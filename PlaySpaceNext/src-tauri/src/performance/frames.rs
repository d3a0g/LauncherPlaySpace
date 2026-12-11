use super::hardware::system_dir;
use crate::common::{atomic, err, id, no_links, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read};
use std::mem::{size_of, zeroed};
use std::os::windows::{
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::CommandExt,
};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::null;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::{
    Diagnostics::Etw::{
        ControlTraceW, CONTROLTRACE_HANDLE, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_PROPERTIES,
    },
    JobObjects::*,
    Threading::{CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION},
};

pub const VERSION: &str = "2.6.1";
pub const SHA256: &str = "809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a";
pub const RELEASE: &str = "https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1";
const EXE: &str = "PresentMon-2.6.1-x64.exe";
const LIMIT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_STREAMS: usize = 6;
const MAX_FRAMES: usize = 300_000;

fn provider(profile: &Path) -> PathBuf {
    profile.join("performance/provider/2.6.1").join(EXE)
}

fn verified(source: &Path) -> Result<(File, Vec<u8>)> {
    no_links(source).map_err(|_| "providerRejected".to_string())?;
    if !source.is_absolute()
        || !source
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
    {
        return Err("providerRejected".into());
    }
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(source)
        .map_err(|_| "providerMissing".to_string())?;
    if !file.metadata().map_err(err)?.is_file() {
        return Err("providerRejected".into());
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(LIMIT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > LIMIT_BYTES || format!("{:x}", Sha256::digest(&bytes)) != SHA256 {
        return Err("providerRejected".into());
    }
    Ok((file, bytes))
}

pub fn install(profile: &Path, source: &Path) -> Result<()> {
    let (guard, bytes) = verified(source)?;
    let target = provider(profile);
    if source == target {
        return Ok(());
    }
    drop(guard);
    atomic(&target, &bytes).map_err(|_| "providerInstallFailed".into())
}

pub fn status(profile: &Path) -> &'static str {
    let path = provider(profile);
    if no_links(&path).is_err() {
        "providerRejected"
    } else if path.is_file() {
        if verified(&path).is_ok() {
            "providerInstalled"
        } else {
            "providerRejected"
        }
    } else {
        "providerMissing"
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Point {
    pub second: u32,
    pub mean_ms: f64,
    pub max_ms: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Statistics {
    pub count: usize,
    pub mean_ms: f64,
    pub average_fps: f64,
    pub median_fps: f64,
    pub min_fps: f64,
    pub max_fps: f64,
    pub low1: Option<f64>,
    pub low01: Option<f64>,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub spikes: usize,
    pub measured_seconds: f64,
    pub generated_frames: u64,
    pub frame_type_available: bool,
    pub sync_interval: Option<u32>,
    pub points: Vec<Point>,
}

fn statistics(mut samples: Vec<f32>) -> Option<Statistics> {
    if samples.is_empty() {
        return None;
    }
    let count = samples.len();
    let sum = samples.iter().map(|&value| f64::from(value)).sum::<f64>();
    let mean = sum / count as f64;
    samples.sort_unstable_by(f32::total_cmp);
    let median = (f64::from(samples[count / 2]) + f64::from(samples[(count - 1) / 2])) / 2.;
    let percentile = |p: usize| f64::from(samples[(count * p).div_ceil(100) - 1]);
    let low = |denominator: usize| {
        if count < denominator {
            return None;
        }
        let n = count.div_ceil(denominator);
        let slow_sum = samples[count - n..]
            .iter()
            .map(|&value| f64::from(value))
            .sum::<f64>();
        Some(1000. * n as f64 / slow_sum)
    };
    Some(Statistics {
        count,
        mean_ms: mean,
        average_fps: 1000. / mean,
        median_fps: 1000. / median,
        min_fps: 1000. / f64::from(samples[count - 1]),
        max_fps: 1000. / f64::from(samples[0]),
        low1: low(100),
        low01: low(1_000),
        p95_ms: percentile(95),
        p99_ms: percentile(99),
        spikes: samples
            .iter()
            .filter(|&&ms| f64::from(ms) >= (median * 2.).max(50.))
            .count(),
        measured_seconds: sum / 1000.,
        ..Statistics::default()
    })
}

#[derive(Default)]
struct Bin {
    total: f64,
    max: f64,
    count: u64,
}

impl Bin {
    fn add(&mut self, ms: f64) {
        self.total += ms;
        self.max = self.max.max(ms);
        self.count += 1;
    }

    fn mean(&self) -> f64 {
        self.total / self.count as f64
    }

    fn merge(&mut self, next: &Self) {
        self.total += next.total;
        self.max = self.max.max(next.max);
        self.count += next.count;
    }
}

#[derive(Default)]
struct Stream {
    intervals: Vec<f32>,
    first_qpc: Option<f64>,
    bins: BTreeMap<u32, Bin>,
    recent_second: u32,
    recent: Bin,
    latest: Option<Instant>,
    limit: bool,
    generated: u64,
    classified: bool,
    sync_interval: Option<u32>,
    mixed_sync: bool,
}

impl Stream {
    fn add(&mut self, row: Row<'_>) {
        match row.kind {
            "Intel XeSS-FG" | "AMD AFMF" | "NVIDIA DLSS-FG" => {
                self.generated += 1;
                self.classified = true;
                return;
            }
            "Repeated" => return,
            _ => {}
        }
        let Some(ms) = row.ms else { return };
        self.classified |= row.kind == "Application";
        if let Some(sync) = row.sync {
            self.mixed_sync |= self.sync_interval.is_some_and(|old| old != sync);
            self.sync_interval = Some(sync);
        }
        let origin = *self.first_qpc.get_or_insert(row.qpc);
        let second = ((row.qpc - origin) / 1000.).max(0.) as u32;
        if second > 14_400 || self.intervals.len() >= MAX_FRAMES {
            self.limit = true;
            return;
        }
        if second != self.recent_second {
            self.recent = Bin::default();
            self.recent_second = second;
        }
        self.recent.add(ms);
        self.latest = Some(Instant::now());
        self.bins.entry(second).or_default().add(ms);
        self.intervals.push(ms as f32);
    }

    fn stats(self) -> Option<Statistics> {
        let mut stats = statistics(self.intervals)?;
        let last = self
            .bins
            .last_key_value()
            .map(|(second, _)| *second)
            .unwrap_or(0);
        let stride = (last + 1).div_ceil(600).max(1);
        let mut plot = BTreeMap::<u32, Bin>::new();
        for (second, bin) in self.bins {
            plot.entry(second / stride * stride)
                .or_default()
                .merge(&bin);
        }
        stats.points = plot
            .into_iter()
            .map(|(second, bin)| Point {
                second,
                mean_ms: bin.mean(),
                max_ms: bin.max,
            })
            .collect();
        stats.generated_frames = self.generated;
        stats.frame_type_available = self.classified;
        stats.sync_interval = (!self.mixed_sync).then_some(self.sync_interval).flatten();
        Some(stats)
    }
}

struct Row<'a> {
    chain: u64,
    qpc: f64,
    ms: Option<f64>,
    kind: &'a str,
    sync: Option<u32>,
}

struct Columns {
    pid: usize,
    chain: usize,
    qpc: usize,
    frame: usize,
    kind: Option<usize>,
    sync: Option<usize>,
}

impl Columns {
    fn from_header(columns: &[&str]) -> Option<Self> {
        let col = |key| columns.iter().position(|v| v.eq_ignore_ascii_case(key));
        Some(Self {
            pid: col("ProcessID")?,
            chain: col("SwapChainAddress")?,
            qpc: col("CPUStartQPCTime").or_else(|| col("CPUStartQPCTimeInMs"))?,
            frame: col("FrameTime").or_else(|| col("MsBetweenAppStart"))?,
            kind: col("FrameType"),
            sync: col("SyncInterval"),
        })
    }

    fn row<'a>(&self, values: &[&'a str], target: u32) -> Option<Row<'a>> {
        let get = |idx| values.get(idx).copied();
        if get(self.pid)?.parse::<u32>().ok()? != target {
            return None;
        }
        let chain = u64::from_str_radix(get(self.chain)?.trim_start_matches("0x"), 16).ok()?;
        let qpc = get(self.qpc)?.parse::<f64>().ok()?;
        if !qpc.is_finite() || qpc <= 0. {
            return None;
        }
        let ms = get(self.frame)?
            .parse::<f64>()
            .ok()
            .filter(|ms| (0.01..=60_000.).contains(ms));
        Some(Row {
            chain,
            qpc,
            ms,
            kind: self.kind.and_then(get).unwrap_or_default(),
            sync: self
                .sync
                .and_then(get)
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|&v| v <= 4),
        })
    }
}

#[derive(Default)]
struct TraceData {
    streams: BTreeMap<u64, Stream>,
    overflow: bool,
    access_denied: bool,
    parse_error: bool,
}

impl TraceData {
    fn collect(&mut self, row: Row<'_>) {
        if !self.streams.contains_key(&row.chain) && self.streams.len() >= MAX_STREAMS {
            self.overflow = true;
            return;
        }
        self.streams.entry(row.chain).or_default().add(row);
    }
}

fn read_csv(stdout: impl Read, pid: u32, trace: &Mutex<TraceData>) {
    let mut input = BufReader::new(stdout);
    let mut buffer = Vec::with_capacity(512);
    let mut columns = None;
    loop {
        buffer.clear();
        // Keep even unexpected provider output bounded.
        let read = (&mut input).take(8193).read_until(b'\n', &mut buffer);
        match read {
            Ok(0) => break,
            Ok(n) if n < 8193 => {}
            _ => {
                trace.lock().unwrap().parse_error = true;
                break;
            }
        }
        let line = String::from_utf8_lossy(&buffer);
        let cols = line
            .trim_start_matches('\u{feff}')
            .trim_end()
            .split(',')
            .collect::<Vec<_>>();
        if columns.is_none() {
            columns = Columns::from_header(&cols);
            continue;
        }
        if let Some(row) = columns.as_ref().and_then(|columns| columns.row(&cols, pid)) {
            trace.lock().unwrap().collect(row);
        }
    }
}

pub struct Capture {
    child: Child,
    name: String,
    marker: PathBuf,
    owner: Option<File>,
    _job: OwnedHandle,
    _target: OwnedHandle,
    data: Arc<Mutex<TraceData>>,
    readers: Vec<JoinHandle<()>>,
    stopped: bool,
}

fn stop_trace(name: &str) {
    #[repr(C)]
    struct Properties {
        data: EVENT_TRACE_PROPERTIES,
        logger: [u16; 128],
    }
    let mut properties: Properties = unsafe { zeroed() };
    properties.data.Wnode.BufferSize = size_of::<Properties>() as u32;
    properties.data.LoggerNameOffset = std::mem::offset_of!(Properties, logger) as u32;
    let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
    let _ = unsafe {
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            name.as_ptr(),
            &mut properties.data,
            EVENT_TRACE_CONTROL_STOP,
        )
    };
}

fn job() -> Result<OwnedHandle> {
    let handle = unsafe { CreateJobObjectW(null(), null()) };
    if handle.is_null() {
        return Err("collectorError".into());
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut options: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    options.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            handle.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&options as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        Err("collectorError".into())
    } else {
        Ok(handle)
    }
}

pub fn recover(profile: &Path) {
    let dir = profile.join("performance/traces");
    if no_links(&dir).is_err() {
        return;
    }
    let Ok(items) = fs::read_dir(dir) else { return };
    for entry in items.take(32).flatten() {
        let path = entry.path();
        let Some(key) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| super::storage::valid_id(s))
        else {
            continue;
        };
        if path.extension().and_then(|s| s.to_str()) != Some("trace") || no_links(&path).is_err() {
            continue;
        }
        if let Ok(file) = OpenOptions::new().read(true).share_mode(0).open(&path) {
            stop_trace(&format!("PlaySpace-{key}"));
            drop(file);
            let _ = fs::remove_file(path);
        }
    }
}

impl Capture {
    pub fn start(profile: &Path, pid: u32, expected_start: u64, seconds: u32) -> Result<Self> {
        use windows_sys::Win32::Storage::FileSystem::SYNCHRONIZE;
        use windows_sys::Win32::System::Threading::{
            GetProcessTimes, OpenProcess, WaitForSingleObject,
        };
        let target =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };
        if target.is_null() {
            return Err("targetUnavailable".into());
        }
        // Keep the process object alive while attaching to its already verified PID.
        let target = unsafe { OwnedHandle::from_raw_handle(target) };
        const WAIT_TIMEOUT: u32 = 258;
        if unsafe { WaitForSingleObject(target.as_raw_handle(), 0) } != WAIT_TIMEOUT {
            return Err("targetUnavailable".into());
        }
        let (mut creation, mut exit, mut kernel, mut user) =
            unsafe { (zeroed(), zeroed(), zeroed(), zeroed()) };
        if unsafe {
            GetProcessTimes(
                target.as_raw_handle(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } == 0
        {
            return Err("targetUnavailable".into());
        }
        let ticks = (u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime);
        if (ticks / 10_000_000).checked_sub(11_644_473_600) != Some(expected_start) {
            return Err("targetUnavailable".into());
        }
        let exe = provider(profile);
        let (_verified, _) = verified(&exe).map_err(|error| {
            if error == "providerMissing" {
                error
            } else {
                "providerRejected".into()
            }
        })?;
        let parent = exe.parent().ok_or("providerRejected")?;
        if fs::read_dir(parent)
            .map_err(|_| "providerRejected")?
            .any(|entry| entry.map_or(true, |v| v.file_name() != EXE))
        {
            return Err("providerRejected".into());
        }
        let system_dir = system_dir().ok_or("collectorError")?;
        let job = job()?;
        let key = id();
        let name = format!("PlaySpace-{key}");
        let marker = profile
            .join("performance/traces")
            .join(format!("{key}.trace"));
        no_links(&marker).map_err(|_| "collectorError".to_string())?;
        fs::create_dir_all(marker.parent().unwrap()).map_err(|_| "collectorError")?;
        let owner = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&marker)
            .map_err(|_| "collectorError")?;
        let mut command = Command::new(&exe);
        let child = command
            .args([
                "--process_id",
                &pid.to_string(),
                "--session_name",
                &name,
                "--output_stdout",
                "--no_console_stats",
                "--v2_metrics",
                "--track_frame_type",
                "--no_track_input",
                "--no_track_gpu",
                "--qpc_time_ms",
                "--set_circular_buffer_size",
                "8192",
                "--terminate_on_proc_exit",
                "--timed",
                &seconds.clamp(1, 14_400).to_string(),
                "--terminate_after_timed",
            ])
            .current_dir(&system_dir)
            .env("PATH", &system_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(error) => {
                drop(owner);
                let _ = fs::remove_file(marker);
                return Err(if error.kind() == std::io::ErrorKind::PermissionDenied {
                    "accessDenied".into()
                } else {
                    "collectorError".into()
                });
            }
        };
        if unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) } == 0 {
            let _ = child.kill();
            let _ = child.wait();
            stop_trace(&name);
            drop(owner);
            let _ = fs::remove_file(marker);
            return Err("collectorError".into());
        }

        let data = Arc::new(Mutex::new(TraceData::default()));
        let mut readers = Vec::new();
        if let Some(stdout) = child.stdout.take() {
            let collected = data.clone();
            readers.push(thread::spawn(move || read_csv(stdout, pid, &collected)));
        }
        if let Some(stderr) = child.stderr.take() {
            let collected = data.clone();
            readers.push(thread::spawn(move || {
                let mut stream = BufReader::new(stderr);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    if !matches!((&mut stream).take(8192).read_until(b'\n', &mut line), Ok(n) if n > 0) {
                        break;
                    }
                    let message = String::from_utf8_lossy(&line).to_ascii_lowercase();
                    let mut data = collected.lock().unwrap();
                    data.access_denied |= message.contains("access is denied") || message.contains("access denied")
                        || message.contains("error_access_denied") || message.contains("insufficient privilege");
                    data.overflow |= message.contains("overflowed present events") || message.contains("events were lost");
                }
            }));
        }
        Ok(Self {
            child,
            name,
            marker,
            owner: Some(owner),
            _job: job,
            _target: target,
            data,
            readers,
            stopped: false,
        })
    }

    pub fn live(&self) -> Option<(f64, f64)> {
        let data = self.data.lock().unwrap();
        let stream = data.streams.values().max_by_key(|s| s.intervals.len())?;
        stream
            .latest
            .filter(|time| time.elapsed() < Duration::from_secs(3))?;
        let mean = stream.recent.mean();
        Some((1000. / mean, mean))
    }

    pub fn state(&mut self) -> &'static str {
        if self.data.lock().unwrap().access_denied {
            "accessDenied"
        } else if self.child.try_wait().ok().flatten().is_some() {
            "traceEnded"
        } else {
            "capturing"
        }
    }

    fn stop(&mut self) -> bool {
        if self.stopped {
            return true;
        }
        self.stopped = true;
        let mut status = self.child.try_wait().ok().flatten();
        if status.is_none() {
            stop_trace(&self.name);
            let deadline = Instant::now() + Duration::from_millis(750);
            while Instant::now() < deadline {
                status = self.child.try_wait().ok().flatten();
                if status.is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        if status.is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            stop_trace(&self.name);
        }
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
        self.owner.take();
        let _ = fs::remove_file(&self.marker);
        status.is_none_or(|status| status.success())
    }

    pub fn finish(mut self) -> (&'static str, Option<Statistics>) {
        let success = self.stop();
        let data = std::mem::take(&mut *self.data.lock().unwrap());
        let main = data
            .streams
            .into_values()
            .max_by_key(|stream| stream.intervals.len());
        let limited = data.overflow || main.as_ref().is_some_and(|stream| stream.limit);
        let stats = main.and_then(Stream::stats);
        let state = match (
            stats.is_some(),
            data.access_denied,
            success && !data.parse_error,
            limited,
        ) {
            (true, _, true, false) => "captured",
            (true, _, _, _) => "partialFrames",
            (false, true, _, _) => "accessDenied",
            (false, false, false, _) => "collectorError",
            (false, false, true, _) => "noFrames",
        };
        (state, stats)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_use_frame_intervals_and_slowest_subsets() {
        let mut frames = vec![10.0; 990];
        frames.extend([50.0; 9]);
        frames.push(100.);
        let stats = statistics(frames).unwrap();
        assert_eq!(stats.count, 1000);
        assert_eq!(stats.low1, Some(1000. / 55.));
        assert_eq!(stats.low01, Some(10.));
        assert_eq!(stats.median_fps, 100.);
        assert_eq!(stats.min_fps, 10.);
        assert_eq!(stats.max_fps, 100.);
        assert_eq!(stats.p95_ms, 10.);
        assert_eq!(stats.p99_ms, 10.);
        assert_eq!(stats.spikes, 10);
        assert_eq!(statistics(vec![16.]).map(|s| s.low1), Some(None));
        assert!(statistics(vec![]).is_none());
    }

    #[test]
    fn stdout_processing_matches_pid_and_keeps_generated_frames_separate() {
        let data = Mutex::new(TraceData::default());
        let csv = "Application,ProcessID,SwapChainAddress,FrameType,CPUStartQPCTime,FrameTime,SyncInterval\r\n\
                  fixture,42,0xff,Application,2000,16.0,1\r\n\
                  fixture,42,0xff,AMD AFMF,2008,8.0,1\r\n\
                  fixture,42,0xff,Unknown,2032,NA,1\r\n\
                  fixture,42,0xff,Application,2048,16.0,1\r\n\
                  other,32,0xff,Application,2070,6.0,1\r\n";
        read_csv(csv.as_bytes(), 42, &data);
        let stats = data
            .into_inner()
            .unwrap()
            .streams
            .remove(&255)
            .unwrap()
            .stats()
            .unwrap();
        assert_eq!(stats.count, 2);
        assert_eq!(stats.generated_frames, 1);
        assert_eq!(stats.average_fps, 62.5);
        assert_eq!(stats.sync_interval, Some(1));
    }
}
