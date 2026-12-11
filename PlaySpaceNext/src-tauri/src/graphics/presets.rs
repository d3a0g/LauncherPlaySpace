use super::{checked_config, doctor_bytes, doctor_file, ini, profile, validate};
use crate::{common::*, library::set};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static WRITES: Mutex<()> = Mutex::new(());

struct Plan {
    destination: PathBuf,
    before: Vec<u8>,
    after: Vec<u8>,
    settings: Value,
    review: String,
    changes: Vec<Value>,
}

fn relevant(data: &str) -> BTreeMap<String, String> {
    let mut keys = BTreeMap::new();
    for line in data.lines() {
        let Some((name, value)) = line.trim().split_once('=') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if (matches!(
            name,
            "ResolutionSizeX"
                | "ResolutionSizeY"
                | "LastUserConfirmedResolutionSizeX"
                | "LastUserConfirmedResolutionSizeY"
                | "FullscreenMode"
                | "LastConfirmedFullscreenMode"
                | "FrameRateLimit"
                | "bUseVSync"
                | "bUseDynamicResolution"
        ) || name.starts_with("sg.") && name.ends_with("Quality"))
            && name.len() < 60
            && value.len() < 15
            && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '.')
        {
            keys.insert(name.into(), value.into());
        }
    }
    keys
}

fn proposed(preset: &str, values: &Value, mut settings: Value) -> Result<Value> {
    if preset == "custom" {
        for key in [
            "TargetFps",
            "RenderScale",
            "ResolutionWidth",
            "ResolutionHeight",
            "WindowMode",
            "Quality",
            "VSync",
            "UnlimitedFps",
            "DetailLevels",
        ] {
            if let Some(value) = values.get(key) {
                settings[key] = value.clone();
            }
        }
    } else {
        let (quality, scale, cap, unlimited) = match preset {
            "performance" => ("Низкие", 75, 120, true),
            "balanced" => ("Средние", 85, 60, false),
            "quality" => ("Высокие", 100, 60, false),
            "stable30" => ("Средние", 90, 30, false),
            "stable60" => ("Средние", 85, 60, false),
            "highRefresh" => ("Низкие", 85, 120, false),
            "powerSaver" => ("Низкие", 75, 45, false),
            _ => return Err("Unknown graphics preset".into()),
        };
        settings["Quality"] = json!(quality);
        settings["RenderScale"] = json!(scale);
        settings["TargetFps"] = json!(cap);
        settings["UnlimitedFps"] = json!(unlimited);
        settings["DetailLevels"] = json!({});
    }
    settings["Preset"] = json!(preset);
    validate(&settings)?;
    Ok(settings)
}

fn plan(game: &Value, p: &Value) -> Result<Plan> {
    if super::backend(game) != "Unreal" {
        return Err("This game has no verified preset adapter".into());
    }
    let destination = doctor_file(game).ok_or("No supported graphics configuration found")?;
    let before = doctor_bytes(&destination)?;
    if !checked_config(&destination, &before) {
        return Err("The graphics configuration cannot be read".into());
    }
    let original = std::str::from_utf8(before.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&before))
        .map_err(err)?;
    let actual = relevant(original);
    let mut current = profile(game);
    for (from, to) in [
        ("ResolutionSizeX", "ResolutionWidth"),
        ("ResolutionSizeY", "ResolutionHeight"),
    ] {
        if let Some(value) = actual.get(from).and_then(|v| v.parse::<u32>().ok()) {
            current[to] = json!(value);
        }
    }
    if let Some(mode) = actual.get("FullscreenMode") {
        current["WindowMode"] = json!(match mode.as_str() {
            "0" => "Полноэкранный",
            "2" => "Оконный",
            _ => "Безрамочный",
        });
    }
    if let Some(vsync) = actual.get("bUseVSync") {
        current["VSync"] = json!(vsync.eq_ignore_ascii_case("true") || vsync == "1");
    }
    let settings = proposed(str(p, "preset"), &p["value"], current)?;
    let output = ini(original, &settings)?;
    let updated = relevant(&output);
    let keys: BTreeSet<_> = actual.keys().chain(updated.keys()).collect();
    let changes = keys
        .into_iter()
        .filter_map(|name| {
            let before = actual.get(name);
            let after = updated.get(name);
            (before != after).then(|| json!({"setting":name,"before":before,"after":after}))
        })
        .collect();
    let mut after = Vec::new();
    if before.starts_with(&[0xEF, 0xBB, 0xBF]) {
        after.extend([0xEF, 0xBB, 0xBF]);
    }
    after.extend(output.as_bytes());
    let mut review = Sha256::new();
    review.update(destination.to_string_lossy().as_bytes());
    review.update(Sha256::digest(&before));
    review.update(Sha256::digest(&after));
    review.update(serde_json::to_vec(&settings).map_err(err)?);
    Ok(Plan {
        destination,
        before,
        after,
        settings,
        review: format!("{:x}", review.finalize()),
        changes,
    })
}

fn rollback_path(folder: &Path, id: &str) -> Result<PathBuf> {
    if !crate::performance::storage::valid_id(id) {
        return Err("Invalid game ID".into());
    }
    let path = folder
        .join("performance/graphics-undo")
        .join(format!("{id}.json"));
    no_links(&path)?;
    Ok(path)
}

fn undo(folder: &Path, game: &Value, p: &Value, preview: bool) -> Result<Value> {
    let point = rollback_path(folder, str(p, "id"))?;
    let saved: Value = crate::performance::storage::read_limited(&point, 256 * 1024)?;
    if saved["proposed"] != game["Performance"] {
        return Err("The file changed. Review the action again".into());
    }
    let destination = doctor_file(game).ok_or("No supported graphics configuration found")?;
    let name = destination.file_name().unwrap().to_string_lossy();
    let rollback = destination.with_file_name(format!("{name}.playspace-doctor-undo"));
    let current = doctor_bytes(&destination)?;
    let previous = doctor_bytes(&rollback)?;
    if saved["beforeHash"] != format!("{:x}", Sha256::digest(&previous))
        || saved["afterHash"] != format!("{:x}", Sha256::digest(&current))
    {
        return Err("The file changed. Review the action again".into());
    }
    let (review, changed) = super::doctor_plan(game, true)?;
    if preview {
        return Ok(json!({"review":review,"change":changed}));
    }
    if p["confirmed"] != true || p["review"] != review {
        return Err("Review and confirm this action first".into());
    }
    super::doctor_restore(game, true, &review)?;
    if let Err(error) = update_game(folder, str(p, "id"), |game| {
        set(game, "Performance", saved["previous"].clone());
        Ok(())
    }) {
        atomic(&destination, &current)?;
        return Err(error);
    }
    let _ = std::fs::remove_file(point);
    Ok(json!({"applied":true}))
}

pub(super) fn handle(folder: &Path, game: &Value, p: &Value) -> Result<Value> {
    let action = str(p, "action");
    if matches!(action, "preset_undo_plan" | "preset_undo") {
        let _guard = WRITES.lock().map_err(err)?;
        return undo(folder, game, p, action == "preset_undo_plan");
    }
    if action == "preset_plan" {
        let plan = plan(game, p)?;
        return Ok(
            json!({"review":plan.review,"changes":plan.changes,"file":plan.destination.file_name()}),
        );
    }
    if p["confirmed"] != true {
        return Err("Review and confirm this action first".into());
    }
    let _guard = WRITES.lock().map_err(err)?;
    let updated = crate::common::game(folder, p)?;
    crate::saves::closed(&updated)?;
    let plan = plan(&updated, p)?;
    if p["review"] != plan.review {
        return Err("The file changed. Review the action again".into());
    }
    let name = plan.destination.file_name().unwrap().to_string_lossy();
    let point = plan
        .destination
        .with_file_name(format!("{name}.playspace-doctor-undo"));
    let backup = plan
        .destination
        .with_file_name(format!("{name}.playspace-backup"));
    no_links(&backup)?;
    if !backup.exists() {
        atomic(&backup, &plan.before)?;
    }
    write(
        &rollback_path(folder, str(p, "id"))?,
        &json!({
            "previous":updated["Performance"],"proposed":plan.settings,
            "beforeHash":format!("{:x}",Sha256::digest(&plan.before)),
            "afterHash":format!("{:x}",Sha256::digest(&plan.after))
        }),
    )?;
    atomic(&point, &plan.before)?;
    atomic(&plan.destination, &plan.after)?;
    if let Err(error) = update_game(folder, str(p, "id"), |game| {
        set(game, "Performance", plan.settings.clone());
        Ok(())
    }) {
        atomic(&plan.destination, &plan.before)?;
        return Err(error);
    }
    history(folder, game, "Graphics", "Reviewed graphics preset applied");
    Ok(json!({"applied":true,"file":plan.destination.file_name()}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_supported_values_apply_and_unchanged_resolution_is_preserved() {
        let settings =
            profile(&json!({"Performance":{"ResolutionWidth":2560,"ResolutionHeight":1440}}));
        let p = proposed("stable30", &Value::Null, settings.clone()).unwrap();
        assert_eq!(p["ResolutionWidth"], 2560);
        assert_eq!(p["TargetFps"], 30);
        assert_eq!(p["UnlimitedFps"], false);
        assert!(proposed("unknown", &Value::Null, settings.clone()).is_err());
        assert!(proposed("custom", &json!({"ResolutionWidth":2}), settings).is_err());
    }
}
