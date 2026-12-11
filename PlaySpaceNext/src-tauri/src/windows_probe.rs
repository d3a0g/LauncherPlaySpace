use crate::performance::hardware::system_dir;
use serde_json::Value;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub enum Probe {
    Disks,
    GamingServices,
    ExternalSensors,
}

pub fn powershell(
    probe: Probe,
    cancelled: &AtomicBool,
) -> std::result::Result<Value, &'static str> {
    let script = match probe {
        Probe::Disks => {
            r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
try {
 $disks = @(Get-PhysicalDisk | Select-Object -First 24 | ForEach-Object {
  $d = $_
  $r = $null
  $denied = $false
  try { $r = Get-StorageReliabilityCounter -PhysicalDisk $d -ErrorAction Stop }
  catch { $denied = ($_.CategoryInfo.Category -eq 'PermissionDenied' -or $_.Exception.StatusCode -eq 'AccessDenied' -or $_.Exception.HResult -in @(-2147024891,-2147217405)) }
  [pscustomobject]@{
   media = $d.CimInstanceProperties['MediaType'].Value
   bus = $d.CimInstanceProperties['BusType'].Value
   health = $d.CimInstanceProperties['HealthStatus'].Value
   denied = $denied
   temperature = $r.Temperature
   readErrors = $r.ReadErrorsUncorrected
   writeErrors = $r.WriteErrorsUncorrected
   size = $d.Size
  }
 })
 $volumes = @(Get-Volume | Where-Object DriveLetter | Select-Object -First 32 | ForEach-Object {
  [pscustomobject]@{drive = [string]$_.DriveLetter; health = $_.CimInstanceProperties['HealthStatus'].Value}
 })
 [pscustomobject]@{disks=$disks; volumes=$volumes} | ConvertTo-Json -Compress -Depth 4
} catch {
 [pscustomobject]@{accessDenied=($_.Exception.HResult -eq -2147024891); unavailable=$true} | ConvertTo-Json -Compress
}"#
        }
        Probe::ExternalSensors => {
            r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
try {
 $namespace = 'root\LibreHardwareMonitor'
 $hardware = @(Get-CimInstance -Namespace $namespace -ClassName Hardware | Select-Object -First 24 Name,Identifier,HardwareType)
 $readings = @(Get-CimInstance -Namespace $namespace -ClassName Sensor -Filter "SensorType='Temperature' OR SensorType='Power' OR SensorType='Clock' OR SensorType='Fan'" |
  Select-Object -First 180 Name,Parent,SensorType,Value)
 [pscustomobject]@{hardware=$hardware; readings=$readings} | ConvertTo-Json -Compress -Depth 4
} catch {
 [pscustomobject]@{accessDenied=($_.Exception.HResult -eq -2147024891); unavailable=$true} | ConvertTo-Json -Compress
}"#
        }
        Probe::GamingServices => {
            r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ErrorActionPreference = 'Stop'
try {
 $package = Get-AppxPackage -Name 'Microsoft.GamingServices' | Select-Object -First 1
 $service = Get-Service -Name 'GamingServices' -ErrorAction SilentlyContinue
 [pscustomobject]@{version=[string]$package.Version; service=[bool]$service} | ConvertTo-Json -Compress
} catch {
 [pscustomobject]@{accessDenied=($_.Exception.HResult -eq -2147024891); unavailable=$true} | ConvertTo-Json -Compress
}"#
        }
    };
    let system = system_dir().ok_or("unsupported")?;
    let exe = system.join("WindowsPowerShell/v1.0/powershell.exe");
    if crate::common::no_links(&exe).is_err() || !exe.is_file() {
        return Err("unsupported");
    }
    let mut child = Command::new(exe)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        .current_dir(&system)
        .env("PATH", &system)
        .env(
            "PSModulePath",
            system.join("WindowsPowerShell/v1.0/Modules"),
        )
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                "permission"
            } else {
                "unsupported"
            }
        })?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("unavailable");
    };
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(65537).read_to_end(&mut bytes).ok()?;
        (bytes.len() <= 65536).then_some(bytes)
    });
    let started = Instant::now();
    loop {
        if cancelled.load(Ordering::Relaxed) || started.elapsed() > Duration::from_secs(12) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(if cancelled.load(Ordering::Relaxed) {
                "cancelled"
            } else {
                "timeout"
            });
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().ok().flatten().ok_or("unavailable")?;
                if !status.success() {
                    return Err("unavailable");
                }
                let value: Value = serde_json::from_slice(&bytes).map_err(|_| "unavailable")?;
                return match (
                    value["accessDenied"].as_bool(),
                    value["unavailable"].as_bool(),
                ) {
                    (Some(true), _) => Err("permission"),
                    (_, Some(true)) => Err("unavailable"),
                    _ => Ok(value),
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err("unavailable");
            }
        }
    }
}
