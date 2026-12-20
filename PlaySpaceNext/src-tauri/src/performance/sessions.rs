use super::{
    frames::{Capture, Statistics},
    hardware::Hardware,
    monitor::{self, ActiveView, Monitor, Totals},
    storage::{self, Collection},
    Unavailable,
};
use crate::{
    common::{self, Result},
    library::text,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{Pid, Process, System};

const METHOD: &str = "presentmon-2.6.1-app-frame-time-v1";
const SESSION: Collection = Collection::Sessions;

#[derive(Clone, Debug)]
pub struct Benchmark {
    seconds: u32,
    warmup: u32,
    scene: String,
    target_fps: Option<u32>,
}

impl Benchmark {
    pub fn parse(p: &Value) -> Result<Self> {
        let seconds = p["seconds"]
            .as_u64()
            .filter(|v| (10..=600).contains(v))
            .ok_or("Benchmark duration must be between 10 and 600 seconds")?
            as u32;
        let warmup = p["warmup"]
            .as_u64()
            .filter(|v| *v <= 120)
            .ok_or("Warm-up must be between 0 and 120 seconds")? as u32;
        let scene = storage::label(common::str(p, "scene"));
        let target_fps = p["targetFps"]
            .as_u64()
            .filter(|v| (1..=480).contains(v))
            .map(|v| v as u32);
        Ok(Self {
            seconds,
            warmup,
            scene,
            target_fps,
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Session {
    schema: u32,
    id: String,
    game_id: String,
    game_name: String,
    started_at: String,
    pub seconds: u64,
    status: String,
    kind: String,
    scene: String,
    target_fps: Option<u32>,
    launch_profile: String,
    graphics: Value,
    hardware: Hardware,
    pub totals: Totals,
    method: String,
    frame_state: String,
    pub frame: Option<Statistics>,
}

impl Session {
    pub fn target_fps(&self) -> Option<u32> {
        self.target_fps
    }
    pub fn hardware(&self) -> &Hardware {
        &self.hardware
    }
    fn valid(&self) -> bool {
        self.schema == 1
            && storage::valid_id(&self.id)
            && storage::valid_id(&self.game_id)
            && chrono::DateTime::parse_from_rfc3339(&self.started_at).is_ok()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Attempt {
    pub state: String,
    pub at: String,
    pub exit_code: Option<u32>,
    pub backup_failed: bool,
}

impl Attempt {
    fn path(profile: &Path, game_id: &str) -> Option<PathBuf> {
        storage::valid_id(game_id).then(|| {
            profile
                .join("performance/launch")
                .join(format!("{game_id}.json"))
        })
    }

    pub fn load(profile: &Path, game_id: &str) -> Option<Self> {
        storage::read_limited(&Self::path(profile, game_id)?, 8192).ok()
    }

    pub fn save(
        profile: &Path,
        game_id: &str,
        state: &str,
        exit_code: Option<i32>,
        backup_failed: bool,
    ) {
        let Some(path) = Self::path(profile, game_id) else {
            return;
        };
        let report = json!(Self {
            at: common::now(),
            state: state.into(),
            exit_code: exit_code.map(|code| code as u32),
            backup_failed,
        });
        let _ = common::write(&path, &report);
        if state == "launchFailed" || state == "targetUnavailable" || backup_failed {
            let monitor = monitor::get(profile);
            if monitor.settings().launch_notices {
                monitor.notify(
                    if backup_failed {
                        "backupFailed"
                    } else {
                        "launchFailed"
                    },
                    None,
                );
            }
        }
        // Keep only one small result per game and discard old results.
        if let Ok(entries) = fs::read_dir(path.parent().unwrap()) {
            let mut entries = entries
                .take(2048)
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    if path.extension().and_then(|v| v.to_str()) != Some("json")
                        || !path
                            .file_stem()
                            .and_then(|v| v.to_str())
                            .is_some_and(storage::valid_id)
                        || common::no_links(&path).is_err()
                    {
                        return None;
                    }
                    Some((entry.metadata().ok()?.modified().ok()?, path))
                })
                .collect::<Vec<_>>();
            if entries.len() > 512 {
                entries.sort_unstable_by(|a, b| b.0.cmp(&a.0));
                for (_, path) in entries.into_iter().skip(512) {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
}

fn normal(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("//?/")
        .trim_end_matches('/')
        .to_lowercase()
}

fn known_helper(name: &str) -> bool {
    matches!(
        name,
        "steam.exe"
            | "steamservice.exe"
            | "steamwebhelper.exe"
            | "epicgameslauncher.exe"
            | "eadesktop.exe"
            | "ubisoftconnect.exe"
            | "goggalaxy.exe"
            | "galaxyclient.exe"
            | "battle.net.exe"
            | "riotclientservices.exe"
            | "riotclientux.exe"
            | "valorant.exe"
            | "start_protected_game.exe"
            | "eac_launcher.exe"
            | "easyanticheat_eos.exe"
            | "easyanticheat.exe"
            | "vanguard.exe"
            | "vgc.exe"
            | "vgtray.exe"
    ) || name.contains("crashreport")
        || name.ends_with("launcher.exe")
        || name.ends_with("updater.exe")
        || name.ends_with("setup.exe")
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    pid: u32,
    start: u64,
}

struct Target {
    executable: String,
    root: Option<String>,
    tracking: String,
    started: u64,
    child: Option<u32>,
    riot: bool,
}

impl Target {
    fn new(game: &Value, root: Option<&Path>, child: Option<u32>, started: u64) -> Self {
        let exe = PathBuf::from(text(game, "ExePath"));
        let resolved = fs::canonicalize(&exe).unwrap_or(exe);
        let root = root
            .map(|root| normal(&fs::canonicalize(root).unwrap_or_else(|_| root.to_owned())) + "/");
        Self {
            executable: normal(&resolved),
            root,
            tracking: text(game, "TrackingExecutable").to_lowercase(),
            started,
            child,
            riot: text(game, "LaunchArguments").contains("--launch-product=valorant"),
        }
    }

    fn rank(&self, process: &Process, system: &System) -> u8 {
        if process.start_time() < self.started || process.start_time() == 0 {
            return 0;
        }
        let Some(path) = process.exe() else { return 0 };
        let Some(name) = path
            .file_name()
            .and_then(|v| v.to_str())
            .map(str::to_lowercase)
        else {
            return 0;
        };
        let current = normal(path);
        let under_root = self
            .root
            .as_ref()
            .is_some_and(|root| current.starts_with(root));
        let direct = self.child == Some(process.pid().as_u32());
        if known_helper(&name) || !name.ends_with(".exe") {
            return 0;
        }
        if self.riot && name == "valorant-win64-shipping.exe" && under_root {
            return 5;
        }
        if under_root && !self.tracking.is_empty() && name == self.tracking {
            return 5;
        }
        if current == self.executable && (direct || under_root) {
            return if direct { 5 } else { 4 };
        }
        if !under_root {
            return 0;
        }
        let mut parent = process.parent();
        for _ in 0..8 {
            let Some(process) = parent.and_then(|pid| system.process(pid)) else {
                break;
            };
            if Some(process.pid().as_u32()) == self.child && process.start_time() >= self.started {
                return 3;
            }
            parent = process.parent();
        }
        if name.ends_with("-win64-shipping.exe") {
            return 2;
        }
        0
    }

    fn find(&self, system: &System, current: Option<Identity>) -> Option<Identity> {
        if let Some(identity) = current {
            if system
                .process(Pid::from_u32(identity.pid))
                .is_some_and(|p| p.start_time() == identity.start)
            {
                return Some(identity);
            }
        }
        let mut best = None;
        let mut best_rank = 0;
        for process in system.processes().values() {
            let rank = self.rank(process, system);
            if rank > best_rank {
                best_rank = rank;
                best = Some(Identity {
                    pid: process.pid().as_u32(),
                    start: process.start_time(),
                });
            } else if rank != 0 && rank == best_rank {
                // Refuse to choose between equally plausible new processes.
                best = None;
            }
        }
        best
    }
}

fn graphics_metadata(game: &Value) -> Value {
    let source = &game["Performance"];
    let result = [
        "TargetFps",
        "RenderScale",
        "ResolutionWidth",
        "ResolutionHeight",
        "Quality",
        "WindowMode",
        "VSync",
        "ApplyOnLaunch",
        "UnlimitedFps",
        "Preset",
    ]
    .into_iter()
    .filter_map(|name| {
        source.get(name).and_then(|v| match v {
            Value::String(s) => Some((name.into(), json!(storage::label(s)))),
            Value::Number(_) | Value::Bool(_) => Some((name.into(), v.clone())),
            _ => None,
        })
    })
    .collect::<serde_json::Map<String, Value>>();
    Value::Object(result)
}

struct Recording {
    view: ActiveView,
    record: Session,
    created: Instant,
    started: Option<Instant>,
    capture: Option<Capture>,
    capture_attempted: bool,
    target: Option<Identity>,
    checkpoint: Instant,
}

impl Recording {
    fn save(&mut self, profile: &Path, monitor: &Monitor, status: &str) -> Result<()> {
        self.record.status = status.into();
        self.record.seconds = self
            .started
            .map(|start| start.elapsed().as_secs())
            .unwrap_or_default();
        self.record.totals = if status == "interrupted" {
            monitor.snapshot(&self.record.id)
        } else {
            monitor.detach(&self.record.id)
        };
        if status == "interrupted" && self.record.frame_state == "capturing" {
            let mut checkpoint = self.record.clone();
            checkpoint.frame_state = "interrupted".into();
            super::save_record(profile, SESSION, &checkpoint.id, &checkpoint)
        } else {
            super::save_record(profile, SESSION, &self.record.id, &self.record)
        }
    }
}

pub struct LaunchWatch {
    path: PathBuf,
    monitor: Arc<Monitor>,
    target: Target,
    template: Session,
    benchmark: Option<Benchmark>,
    active: Option<Recording>,
    last_target: Option<Identity>,
    done: bool,
}

impl LaunchWatch {
    pub fn begin(
        profile: &Path,
        game: &Value,
        root: Option<&Path>,
        direct_pid: Option<u32>,
        before_launch: u64,
        launch_profile: &str,
        benchmark: Option<Benchmark>,
    ) -> Option<Self> {
        let monitor = monitor::get(profile);
        let settings = monitor.settings();
        if !settings.monitoring || (!settings.record_sessions && benchmark.is_none()) {
            return None;
        }
        let kind = if benchmark.is_some() {
            "benchmark"
        } else {
            "session"
        };
        let graphics = graphics_metadata(game);
        let target_fps = benchmark
            .as_ref()
            .and_then(|bench| bench.target_fps)
            .or_else(|| {
                graphics["TargetFps"]
                    .as_u64()
                    .filter(|v| (1..=480).contains(v))
                    .map(|v| v as u32)
            });
        let launch_profile = game["LaunchProfiles"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["id"] == launch_profile)
            .map(|p| storage::label(common::str(p, "name")))
            .unwrap_or_default();
        let launch = Session {
            schema: 1,
            game_id: text(game, "LibraryId"),
            game_name: storage::label(&text(game, "Name")),
            kind: kind.into(),
            target_fps,
            scene: benchmark
                .as_ref()
                .map(|b| b.scene.clone())
                .unwrap_or_default(),
            launch_profile,
            graphics,
            method: METHOD.into(),
            ..Session::default()
        };
        let mut watch = Self {
            path: profile.to_owned(),
            monitor,
            target: Target::new(game, root, direct_pid, before_launch),
            template: launch,
            benchmark,
            active: None,
            last_target: None,
            done: false,
        };
        watch.start_waiting();
        Some(watch)
    }

    fn start_waiting(&mut self) {
        let id = common::id();
        let mut record = self.template.clone();
        record.id = id.clone();
        record.started_at = common::now();
        record.frame_state = "pending".into();
        let kind = if self.benchmark.is_some() {
            "benchmark"
        } else {
            "session"
        };
        let view = ActiveView {
            id,
            game_id: record.game_id.clone(),
            game_name: record.game_name.clone(),
            kind,
            state: "awaitingTarget",
            elapsed: 0,
            remaining: None,
            frames: "pending",
            fps: None,
            frame_ms: None,
        };
        if self.monitor.attach(view.clone()) {
            self.active = Some(Recording {
                view,
                record,
                created: Instant::now(),
                started: None,
                capture: None,
                capture_attempted: false,
                target: None,
                checkpoint: Instant::now(),
            });
        } else {
            self.monitor
                .notify("captureLimit", Some(self.template.game_name.clone()));
            self.done = true;
        }
    }

    pub fn tick(&mut self, system: &System) {
        if self.done {
            return;
        }
        if self
            .active
            .as_ref()
            .is_some_and(|active| self.monitor.should_stop(&active.record.id))
        {
            self.finish("cancelled");
            self.done = true;
            return;
        }
        let identity = self.target.find(system, self.last_target);
        if let Some(previous) = self.last_target {
            if identity != Some(previous) && self.active.is_some() {
                let status = if self.benchmark.is_some() {
                    "endedEarly"
                } else {
                    "completed"
                };
                self.finish(status);
                self.done = self.benchmark.is_some();
            }
        }
        self.last_target = identity;
        let Some(identity) = identity.filter(|_| !self.done) else {
            return;
        };
        if self.active.is_none() {
            self.start_waiting();
        }
        let Some(active) = &mut self.active else {
            return;
        };
        if active.target.is_none() {
            active.target = Some(identity);
            active.created = Instant::now();
        }

        let warmup = self.benchmark.as_ref().map_or(0, |b| u64::from(b.warmup));
        let duration = self
            .benchmark
            .as_ref()
            .map_or(14_400, |b| u64::from(b.seconds));
        if active.created.elapsed().as_secs() < warmup {
            active.view.state = "warmup";
            active.view.remaining = Some(warmup.saturating_sub(active.created.elapsed().as_secs()));
            self.monitor.update(active.view.clone());
            return;
        }
        if active.started.is_none() {
            let options = self.monitor.settings();
            active.started = Some(Instant::now());
            active.record.started_at = common::now();
            active.record.hardware = self.monitor.hardware().clone();
            active.view.state = "recording";
            crate::analytics::Scope::current()
                .native(crate::analytics::NativeEvent::PerformanceRecordingStarted);
            active.capture_attempted = options.fps;
            active.view.frames = if options.fps {
                match Capture::start(&self.path, identity.pid, identity.start, duration as u32) {
                    Ok(capture) => {
                        active.capture = Some(capture);
                        "capturing"
                    }
                    Err(error) => capture_error(&error),
                }
            } else {
                "disabled"
            };
            if active.capture_attempted
                && active.capture.is_none()
                && options.unavailable == Unavailable::Explain
            {
                self.monitor
                    .notify(active.view.frames, Some(active.record.game_name.clone()));
            }
            active.record.frame_state = active.view.frames.into();
            let _ = active.save(&self.path, &self.monitor, "interrupted");
        }
        if let Some(started) = active.started {
            let elapsed = started.elapsed().as_secs();
            if elapsed >= duration {
                self.finish(if self.benchmark.is_some() {
                    "completed"
                } else {
                    "timeLimit"
                });
                self.done = true;
                return;
            }
            active.view.elapsed = elapsed;
            active.view.remaining = self
                .benchmark
                .as_ref()
                .map(|_| duration.saturating_sub(elapsed));
        }
        if active.capture.is_some() && !self.monitor.settings().fps {
            if let Some(capture) = active.capture.take() {
                let (_, saved) = capture.finish();
                active.record.frame = saved;
                active.record.frame_state = "disabledDuringCapture".into();
                active.view.frames = "disabled";
                active.view.fps = None;
                active.view.frame_ms = None;
            }
        }
        if let Some(capture) = &mut active.capture {
            active.view.frames = capture.state();
            (active.view.fps, active.view.frame_ms) = capture
                .live()
                .map_or((None, None), |(fps, ms)| (Some(fps), Some(ms)));
        }
        self.monitor.update(active.view.clone());
        if active.checkpoint.elapsed() >= Duration::from_secs(60) {
            active.checkpoint = Instant::now();
            let _ = active.save(&self.path, &self.monitor, "interrupted");
        }
    }

    pub fn complete(&mut self) {
        let status = if self.active.as_ref().is_some_and(|a| a.target.is_none()) {
            "targetUnavailable"
        } else if self.benchmark.is_some() {
            "endedEarly"
        } else {
            "completed"
        };
        self.finish(status);
    }

    fn finish(&mut self, status: &'static str) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        if let Some(capture) = active.capture.take() {
            let (state, statistics) = capture.finish();
            active.record.frame_state = state.into();
            active.record.frame = statistics;
        } else if active.record.frame_state == "pending" {
            active.record.frame_state = status.into();
        }
        let success = active.save(&self.path, &self.monitor, status).is_ok();
        let notice = if !success {
            crate::analytics::Scope::current().failure(crate::analytics::Fault::PerformanceWrite);
            "historyWriteFailed"
        } else if status == "targetUnavailable" {
            "targetUnavailable"
        } else if self.benchmark.is_some() {
            status
        } else {
            "sessionSaved"
        };
        self.monitor.notify(notice, Some(active.record.game_name));
    }
}

fn capture_error(error: &str) -> &'static str {
    match error {
        "providerMissing" => "providerMissing",
        "providerRejected" => "providerRejected",
        "targetUnavailable" => "targetUnavailable",
        "accessDenied" => "accessDenied",
        _ => "collectorError",
    }
}

fn details(profile: &Path, id: &str) -> Result<Session> {
    let value = SESSION
        .read::<Session>(profile, id)
        .map_err(|_| "Session is unavailable")?;
    if !value.valid() || value.id != id {
        return Err("Invalid or incompatible session".into());
    }
    Ok(value)
}

fn delta(a: Option<f64>, b: Option<f64>) -> Option<Value> {
    let (a, b) = a.zip(b)?;
    let difference = b - a;
    let percent = (a.abs() > f64::EPSILON).then(|| 100. * difference / a.abs());
    Some(json!({"a":a,"b":b,"difference":difference,"percent":percent}))
}

pub(crate) fn main_gpu(s: &Session) -> Option<&super::monitor::GpuSummary> {
    if s.hardware.gpus.len() != 1 {
        return None;
    }
    s.totals
        .gpus
        .iter()
        .find(|gpu| gpu.key == s.hardware.gpus[0].key)
}

fn compare(a: &Session, b: &Session) -> Value {
    let fps = |s: &Session| s.frame.as_ref().map(|f| f.average_fps);
    let low1 = |s: &Session| s.frame.as_ref().and_then(|f| f.low1);
    let p99 = |s: &Session| s.frame.as_ref().map(|f| f.p99_ms);
    let temp = |s: &Session| main_gpu(s).and_then(|g| g.temp.average);
    let vram = |s: &Session| main_gpu(s).and_then(|g| g.dedicated.average);
    let hw_key = |s: &Session| {
        let mut adapters: Vec<_> = s
            .hardware
            .gpus
            .iter()
            .map(|g| (g.vendor, g.device, g.name.clone(), g.dedicated_bytes))
            .collect();
        adapters.sort();
        (s.hardware.cpu.clone(), s.hardware.ram_bytes, adapters)
    };
    let drivers = |s: &Session| {
        let mut versions: Vec<_> = s
            .hardware
            .gpus
            .iter()
            .map(|g| (g.vendor, g.device, g.driver.clone()))
            .collect();
        versions.sort();
        versions
    };
    let mut warnings = vec!["gameVersionUnverified"];
    if a.game_id != b.game_id {
        warnings.push("differentGames");
    }
    if a.scene.is_empty() || b.scene.is_empty() || a.scene != b.scene {
        warnings.push("sceneUnverified");
    }
    if hw_key(a) != hw_key(b) {
        warnings.push("differentHardware");
    }
    if drivers(a) != drivers(b) {
        warnings.push("differentDrivers");
    }
    if a.seconds.abs_diff(b.seconds) > 5 {
        warnings.push("differentDurations");
    }
    if a.status != "completed"
        || b.status != "completed"
        || a.frame_state != "captured"
        || b.frame_state != "captured"
    {
        warnings.push("incompleteMeasurement");
    }
    let same_method = a.method == b.method && a.method == METHOD;
    if !same_method {
        warnings.push("differentMethod");
    }
    json!({
        "a": a, "b": b, "warnings":warnings,
        "fps": same_method.then(|| delta(fps(a), fps(b))).flatten(),
        "low1": same_method.then(|| delta(low1(a), low1(b))).flatten(),
        "p99": same_method.then(|| delta(p99(a), p99(b))).flatten(),
        "ram": delta(a.totals.ram.average, b.totals.ram.average),
        "gpuTemp": delta(temp(a), temp(b)),
        "vram": delta(vram(a), vram(b)),
    })
}

pub fn latest(profile: &Path, game: &str) -> Result<Option<Session>> {
    let active = monitor::get(profile).view(60, "", false, false);
    let all = SESSION.list::<Session>(profile, |s| s.valid() && s.game_id == game)?;
    Ok(all
        .0
        .into_iter()
        .filter(|s| !is_active(&active, &s.id))
        .max_by(|a, b| a.started_at.cmp(&b.started_at)))
}

fn is_active(view: &Value, key: &str) -> bool {
    view["active"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|a| a["id"] == key)
}

fn exported(session: &Session) -> Value {
    let mut view = json!(session);
    if let Some(object) = view.as_object_mut() {
        for key in ["id", "gameId", "gameName", "scene", "launchProfile"] {
            object.remove(key);
        }
    }
    view
}

pub fn handle(profile: &Path, p: &Value, action: &str) -> Result<Value> {
    let id = common::str(p, "session");
    match action {
        "sessions" => {
            let game = common::str(p, "id");
            let from = p["from"].as_i64().unwrap_or(i64::MIN);
            let to = p["to"].as_i64().unwrap_or(i64::MAX);
            let active = monitor::get(profile).view(60, "", false, false);
            let (mut entries, skipped) = SESSION.list::<Session>(profile, Session::valid)?;
            entries.retain(|s| {
                let time = chrono::DateTime::parse_from_rfc3339(&s.started_at)
                    .map(|time| time.timestamp_millis())
                    .unwrap_or(0);
                (game.is_empty() || s.game_id == game)
                    && (from..=to).contains(&time)
                    && !is_active(&active, &s.id)
            });
            match common::str(p, "sort") {
                "duration" => entries.sort_by_key(|s| std::cmp::Reverse(s.seconds)),
                "fps" => entries.sort_by(|a, b| {
                    let fps = |s: &Session| s.frame.as_ref().map_or(-1., |f| f.average_fps);
                    fps(b).total_cmp(&fps(a))
                }),
                _ => entries.sort_by(|a, b| b.started_at.cmp(&a.started_at)),
            }
            let total = entries.len();
            let offset = p["offset"].as_u64().unwrap_or(0).min(512) as usize;
            let limit = p["limit"].as_u64().unwrap_or(100).clamp(1, 100) as usize;
            let entries = entries
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|mut session| {
                    if let Some(frame) = &mut session.frame {
                        frame.points.clear()
                    }
                    session
                })
                .collect::<Vec<_>>();
            Ok(json!({"sessions":entries,"skipped":skipped, "total":total}))
        }
        "session" => Ok(json!(details(profile, id)?)),
        "compare" => {
            let a = details(profile, common::str(p, "a"))?;
            let b = details(profile, common::str(p, "b"))?;
            if a.id == b.id {
                return Err("Select two different sessions".into());
            }
            Ok(compare(&a, &b))
        }
        "recommend" => {
            let game = common::game(profile, p)?;
            let game_id = text(&game, "LibraryId");
            let session = if id.is_empty() {
                latest(profile, &game_id)?
            } else {
                let found = details(profile, id)?;
                if found.game_id != game_id {
                    return Err("Session belongs to another game".into());
                }
                Some(found)
            };
            Ok(json!(session
                .as_ref()
                .map(super::recommend::rules)
                .unwrap_or_default()))
        }
        "sessionRemove" | "historyClear" => {
            if p["confirmed"] != true {
                return Err("Confirm removal of local history".into());
            }
            let active = monitor::get(profile).view(60, "", false, false);
            if (action == "sessionRemove" && is_active(&active, id))
                || (action == "historyClear"
                    && active["active"].as_array().is_some_and(|a| !a.is_empty()))
            {
                return Err("Wait for active recordings before clearing this history".into());
            }
            if action == "sessionRemove" {
                SESSION.remove(profile, id)?
            } else {
                SESSION.clear(profile)?
            }
            Ok(json!({}))
        }
        "sessionExportPreview" | "sessionExport" => {
            let session = details(profile, id)?;
            let value = exported(&session);
            if action == "sessionExportPreview" {
                return Ok(value);
            }
            if p["confirmed"] != true {
                return Err("Confirm export of local metrics".into());
            }
            let extension = common::str(p, "format");
            let bytes = match extension {
                "json" => serde_json::to_vec_pretty(&value).map_err(common::err)?,
                "csv" => {
                    let mut lines = String::new();
                    use std::fmt::Write as _;
                    let _ = writeln!(lines, "started_utc,duration_seconds,status,method,frame_count,average_fps,low_1_pct,low_0_1_pct,p95_ms,p99_ms,cpu_pct,ram_bytes,gpu_temp_c,vram_bytes");
                    let optional =
                        |v: Option<f64>| v.map(|v| format!("{v:.4}")).unwrap_or_default();
                    let stat = session.frame.as_ref();
                    let _ = writeln!(
                        lines,
                        "{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                        storage::csv_field(&session.started_at),
                        session.seconds,
                        storage::csv_field(&session.status),
                        storage::csv_field(&session.method),
                        stat.map(|f| f.count.to_string()).unwrap_or_default(),
                        optional(stat.map(|f| f.average_fps)),
                        optional(stat.and_then(|f| f.low1)),
                        optional(stat.and_then(|f| f.low01)),
                        optional(stat.map(|f| f.p95_ms)),
                        optional(stat.map(|f| f.p99_ms)),
                        optional(session.totals.cpu.average),
                        optional(session.totals.ram.average),
                        optional(main_gpu(&session).and_then(|g| g.temp.average)),
                        optional(main_gpu(&session).and_then(|g| g.dedicated.average))
                    );
                    lines.into_bytes()
                }
                _ => return Err("Choose CSV or JSON".into()),
            };
            storage::export(Path::new(common::str(p, "path")), extension, &bytes)?;
            Ok(json!({}))
        }
        _ => Err("Unknown performance action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_omit_unknown_data_and_flag_unmatched_method() {
        assert_eq!(delta(Some(50.), Some(65.)).unwrap()["percent"], 30.);
        assert!(delta(None, Some(30.)).is_none());
        assert!(delta(Some(0.), Some(12.)).unwrap()["percent"].is_null());
        let a = Session {
            method: METHOD.into(),
            ..Session::default()
        };
        let b = Session::default();
        assert!(compare(&a, &b)["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "differentMethod"));
    }

    #[test]
    fn benchmark_and_process_constraints_exclude_store_and_helper_apps() {
        assert!(Benchmark::parse(&json!({"seconds":600,"warmup":120})).is_ok());
        assert!(Benchmark::parse(&json!({"seconds":1,"warmup":0})).is_err());
        assert!(known_helper("riotclientservices.exe"));
        assert!(known_helper("steamwebhelper.exe"));
        assert!(known_helper("unrealcrashreporter.exe"));
        assert!(!known_helper("valorant-win64-shipping.exe"));
        assert!(!known_helper("playspace.performancefixture.exe"));
    }
}
