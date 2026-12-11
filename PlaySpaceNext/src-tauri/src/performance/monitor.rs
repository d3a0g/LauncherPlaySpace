use super::{
    hardware::{self, Hardware, Sample, Sampler},
    storage, Settings,
};
use crate::common::{err, write, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

static MONITORS: LazyLock<Mutex<HashMap<PathBuf, Arc<Monitor>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const MAX_POINTS: usize = 901;
const MAX_CAPTURE_SESSIONS: usize = 4;

pub fn get(profile: &Path) -> Arc<Monitor> {
    let mut monitors = MONITORS.lock().unwrap();
    monitors
        .entry(profile.to_owned())
        .or_insert_with(|| {
            let (settings, preference_error) = Settings::load(profile);
            let monitor = Arc::new(Monitor {
                profile: profile.to_owned(),
                hardware: OnceLock::new(),
                state: Mutex::new(State {
                    settings,
                    preference_error,
                    ..State::default()
                }),
                changed: Condvar::new(),
            });
            let worker = monitor.clone();
            std::thread::spawn(move || worker.run());
            monitor
        })
        .clone()
}

#[derive(Default, Debug)]
struct Metric {
    sum: f64,
    count: u64,
    peak: Option<f64>,
}

#[derive(Clone, Debug, Default, serde::Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Summary {
    pub average: Option<f64>,
    pub max: Option<f64>,
    pub count: u64,
}

impl Metric {
    fn push(&mut self, value: Option<f64>) {
        if let Some(value) = value.filter(|v| v.is_finite()) {
            self.sum += value;
            self.peak = Some(self.peak.map_or(value, |max| max.max(value)));
            self.count += 1;
        }
    }

    fn summary(&self) -> Summary {
        Summary {
            average: (self.count > 0).then(|| self.sum / self.count as f64),
            max: self.peak,
            count: self.count,
        }
    }
}

#[derive(Default)]
struct GpuTotals {
    busy: Metric,
    dedicated: Metric,
    temp: Metric,
    warning: Option<f64>,
    hot_count: u32,
}

#[derive(Clone, Debug, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSummary {
    pub key: String,
    pub busy: Summary,
    pub dedicated: Summary,
    pub temp: Summary,
    pub warning_temp: Option<f64>,
    pub hot_count: u32,
}

#[derive(Default)]
pub struct Aggregate {
    cpu: Metric,
    busiest_core: Metric,
    cpu_temp: Metric,
    ram: Metric,
    ram_free: Metric,
    gpus: BTreeMap<String, GpuTotals>,
    count: u32,
    plot: VecDeque<ChartPoint>,
}

#[derive(Clone, Debug, Default, serde::Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Totals {
    pub samples: u32,
    pub cpu: Summary,
    pub busiest_core: Summary,
    pub cpu_temp: Summary,
    pub ram: Summary,
    pub ram_free: Summary,
    pub gpus: Vec<GpuSummary>,
}

impl Aggregate {
    fn add(&mut self, sample: &Sample) {
        self.cpu.push(sample.cpu);
        self.busiest_core.push(
            sample
                .cores
                .iter()
                .copied()
                .max_by(f32::total_cmp)
                .map(f64::from),
        );
        self.cpu_temp.push(sample.cpu_temp);
        self.ram.push(sample.ram_bytes.map(|n| n as f64));
        self.ram_free.push(sample.available_bytes.map(|n| n as f64));
        self.count += 1;
        for gpu in &sample.gpus {
            let item = self.gpus.entry(gpu.key.clone()).or_default();
            item.busy.push(gpu.busy);
            item.dedicated.push(gpu.dedicated_bytes.map(|n| n as f64));
            item.temp.push(gpu.temp);
            item.warning = gpu.warning_temp.or(item.warning);
            if gpu
                .temp
                .zip(gpu.warning_temp)
                .is_some_and(|(temp, min)| temp >= min)
            {
                item.hot_count += 1;
            }
        }
        if self.plot.len() == MAX_POINTS {
            self.plot.pop_front();
        }
        self.plot.push_back(ChartPoint::from(sample));
    }

    pub fn totals(&self) -> Totals {
        Totals {
            samples: self.count,
            cpu: self.cpu.summary(),
            busiest_core: self.busiest_core.summary(),
            cpu_temp: self.cpu_temp.summary(),
            ram: self.ram.summary(),
            ram_free: self.ram_free.summary(),
            gpus: self
                .gpus
                .iter()
                .map(|(key, totals)| GpuSummary {
                    key: key.clone(),
                    busy: totals.busy.summary(),
                    dedicated: totals.dedicated.summary(),
                    temp: totals.temp.summary(),
                    warning_temp: totals.warning,
                    hot_count: totals.hot_count,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ChartPoint {
    at: i64,
    cpu: Option<f64>,
    ram_bytes: Option<u64>,
    cpu_temp: Option<f64>,
    gpus: Vec<GpuPoint>,
    disk: Option<f64>,
    read_bps: Option<f64>,
    write_bps: Option<f64>,
    rx_bps: Option<f64>,
    tx_bps: Option<f64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GpuPoint {
    key: String,
    busy: Option<f64>,
    temp: Option<f64>,
    vram_bytes: Option<u64>,
}

impl From<&Sample> for ChartPoint {
    fn from(sample: &Sample) -> Self {
        Self {
            at: sample.at,
            cpu: sample.cpu,
            ram_bytes: sample.ram_bytes,
            cpu_temp: sample.cpu_temp,
            disk: sample.disk_percent,
            read_bps: sample.read_bps,
            write_bps: sample.write_bps,
            rx_bps: sample.rx_bps,
            tx_bps: sample.tx_bps,
            gpus: sample
                .gpus
                .iter()
                .map(|g| GpuPoint {
                    key: g.key.clone(),
                    busy: g.busy,
                    temp: g.temp,
                    vram_bytes: g.dedicated_bytes,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveView {
    pub id: String,
    pub game_id: String,
    pub game_name: String,
    pub kind: &'static str,
    pub state: &'static str,
    pub elapsed: u64,
    pub remaining: Option<u64>,
    pub frames: &'static str,
    pub fps: Option<f64>,
    pub frame_ms: Option<f64>,
}

struct Active {
    view: ActiveView,
    stats: Aggregate,
    stop: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Notification {
    id: String,
    kind: &'static str,
    at: String,
    game_name: Option<String>,
}

#[derive(Default)]
struct State {
    settings: Settings,
    preference_error: bool,
    lease: Option<Instant>,
    next: Option<Instant>,
    latest: Option<Sample>,
    history: VecDeque<ChartPoint>,
    active: BTreeMap<String, Active>,
    notices: VecDeque<Notification>,
    hot: BTreeMap<String, (Instant, bool)>,
}

pub struct Monitor {
    profile: PathBuf,
    hardware: OnceLock<Hardware>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Monitor {
    pub fn hardware(&self) -> &Hardware {
        self.hardware.get_or_init(hardware::inventory)
    }

    pub fn settings(&self) -> Settings {
        self.state.lock().unwrap().settings.clone()
    }

    pub fn settings_view(&self) -> Value {
        let state = self.state.lock().unwrap();
        json!({"settings":state.settings, "settingsError":state.preference_error,
            "provider":super::frames::status(&self.profile), "providerVersion":super::frames::VERSION})
    }

    pub fn configure(&self, options: Settings) -> Result<Value> {
        options.validate()?;
        let mut state = self.state.lock().map_err(err)?;
        let (previous, damaged) = Settings::load(&self.profile);
        if !damaged && self.profile.join("performance/settings.json").is_file() {
            write(
                &self.profile.join("performance/settings.backup.json"),
                &json!(previous),
            )?;
        }
        write(
            &self.profile.join("performance/settings.json"),
            &json!(options),
        )
        .map_err(|_| "Could not save performance settings".to_string())?;
        let changed_sensors = options.temperatures != state.settings.temperatures
            || options.disks != state.settings.disks
            || options.external_sensors != state.settings.external_sensors;
        state.settings = options;
        state.preference_error = false;
        state.next = None;
        if !state.settings.monitoring || changed_sensors {
            state.latest = None;
            state.history.clear();
            state.hot.clear();
        }
        self.changed.notify_one();
        drop(state);
        self.settings().prune(&self.profile)?;
        Ok(self.settings_view())
    }

    pub fn view(&self, range: u32, capture: &str, visible: bool, renew: bool) -> Value {
        let mut state = self.state.lock().unwrap();
        if renew {
            state.lease = (visible && state.settings.monitoring).then(|| {
                Instant::now()
                    + Duration::from_secs(u64::from(state.settings.graph_seconds) * 2 + 3)
            });
            self.changed.notify_one();
        }
        let limit = chrono::Utc::now().timestamp_millis() - i64::from(range) * 1000;
        let points = if capture.is_empty() {
            state
                .history
                .iter()
                .filter(|point| point.at >= limit)
                .collect::<Vec<_>>()
        } else {
            state
                .active
                .get(capture)
                .map(|a| a.stats.plot.iter().collect())
                .unwrap_or_default()
        };
        let stride = points.len().div_ceil(300).max(1);
        let mut chosen = points.iter().step_by(stride).copied().collect::<Vec<_>>();
        if let Some(last) = points.last() {
            if chosen.last().is_none_or(|value| value.at != last.at) {
                chosen.push(last);
            }
        }
        let active: Vec<_> = state.active.values().map(|session| &session.view).collect();
        json!({"latest":state.latest, "points":chosen, "active":active, "notices":state.notices})
    }

    pub fn activity(&self) -> Value {
        let state = self.state.lock().unwrap();
        let active: Vec<_> = state.active.values().map(|session| &session.view).collect();
        json!({"active":active, "notices":state.notices, "running":crate::runtime::sessions()})
    }

    pub fn release(&self) {
        self.state.lock().unwrap().lease = None;
        self.changed.notify_one();
    }

    pub fn attach(&self, view: ActiveView) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.active.len() >= MAX_CAPTURE_SESSIONS || !state.settings.monitoring {
            return false;
        }
        state.active.insert(
            view.id.clone(),
            Active {
                view,
                stats: Aggregate::default(),
                stop: false,
            },
        );
        self.changed.notify_one();
        true
    }

    pub fn update(&self, view: ActiveView) {
        let mut state = self.state.lock().unwrap();
        if let Some(session) = state.active.get_mut(&view.id) {
            let phase_changed = session.view.state != view.state;
            session.view = view;
            if phase_changed {
                self.changed.notify_one();
            }
        }
    }

    pub fn snapshot(&self, id: &str) -> Totals {
        self.state
            .lock()
            .unwrap()
            .active
            .get(id)
            .map(|a| a.stats.totals())
            .unwrap_or_default()
    }

    pub fn detach(&self, id: &str) -> Totals {
        let mut state = self.state.lock().unwrap();
        let stats = state
            .active
            .remove(id)
            .map(|a| a.stats.totals())
            .unwrap_or_default();
        self.changed.notify_one();
        stats
    }

    pub fn should_stop(&self, id: &str) -> bool {
        let state = self.state.lock().unwrap();
        !state.settings.monitoring || state.active.get(id).is_none_or(|a| a.stop)
    }

    pub fn cancel_benchmark(&self, id: &str) -> Result<Value> {
        let mut state = self.state.lock().map_err(err)?;
        let item = state
            .active
            .get_mut(id)
            .filter(|a| a.view.kind == "benchmark")
            .ok_or("Benchmark is no longer active")?;
        item.stop = true;
        Ok(json!({"accepted":true}))
    }

    pub fn notify(&self, kind: &'static str, game_name: Option<String>) {
        let mut state = self.state.lock().unwrap();
        push_notice(&mut state, kind, game_name);
    }

    fn run(&self) {
        let mut sampler = None;
        let mut supplemental = None;
        let mut disks = false;
        loop {
            let mut state = self.state.lock().unwrap();
            let sampling_active = state
                .active
                .values()
                .any(|a| !a.stop && a.view.state == "recording");
            let visible = state.lease.is_some_and(|time| Instant::now() < time);
            if !state.settings.monitoring || (!visible && !sampling_active) {
                sampler = None;
                supplemental = None;
                state.latest = None;
                state.next = None;
                drop(self.changed.wait(state).unwrap());
                continue;
            }

            let next = state.next.unwrap_or_else(Instant::now);
            if let Some(wait) = next.checked_duration_since(Instant::now()) {
                let wait = state
                    .lease
                    .filter(|_| !sampling_active)
                    .and_then(|lease| lease.checked_duration_since(Instant::now()))
                    .map_or(wait, |remaining| remaining.min(wait));
                drop(self.changed.wait_timeout(state, wait).unwrap());
                continue;
            }
            let options = state.settings.clone();
            state.next =
                Some(Instant::now() + Duration::from_secs(u64::from(options.sensor_seconds)));
            drop(state);

            if disks != options.disks || sampler.is_none() {
                sampler = Some(Sampler::new(self.hardware(), options.disks));
                disks = options.disks;
            }
            let mut sample = sampler.as_mut().unwrap().sample(options.temperatures);
            if options.temperatures && options.external_sensors {
                let collector =
                    supplemental.get_or_insert_with(super::supplement::Collector::default);
                collector.fill(self.hardware(), &mut sample);
            } else {
                supplemental = None;
            }
            let mut state = self.state.lock().unwrap();
            if state.settings != options {
                continue;
            }
            for active in state.active.values_mut() {
                if active.view.state == "recording" && !active.stop {
                    active.stats.add(&sample);
                }
            }
            if state.lease.is_some_and(|lease| Instant::now() < lease) {
                if state.history.len() == MAX_POINTS {
                    state.history.pop_front();
                }
                state.history.push_back(ChartPoint::from(&sample));
            }
            if options.heat_notices {
                check_heat(&mut state, &sample);
            }
            state.latest = Some(sample);
        }
    }
}

fn push_notice(state: &mut State, kind: &'static str, game_name: Option<String>) {
    if state.notices.len() == 24 {
        state.notices.pop_front();
    }
    state.notices.push_back(Notification {
        id: crate::common::id(),
        kind,
        at: crate::common::now(),
        game_name: game_name.map(|name| storage::label(&name)),
    });
}

fn check_heat(state: &mut State, sample: &Sample) {
    for gpu in &sample.gpus {
        if gpu
            .temp
            .zip(gpu.warning_temp)
            .is_some_and(|(actual, limit)| actual >= limit)
        {
            let (since, noticed) = state
                .hot
                .entry(gpu.key.clone())
                .or_insert((Instant::now(), false));
            if !*noticed && since.elapsed() >= Duration::from_secs(30) {
                *noticed = true;
                push_notice(state, "thermalWarning", None);
            }
        } else {
            state.hot.remove(&gpu.key);
        }
    }
}
