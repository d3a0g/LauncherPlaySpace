mod frames;
pub(crate) mod hardware;
pub(crate) mod monitor;
mod recommend;
mod sessions;
pub(crate) mod storage;
mod supplement;
pub(crate) use sessions::{Attempt, LaunchWatch};

use crate::common::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use tauri::Manager;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    schema: u32,
    monitoring: bool,
    record_sessions: bool,
    fps: bool,
    temperatures: bool,
    external_sensors: bool,
    disks: bool,
    sensor_seconds: u32,
    graph_seconds: u32,
    retention_days: u32,
    storage_mb: u32,
    heat_notices: bool,
    launch_notices: bool,
    unavailable: Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Unavailable {
    #[default]
    Continue,
    Explain,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: 1,
            monitoring: true,
            record_sessions: false,
            fps: false,
            temperatures: true,
            external_sensors: false,
            disks: true,
            sensor_seconds: 2,
            graph_seconds: 2,
            retention_days: 30,
            storage_mb: 32,
            heat_notices: true,
            launch_notices: true,
            unavailable: Unavailable::Explain,
        }
    }
}

impl Settings {
    fn load(profile: &Path) -> (Self, bool) {
        let path = profile.join("performance/settings.json");
        if !path.exists() {
            return (Self::default(), false);
        }
        match storage::read_limited::<Self>(&path, 8192) {
            Ok(options) if options.validate().is_ok() => (options, false),
            _ => (Self::default(), true),
        }
    }

    fn validate(&self) -> Result<()> {
        if self.schema != 1
            || ![1, 2, 5, 10].contains(&self.sensor_seconds)
            || ![1, 2, 5, 10].contains(&self.graph_seconds)
            || ![7, 30, 90, 365].contains(&self.retention_days)
            || ![8, 32, 64, 128].contains(&self.storage_mb)
        {
            return Err("Invalid performance settings".into());
        }
        Ok(())
    }

    fn bytes(&self, collection: storage::Collection) -> u64 {
        let size = u64::from(self.storage_mb) * 1024 * 1024;
        match collection {
            storage::Collection::Sessions => size * 3 / 4,
            storage::Collection::Diagnoses => size / 4,
        }
    }

    fn prune(&self, profile: &Path) -> Result<()> {
        for collection in [
            storage::Collection::Sessions,
            storage::Collection::Diagnoses,
        ] {
            collection.prune(profile, self.retention_days, self.bytes(collection))?;
        }
        Ok(())
    }
}

pub(crate) fn save_record<T: Serialize>(
    profile: &Path,
    collection: storage::Collection,
    id: &str,
    value: &T,
) -> Result<()> {
    let settings = monitor::get(profile).settings();
    collection.save(
        profile,
        id,
        value,
        settings.retention_days,
        settings.bytes(collection),
    )
}

pub(crate) fn temperatures(profile: &Path) -> bool {
    monitor::get(profile).settings().temperatures
}

pub(crate) fn settings_damaged(profile: &Path) -> bool {
    Settings::load(profile).1
}

pub(crate) fn settings_recovery_key(profile: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    if !settings_damaged(profile) {
        return None;
    }
    let path = profile.join("performance/settings.json");
    let backup =
        storage::read_limited::<Settings>(&profile.join("performance/settings.backup.json"), 8192)
            .ok()?;
    backup.validate().ok()?;
    let mut digest = Sha256::new();
    digest.update(serde_json::to_vec(&backup).ok()?);
    common::no_links(&path).ok()?;
    use std::io::Read;
    let mut broken = Vec::new();
    std::fs::File::open(&path)
        .ok()?
        .take(8193)
        .read_to_end(&mut broken)
        .ok()?;
    if broken.len() > 8192 {
        return None;
    }
    digest.update(broken);
    Some(format!("{:x}", digest.finalize()))
}

pub(crate) fn restore_settings(profile: &Path, key: &str) -> Result<()> {
    if settings_recovery_key(profile).as_deref() != Some(key) {
        return Err("The file changed. Review the action again".into());
    }
    let backup =
        storage::read_limited::<Settings>(&profile.join("performance/settings.backup.json"), 8192)?;
    monitor::get(profile).configure(backup)?;
    Ok(())
}

pub(crate) fn recover(profile: &Path) {
    frames::recover(profile);
    let _ = Settings::load(profile).0.prune(profile);
}

pub fn handle(profile: &Path, p: &Value, app: &tauri::AppHandle) -> Result<Value> {
    let monitor = monitor::get(profile);
    match common::str(p, "action") {
        "inventory" => {
            Ok(json!({"hardware":monitor.hardware(), "volumes":hardware::volume_list()}))
        }
        "live" => {
            let range = p["range"].as_u64().unwrap_or(60);
            if ![60, 300, 900].contains(&range) {
                return Err("Invalid time range".into());
            }
            let visible = p["visible"] == true
                && app.get_webview_window("main").is_some_and(|w| {
                    w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true)
                });
            Ok(monitor.view(range as u32, common::str(p, "capture"), visible, true))
        }
        "activity" => Ok(monitor.activity()),
        "release" => {
            monitor.release();
            Ok(json!({}))
        }
        "settings" => Ok(monitor.settings_view()),
        "configure" => monitor.configure(
            serde_json::from_value(p["settings"].clone())
                .map_err(|_| "Invalid performance settings".to_string())?,
        ),
        "providerInstall" => {
            frames::install(profile, Path::new(common::str(p, "path")))?;
            Ok(monitor.settings_view())
        }
        "providerOpen" => {
            crate::os::launch_uri(frames::RELEASE)?;
            Ok(json!({}))
        }
        "benchmark" => {
            let bench = sessions::Benchmark::parse(p)?;
            if !monitor.settings().monitoring {
                return Err("Enable performance monitoring first".into());
            }
            crate::runtime::launch_with_benchmark(profile, p, app, Some(bench))
        }
        "benchmarkStop" => monitor.cancel_benchmark(common::str(p, "session")),
        action => sessions::handle(profile, p, action),
    }
}
pub(crate) use sessions::Benchmark;
