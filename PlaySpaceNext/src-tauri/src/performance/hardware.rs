use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use sysinfo::{CpuRefreshKind, DiskKind, Disks, Networks, System};
use windows::Wdk::Graphics::Direct3D::*;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*};
use windows_sys::Win32::{Graphics::Gdi::*, System::Performance::*};
use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hardware {
    pub cpu: String,
    pub physical_cores: Option<usize>,
    pub logical_cores: usize,
    pub cpu_mhz: Option<u64>,
    pub ram_bytes: u64,
    pub board: Option<String>,
    pub windows: String,
    pub directx_major: Option<u8>,
    pub gpus: Vec<Gpu>,
    pub displays: Vec<Display>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Gpu {
    pub key: String,
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub dedicated_bytes: u64,
    pub shared_bytes: u64,
    pub driver: Option<String>,
    pub feature_level: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Display {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub hertz: Option<u32>,
    pub primary: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
    pub drive: String,
    pub kind: &'static str,
    pub filesystem: String,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sample {
    pub at: i64,
    pub cpu: Option<f64>,
    pub cores: Vec<f32>,
    pub cpu_mhz: Option<u64>,
    pub cpu_temp: Option<f64>,
    pub cpu_watts: Option<f64>,
    pub ram_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub disk_percent: Option<f64>,
    pub read_bps: Option<f64>,
    pub write_bps: Option<f64>,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
    pub uptime: u64,
    pub gpus: Vec<GpuSample>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GpuSample {
    pub key: String,
    pub busy: Option<f64>,
    pub dedicated_bytes: Option<u64>,
    pub shared_bytes: Option<u64>,
    pub temp: Option<f64>,
    pub warning_temp: Option<f64>,
    pub hotspot: Option<f64>,
    pub mhz: Option<f64>,
    pub memory_mhz: Option<f64>,
    pub fan_rpm: Option<u32>,
    pub power_percent: Option<f64>,
    pub watts: Option<f64>,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn display_text(text: &[u16]) -> String {
    let end = text.iter().position(|&n| n == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end]).trim().to_owned()
}

fn clean(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && !text.eq_ignore_ascii_case("To Be Filled By O.E.M."))
        .then(|| text.chars().filter(|c| !c.is_control()).take(128).collect())
}

pub(crate) fn system_dir() -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    let len = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            buffer.as_mut_ptr(),
            buffer.len() as u32,
        )
    } as usize;
    (len > 0 && len < buffer.len()).then(|| {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        PathBuf::from(OsString::from_wide(&buffer[..len]))
    })
}

pub(crate) fn volume_list() -> Vec<Volume> {
    Disks::new_with_refreshed_list()
        .iter()
        .filter_map(|disk| {
            let mount = disk.mount_point().to_str()?.as_bytes();
            if mount.len() != 3 || !mount[0].is_ascii_alphabetic() || &mount[1..] != b":\\" {
                return None;
            }
            Some(Volume {
                drive: format!("{}:", (mount[0] as char).to_ascii_uppercase()),
                kind: match disk.kind() {
                    DiskKind::SSD => "ssd",
                    DiskKind::HDD => "hdd",
                    _ => "unknown",
                },
                filesystem: disk
                    .file_system()
                    .to_string_lossy()
                    .chars()
                    .take(16)
                    .collect(),
                free_bytes: disk.available_space(),
                total_bytes: disk.total_space(),
            })
        })
        .collect()
}

fn displays() -> Vec<Display> {
    let mut result = Vec::new();
    for i in 0..32 {
        // The size fields identify the ABI of the initialized output structures.
        let mut adapter: DISPLAY_DEVICEW = unsafe { zeroed() };
        adapter.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(null(), i, &mut adapter, 0) } == 0 {
            break;
        }
        if adapter.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0
            || adapter.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0
        {
            continue;
        }
        let mut mode: DEVMODEW = unsafe { zeroed() };
        mode.dmSize = size_of::<DEVMODEW>() as u16;
        if unsafe {
            EnumDisplaySettingsW(
                adapter.DeviceName.as_ptr(),
                ENUM_CURRENT_SETTINGS,
                &mut mode,
            )
        } == 0
        {
            continue;
        }
        let mut monitor: DISPLAY_DEVICEW = unsafe { zeroed() };
        monitor.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        let found = unsafe { EnumDisplayDevicesW(adapter.DeviceName.as_ptr(), 0, &mut monitor, 0) };
        let name = if found != 0 {
            display_text(&monitor.DeviceString)
        } else {
            String::new()
        };
        result.push(Display {
            name,
            width: mode.dmPelsWidth,
            height: mode.dmPelsHeight,
            hertz: (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency),
            primary: adapter.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0,
        });
    }
    result
}

fn driver_version(vendor: u32, device: u32, subsystem: u32, name: &str) -> Option<String> {
    let root = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        )
        .ok()?;
    let key = format!(r"pci\ven_{vendor:04x}&dev_{device:04x}");
    let subsystem = format!("&subsys_{subsystem:08x}");
    let mut exact = Vec::new();
    let mut compatible = Vec::new();
    for entry in root.enum_keys().take(128).flatten() {
        let Ok(device_key) = root.open_subkey(entry) else {
            continue;
        };
        let Ok(hardware_id) = device_key.get_value::<String, _>("MatchingDeviceId") else {
            continue;
        };
        let desc: String = device_key.get_value("DriverDesc").unwrap_or_default();
        let hardware_id = hardware_id.to_ascii_lowercase();
        if !hardware_id.starts_with(&key) || !desc.eq_ignore_ascii_case(name) {
            continue;
        }
        let Some(version) = device_key
            .get_value::<String, _>("DriverVersion")
            .ok()
            .and_then(|v| clean(&v))
        else {
            continue;
        };
        if hardware_id.contains(&subsystem) {
            exact.push(version);
        } else {
            compatible.push(version);
        }
    }
    let candidates = if exact.is_empty() {
        &mut compatible
    } else {
        &mut exact
    };
    candidates.sort();
    candidates.dedup();
    (candidates.len() == 1).then(|| candidates[0].clone())
}

fn feature_level(adapter: &IDXGIAdapter1) -> Option<String> {
    let levels = [
        D3D_FEATURE_LEVEL_12_1,
        D3D_FEATURE_LEVEL_12_0,
        D3D_FEATURE_LEVEL_11_1,
        D3D_FEATURE_LEVEL_11_0,
        D3D_FEATURE_LEVEL_10_1,
        D3D_FEATURE_LEVEL_10_0,
        D3D_FEATURE_LEVEL_9_3,
        D3D_FEATURE_LEVEL_9_2,
        D3D_FEATURE_LEVEL_9_1,
    ];
    let mut level = D3D_FEATURE_LEVEL::default();
    unsafe {
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            Some(&levels),
            D3D11_SDK_VERSION,
            None,
            Some(&mut level),
            None,
        )
        .ok()?;
    }
    Some(format!(
        "{}.{}",
        (level.0 >> 12) & 0xF,
        (level.0 >> 8) & 0xF
    ))
}

pub fn inventory() -> Hardware {
    let mut system = System::new();
    system.refresh_cpu_list(CpuRefreshKind::nothing().with_frequency());
    system.refresh_memory();
    let cpu = system.cpus().first();
    let board = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")
        .ok()
        .and_then(|bios| {
            let maker: String = bios.get_value("BaseBoardManufacturer").unwrap_or_default();
            let model: String = bios.get_value("BaseBoardProduct").ok()?;
            clean(&format!("{maker} {model}"))
        });
    let directx_major = system_dir().and_then(|dir| {
        [(12, "d3d12.dll"), (11, "d3d11.dll"), (9, "d3d9.dll")]
            .into_iter()
            .find_map(|(major, dll)| dir.join(dll).is_file().then_some(major))
    });
    let mut gpus = Vec::new();
    if let Ok(factory) = unsafe { CreateDXGIFactory1::<IDXGIFactory1>() } {
        for index in 0..16 {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
                break;
            };
            let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let name = display_text(&desc.Description);
            gpus.push(Gpu {
                key: format!(
                    "{:08x}:{:08x}",
                    desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
                ),
                driver: driver_version(desc.VendorId, desc.DeviceId, desc.SubSysId, &name),
                feature_level: feature_level(&adapter),
                name,
                vendor: desc.VendorId,
                device: desc.DeviceId,
                dedicated_bytes: desc.DedicatedVideoMemory as u64,
                shared_bytes: desc.SharedSystemMemory as u64,
            });
        }
    }
    Hardware {
        cpu: cpu.map(|c| c.brand().trim().to_owned()).unwrap_or_default(),
        physical_cores: system.physical_core_count(),
        logical_cores: system.cpus().len(),
        cpu_mhz: cpu.map(|c| c.frequency()).filter(|&value| value > 0),
        ram_bytes: system.total_memory(),
        board,
        windows: System::long_os_version().unwrap_or_default(),
        directx_major,
        gpus,
        displays: displays(),
    }
}

fn temp(value: u32) -> Option<f64> {
    (100..=1500)
        .contains(&value)
        .then_some(f64::from(value) / 10.)
}

fn mhz(value: u64) -> Option<f64> {
    (1_000_000..=50_000_000_000)
        .contains(&value)
        .then_some(value as f64 / 1e6)
}

struct Adapter(u32);

impl Adapter {
    fn open(key: &str) -> Option<Self> {
        let (high, low) = key.split_once(':')?;
        let mut adapter = D3DKMT_OPENADAPTERFROMLUID {
            AdapterLuid: LUID {
                HighPart: u32::from_str_radix(high, 16).ok()? as i32,
                LowPart: u32::from_str_radix(low, 16).ok()?,
            },
            hAdapter: 0,
        };
        (unsafe { D3DKMTOpenAdapterFromLuid(&mut adapter) }.0 == 0)
            .then_some(Self(adapter.hAdapter))
    }

    fn query<T>(&self, kind: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> bool {
        let mut query = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.0,
            Type: kind,
            pPrivateDriverData: (data as *mut T).cast(),
            PrivateDriverDataSize: size_of::<T>() as u32,
        };
        // Each caller supplies the WDK structure that matches the query kind.
        unsafe { D3DKMTQueryAdapterInfo(&mut query) }.0 == 0
    }

    fn warning_temp(&self) -> Option<f64> {
        let mut caps: D3DKMT_ADAPTER_PERFDATACAPS = unsafe { zeroed() };
        self.query(KMTQAITYPE_ADAPTERPERFDATA_CAPS, &mut caps)
            .then(|| temp(caps.TemperatureWarning))
            .flatten()
    }

    fn fill(&self, sample: &mut GpuSample, temperatures: bool) {
        let mut perf: D3DKMT_ADAPTER_PERFDATA = unsafe { zeroed() };
        if self.query(KMTQAITYPE_ADAPTERPERFDATA, &mut perf) {
            sample.temp = temperatures.then(|| temp(perf.Temperature)).flatten();
            sample.fan_rpm = (0 < perf.FanRPM && perf.FanRPM <= 25_000).then_some(perf.FanRPM);
            sample.memory_mhz = mhz(perf.MemoryFrequency);
            sample.power_percent =
                (0 < perf.Power && perf.Power <= 3_000).then_some(f64::from(perf.Power) / 10.);
        }
        let mut node: D3DKMT_NODE_PERFDATA = unsafe { zeroed() };
        if self.query(KMTQAITYPE_NODEPERFDATA, &mut node) {
            sample.mhz = mhz(node.Frequency);
        }
    }
}

impl Drop for Adapter {
    fn drop(&mut self) {
        let _ = unsafe { D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: self.0 }) };
    }
}

#[derive(Default)]
struct Pdh {
    query: isize,
    engine: isize,
    dedicated: isize,
    shared: isize,
    disk: isize,
    read: isize,
    write: isize,
    ticks: u32,
    buffer: Vec<u64>,
}

impl Pdh {
    fn new(disks: bool) -> Self {
        let mut pdh = Self::default();
        if unsafe { PdhOpenQueryW(null(), 0, &mut pdh.query) } != 0 {
            return pdh;
        }
        let add = |name| {
            let mut counter = 0;
            if unsafe { PdhAddEnglishCounterW(pdh.query, wide(name).as_ptr(), 0, &mut counter) }
                != 0
            {
                return 0;
            }
            counter
        };
        pdh.engine = add(r"\GPU Engine(*)\Utilization Percentage");
        pdh.dedicated = add(r"\GPU Adapter Memory(*)\Dedicated Usage");
        pdh.shared = add(r"\GPU Adapter Memory(*)\Shared Usage");
        if disks {
            pdh.disk = add(r"\PhysicalDisk(_Total)\% Disk Time");
            pdh.read = add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
            pdh.write = add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
        }
        pdh
    }

    fn collect(&mut self) {
        if self.query != 0 && unsafe { PdhCollectQueryData(self.query) } == 0 {
            self.ticks = self.ticks.saturating_add(1);
        } else {
            self.ticks = 0;
        }
    }

    fn number(value: PDH_FMT_COUNTERVALUE) -> Option<f64> {
        if value.CStatus > 1 {
            return None;
        }
        let scalar = unsafe { value.Anonymous.doubleValue };
        (scalar.is_finite() && scalar >= 0.).then_some(scalar)
    }

    fn scalar(&self, counter: isize) -> Option<f64> {
        if self.ticks < 2 || counter == 0 {
            return None;
        }
        let mut value = unsafe { zeroed() };
        (unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, null_mut(), &mut value) }
            == 0)
            .then(|| Self::number(value))
            .flatten()
    }

    fn array(&mut self, counter: isize, mut visit: impl FnMut(&str, f64)) {
        if self.ticks < 2 || counter == 0 {
            return;
        }
        let mut bytes = 0;
        let mut count = 0;
        let result = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                null_mut(),
            )
        };
        if result != PDH_MORE_DATA || bytes == 0 || bytes > 4 * 1024 * 1024 {
            return;
        }
        self.buffer.resize((bytes as usize).div_ceil(8), 0);
        let start = self.buffer.as_mut_ptr();
        let result = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut bytes,
                &mut count,
                start.cast(),
            )
        };
        if result != 0 || count as usize > bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()
        {
            return;
        }
        // PDH returns an array followed by names located in this same aligned buffer.
        let items = unsafe {
            std::slice::from_raw_parts(start.cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(), count as usize)
        };
        let begin = start as usize;
        let end = begin + bytes as usize;
        for item in items {
            let ptr = item.szName as usize;
            if ptr < begin || ptr >= end || ptr % 2 != 0 {
                continue;
            }
            let name =
                unsafe { std::slice::from_raw_parts(item.szName, ((end - ptr) / 2).min(512)) };
            if let Some(value) = Self::number(item.FmtValue) {
                visit(&display_text(name), value);
            }
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        if self.query != 0 {
            let _ = unsafe { PdhCloseQuery(self.query) };
        }
    }
}

fn gpu_instance(name: &str) -> Option<(String, &str)> {
    let rest = name.split_once("luid_0x")?.1;
    let (high, rest) = rest.split_once("_0x")?;
    let (low, physical) = rest.split_once("_phys_")?;
    let high = u32::from_str_radix(high, 16).ok()?;
    let low = u32::from_str_radix(low, 16).ok()?;
    Some((format!("{high:08x}:{low:08x}"), physical))
}

pub struct Sampler {
    system: System,
    network: Networks,
    pdh: Pdh,
    adapters: Vec<(String, Option<Adapter>, Option<f64>)>,
    last: Option<std::time::Instant>,
    frequency_read: Option<std::time::Instant>,
}

impl Sampler {
    pub fn new(info: &Hardware, disks: bool) -> Self {
        let adapters = info
            .gpus
            .iter()
            .map(|gpu| {
                let adapter = Adapter::open(&gpu.key);
                let warning = adapter.as_ref().and_then(Adapter::warning_temp);
                (gpu.key.clone(), adapter, warning)
            })
            .collect();
        Self {
            system: System::new(),
            network: Networks::new_with_refreshed_list(),
            pdh: Pdh::new(disks),
            adapters,
            last: None,
            frequency_read: None,
        }
    }

    pub fn sample(&mut self, temperatures: bool) -> Sample {
        let previous = self.last.replace(std::time::Instant::now());
        self.system.refresh_cpu_usage();
        if self
            .frequency_read
            .is_none_or(|last| last.elapsed().as_secs() >= 5)
        {
            self.system.refresh_cpu_frequency();
            self.frequency_read = Some(std::time::Instant::now());
        }
        self.system.refresh_memory();
        self.pdh.collect();
        self.network.refresh(true);
        let speeds = previous
            .filter(|_| !self.network.is_empty())
            .map(|previous| {
                let elapsed = previous.elapsed().as_secs_f64().max(0.1);
                let received: f64 = self
                    .network
                    .iter()
                    .map(|(_, net)| net.received() as f64)
                    .sum();
                let transmitted: f64 = self
                    .network
                    .iter()
                    .map(|(_, net)| net.transmitted() as f64)
                    .sum();
                (received / elapsed, transmitted / elapsed)
            });

        let mut engines = HashMap::<(String, String), f64>::new();
        self.pdh.array(self.pdh.engine, |name, value| {
            if let Some((key, engine)) = gpu_instance(name) {
                *engines.entry((key, engine.to_string())).or_default() += value;
            }
        });
        let mut busiest = BTreeMap::<String, f64>::new();
        for ((key, _), value) in engines {
            let busy = busiest.entry(key).or_default();
            *busy = busy.max(value.clamp(0., 100.));
        }
        let mut dedicated = BTreeMap::<String, f64>::new();
        self.pdh.array(self.pdh.dedicated, |name, value| {
            if let Some((key, physical)) = gpu_instance(name) {
                if physical == "0" {
                    dedicated.insert(key, value);
                }
            }
        });
        let mut shared = BTreeMap::<String, f64>::new();
        self.pdh.array(self.pdh.shared, |name, value| {
            if let Some((key, physical)) = gpu_instance(name) {
                if physical == "0" {
                    shared.insert(key, value);
                }
            }
        });

        let gpus = self
            .adapters
            .iter()
            .map(|(key, adapter, warning)| {
                let mut sample = GpuSample {
                    key: key.clone(),
                    busy: busiest.get(key).copied(),
                    dedicated_bytes: dedicated.get(key).map(|v| *v as u64),
                    shared_bytes: shared.get(key).map(|v| *v as u64),
                    warning_temp: temperatures.then_some(*warning).flatten(),
                    ..GpuSample::default()
                };
                if let Some(adapter) = adapter {
                    adapter.fill(&mut sample, temperatures);
                }
                sample
            })
            .collect();
        Sample {
            at: chrono::Utc::now().timestamp_millis(),
            cpu: previous
                .filter(|_| !self.system.cpus().is_empty())
                .map(|_| f64::from(self.system.global_cpu_usage())),
            cores: previous
                .map(|_| {
                    self.system
                        .cpus()
                        .iter()
                        .take(512)
                        .map(|cpu| cpu.cpu_usage())
                        .collect()
                })
                .unwrap_or_default(),
            cpu_mhz: self
                .system
                .cpus()
                .iter()
                .map(|cpu| cpu.frequency())
                .max()
                .filter(|&mhz| mhz > 0),
            ram_bytes: (self.system.total_memory() > 0).then(|| self.system.used_memory()),
            available_bytes: (self.system.total_memory() > 0)
                .then(|| self.system.available_memory()),
            disk_percent: self.pdh.scalar(self.pdh.disk).map(|value| value.min(100.)),
            read_bps: self.pdh.scalar(self.pdh.read),
            write_bps: self.pdh.scalar(self.pdh.write),
            rx_bps: speeds.map(|speed| speed.0),
            tx_bps: speeds.map(|speed| speed.1),
            uptime: System::uptime(),
            gpus,
            ..Sample::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wddm_counters_are_associated_by_full_adapter_luid() {
        assert_eq!(
            gpu_instance("pid_948_luid_0x00000000_0x00007DF3_phys_0_eng_0_engtype_3D"),
            Some(("00000000:00007df3".into(), "0_eng_0_engtype_3D"))
        );
        assert_eq!(
            gpu_instance("luid_0x0000abcd_0x00007df3_phys_0"),
            Some(("0000abcd:00007df3".into(), "0"))
        );
        assert_eq!(gpu_instance("other"), None);
        assert!(temp(0).is_none());
        assert_eq!(temp(984), Some(98.4));
    }
}
