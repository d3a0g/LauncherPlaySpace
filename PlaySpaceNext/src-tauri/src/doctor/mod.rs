mod checks;
mod fixes;
mod windows;

use crate::{
    common::{self, Result},
    library,
    performance::{
        self, monitor,
        storage::{self, Collection},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex,
};

static SCANS: LazyLock<Mutex<HashMap<PathBuf, Job>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
const REPORTS: Collection = Collection::Diagnoses;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    key: String,
    status: String,
    source: String,
    confidence: String,
    action: String,
    risk: String,
    undo: String,
    detail: String,
    number: Option<f64>,
    unit: String,
}

impl Finding {
    pub fn new(key: &str, status: &str, source: &str, confidence: &str, action: &str) -> Self {
        let (risk, undo) = fixes::impact(action);
        Self {
            key: key.into(),
            status: status.into(),
            source: source.into(),
            confidence: confidence.into(),
            action: action.into(),
            risk: risk.into(),
            undo: undo.into(),
            detail: String::new(),
            number: None,
            unit: String::new(),
        }
    }

    pub fn number(mut self, value: f64, unit: &str) -> Self {
        self.number = value.is_finite().then_some(value);
        self.unit = unit.into();
        self
    }

    pub fn detail(mut self, evidence: String) -> Self {
        self.detail = storage::label(&evidence);
        self
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    schema: u32,
    id: String,
    game_id: String,
    game_name: String,
    started_at: String,
    mode: String,
    state: String,
    stage: String,
    progress: u8,
    findings: Vec<Finding>,
}

impl Report {
    fn valid(&self) -> bool {
        self.schema == 1
            && storage::valid_id(&self.id)
            && (self.game_id.is_empty() || storage::valid_id(&self.game_id))
            && self.findings.len() <= 240
    }
}

struct Job {
    cancel: Arc<AtomicBool>,
    report: Report,
}

fn publish(profile: &Path, report: &Report) {
    if let Some(job) = SCANS.lock().unwrap().get_mut(profile) {
        if job.report.id == report.id {
            job.report = report.clone();
        }
    }
}

fn scan(profile: PathBuf, game: Option<Value>, cancel: Arc<AtomicBool>, mut report: Report) {
    let scope = crate::analytics::Scope::current();
    let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let monitor = monitor::get(&profile);
        let hardware = monitor.hardware();
        let full = report.mode == "full";
        let section = |report: &mut Report, key: &str, percent: u8| {
            report.stage = key.into();
            report.progress = percent;
            publish(&profile, report);
            !cancel.load(Ordering::Relaxed)
        };
        if !section(&mut report, "system", 7) {
            return;
        }
        report.findings.push(checks::memory(hardware));
        report.findings.extend(checks::volumes(game.as_ref()));
        report.findings.extend(checks::device_checks());
        report.findings.extend(checks::graphics(
            hardware,
            performance::temperatures(&profile),
        ));
        if performance::settings_damaged(&profile) {
            let action = if performance::settings_recovery_key(&profile).is_some() {
                "restoreSettings"
            } else {
                ""
            };
            report.findings.push(Finding::new(
                "performanceSettings",
                "problem",
                "localProfile",
                "high",
                action,
            ));
        }

        if !section(&mut report, "components", 30) {
            return;
        }
        report.findings.extend(checks::components(hardware));
        if !section(&mut report, "games", 50) {
            return;
        }
        if let Some(game) = game.as_ref() {
            report.findings.extend(checks::game_checks(&profile, game));
            report.findings.extend(checks::dotnet(game));
            let exe = library::text(game, "ExePath");
            if Path::new(&exe).is_absolute() && !cancel.load(Ordering::Relaxed) {
                report
                    .findings
                    .push(windows::application_log(Path::new(&exe), &cancel));
            }
            if full && !cancel.load(Ordering::Relaxed) {
                report
                    .findings
                    .extend(checks::gaming_services(game, &cancel));
                report.findings.extend(checks::game_log(game));
                report.findings.extend(checks::managed_mods(game, &cancel));
            }
        } else if let Ok((games, _)) = library::load(&profile.join("games.json")) {
            for game in games.iter().take(120) {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let exe = library::text(game, "ExePath");
                if Path::new(&exe).is_absolute()
                    && !Path::new(&exe).is_file()
                    && library::text(game, "SteamAppId").is_empty()
                {
                    report.findings.push(
                        Finding::new(
                            "libraryMissingExe",
                            "warning",
                            "libraryRecord",
                            "medium",
                            "",
                        )
                        .detail(library::text(game, "Name")),
                    );
                }
            }
        }

        if !section(&mut report, "storage", 74) {
            return;
        }
        report.findings.push(windows::disk_log(&cancel));
        if full && !cancel.load(Ordering::Relaxed) {
            report.findings.extend(checks::physical_disks(&cancel));
        }
    }));

    let done = if output.is_err() {
        scope.failure(crate::analytics::Fault::DoctorScan);
        "error"
    } else if cancel.load(Ordering::Relaxed) {
        "cancelled"
    } else {
        "completed"
    };
    report.state = done.into();
    report.stage = done.into();
    if done == "completed" {
        report.progress = 100;
        scope.native(crate::analytics::NativeEvent::DoctorScanCompleted);
    }
    report.findings.truncate(240);
    report
        .findings
        .sort_by_key(|item| match item.status.as_str() {
            "problem" => 0,
            "warning" => 1,
            "checked" => 3,
            _ => 2,
        });
    let saved = performance::save_record(&profile, REPORTS, &report.id, &report).is_ok();
    let monitor = monitor::get(&profile);
    if !saved {
        scope.failure(crate::analytics::Fault::DoctorWrite);
        monitor.notify("historyWriteFailed", None);
    }
    monitor.notify(
        if done == "completed" && report.findings.iter().any(|f| f.status == "problem") {
            "doctorProblems"
        } else if done == "completed" {
            "doctorFinished"
        } else {
            done
        },
        None,
    );
    publish(&profile, &report);
}

fn start(profile: &Path, p: &Value) -> Result<Value> {
    let mode = common::str(p, "mode");
    if !matches!(mode, "quick" | "full") {
        return Err("Invalid diagnosis mode".into());
    }
    let id = common::str(p, "id");
    let game = if id.is_empty() {
        None
    } else {
        Some(common::game(profile, p)?)
    };
    let report = Report {
        schema: 1,
        id: common::id(),
        game_id: id.into(),
        game_name: game
            .as_ref()
            .map(|g| storage::label(&library::text(g, "Name")))
            .unwrap_or_default(),
        started_at: common::now(),
        mode: mode.into(),
        state: "running".into(),
        stage: "system".into(),
        progress: 0,
        findings: Vec::new(),
    };
    let mut scans = SCANS.lock().map_err(common::err)?;
    if scans
        .get(profile)
        .is_some_and(|s| s.report.state == "running")
    {
        return Err("A diagnosis is already running".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    scans.insert(
        profile.to_owned(),
        Job {
            cancel: cancel.clone(),
            report: report.clone(),
        },
    );
    let profile = profile.to_owned();
    let response = json!(&report);
    std::thread::spawn(move || scan(profile, game, cancel, report));
    Ok(response)
}

fn report(profile: &Path, id: &str) -> Result<Report> {
    if let Some(job) = SCANS.lock().map_err(common::err)?.get(profile) {
        if job.report.id == id {
            return Ok(job.report.clone());
        }
    }
    let value = REPORTS
        .read::<Report>(profile, id)
        .map_err(|_| "Diagnosis report is unavailable")?;
    if !value.valid() || value.id != id {
        return Err("Invalid diagnosis report".into());
    }
    Ok(value)
}

fn export_view(report: &Report) -> Value {
    let mut value = json!(report);
    if let Some(value) = value.as_object_mut() {
        for field in ["id", "gameId", "gameName"] {
            value.remove(field);
        }
        // Free-form titles and hardware descriptions remain local. The report
        // retains check codes, version-independent evidence, quantities and states.
        if let Some(findings) = value.get_mut("findings").and_then(Value::as_array_mut) {
            for item in findings {
                if let Some(item) = item.as_object_mut() {
                    item.remove("detail");
                }
            }
        }
    }
    value
}

pub fn handle(profile: &Path, p: &Value) -> Result<Value> {
    let report_id = common::str(p, "report");
    match common::str(p, "action") {
        "start" => start(profile, p),
        "availableActions" => Ok(json!({"webviewInstaller":fixes::component_available()})),
        "status" => {
            if report_id.is_empty() {
                let jobs = SCANS.lock().map_err(common::err)?;
                Ok(jobs
                    .get(profile)
                    .map_or(Value::Null, |job| json!(&job.report)))
            } else {
                Ok(json!(report(profile, report_id)?))
            }
        }
        "cancel" => {
            let jobs = SCANS.lock().map_err(common::err)?;
            let scan = jobs
                .get(profile)
                .filter(|s| s.report.id == report_id && s.report.state == "running")
                .ok_or("Diagnosis is no longer running")?;
            scan.cancel.store(true, Ordering::Relaxed);
            Ok(json!({"accepted":true}))
        }
        "history" => {
            let (mut entries, skipped) = REPORTS.list::<Report>(profile, Report::valid)?;
            entries.sort_by(|a, b| b.started_at.cmp(&a.started_at));
            entries.truncate(50);
            for entry in &mut entries {
                entry.findings.clear()
            }
            Ok(json!({"reports":entries,"skipped":skipped}))
        }
        "historyClear" => {
            if p["confirmed"] != true {
                return Err("Confirm removal of local history".into());
            }
            let mut scans = SCANS.lock().map_err(common::err)?;
            if scans
                .get(profile)
                .is_some_and(|s| s.report.state == "running")
            {
                return Err("Wait for the running diagnosis".into());
            }
            REPORTS.clear(profile)?;
            scans.remove(profile);
            Ok(json!({}))
        }
        "exportPreview" | "export" => {
            let value = report(profile, report_id)?;
            if value.state == "running" {
                return Err("Wait for the running diagnosis".into());
            }
            let preview = export_view(&value);
            if p["action"] == "exportPreview" {
                return Ok(preview);
            }
            if p["confirmed"] != true {
                return Err("Confirm export of local metrics".into());
            }
            let bytes = serde_json::to_vec_pretty(&preview).map_err(common::err)?;
            storage::export(Path::new(common::str(p, "path")), "json", &bytes)?;
            Ok(json!({}))
        }
        "fixPrepare" => fixes::prepare(profile, p),
        "fixApply" => fixes::apply(profile, p),
        "open" => fixes::open(profile, p),
        _ => Err("Unknown Doctor action".into()),
    }
}

pub fn exception_key(code: &str) -> &'static str {
    match code {
        "c0000005" => "accessViolation",
        "c0000135" | "c0000142" | "c000007b" => "runtimeLoaderError",
        "c0000017" | "8007000e" => "outOfMemory",
        "887a0005" | "887a0006" => "gpuDeviceLost",
        _ => "processExitEvent",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_export_excludes_game_identifiers_and_free_text() {
        let mut item = Finding::new("executable", "problem", "fileProbe", "high", "rebind");
        item.detail = "C:\\Users\\Somebody\\Documents".into();
        let report = Report {
            schema: 1,
            id: common::id(),
            game_id: common::id(),
            game_name: "test-label".into(),
            started_at: common::now(),
            mode: "quick".into(),
            state: "completed".into(),
            stage: "completed".into(),
            findings: vec![item],
            progress: 100,
        };
        let redacted = export_view(&report);
        assert!(redacted.get("gameId").is_none());
        assert!(!redacted.to_string().contains("Somebody"));
        assert!(!redacted.to_string().contains("test-label"));
        assert_eq!(redacted["findings"][0]["key"], "executable");
        assert_eq!(exception_key("c0000135"), "runtimeLoaderError");
    }
}
