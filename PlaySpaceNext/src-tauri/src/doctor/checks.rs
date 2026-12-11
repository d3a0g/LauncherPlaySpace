use super::Finding;
use crate::windows_probe::{powershell, Probe};
use crate::{
    common::{self, no_links},
    library::text,
    performance::{
        hardware::{self, Hardware, Sampler},
        Attempt,
    },
};
use chrono::Datelike;
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use sysinfo::System;
use winreg::{
    enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
    RegKey,
};

const GIB: u64 = 1024 * 1024 * 1024;

pub fn memory(info: &Hardware) -> Finding {
    let mut system = System::new();
    system.refresh_memory();
    let free = system.available_memory();
    if info.ram_bytes == 0 {
        return Finding::new("memory", "unavailable", "memoryApi", "unknown", "");
    }
    let low = free < GIB;
    Finding::new(
        if low { "lowMemory" } else { "memory" },
        if low { "warning" } else { "checked" },
        "memoryApi",
        "high",
        if low { "reviewMemory" } else { "" },
    )
    .number(free as f64 / GIB as f64, "GiB")
}

pub fn volumes(game: Option<&Value>) -> Vec<Finding> {
    let volumes = hardware::volume_list();
    let sys = hardware::system_dir().and_then(|path| drive(&path));
    let game_volume = game.and_then(|g| drive(Path::new(&text(g, "InstallDirectory"))));
    if volumes.is_empty() {
        return vec![Finding::new(
            "diskSpace",
            "unavailable",
            "storageApi",
            "unknown",
            "",
        )];
    }
    volumes
        .into_iter()
        .map(|vol| {
            let system_disk = Some(&vol.drive) == sys.as_ref();
            let key = if system_disk {
                "systemDiskSpace"
            } else if Some(&vol.drive) == game_volume.as_ref() {
                "gameDiskSpace"
            } else {
                "diskSpace"
            };
            let low = vol.free_bytes < if system_disk { 5 * GIB } else { GIB };
            Finding::new(
                key,
                if low { "warning" } else { "checked" },
                "storageApi",
                "high",
                if low { "reviewFreeSpace" } else { "" },
            )
            .number(vol.free_bytes as f64 / GIB as f64, "GiB")
            .detail(vol.drive)
        })
        .collect()
}

fn drive(path: &Path) -> Option<String> {
    let bytes = path.to_str()?.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/'))
    .then(|| format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
}

pub fn graphics(info: &Hardware, temps: bool) -> Vec<Finding> {
    if info.gpus.is_empty() {
        return vec![Finding::new("gpu", "unavailable", "dxgi", "unknown", "")];
    }
    let mut items = Vec::new();
    let sample = temps.then(|| Sampler::new(info, false).sample(true));
    for gpu in &info.gpus {
        items.push(
            Finding::new(
                "gpu",
                if gpu.feature_level.is_some() {
                    "checked"
                } else {
                    "partial"
                },
                "dxgi",
                "high",
                "",
            )
            .detail(gpu.name.clone()),
        );
        let action = match gpu.vendor {
            0x1002 => "amdDriver",
            0x10de => "nvidiaDriver",
            0x8086 => "intelDriver",
            _ => "",
        };
        items.push(
            Finding::new(
                "gpuDriver",
                if gpu.driver.is_some() {
                    "checked"
                } else {
                    "partial"
                },
                "driverRegistry",
                "medium",
                action,
            )
            .detail(gpu.driver.clone().unwrap_or_default()),
        );
        if let Some(sample) = &sample {
            let data = sample.gpus.iter().find(|read| read.key == gpu.key);
            match data.and_then(|read| read.temp) {
                Some(temp) => {
                    let warning = data.and_then(|read| read.warning_temp);
                    let hot = warning.is_some_and(|warning| temp >= warning);
                    items.push(
                        Finding::new(
                            "gpuTemperature",
                            if hot { "warning" } else { "checked" },
                            "wddm",
                            if hot { "medium" } else { "high" },
                            if hot { "reviewCooling" } else { "" },
                        )
                        .number(temp, "°C"),
                    );
                }
                None => items.push(Finding::new(
                    "gpuTemperature",
                    "unsupported",
                    "wddm",
                    "unknown",
                    "",
                )),
            }
        }
    }
    items
}

pub fn device_checks() -> Vec<Finding> {
    let mut flags = 0;
    let connected = unsafe {
        windows_sys::Win32::Networking::WinInet::InternetGetConnectedState(&mut flags, 0)
    } != 0;
    let year = chrono::Local::now().year();
    vec![
        Finding::new(
            "networkStatus",
            if connected { "checked" } else { "offline" },
            "wininet",
            "medium",
            "",
        ),
        Finding::new(
            "localClock",
            if (2020..=2100).contains(&year) {
                "partial"
            } else {
                "warning"
            },
            "windowsClock",
            "medium",
            "clockSettings",
        ),
        Finding::new("webView", "checked", "webviewProcess", "high", "webview"),
    ]
}

fn has_files(path: Option<&Path>, names: &[&str]) -> bool {
    path.is_some_and(|dir| names.iter().all(|name| dir.join(name).is_file()))
}

pub fn components(info: &Hardware) -> Vec<Finding> {
    let mut list = Vec::new();
    let system = hardware::system_dir();
    let x86 = system
        .as_ref()
        .and_then(|dir| dir.parent())
        .map(|base| base.join("SysWOW64"));
    let root = RegKey::predef(HKEY_LOCAL_MACHINE);
    for (arch, dir) in [("x64", system.as_deref()), ("x86", x86.as_deref())] {
        let name = format!(r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\{arch}");
        let installed = [KEY_WOW64_32KEY, KEY_WOW64_64KEY].into_iter().any(|flag| {
            root.open_subkey_with_flags(&name, KEY_READ | flag)
                .is_ok_and(|reg| reg.get_value::<u32, _>("Installed").ok() == Some(1))
        });
        let files = has_files(dir, &["vcruntime140.dll", "msvcp140.dll"]);
        list.push(
            Finding::new(
                "visualCpp",
                if installed && files {
                    "checked"
                } else {
                    "partial"
                },
                "componentProbe",
                "medium",
                "visualCpp",
            )
            .detail(arch.into()),
        );
    }
    list.push(
        Finding::new(
            "directX",
            if info.directx_major.is_some() {
                "checked"
            } else {
                "partial"
            },
            "systemRuntime",
            "high",
            "",
        )
        .detail(
            info.directx_major
                .map(|v| format!("Direct3D {v}"))
                .unwrap_or_default(),
        ),
    );
    let legacy = has_files(
        system.as_deref(),
        &["D3DX9_43.dll", "XInput1_3.dll", "XAudio2_7.dll"],
    );
    list.push(Finding::new(
        "legacyDirectX",
        if legacy { "checked" } else { "partial" },
        "systemRuntime",
        "medium",
        "directX",
    ));
    list
}

pub fn game_checks(profile: &Path, game: &Value) -> Vec<Finding> {
    let executable = text(game, "ExePath");
    let path = Path::new(&executable);
    let steam = text(game, "SteamAppId");
    let via_steam = steam.parse::<u32>().is_ok_and(|n| n > 0)
        && executable == format!("steam://rungameid/{steam}");
    let mut findings = Vec::new();
    let riot = text(game, "LaunchArguments").contains("--launch-product=");
    let action = if riot {
        ""
    } else if !steam.is_empty() {
        "storeVerify"
    } else {
        "rebind"
    };
    if via_steam {
        findings.push(Finding::new(
            "steamRoute",
            "partial",
            "libraryRecord",
            "high",
            "storeVerify",
        ));
    } else if path.is_absolute() && no_links(path).is_ok() {
        let (key, status, next) = match File::open(path) {
            Ok(file) if file.metadata().is_ok_and(|meta| meta.is_file()) => {
                ("executable", "checked", "")
            }
            Ok(_) => ("pathInvalid", "problem", action),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                ("executable", "permission", "")
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                ("executableMissing", "problem", action)
            }
            Err(_) => ("executable", "unavailable", ""),
        };
        findings.push(Finding::new(key, status, "fileProbe", "high", next));
    } else {
        findings.push(Finding::new(
            "pathInvalid",
            "problem",
            "libraryRecord",
            "high",
            action,
        ));
    }
    if !text(game, "InstallDirectory").is_empty() && crate::mods::game_root(game).is_err() {
        findings.push(Finding::new(
            "installFolder",
            "warning",
            "libraryRecord",
            "medium",
            action,
        ));
    }
    let saves = common::str(&game["Care"], "SaveDirectory");
    if !saves.is_empty() {
        let path = Path::new(saves);
        let status = if path.is_absolute() && no_links(path).is_ok() {
            match fs::read_dir(path) {
                Ok(_) => "checked",
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => "permission",
                Err(_) => "warning",
            }
        } else {
            "warning"
        };
        findings.push(Finding::new(
            "saveFolder",
            status,
            "fileProbe",
            "high",
            if status == "checked" { "" } else { "openSaves" },
        ));
    }
    if let Some(last) = Attempt::load(profile, &text(game, "LibraryId")) {
        if let Some(code) = last.exit_code.filter(|code| *code != 0) {
            findings.push(
                Finding::new(
                    super::exception_key(&format!("{code:08x}")),
                    "warning",
                    "launchStatus",
                    "high",
                    "reliability",
                )
                .detail(format!("0x{code:08X}")),
            );
        } else if matches!(last.state.as_str(), "launchFailed" | "targetUnavailable") {
            findings.push(Finding::new(
                "launchUnconfirmed",
                "warning",
                "launchStatus",
                "high",
                if action == "storeVerify" {
                    action
                } else {
                    "reliability"
                },
            ));
        }
        if last.backup_failed {
            findings.push(Finding::new(
                "saveBackup",
                "warning",
                "launchStatus",
                "high",
                "openSaves",
            ));
        }
    }
    if let Some(config) = crate::graphics::doctor_config(game) {
        let status = if config.valid { "checked" } else { "problem" };
        let action = if !config.valid && config.restore_ready {
            "restoreGraphics"
        } else {
            ""
        };
        findings.push(
            Finding::new("graphicsConfig", status, "graphicsAdapter", "high", action)
                .detail(config.file),
        );
    }
    findings
}

pub fn dotnet(game: &Value) -> Vec<Finding> {
    let exe = PathBuf::from(text(game, "ExePath"));
    let config = exe.with_extension("runtimeconfig.json");
    if !config.is_file() || !config.is_absolute() || no_links(&config).is_err() {
        return Vec::new();
    }
    let Ok(data) = crate::performance::storage::read_limited::<Value>(&config, 64 * 1024) else {
        return vec![Finding::new(
            "dotNet",
            "partial",
            "runtimeManifest",
            "unknown",
            "",
        )];
    };
    let options = &data["runtimeOptions"];
    let arch = if architecture(&exe) == Some(0x014c) {
        "ProgramFiles(x86)"
    } else {
        "ProgramFiles"
    };
    let root = std::env::var_os(arch).map(PathBuf::from);
    let frameworks = std::iter::once(&options["framework"])
        .chain(options["frameworks"].as_array().into_iter().flatten());
    frameworks
        .filter_map(|v| {
            let name = common::str(v, "name");
            if !matches!(
                name,
                "Microsoft.NETCore.App"
                    | "Microsoft.WindowsDesktop.App"
                    | "Microsoft.AspNetCore.App"
            ) {
                return None;
            }
            let version = common::str(v, "version");
            if version.len() > 25 || !version.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
                return None;
            }
            let required = version_tuple(version)?;
            let exact = matches!(common::str(options, "rollForward"), "Disable");
            let suitable = root
                .as_ref()
                .and_then(|root| fs::read_dir(root.join("dotnet/shared").join(name)).ok())
                .into_iter()
                .flatten()
                .take(100)
                .flatten()
                .any(|entry| {
                    let found = entry.file_name();
                    let parsed = found.to_str().and_then(version_tuple);
                    if exact {
                        parsed == Some(required)
                    } else {
                        parsed.is_some_and(|v| {
                            (v.0, v.1) == (required.0, required.1) && v.2 >= required.2
                        })
                    }
                });
            Some(
                Finding::new(
                    "dotNet",
                    if suitable { "checked" } else { "partial" },
                    "runtimeManifest",
                    "medium",
                    if suitable { "" } else { "dotNet" },
                )
                .detail(format!("{name} {version}")),
            )
        })
        .collect()
}

fn architecture(exe: &Path) -> Option<u16> {
    no_links(exe).ok()?;
    let mut file = File::open(exe).ok()?;
    let mut header = [0; 64];
    file.read_exact(&mut header).ok()?;
    if &header[..2] != b"MZ" {
        return None;
    }
    let start = u32::from_le_bytes(header[60..64].try_into().ok()?);
    if start > 1024 * 1024 {
        return None;
    }
    file.seek(SeekFrom::Start(u64::from(start))).ok()?;
    let mut machine = [0; 6];
    file.read_exact(&mut machine).ok()?;
    (&machine[..4] == b"PE\0\0").then(|| u16::from_le_bytes([machine[4], machine[5]]))
}

fn version_tuple(v: &str) -> Option<(u32, u32, u32)> {
    let mut parts = v.split('.');
    let result = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(result)
}

pub fn gaming_services(game: &Value, cancel: &AtomicBool) -> Option<Finding> {
    let path = text(game, "ExePath").to_lowercase().replace('\\', "/");
    if !path.contains("/windowsapps/") {
        return None;
    }
    let result = powershell(Probe::GamingServices, cancel);
    let (status, version) = match result {
        Ok(probe) if probe["service"] == true && !common::str(&probe, "version").is_empty() => {
            ("checked", common::str(&probe, "version").to_owned())
        }
        Ok(_) => ("partial", String::new()),
        Err(reason) => (reason, String::new()),
    };
    Some(Finding::new("gamingServices", status, "packageService", "medium", "").detail(version))
}

pub fn physical_disks(cancel: &AtomicBool) -> Vec<Finding> {
    match powershell(Probe::Disks, cancel) {
        Ok(value) => {
            let mut list = Vec::new();
            for disk in value["disks"].as_array().into_iter().flatten() {
                let key = if disk["bus"] == 17 {
                    "nvmeStatus"
                } else {
                    "physicalDisk"
                };
                let media = match disk["media"].as_u64() {
                    Some(3) => "HDD",
                    Some(4) => "SSD",
                    _ => "",
                };
                let status = health(&disk["health"]);
                list.push(
                    Finding::new(
                        key,
                        status,
                        "storageCim",
                        "high",
                        if status == "checked" {
                            ""
                        } else {
                            "reliability"
                        },
                    )
                    .detail(media.into()),
                );
                if let Some(temp) = disk["temperature"]
                    .as_f64()
                    .filter(|v| (1.0..=120.).contains(v))
                {
                    list.push(
                        Finding::new("diskTemp", "checked", "storageCim", "high", "")
                            .number(temp, "°C"),
                    );
                }
                let errors = [disk["readErrors"].as_u64(), disk["writeErrors"].as_u64()];
                if errors.iter().any(Option::is_some) {
                    let total = errors
                        .into_iter()
                        .flatten()
                        .fold(0_u64, u64::saturating_add);
                    list.push(
                        Finding::new(
                            "diskErrors",
                            if total > 0 { "warning" } else { "checked" },
                            "storageCim",
                            "high",
                            if total > 0 { "reliability" } else { "" },
                        )
                        .number(total as f64, "events"),
                    );
                } else {
                    list.push(Finding::new(
                        "smartCounters",
                        if disk["denied"] == true {
                            "permission"
                        } else {
                            "unsupported"
                        },
                        "storageCim",
                        "unknown",
                        "",
                    ));
                }
            }
            for vol in value["volumes"].as_array().into_iter().flatten() {
                let letter = common::str(vol, "drive");
                if letter.len() == 1 && letter.as_bytes()[0].is_ascii_alphabetic() {
                    list.push(
                        Finding::new(
                            "volumeHealth",
                            health(&vol["health"]),
                            "storageCim",
                            "medium",
                            "",
                        )
                        .detail(format!("{letter}:")),
                    );
                }
            }
            if list.is_empty() {
                list.push(Finding::new(
                    "physicalDisk",
                    "unavailable",
                    "storageCim",
                    "unknown",
                    "",
                ));
            }
            list
        }
        Err(reason) => vec![Finding::new(
            "physicalDisk",
            reason,
            "storageCim",
            "unknown",
            "",
        )],
    }
}

fn health(value: &Value) -> &'static str {
    match value.as_u64() {
        Some(0) => "checked",
        Some(1) => "warning",
        Some(2) => "problem",
        _ => "partial",
    }
}

pub fn game_log(game: &Value) -> Option<Finding> {
    let path = match text(game, "SteamAppId").as_str() {
        "892970" => PathBuf::from(std::env::var_os("USERPROFILE")?)
            .join("AppData/LocalLow/IronGate/Valheim/Player.log"),
        _ => return None,
    };
    no_links(&path).ok()?;
    let mut file = File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if metadata.modified().ok()?.elapsed().ok()?.as_secs() > 86_400 {
        return None;
    }
    file.seek(SeekFrom::Start(metadata.len().saturating_sub(65_536)))
        .ok()?;
    let mut bytes = Vec::new();
    file.take(65_536).read_to_end(&mut bytes).ok()?;
    let log = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    let key =
        if log.contains("d3d11: failed to create") || log.contains("dxgi_error_device_removed") {
            "gpuDeviceLost"
        } else if log.contains("system.outofmemoryexception") {
            "outOfMemory"
        } else if log.contains("dllnotfoundexception") {
            "missingDll"
        } else {
            "gameLogSample"
        };
    Some(Finding::new(
        key,
        if key == "gameLogSample" {
            "checked"
        } else {
            "warning"
        },
        "gameEngineLog",
        "medium",
        if key == "gameLogSample" {
            ""
        } else {
            "reliability"
        },
    ))
}

pub fn managed_mods(game: &Value, cancel: &AtomicBool) -> Option<Finding> {
    let (checked, issues, partial) = crate::mods::doctor_audit(game, cancel)?;
    if checked == 0 && !partial {
        return None;
    }
    let status = if issues > 0 {
        "warning"
    } else if partial {
        "partial"
    } else {
        "checked"
    };
    Some(
        Finding::new(
            "managedMods",
            status,
            "modOwnership",
            "high",
            if issues > 0 { "openMods" } else { "" },
        )
        .number(issues as f64, "files"),
    )
}
