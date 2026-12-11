use super::{catalog, downloads, lock, package_id, profiles, recover, resolve_plan, state, unpack};
use crate::common::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

type Packages = Vec<(Value, Value)>;

fn package_files(package: &Value) -> impl Iterator<Item = &str> {
    package["Files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn installed_packages(state: &Value) -> &serde_json::Map<String, Value> {
    state["Packages"]
        .as_object()
        .expect("validated installed mod state")
}

fn audit(root: &Path, state: &Value) -> Result<Value> {
    let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (id, package) in installed_packages(state) {
        for path in package_files(package) {
            owners.entry(path).or_default().push(id);
        }
    }
    let files = state["Files"].as_object().unwrap();
    let mut issues = Vec::new();
    let mut repairable = BTreeSet::new();
    for (relative, expected) in files {
        let kind = match observed_hash(root, relative) {
            Ok(Some(actual)) if actual == str(expected, "Hash") => continue,
            Ok(Some(_)) => "modified",
            Ok(None) => "missing",
            Err(_) => "blocked",
        };
        let packages = owners.get(relative.as_str()).cloned().unwrap_or_default();
        if expected["Created"] == true && kind != "blocked" {
            repairable.extend(
                packages
                    .iter()
                    .copied()
                    .filter(|id| str(&state["Packages"][id], "Version") != "local"),
            );
        }
        issues.push(json!({"path":relative,"kind":kind,"owners":packages}));
    }
    Ok(json!({
        "checked":files.len(),"issues":issues,"repairable":repairable,
        "dependencies":profiles::dependencies(state)?
    }))
}

pub(super) fn doctor_audit(
    root: &Path,
    state: &Value,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Option<(u32, u32, bool)> {
    let files = state["Files"].as_object()?;
    let start = std::time::Instant::now();
    let mut checked = 0;
    let mut issues = 0;
    let mut partial = false;
    for (relative, expected) in files {
        if checked >= 1000
            || start.elapsed().as_secs() >= 3
            || cancelled.load(std::sync::atomic::Ordering::Relaxed)
        {
            partial = true;
            break;
        }
        let path = profiles::mod_path(root, relative);
        if path
            .as_ref()
            .is_ok_and(|p| p.metadata().is_ok_and(|m| m.len() > 32 * 1024 * 1024))
        {
            partial = true;
            continue;
        }
        match observed_hash(root, relative) {
            Ok(Some(actual)) if actual == str(expected, "Hash") => {}
            _ => issues += 1,
        }
        checked += 1;
    }
    Some((checked, issues, partial))
}

fn observed_hash(root: &Path, relative: &str) -> Result<Option<String>> {
    let path = profiles::mod_path(root, relative)?;
    if path
        .ancestors()
        .skip(1)
        .take_while(|parent| *parent != root)
        .any(Path::is_file)
    {
        return Err(format!("Mod path is blocked: {relative}"));
    }
    match fs::metadata(&path) {
        Ok(metadata) if metadata.is_file() => Ok(Some(hash(&path)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err(format!("Mod file is unavailable: {relative}")),
    }
}

fn external_package<'a>(state: &'a Value, id: &str) -> Result<&'a Value> {
    installed_packages(state)
        .get(id)
        .filter(|package| {
            let version = str(package, "Version");
            !version.is_empty() && version != "local"
        })
        .ok_or("Select an installed Thunderstore package".into())
}

fn repair_changes(root: &Path, state: &Value, id: &str) -> Result<Vec<Value>> {
    let package = external_package(state, id)?;
    let mut changes = Vec::new();
    for relative in package_files(package) {
        let expected = &state["Files"][relative];
        if expected["Created"] != true {
            continue;
        }
        let actual = observed_hash(root, relative)?;
        let digest = str(expected, "Hash");
        if actual.as_deref() != Some(digest) {
            changes.push(json!({"path":relative,"hash":digest,"beforeHash":actual}));
        }
    }
    Ok(changes)
}

fn version_key(version: &str) -> Option<(u64, u64, u64)> {
    let mut numbers = version.split('.');
    let key = (
        numbers.next()?.parse().ok()?,
        numbers.next()?.parse().ok()?,
        numbers.next()?.parse().ok()?,
    );
    numbers.next().is_none().then_some(key)
}

fn update_plan(id: &str, catalogue: &Value, adapter: &Value, before: &Value) -> Result<Packages> {
    let current = external_package(before, id)?;
    let current_key =
        version_key(str(current, "Version")).ok_or("Unsupported Thunderstore version")?;
    let available = catalogue
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| package_id(p) == id)
        .and_then(|package| package["versions"].as_array())
        .ok_or("Package is unavailable in Thunderstore")?;
    let latest = available
        .iter()
        .filter(|version| version["is_active"] != false)
        .filter_map(|version| version_key(str(version, "version_number")).map(|key| (key, version)))
        .max_by_key(|(key, _)| *key);
    let Some((_, latest)) = latest.filter(|(key, _)| *key > current_key) else {
        return Ok(vec![]);
    };
    let mut remaining = before.clone();
    remaining["Packages"].as_object_mut().unwrap().remove(id);
    resolve_plan(
        id,
        str(latest, "version_number"),
        catalogue,
        adapter,
        &remaining,
        true,
    )
}

fn package_metadata(package: &Value, release: &Value, files: Vec<&String>) -> Value {
    json!({
        "Id":package_id(package),"Version":release["version_number"],
        "Dependencies":release["dependencies"].as_array().cloned().unwrap_or_default(),
        "Files":files
    })
}

fn review_digest(before: &Value, details: &Value) -> Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(before, details)).map_err(err)?)
    ))
}

fn archive(
    profile: &Path,
    adapter: &Value,
    job: &str,
    stage: &Path,
    package: &Value,
    release: &Value,
) -> Result<BTreeMap<String, PathBuf>> {
    if downloads::cancelled(job) {
        return Err("Cancelled".into());
    }
    let id = package_id(package);
    if id.len() > 180
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("Invalid package ID".into());
    }
    let bytes = downloads::fetch(
        profile,
        job,
        str(release, "download_url"),
        100 * 1024 * 1024,
    )?;
    unpack(
        bytes,
        "thunderstore",
        adapter,
        &id,
        &safe(stage, &format!("archives/{id}"))?,
    )
}

fn prepare_update(
    root: &Path,
    point: &Path,
    before: &Value,
    archives: &[(Value, Value, BTreeMap<String, PathBuf>)],
) -> Result<(Value, Vec<Value>)> {
    let mut after = before.clone();
    for (package, release, files) in archives {
        after["Packages"][package_id(package)] =
            package_metadata(package, release, files.keys().collect());
    }
    let replaced: BTreeSet<_> = archives
        .iter()
        .map(|(package, _, _)| package_id(package))
        .collect();
    let retained_paths: BTreeSet<String> = installed_packages(before)
        .iter()
        .filter(|(id, _)| !replaced.contains(*id))
        .flat_map(|(_, package)| package_files(package).map(String::from))
        .collect();
    after["Files"]
        .as_object_mut()
        .unwrap()
        .retain(|path, _| retained_paths.contains(path));
    let mut bytes = 0u64;
    for (_, _, files) in archives {
        for (relative, source) in files {
            profiles::mod_path(root, relative)?;
            bytes += fs::metadata(source).map_err(err)?.len();
            if bytes > 256 * 1024 * 1024 {
                return Err("Combined mod installation exceeds 256 MB".into());
            }
            let digest = hash(source)?;
            if let Some(record) = after["Files"].get(relative) {
                if str(record, "Hash") != digest {
                    return Err(format!("File conflict: {relative}"));
                }
                continue;
            }
            let target = safe(&point.join("files"), relative)?;
            fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
            fs::copy(source, target).map_err(err)?;
            let original = &before["Files"][relative];
            let created = original.is_null() || original["Created"] == true;
            after["Files"][relative] = json!({"Hash":digest,"Created":created});
        }
    }
    let (changes, conflicts) = profiles::file_plan(root, point, before, &mut after, true, true)?;
    if let Some(conflict) = conflicts.first() {
        return Err(format!(
            "Mod profile file conflict: {}",
            str(conflict, "path")
        ));
    }
    Ok((after, changes))
}

fn run_job(
    profile: &Path,
    label: &str,
    work: impl FnOnce(&str, &Path) -> Result<Value>,
) -> Result<Value> {
    let area = safe(profile, &format!("mod-staging/{}", id()))?;
    fs::create_dir_all(&area).map_err(err)?;
    let job = downloads::begin(label);
    let result = work(&job, &area);
    downloads::finish(&job, &result);
    if no_links(&area).is_ok() {
        let _ = fs::remove_dir_all(area);
    }
    result
}

pub(super) fn handle(
    profile: &Path,
    root: &Path,
    game: &Value,
    adapter: &Value,
    p: &Value,
) -> Result<Value> {
    let action = str(p, "action");
    let selected = str(p, "package");
    let before = {
        let _guard = lock(root)?;
        recover(root)?;
        let before = state(root)?;
        if action == "maintenance_verify" {
            return audit(root, &before);
        }
        before
    };
    let package = external_package(&before, selected)?;
    let version = str(package, "Version");
    let apply = action == "maintenance_apply";
    if apply && p["confirmed"] != true {
        return Err("Review the installation plan first".into());
    }
    if str(p, "mode") == "repair" {
        let mut changes = repair_changes(root, &before, selected)?;
        let review = review_digest(&before, &json!(["repair", selected, changes]))?;
        if !apply {
            let files: Vec<_> = changes
                .iter()
                .map(|file| json!({"path":file["path"],"modified":file["beforeHash"].is_string()}))
                .collect();
            return Ok(json!({"review":review,"version":version,"files":files}));
        }
        if p["review"] != review || changes.is_empty() {
            return Err("The build changed. Review its plan again".into());
        }
        if selected == str(adapter, "Loader") && p["allowLoader"] != true {
            return Err("Confirm installation of the mod loader binaries".into());
        }
        crate::saves::closed(game)?;
        let catalogue = catalog(profile, adapter, false)?;
        let package = catalogue
            .as_array()
            .into_iter()
            .flatten()
            .find(|pkg| package_id(pkg) == selected)
            .ok_or("Original Thunderstore package is unavailable")?;
        let release = package["versions"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|entry| entry["version_number"] == version)
            .ok_or("Original Thunderstore version is unavailable")?;
        return run_job(profile, "Mod repair", |job, point| {
            let files = archive(profile, adapter, job, point, package, release)?;
            for change in &changes {
                let relative = str(change, "path");
                let source = files
                    .get(relative)
                    .ok_or("Original package file is unavailable")?;
                if hash(source)? != str(change, "hash") {
                    return Err(format!(
                        "Original package file has a different hash: {relative}"
                    ));
                }
                let staged = safe(&point.join("files"), relative)?;
                fs::create_dir_all(staged.parent().unwrap()).map_err(err)?;
                fs::copy(source, staged).map_err(err)?;
            }
            let _guard = lock(root)?;
            recover(root)?;
            let mut active = state(root)?;
            if active != before || repair_changes(root, &active, selected)? != changes {
                return Err("The build changed. Review its plan again".into());
            }
            crate::saves::closed(game)?;
            if downloads::cancelled(job) {
                return Err("Cancelled".into());
            }
            let backup = format!(".playspace-mods/repairs/{}", id());
            for change in changes
                .iter()
                .filter(|change| change["beforeHash"].is_string())
            {
                let relative = str(change, "path");
                let target = safe(root, &format!("{backup}/{relative}"))?;
                fs::create_dir_all(target.parent().unwrap()).map_err(err)?;
                fs::copy(profiles::mod_path(root, relative)?, &target).map_err(err)?;
                if hash(&target)? != str(change, "beforeHash") {
                    return Err("The build changed. Review its plan again".into());
                }
            }
            profiles::commit(root, point, &mut active, &mut changes)?;
            Ok(
                json!({"repaired":changes.len(),"backup":safe(root, &backup)?.is_dir().then(|| root.join(backup))}),
            )
        });
    }
    if str(p, "mode") != "update" {
        return Err("Unknown mod maintenance mode".into());
    }
    let catalogue = catalog(profile, adapter, false)?;
    let versions = update_plan(selected, &catalogue, adapter, &before)?;
    let mut projected = before.clone();
    let mut rows = Vec::new();
    let mut loader = false;
    for (package, release) in &versions {
        let id = package_id(package);
        let from = before["Packages"][&id]["Version"].as_str();
        rows.push(json!({"id":id,"from":from,"to":release["version_number"],"dependencies":release["dependencies"]}));
        projected["Packages"][&id] = package_metadata(package, release, vec![]);
        loader |= id == str(adapter, "Loader");
    }
    let dependencies = profiles::dependencies(&projected)?;
    let review = review_digest(&before, &json!(["update", selected, versions]))?;
    if !apply {
        return Ok(
            json!({"review":review,"packages":rows,"dependencies":dependencies,"loader":loader}),
        );
    }
    if p["review"] != review || versions.is_empty() {
        return Err("The build changed. Review its plan again".into());
    }
    if !dependencies.is_empty() {
        return Err("Missing mod profile dependency".into());
    }
    if loader && p["allowLoader"] != true {
        return Err("Confirm installation of the mod loader binaries".into());
    }
    crate::saves::closed(game)?;
    run_job(profile, "Mod update", |job, point| {
        let mut archives = Vec::new();
        for (package, release) in &versions {
            archives.push((
                package.clone(),
                release.clone(),
                archive(profile, adapter, job, point, package, release)?,
            ));
        }
        let _guard = lock(root)?;
        recover(root)?;
        if state(root)? != before {
            return Err("The build changed. Review its plan again".into());
        }
        let (mut after, mut changes) = prepare_update(root, point, &before, &archives)?;
        if downloads::cancelled(job) {
            return Err("Cancelled".into());
        }
        profiles::commit_with_history(
            root,
            game,
            point,
            &before,
            &mut after,
            &mut changes,
            "update",
        )?;
        Ok(json!({"updated":rows.len()}))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, PathBuf, Value) {
        let area = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/native-tests")
            .join(id());
        let game = area.join("game");
        fs::create_dir_all(&game).unwrap();
        let exe = game.join("game.exe");
        fs::write(&exe, "original game fixture").unwrap();
        (
            area,
            game.clone(),
            json!({"ExePath":exe,"InstallDirectory":game}),
        )
    }

    #[test]
    fn repair_detects_missing_and_modified_files_and_recovers_exact_bytes() {
        let (area, root, _) = fixture();
        let original = area.join("original.dat");
        fs::write(&original, b"exact archived version").unwrap();
        crate::mods::apply(
            &root,
            &[(
                "Demo-Tools".into(),
                "1.2.0".into(),
                vec!["Demo-Dependency-1.0.0".into()],
                [
                    ("missing.cfg".into(), original.clone()),
                    ("edited.cfg".into(), original.clone()),
                ]
                .into(),
            )],
        )
        .unwrap();
        fs::remove_file(root.join("missing.cfg")).unwrap();
        fs::write(root.join("edited.cfg"), b"user settings").unwrap();
        let mut current = state(&root).unwrap();
        let report = audit(&root, &current).unwrap();
        assert_eq!(report["checked"], 2);
        assert_eq!(report["issues"][0]["kind"], "modified");
        assert_eq!(report["issues"][1]["kind"], "missing");
        assert_eq!(
            report["dependencies"][0]["dependency"],
            "Demo-Dependency-1.0.0"
        );
        assert_eq!(report["repairable"], json!(["Demo-Tools"]));
        let mut changes = repair_changes(&root, &current, "Demo-Tools").unwrap();
        assert_eq!(
            changes[0]["beforeHash"],
            hash(&root.join("edited.cfg")).unwrap()
        );
        assert_eq!(changes[1]["beforeHash"], Value::Null);
        let staged = area.join("stage");
        fs::create_dir_all(staged.join("files")).unwrap();
        for change in &changes {
            assert_eq!(str(change, "hash"), hash(&original).unwrap());
            fs::copy(&original, staged.join("files").join(str(change, "path"))).unwrap();
        }
        profiles::commit(&root, &staged, &mut current, &mut changes).unwrap();
        assert_eq!(
            fs::read(root.join("missing.cfg")).unwrap(),
            b"exact archived version"
        );
        assert_eq!(
            fs::read(root.join("edited.cfg")).unwrap(),
            b"exact archived version"
        );
        assert_eq!(
            audit(&root, &state(&root).unwrap()).unwrap()["issues"],
            json!([])
        );
        assert_eq!(
            state(&root).unwrap()["Packages"]["Demo-Tools"]["Version"],
            "1.2.0"
        );
    }

    #[test]
    fn update_replaces_exact_dependencies_and_stores_a_restorable_working_build() {
        let (area, root, game) = fixture();
        let old = area.join("old.dat");
        fs::write(&old, b"old version").unwrap();
        crate::mods::apply(
            &root,
            &[
                (
                    "Demo-Base".into(),
                    "1.0.0".into(),
                    vec![],
                    [("base.dat".into(), old.clone())].into(),
                ),
                (
                    "Demo-Tools".into(),
                    "1.0.0".into(),
                    vec!["Demo-Base-1.0.0".into()],
                    [("tools.dat".into(), old)].into(),
                ),
            ],
        )
        .unwrap();
        let before = state(&root).unwrap();
        let catalogue = json!([
            {"owner":"Demo","name":"Tools","versions":[
                {"version_number":"1.0.0","dependencies":["Demo-Base-1.0.0"]},
                {"version_number":"2.0.0","dependencies":["Demo-Base-2.0.0"]},
                {"version_number":"3.0.0","is_active":false},
            ]},
            {"owner":"Demo","name":"Base","versions":[{"version_number":"2.0.0","dependencies":[]}]}
        ]);
        let versions = update_plan("Demo-Tools", &catalogue, &json!({}), &before).unwrap();
        assert_eq!(package_id(&versions[0].0), "Demo-Base");
        assert_eq!(versions[1].1["version_number"], "2.0.0");
        let new = area.join("new.dat");
        fs::write(&new, b"new version").unwrap();
        let archives = versions
            .into_iter()
            .zip(["base.dat", "tools.dat"])
            .map(|((package, release), relative)| {
                (package, release, [(relative.into(), new.clone())].into())
            })
            .collect::<Vec<_>>();
        let stage = area.join("stage");
        let (mut after, mut changes) = prepare_update(&root, &stage, &before, &archives).unwrap();
        assert!(profiles::dependencies(&after).unwrap().is_empty());
        assert_eq!(state(&root).unwrap(), before);
        profiles::commit_with_history(
            &root,
            &game,
            &stage,
            &before,
            &mut after,
            &mut changes,
            "update",
        )
        .unwrap();
        assert_eq!(fs::read(root.join("base.dat")).unwrap(), b"new version");
        let overview = profiles::handle(
            &root,
            &game,
            "thunderstore",
            &json!({"action":"profile_overview"}),
        )
        .unwrap();
        let point = &overview["history"][0];
        assert_eq!(point["kind"], "update");
        assert_eq!(point["changes"].as_array().unwrap().len(), 2);
        profiles::handle(
            &root,
            &game,
            "thunderstore",
            &json!({
                "action":"profile_history_mark","profile":point["id"],"working":true
            }),
        )
        .unwrap();
        let preview = profiles::handle(
            &root,
            &game,
            "thunderstore",
            &json!({
                "action":"profile_switch","profile":point["id"]
            }),
        )
        .unwrap();
        profiles::handle(&root, &game, "thunderstore", &json!({
            "action":"profile_switch","profile":point["id"],"review":preview["review"],"confirmed":true
        })).unwrap();
        assert_eq!(fs::read(root.join("base.dat")).unwrap(), b"old version");
        assert_eq!(fs::read(root.join("tools.dat")).unwrap(), b"old version");
        assert_eq!(
            fs::read(root.join("game.exe")).unwrap(),
            b"original game fixture"
        );
        let history = profiles::handle(
            &root,
            &game,
            "thunderstore",
            &json!({"action":"profile_overview"}),
        )
        .unwrap();
        assert_eq!(history["history"].as_array().unwrap().len(), 2);
        assert_eq!(history["history"][1]["working"], true);
    }
}
