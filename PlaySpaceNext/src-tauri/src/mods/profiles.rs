use super::{lock, recover, shareable_packages, state};
use crate::common::*;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const PREVIOUS: &str = "PreviousProfile";
const HISTORY: &str = "BuildHistory";
const HISTORY_LIMIT: usize = 5;

fn fingerprint(root: &Path) -> String {
    format!(
        "{:X}",
        Sha256::digest(root.to_string_lossy().to_uppercase().as_bytes())
    )
}

fn files(value: &Value) -> Result<&Map<String, Value>> {
    value["Files"]
        .as_object()
        .ok_or("Invalid mod profile".into())
}

fn packages(value: &Value) -> Result<&Map<String, Value>> {
    value["Packages"]
        .as_object()
        .ok_or("Invalid mod profile".into())
}

fn profile_path(area: &Path, token: &str) -> Result<PathBuf> {
    uuid::Uuid::parse_str(token).map_err(err)?;
    safe(area, token)
}

fn read_profile(area: &Path, token: &str, fingerprint: &str) -> Result<Value> {
    let profile = read(
        &safe(&profile_path(area, token)?, "profile.json")?,
        Value::Null,
    )?;
    if profile["RootHash"] != fingerprint || profile["Id"] != token {
        return Err("Mod profile belongs to another game folder".into());
    }
    files(&profile["State"])?;
    packages(&profile["State"])?;
    Ok(profile)
}

pub(super) fn saved_state(root: &Path, token: &str) -> Result<Value> {
    let area = safe(root, ".playspace-mods/profiles")?;
    let profile = read_profile(&area, token, &fingerprint(root))?;
    if profile["Recovery"] == true {
        return Err("Choose a saved mod build".into());
    }
    Ok(profile["State"].clone())
}

fn list(area: &Path, fingerprint: &str) -> Vec<Value> {
    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir(area) {
        for entry in entries.flatten() {
            let token = entry.file_name();
            if let Some(profile) = token
                .to_str()
                .and_then(|token| read_profile(area, token, fingerprint).ok())
            {
                if profile["Recovery"] != true {
                    let entries = packages(&profile["State"]).unwrap();
                    list.push(json!({
                        "id":profile["Id"],"name":profile["Name"],"packages":entries.len(),
                        "shareable":shareable_packages(entries).count()
                    }));
                }
            }
        }
    }
    list.sort_by(|a, b| {
        str(a, "name")
            .cmp(str(b, "name"))
            .then_with(|| str(a, "id").cmp(str(b, "id")))
    });
    list
}

fn save_snapshot(
    root: &Path,
    area: &Path,
    fingerprint: &str,
    current: &Value,
    name: &str,
    recovery: bool,
) -> Result<String> {
    let token = id();
    let point = profile_path(area, &token)?;
    let mut bytes = 0;
    let mut snapshot = current.clone();
    snapshot.as_object_mut().unwrap().remove(PREVIOUS);
    snapshot.as_object_mut().unwrap().remove(HISTORY);
    let result = (|| {
        for (relative, file) in files(current)? {
            let source = mod_path(root, relative)?;
            if hash(&source)? != str(file, "Hash") {
                return Err("Mod files changed outside PlaySpace".into());
            }
            if file["Created"] != true {
                continue;
            }
            bytes += fs::metadata(&source).map_err(err)?.len();
            if bytes > 512 * 1024 * 1024 {
                return Err("Mod profile exceeds 512 MB".into());
            }
            copy_verified(
                &source,
                &safe(&point.join("files"), relative)?,
                str(file, "Hash"),
            )?;
        }
        write(
            &point.join("profile.json"),
            &json!({
                "Id":token,"Name":name,"RootHash":fingerprint,"State":snapshot,"Recovery":recovery
            }),
        )
    })();
    if result.is_err() && point.exists() {
        let _ = fs::remove_dir_all(&point);
    }
    result.map(|_| token)
}

fn copy_verified(source: &Path, target: &Path, digest: &str) -> Result<()> {
    fs::create_dir_all(target.parent().ok_or("Invalid mod file")?).map_err(err)?;
    fs::copy(source, target).map_err(err)?;
    if hash(target)? != digest {
        return Err("Mod backup changed while being copied".into());
    }
    Ok(())
}

pub(super) fn mod_path(root: &Path, relative: &str) -> Result<PathBuf> {
    let normalized = relative.replace('\\', "/").to_lowercase();
    if normalized.starts_with(".playspace-mods/")
        && !normalized.starts_with(".playspace-mods/unreal/")
    {
        return Err("Mod profile cannot change manager metadata".into());
    }
    safe(root, relative)
}

fn package_changes(before: &Value, after: &Value) -> Result<Vec<Value>> {
    let before = packages(before)?;
    let after = packages(after)?;
    let ids: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    Ok(ids
        .into_iter()
        .filter_map(|id| {
            let from = before.get(id).map(|p| str(p, "Version"));
            let to = after.get(id).map(|p| str(p, "Version"));
            (from != to).then(|| json!({"id":id,"from":from,"to":to}))
        })
        .collect())
}

pub(super) fn dependencies(after: &Value) -> Result<Vec<Value>> {
    let packages = packages(after)?;
    let mut issues = Vec::new();
    for (package, entry) in packages {
        for dependency in entry["Dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let matched = dependency.rsplit_once('-').and_then(|(id, version)| {
                packages
                    .get(id)
                    .map(|entry| (version, str(entry, "Version")))
            });
            if !matches!(matched, Some((required, actual)) if required == actual) {
                issues.push(json!({"package":package,"dependency":dependency,"found":matched.map(|(_, actual)| actual)}));
            }
        }
    }
    Ok(issues)
}

fn file_owners(before: &Value, after: &Value) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut owners: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (id, package) in packages(before)?.iter().chain(packages(after)?) {
        for path in package["Files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            owners
                .entry(path.replace('\\', "/").to_lowercase())
                .or_default()
                .insert(id.clone());
        }
    }
    Ok(owners)
}

pub(super) fn file_plan(
    root: &Path,
    point: &Path,
    before: &Value,
    after: &mut Value,
    require_recovery: bool,
    staged: bool,
) -> Result<(Vec<Value>, Vec<Value>)> {
    let old_files = files(before)?;
    let new_files = files(after)?;
    let paths: BTreeSet<_> = old_files.keys().chain(new_files.keys()).collect();
    let owners = file_owners(before, after)?;
    let mut aliases = BTreeMap::new();
    let mut blocked = BTreeSet::new();
    let mut issues = Vec::new();
    let mut changes = Vec::new();
    let mut adopted = Vec::new();
    for relative in &paths {
        let key = relative.replace('\\', "/").to_lowercase();
        if let Some(first) = aliases.insert(key.clone(), *relative) {
            blocked.insert(key.clone());
            issues.push(json!({"kind":"pathConflict","path":relative,"other":first,"owners":owners.get(&key)}));
        }
    }
    for relative in paths {
        let key = relative.replace('\\', "/").to_lowercase();
        if blocked.contains(&key) {
            continue;
        }
        let target = mod_path(root, relative)?;
        let old = &before["Files"][relative];
        let new = &after["Files"][relative];
        let issue = if target.is_dir()
            || target
                .ancestors()
                .skip(1)
                .take_while(|p| *p != root)
                .any(Path::is_file)
        {
            Some("pathConflict")
        } else {
            let actual = target.exists().then(|| hash(&target)).transpose()?;
            let actual = actual.as_deref();
            let old_hash = str(old, "Hash");
            let new_hash = str(new, "Hash");
            if !old.is_null() && actual.is_some_and(|digest| digest != old_hash) {
                Some("modified")
            } else if require_recovery && !old.is_null() && actual.is_none() {
                Some("missingCurrent")
            } else if new.is_null() {
                if old["Created"] == true && actual.is_some() {
                    changes.push(json!({"path":relative,"remove":true,"hash":old_hash}));
                }
                None
            } else if new["Created"] != true {
                (actual != Some(new_hash)).then_some("missingOriginal")
            } else if (!staged || actual != Some(new_hash))
                && hash(&safe(&point.join("files"), relative)?).ok().as_deref() != Some(new_hash)
            {
                Some("damagedSnapshot")
            } else if actual == Some(new_hash) {
                if old["Created"] != true {
                    adopted.push(relative.clone());
                }
                None
            } else if actual.is_some() && old["Created"] != true {
                Some("unmanaged")
            } else {
                changes.push(json!({"path":relative,"hash":new_hash,"beforeHash":actual}));
                None
            }
        };
        if let Some(kind) = issue {
            issues.push(json!({"kind":kind,"path":relative,"owners":owners.get(&key)}));
        }
    }
    for relative in adopted {
        after["Files"][relative]["Created"] = json!(false);
    }
    Ok((changes, issues))
}

fn discard_recovery(area: &Path, fingerprint: &str, token: &str) {
    if read_profile(area, token, fingerprint).is_ok_and(|v| v["Recovery"] == true) {
        if let Ok(point) = profile_path(area, token) {
            let _ = fs::remove_dir_all(point);
        }
    }
}

pub(super) fn commit(
    root: &Path,
    point: &Path,
    after: &mut Value,
    changes: &mut [Value],
) -> Result<()> {
    let token = id();
    let backup_dir = format!(".playspace-mods/undo/{token}");
    let backups = safe(root, &backup_dir)?;
    let journal = safe(root, ".playspace-mods/native-pending.json")?;
    let result = (|| {
        for (index, change) in changes.iter_mut().enumerate() {
            let expected = if change["remove"] == true {
                str(change, "hash")
            } else {
                str(change, "beforeHash")
            };
            if !expected.is_empty() {
                let relative = format!("{backup_dir}/{index}.bin");
                copy_verified(
                    &mod_path(root, str(change, "path"))?,
                    &safe(root, &relative)?,
                    expected,
                )?;
                change["backup"] = json!(relative);
            }
        }
        write(
            &journal,
            &json!({"id":token,"changes":changes,"backupDir":backup_dir}),
        )?;
        for change in changes {
            let relative = str(change, "path");
            let target = mod_path(root, relative)?;
            let current = target.exists().then(|| hash(&target)).transpose()?;
            if change["remove"] == true {
                if current.as_deref() != change["hash"].as_str() {
                    return Err("Mod files changed outside PlaySpace".into());
                }
                fs::remove_file(target).map_err(err)?;
            } else {
                if current.as_deref() != change["beforeHash"].as_str() {
                    return Err("Mod files changed outside PlaySpace".into());
                }
                let bytes = fs::read(safe(&point.join("files"), relative)?).map_err(err)?;
                if format!("{:x}", Sha256::digest(&bytes))
                    != str(change, "hash").to_ascii_lowercase()
                {
                    return Err("Profile payload changed".into());
                }
                atomic(&target, &bytes)?;
            }
        }
        after["Transaction"] = json!(token);
        write(&safe(root, ".playspace-mods/installed.json")?, after)
    })();
    if journal.exists() {
        if let Err(error) = recover(root) {
            // A committed state is authoritative. A remaining journal will be cleaned on retry.
            if result.is_err() {
                return Err(error);
            }
        }
    } else if backups.exists() {
        let _ = fs::remove_dir_all(backups);
    }
    result
}

fn build_history(root: &Path, state: &Value) -> Result<Vec<Value>> {
    let area = safe(root, ".playspace-mods/profiles")?;
    let fingerprint = fingerprint(root);
    let mut entries = state[HISTORY].as_array().cloned().unwrap_or_default();
    entries.retain(|entry| {
        read_profile(&area, str(entry, "id"), &fingerprint).is_ok_and(|v| v["Recovery"] == true)
    });
    let previous = str(state, PREVIOUS);
    if !previous.is_empty()
        && !entries.iter().any(|entry| entry["id"] == previous)
        && read_profile(&area, previous, &fingerprint).is_ok_and(|v| v["Recovery"] == true)
    {
        entries.push(json!({"id":previous,"kind":"switch","changes":[],"working":false}));
    }
    Ok(entries)
}

pub(super) fn commit_with_history(
    root: &Path,
    game: &Value,
    point: &Path,
    before: &Value,
    after: &mut Value,
    changes: &mut [Value],
    reason: &str,
) -> Result<()> {
    let area = safe(root, ".playspace-mods/profiles")?;
    let fingerprint = fingerprint(root);
    let mut history = build_history(root, before)?;
    let summary = package_changes(before, after)?;
    let checkpoint = save_snapshot(root, &area, &fingerprint, before, "Previous build", true)?;
    history.insert(
        0,
        json!({
            "id":checkpoint,"kind":reason,"date":now(),"changes":summary,"working":false
        }),
    );
    let mut recent = 0;
    let mut obsolete = Vec::new();
    history.retain(|entry| {
        if entry["working"] == true {
            return true;
        }
        recent += 1;
        if recent > HISTORY_LIMIT {
            obsolete.push(str(entry, "id").to_string());
            return false;
        }
        true
    });
    after[HISTORY] = json!(history);
    after[PREVIOUS] = json!(checkpoint);
    let result = crate::saves::closed(game).and_then(|_| commit(root, point, after, changes));
    if result.is_err() {
        discard_recovery(&area, &fingerprint, &checkpoint);
    } else {
        for token in obsolete {
            discard_recovery(&area, &fingerprint, &token);
        }
    }
    result
}

pub(super) fn handle(root: &Path, game: &Value, kind: &str, p: &Value) -> Result<Value> {
    let area = safe(root, ".playspace-mods/profiles")?;
    let fingerprint = fingerprint(root);
    let action = str(p, "action");
    if action == "profile_list" {
        return Ok(json!(list(&area, &fingerprint)));
    }
    if !matches!(
        action,
        "profile_overview"
            | "profile_compare"
            | "profile_switch"
            | "profile_rollback"
            | "profile_history_mark"
            | "profile_save"
            | "profile_activate"
    ) {
        return Err("Unknown mod profile action".into());
    }
    let modern = matches!(
        action,
        "profile_overview"
            | "profile_compare"
            | "profile_switch"
            | "profile_rollback"
            | "profile_history_mark"
    );
    if modern && kind != "thunderstore" {
        return Err("Build comparison requires Thunderstore".into());
    }
    if matches!(
        action,
        "profile_save" | "profile_activate" | "profile_switch" | "profile_rollback"
    ) {
        crate::saves::closed(game)?;
    }
    let _guard = lock(root)?;
    recover(root)?;
    let mut before = state(root)?;
    if action == "profile_overview" {
        let previous = read_profile(&area, str(&before, PREVIOUS), &fingerprint)
            .is_ok_and(|p| p["Recovery"] == true);
        return Ok(
            json!({"profiles":list(&area, &fingerprint),"previous":previous,"history":build_history(root, &before)?}),
        );
    }
    if action == "profile_history_mark" {
        let mut history = build_history(root, &before)?;
        let point = history
            .iter()
            .position(|entry| entry["id"] == p["profile"])
            .ok_or("Build checkpoint is unavailable")?;
        if p["working"] == true
            && history[point]["working"] != true
            && history
                .iter()
                .filter(|entry| entry["working"] == true)
                .count()
                >= HISTORY_LIMIT
        {
            return Err("You can keep up to five working builds".into());
        }
        history[point]["working"] = json!(p["working"] == true);
        before[HISTORY] = json!(history);
        write(&safe(root, ".playspace-mods/installed.json")?, &before)?;
        return Ok(json!({"saved":true}));
    }
    if action == "profile_save" {
        let name = str(p, "name").trim();
        if name.is_empty() || name.chars().count() > 36 {
            return Err("Profile name must contain 1–36 characters".into());
        }
        let token = save_snapshot(root, &area, &fingerprint, &before, name, false)?;
        return Ok(json!({"saved":true,"id":token}));
    }
    let rollback = action == "profile_rollback";
    let profile_id = if rollback {
        str(&before, PREVIOUS)
    } else {
        str(p, "profile")
    };
    let selected = read_profile(&area, profile_id, &fingerprint)?;
    if rollback && selected["Recovery"] != true {
        return Err("Previous build is unavailable".into());
    }
    let mut after = selected["State"].clone();
    let dependency_issues = dependencies(&after)?;
    if action == "profile_compare" {
        let base = read_profile(&area, str(p, "baseline"), &fingerprint)?;
        return Ok(
            json!({"packages":package_changes(&base["State"], &after)?,"dependencies":dependency_issues}),
        );
    }
    let point = profile_path(&area, profile_id)?;
    let (mut changes, conflicts) = file_plan(
        root,
        &point,
        &before,
        &mut after,
        action == "profile_switch",
        false,
    )?;
    let review = format!(
        "{:x}",
        Sha256::digest(
            serde_json::to_vec(&json!([
                action,
                profile_id,
                before,
                after,
                changes,
                dependency_issues,
                conflicts
            ]))
            .map_err(err)?
        )
    );
    let files_preview: Vec<_> = changes
        .iter()
        .map(|c| {
            json!({
                "path":c["path"],"action":if c["remove"] == true {"remove"} else {"write"}
            })
        })
        .collect();
    if !modern || p["confirmed"] == true {
        if !dependency_issues.is_empty() {
            return Err("Missing mod profile dependency".into());
        }
        if let Some(conflict) = conflicts.first() {
            return Err(format!(
                "Mod profile file conflict: {}",
                str(conflict, "path")
            ));
        }
    }
    let packages = package_changes(&before, &after)?;
    if p["confirmed"] != true {
        return Ok(
            json!({"review":review,"changes":files_preview,"packages":packages,"dependencies":dependency_issues,"conflicts":conflicts}),
        );
    }
    if modern && p["review"] != review {
        return Err("The build changed. Review its plan again".into());
    }
    if !rollback
        && changes.is_empty()
        && before["Packages"] == after["Packages"]
        && before["Files"] == after["Files"]
    {
        return Ok(json!({"activated":selected["Name"]}));
    }
    let result = if action == "profile_switch" {
        commit_with_history(
            root,
            game,
            &point,
            &before,
            &mut after,
            &mut changes,
            "switch",
        )
    } else if rollback {
        after[HISTORY] = json!(build_history(root, &before)?);
        after.as_object_mut().unwrap().remove(PREVIOUS);
        crate::saves::closed(game).and_then(|_| commit(root, &point, &mut after, &mut changes))
    } else {
        for key in [PREVIOUS, HISTORY] {
            after.as_object_mut().unwrap().remove(key);
            if let Some(value) = before.get(key) {
                after[key] = value.clone();
            }
        }
        crate::saves::closed(game).and_then(|_| commit(root, &point, &mut after, &mut changes))
    };
    result.map(|_| json!({"activated":selected["Name"]}))
}
