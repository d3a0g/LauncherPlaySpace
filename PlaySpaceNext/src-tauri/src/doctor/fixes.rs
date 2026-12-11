use crate::{
    common::{self, Result},
    library,
    performance::{self, hardware, storage},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

static PLANS: LazyLock<Mutex<BTreeMap<String, Plan>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
static APPLY: Mutex<()> = Mutex::new(());
const WEBVIEW_BOOTSTRAP: &str = "cf2f2445fef0c5c14e372045f84998771eeb8bb01d59be4afd00692fa160082e";

fn component() -> Result<(File, PathBuf)> {
    let exe = std::env::current_exe().map_err(common::err)?;
    let dir = exe
        .parent()
        .ok_or("Component installer is unavailable")?
        .join("components");
    let file = dir.join("MicrosoftEdgeWebview2Setup.exe");
    common::no_links(&file)?;
    let mut guard = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .map_err(|_| "Component installer is unavailable")?;
    let mut bytes = Vec::new();
    (&mut guard)
        .take(4 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(common::err)?;
    if bytes.len() > 4 * 1024 * 1024 || digest(&bytes) != WEBVIEW_BOOTSTRAP {
        return Err("Component installer failed verification".into());
    }
    Ok((guard, file))
}

pub fn component_available() -> bool {
    component().is_ok()
}

#[derive(Clone)]
struct Plan {
    made: Instant,
    owner: PathBuf,
    key: String,
    game: String,
    candidate: String,
    evidence: String,
}

pub fn impact(key: &str) -> (&'static str, &'static str) {
    match key {
        "clearCache" => ("lowRisk", "cacheRebuilds"),
        "webviewInstaller" => ("mayRequireAdmin", "externalTool"),
        "rebind" | "rebindUndo" | "restoreGraphics" | "undoGraphics" | "restoreSettings" => {
            ("localChange", "backupAvailable")
        }
        "openMods" => ("localChange", "reviewInWorkshop"),
        "amdDriver" | "nvidiaDriver" | "intelDriver" | "visualCpp" | "directX" | "dotNet"
        | "webview" | "reliability" | "storeVerify" | "clockSettings" => ("manual", "externalTool"),
        _ => ("none", "none"),
    }
}

fn digest(parts: impl AsRef<[u8]>) -> String {
    format!("{:x}", Sha256::digest(parts.as_ref()))
}

fn relevant(profile: &Path, id: &str) -> Result<Value> {
    common::game(profile, &json!({"id":id}))
}

fn snapshot(profile: &Path, key: &str, game_id: &str, path: &str) -> Result<(String, Value)> {
    match key {
        "clearCache" => {
            let folder = profile.join("posters");
            let mut files = common::files(&folder, 1024 * 1024 * 1024)?;
            files.sort_unstable();
            let inventory: Vec<_> = files
                .iter()
                .filter_map(|path| {
                    let meta = path.metadata().ok()?;
                    Some((path, meta.len(), meta.modified().ok()?))
                })
                .collect();
            let fingerprint = format!("{inventory:?}");
            let length = inventory.iter().map(|(_, len, _)| len).sum::<u64>();
            Ok((
                digest(fingerprint),
                json!({"file":"posters", "count":inventory.len(), "bytes":length}),
            ))
        }
        "rebind" => {
            let original = relevant(profile, game_id)?;
            if !library::text(&original, "SteamAppId").is_empty()
                || library::text(&original, "LaunchArguments").contains("--launch-product=")
            {
                return Err("Run store discovery to repair this game".into());
            }
            let candidate = Path::new(path);
            common::no_links(candidate)?;
            if !candidate.is_absolute()
                || !candidate.is_file()
                || !candidate
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                || fs::metadata(candidate).map_err(common::err)?.len() > 2 * 1024 * 1024 * 1024
            {
                return Err("Select an existing game executable".into());
            }
            common::specific_directory(candidate.parent().ok_or("Invalid location")?)?;
            let metadata = candidate.metadata().map_err(common::err)?;
            let previous = library::text(&original, "ExePath");
            let install = library::text(&original, "InstallDirectory");
            let label = |path: &Path| {
                storage::label(&path.file_name().unwrap_or_default().to_string_lossy())
            };
            Ok((
                digest(format!(
                    "{previous}\n{install}\n{path}\n{}{:?}",
                    metadata.len(),
                    metadata.modified().ok()
                )),
                json!({"before":label(Path::new(&previous)),"after":label(candidate)}),
            ))
        }
        "rebindUndo" => {
            let game = relevant(profile, game_id)?;
            let undo: Value = storage::read_limited(&undo_path(profile, game_id)?, 64 * 1024)?;
            if undo["new"] != library::text(&game, "ExePath") {
                return Err("The file changed. Review the action again".into());
            }
            Ok((digest(undo.to_string()), json!({"file":"games.json"})))
        }
        "restoreGraphics" | "undoGraphics" => {
            let game = relevant(profile, game_id)?;
            let undo = key == "undoGraphics";
            crate::graphics::doctor_plan(&game, undo)
        }
        "webviewInstaller" => {
            component()?;
            Ok((
                WEBVIEW_BOOTSTRAP.into(),
                json!({"file":"MicrosoftEdgeWebview2Setup.exe", "publisher":"Microsoft Corporation"}),
            ))
        }
        "restoreSettings" => {
            let fingerprint =
                performance::settings_recovery_key(profile).ok_or("No usable settings backup")?;
            Ok((fingerprint, json!({"file":"settings.json"})))
        }
        _ => Err("Unknown Doctor action".into()),
    }
}

fn undo_path(profile: &Path, game_id: &str) -> Result<PathBuf> {
    if !storage::valid_id(game_id) {
        return Err("Invalid game ID".into());
    }
    let path = profile
        .join("performance/undo")
        .join(format!("{game_id}.json"));
    common::no_links(&path)?;
    Ok(path)
}

pub fn prepare(profile: &Path, p: &Value) -> Result<Value> {
    let key = common::str(p, "fix");
    let game = common::str(p, "id");
    let candidate = common::str(p, "path");
    let (evidence, change) = snapshot(profile, key, game, candidate)?;
    let (risk, undo) = impact(key);
    let mut plans = PLANS.lock().map_err(common::err)?;
    plans.retain(|_, plan| plan.made.elapsed() < Duration::from_secs(180));
    if plans.len() >= 24 {
        return Err("Too many pending reviews".into());
    }
    let id = common::id();
    plans.insert(
        id.clone(),
        Plan {
            made: Instant::now(),
            owner: profile.to_owned(),
            key: key.into(),
            game: game.into(),
            candidate: candidate.into(),
            evidence,
        },
    );
    Ok(json!({"review":id, "fix":key, "risk":risk, "undo":undo, "change":change}))
}

pub fn apply(profile: &Path, p: &Value) -> Result<Value> {
    if p["confirmed"] != true {
        return Err("Review and confirm this action first".into());
    }
    let key = common::str(p, "review");
    let plan = PLANS
        .lock()
        .map_err(common::err)?
        .remove(key)
        .filter(|plan| plan.owner == profile && plan.made.elapsed() < Duration::from_secs(180))
        .ok_or("The review expired. Review the action again")?;
    let _guard = APPLY.lock().map_err(common::err)?;
    let (current, _) = snapshot(profile, &plan.key, &plan.game, &plan.candidate)?;
    if current != plan.evidence {
        return Err("The file changed. Review the action again".into());
    }

    match plan.key.as_str() {
        "clearCache" => {
            crate::workspace::handle(
                profile,
                &json!({"area":"storage","action":"clear","name":"posters"}),
            )?;
        }
        "rebind" => {
            let original = relevant(profile, &plan.game)?;
            crate::saves::closed(&original)?;
            let undo = undo_path(profile, &plan.game)?;
            common::write(
                &undo,
                &json!({
                    "exe":library::text(&original,"ExePath"),
                    "folder":library::text(&original,"InstallDirectory"),
                    "new":plan.candidate
                }),
            )?;
            crate::library_tools::handle(
                profile,
                &json!({"action":"repair_path","id":plan.game,"path":plan.candidate}),
            )?;
        }
        "rebindUndo" => {
            let original = relevant(profile, &plan.game)?;
            crate::saves::closed(&original)?;
            let undo = undo_path(profile, &plan.game)?;
            let record: Value = storage::read_limited(&undo, 64 * 1024)?;
            common::update_game(profile, &plan.game, |game| {
                if record["new"] != library::text(game, "ExePath") {
                    return Err("The file changed. Review the action again".into());
                }
                library::set(game, "ExePath", record["exe"].clone());
                library::set(game, "InstallDirectory", record["folder"].clone());
                Ok(())
            })?;
            let _ = fs::remove_file(undo);
        }
        "restoreGraphics" | "undoGraphics" => {
            let game = relevant(profile, &plan.game)?;
            crate::graphics::doctor_restore(&game, plan.key == "undoGraphics", &plan.evidence)?;
        }
        "webviewInstaller" => {
            let (_guard, file) = component()?;
            let dir = hardware::system_dir().ok_or("Component installer is unavailable")?;
            crate::os::open_verified_installer(&file, &dir)?;
        }
        "restoreSettings" => performance::restore_settings(profile, &plan.evidence)?,
        _ => return Err("Unknown Doctor action".into()),
    }
    common::audit(profile, "Doctor", &plan.key);
    Ok(json!({"applied":true, "fix":plan.key}))
}

pub fn open(profile: &Path, p: &Value) -> Result<Value> {
    let action = common::str(p, "fix");
    let url = match action {
        "amdDriver" => "https://www.amd.com/en/support/download/drivers.html",
        "intelDriver" => "https://www.intel.com/content/www/us/en/download-center/home.html",
        "nvidiaDriver" => "https://www.nvidia.com/en-us/drivers/",
        "visualCpp" => "https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist",
        "directX" => "https://www.microsoft.com/en-us/download/details.aspx?id=35",
        "dotNet" => "https://dotnet.microsoft.com/en-us/download/dotnet",
        "webview" => "https://developer.microsoft.com/en-us/microsoft-edge/webview2/",
        "clockSettings" => "ms-settings:dateandtime",
        "storeVerify" => {
            return crate::os::game_update(profile, &json!({"id":p["id"],"action":"verify"}))
        }
        "reliability" => {
            let path = hardware::system_dir()
                .ok_or("Windows tool is unavailable")?
                .join("perfmon.exe");
            common::no_links(&path)?;
            Command::new(path)
                .arg("/rel")
                .spawn()
                .map_err(|_| "Windows tool is unavailable")?;
            return Ok(json!({"opened":true}));
        }
        _ => return Err("Unknown external action".into()),
    };
    crate::os::launch_uri(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmations_are_scoped_one_time_and_reject_changed_files() {
        let profile = std::env::temp_dir().join(format!("ps24-doctor-{}", common::id()));
        fs::create_dir_all(profile.join("posters")).unwrap();
        let image = profile.join("posters/fixture.png");
        fs::write(&image, b"example").unwrap();
        let plan = prepare(&profile, &json!({"fix":"clearCache"})).unwrap();
        assert!(apply(&profile, &json!({"review":plan["review"]})).is_err());
        assert!(image.is_file());
        fs::write(&image, b"changed length").unwrap();
        assert!(apply(&profile, &json!({"review":plan["review"],"confirmed":true})).is_err());
        assert!(image.is_file());
        let next = prepare(&profile, &json!({"fix":"clearCache"})).unwrap();
        apply(&profile, &json!({"review":next["review"],"confirmed":true})).unwrap();
        assert!(!image.is_file());
        assert!(apply(&profile, &json!({"review":next["review"],"confirmed":true})).is_err());
        fs::remove_dir_all(profile).unwrap();
    }
}
