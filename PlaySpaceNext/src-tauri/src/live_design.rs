//! Verified visual packages. The WebView receives only checked metadata and individual WebP files.
pub(crate) mod manifest;
#[cfg(test)]
mod tests;

use crate::{common::*, downloads};
use base64::{engine::general_purpose::STANDARD, Engine};
use manifest::{Asset, Manifest, ENVELOPE_LIMIT};
use rsa::RsaPublicKey;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

const ENDPOINT: &str = "https://raw.githubusercontent.com/d3a0g/playspace-content/main/";
static UPDATE: Mutex<()> = Mutex::new(());
static CACHE: Mutex<()> = Mutex::new(());
static CURRENT_JOB: Mutex<Option<String>> = Mutex::new(None);
static LAST_CHECK: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Index {
    active: Option<u64>,
    previous: Option<u64>,
    highest: u64,
    digest: String,
    #[serde(default)]
    allow_reinstall: bool,
}

fn keys() -> Vec<(&'static str, RsaPublicKey)> {
    let configured = [
        (
            "primary-1",
            Some(include_str!("../catalog/live-design-primary-1.pub").trim()),
        ),
        (
            "secondary-1",
            option_env!("PLAYSPACE_DESIGN_SECONDARY_PUBLIC_KEY"),
        ),
    ];
    let keys: Vec<_> = configured
        .into_iter()
        .filter_map(|(id, key)| manifest::public_key(key?).ok().map(|key| (id, key)))
        .collect();
    #[cfg(debug_assertions)]
    {
        let mut keys = keys;
        if fixture_root().is_some() {
            if let Ok(key) = std::env::var("PLAYSPACE_DESIGN_TEST_PUBLIC_KEY") {
                if let Ok(key) = manifest::public_key(&key) {
                    keys.push(("test-fixture", key));
                }
            }
        }
        keys
    }
    #[cfg(not(debug_assertions))]
    keys
}

#[cfg(debug_assertions)]
fn fixture_root() -> Option<PathBuf> {
    std::env::var_os("PLAYSPACE_DESIGN_TEST_ROOT")
        .map(PathBuf::from)
        .filter(|root| root.is_absolute() && no_links(root).is_ok() && root.is_dir())
}

fn directory(profile: &Path) -> PathBuf {
    profile.join("live-design")
}
fn revision(root: &Path, revision: u64) -> PathBuf {
    root.join(format!("revision-{revision}"))
}
fn current_index(root: &Path) -> Result<Index> {
    let file = root.join("index.json");
    match fs::symlink_metadata(&file) {
        Ok(_) => serde_json::from_slice(&bounded_file(&file, 8192)?)
            .map_err(|_| "Invalid Live Design index".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Index::default()),
        Err(error) => Err(err(error)),
    }
}
fn save_index(root: &Path, index: &Index) -> Result<()> {
    atomic(
        &root.join("index.json"),
        &serde_json::to_vec(index).map_err(err)?,
    )
}

fn bounded_file(path: &Path, max: u64) -> Result<Vec<u8>> {
    no_links(path)?;
    let file = File::open(path).map_err(err)?;
    let metadata = file.metadata().map_err(err)?;
    if !metadata.is_file() || metadata.len() > max {
        return Err("Invalid Live Design cache file".into());
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).map_err(err)?;
    if bytes.len() as u64 > max {
        return Err("Live Design file exceeds size limit".into());
    }
    Ok(bytes)
}
fn asset_path(folder: &Path, asset: &Asset) -> PathBuf {
    folder.join(&asset.file)
}

fn load_manifest(root: &Path, number: u64, keys: &[(&str, RsaPublicKey)]) -> Result<Manifest> {
    let bytes = bounded_file(
        &revision(root, number).join("manifest.json"),
        ENVELOPE_LIMIT,
    )?;
    let (manifest, _) = manifest::verify(&bytes, keys)?;
    if manifest.revision != number {
        return Err("Live Design revision mismatch".into());
    }
    Ok(manifest)
}
fn verify_revision(root: &Path, number: u64, keys: &[(&str, RsaPublicKey)]) -> Result<Manifest> {
    let manifest = load_manifest(root, number, keys)?;
    let folder = revision(root, number);
    for asset in &manifest.assets {
        let bytes = bounded_file(&asset_path(&folder, asset), asset.size)?;
        manifest::check_bytes(asset, &bytes)?;
    }
    Ok(manifest)
}

fn cached(
    profile: &Path,
    root: &Path,
    index: &mut Index,
    keys: &[(&str, RsaPublicKey)],
) -> Option<Manifest> {
    let current = index.active?;
    if let Ok(manifest) = verify_revision(root, current, keys) {
        return Some(manifest);
    }
    let fallback = index
        .previous
        .and_then(|number| verify_revision(root, number, keys).ok());
    index.active = fallback.as_ref().map(|manifest| manifest.revision);
    index.previous = None;
    index.allow_reinstall = false;
    audit(
        profile,
        "Live Design",
        "Cached revision failed verification. Restored last usable appearance.",
    );
    if save_index(root, index).is_ok() {
        prune(root, index);
    }
    fallback
}

// Cache children are direct files. Never recursively traverse anything in the package cache.
fn remove_slot(root: &Path, directory: &Path) {
    if directory.parent() != Some(root) || no_links(directory).is_err() {
        return;
    }
    let Ok(parent) = root.canonicalize() else {
        return;
    };
    let Ok(resolved) = directory.canonicalize() else {
        return;
    };
    if resolved.parent() != Some(&parent) {
        return;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        if kind.is_file()
            && (name == "manifest.json" || name.to_str().is_some_and(manifest::file_name))
            && no_links(&entry.path()).is_ok()
        {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = fs::remove_dir(directory);
}
fn prune(root: &Path, index: &Index) {
    if no_links(root).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(number) = name
            .strip_prefix("revision-")
            .and_then(|n| n.parse::<u64>().ok())
        {
            if Some(number) == index.active || Some(number) == index.previous {
                continue;
            }
            remove_slot(root, &entry.path());
        }
    }
}

fn can_reinstall(index: &Index, number: u64, digest: &str) -> bool {
    index.allow_reinstall
        && index.active.is_none()
        && number == index.highest
        && digest == index.digest
}

fn install(
    profile: &Path,
    body: &[u8],
    keys: &[(&str, RsaPublicKey)],
    job: &str,
    mut fetch: impl FnMut(&str, u64) -> Result<Vec<u8>>,
) -> Result<Value> {
    let root = directory(profile);
    no_links(&root)?;
    let (manifest, digest) = manifest::verify(body, keys)?;
    {
        let _lock = CACHE.lock().map_err(err)?;
        let mut index = current_index(&root)?;
        cached(profile, &root, &mut index, keys);
        if index.highest == manifest.revision && !index.digest.is_empty() && index.digest != digest
        {
            return Err("Live Design revision was reused".into());
        }
        if manifest.revision <= index.highest && !can_reinstall(&index, manifest.revision, &digest)
        {
            return Ok(json!({"state":"current","revision":index.active}));
        }
        prune(&root, &index);
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                if entry
                    .file_name()
                    .to_str()
                    .and_then(|name| name.strip_prefix("stage-"))
                    .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
                {
                    remove_slot(&root, &entry.path());
                }
            }
        }
    }

    let stage = root.join(format!("stage-{}", id()));
    fs::create_dir_all(&root).map_err(err)?;
    fs::create_dir(&stage).map_err(err)?;
    let outcome = (|| {
        let total = manifest.assets.iter().map(|asset| asset.size).sum();
        let mut received = 0;
        for asset in &manifest.assets {
            if downloads::cancelled(job) {
                return Err("Cancelled".into());
            }
            let relative = format!("revisions/{}/assets/{}", manifest.revision, asset.file);
            let bytes = fetch(&relative, asset.size)?;
            manifest::check_image(asset, &bytes)?;
            atomic(&asset_path(&stage, asset), &bytes)?;
            received += asset.size;
            downloads::progress(job, received, Some(total), "Verifying visual assets");
        }
        atomic(&stage.join("manifest.json"), body)?;

        let _lock = CACHE.lock().map_err(err)?;
        let mut index = current_index(&root)?;
        if downloads::cancelled(job) {
            return Err("Cancelled".into());
        }
        if manifest.revision <= index.highest && !can_reinstall(&index, manifest.revision, &digest)
        {
            return Err("Live Design revision changed during installation".into());
        }
        let target = revision(&root, manifest.revision);
        no_links(&target)?;
        fs::rename(&stage, &target).map_err(err)?;
        let next = Index {
            active: Some(manifest.revision),
            previous: index.active,
            highest: manifest.revision,
            digest,
            allow_reinstall: false,
        };
        if let Err(error) = save_index(&root, &next) {
            remove_slot(&root, &target);
            return Err(error);
        }
        index = next;
        prune(&root, &index);
        audit(
            profile,
            "Live Design",
            &format!("Installed design revision {}", manifest.revision),
        );
        Ok(json!({"state":"installed","revision":manifest.revision}))
    })();
    if outcome.is_err() {
        remove_slot(&root, &stage);
    }
    outcome
}

fn fetch(
    client: &reqwest::blocking::Client,
    relative: &str,
    max: u64,
    job: &str,
) -> Result<Vec<u8>> {
    if downloads::cancelled(job) {
        return Err("Cancelled".into());
    }
    #[cfg(debug_assertions)]
    if let Some(root) = fixture_root() {
        return bounded_file(&safe(&root, relative)?, max);
    }
    let mut response = client
        .get(format!("{ENDPOINT}{relative}"))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Live Design server is unavailable")?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > max) {
        return Err("Invalid Live Design download size".into());
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 32 * 1024];
    loop {
        if downloads::cancelled(job) {
            return Err("Cancelled".into());
        }
        let received = response
            .read(&mut chunk)
            .map_err(|_| "Live Design download interrupted")?;
        if received == 0 {
            break;
        }
        if bytes.len() as u64 + received as u64 > max {
            return Err("Live Design file exceeds size limit".into());
        }
        bytes.extend_from_slice(&chunk[..received]);
    }
    Ok(bytes)
}

fn status(profile: &Path, keys: &[(&str, RsaPublicKey)]) -> Result<Value> {
    let settings = prefs(profile)?;
    let embedded = settings["LiveDesignBuiltIn"] == true;
    let root = directory(profile);
    let _lock = CACHE.lock().map_err(err)?;
    let mut index = current_index(&root).unwrap_or_default();
    let active = if embedded || keys.is_empty() {
        None
    } else {
        cached(profile, &root, &mut index, keys)
    };
    Ok(json!({
        "available":!keys.is_empty(), "offline":settings["OfflineMode"]==true,
        "revision":active.as_ref().map(|manifest|manifest.revision),
        "cachedRevision":index.active,"previousRevision":index.previous,
        "designSystem":"1.0", "manifest":active
    }))
}
fn sync(profile: &Path, keys: &[(&str, RsaPublicKey)], automatic: bool) -> Result<Value> {
    let _update = UPDATE
        .try_lock()
        .map_err(|_| "Live Design check is already running")?;
    let settings = prefs(profile)?;
    if settings["LiveDesignBuiltIn"] == true || automatic && settings["LiveDesignAuto"] == false {
        return Ok(json!({"state":"builtIn"}));
    }
    if settings["OfflineMode"] == true {
        return Ok(json!({"state":"offline"}));
    }
    if keys.is_empty() {
        return Ok(json!({"state":"noKey"}));
    }
    {
        let mut checked = LAST_CHECK.lock().map_err(err)?;
        if automatic && checked.is_some_and(|time| time.elapsed() < Duration::from_secs(6 * 3600)) {
            return Ok(json!({"state":"current"}));
        }
        *checked = Some(Instant::now());
    }
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(9))
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .user_agent("PlaySpace-LiveDesign/1")
        .build()
        .map_err(err)?;
    let job = downloads::begin("Live Design");
    *CURRENT_JOB.lock().map_err(err)? = Some(job.clone());
    let result = fetch(&client, "manifest.json", ENVELOPE_LIMIT, &job).and_then(|body| {
        install(profile, &body, keys, &job, |relative, max| {
            fetch(&client, relative, max, &job)
        })
    });
    *CURRENT_JOB.lock().map_err(err)? = None;
    if let Err(error) = &result {
        audit(profile, "Live Design", error);
    }
    downloads::finish(&job, &result);
    result
}

pub fn handle(profile: &Path, p: &Value) -> Result<Value> {
    let keys = keys();
    let root = directory(profile);
    match str(p, "action") {
        "get" => status(profile, &keys),
        "sync" => sync(profile, &keys, p["automatic"] == true),
        "cancel" => {
            if let Some(job) = CURRENT_JOB.lock().map_err(err)?.as_deref() {
                downloads::cancel(job);
            }
            Ok(json!({"cancelled":true}))
        }
        "asset" => {
            let settings = prefs(profile)?;
            if settings["LiveDesignBuiltIn"] == true {
                return Ok(Value::Null);
            }
            let _lock = CACHE.lock().map_err(err)?;
            let index = current_index(&root)?;
            let Some(number) = index
                .active
                .filter(|number| Some(*number) == p["revision"].as_u64())
            else {
                return Ok(Value::Null);
            };
            let manifest = load_manifest(&root, number, &keys)?;
            let Some(asset) = manifest
                .assets
                .iter()
                .find(|asset| asset.file == str(p, "file"))
            else {
                return Ok(Value::Null);
            };
            let bytes = bounded_file(&asset_path(&revision(&root, number), asset), asset.size)?;
            manifest::check_bytes(asset, &bytes)?;
            Ok(json!(format!(
                "data:image/webp;base64,{}",
                STANDARD.encode(bytes)
            )))
        }
        "rollback" | "clear" => {
            let _update = UPDATE
                .try_lock()
                .map_err(|_| "Live Design check is already running")?;
            let _lock = CACHE.lock().map_err(err)?;
            let mut index = current_index(&root).unwrap_or_default();
            if str(p, "action") == "rollback" {
                let previous = index.previous.ok_or("No previous Live Design revision")?;
                verify_revision(&root, previous, &keys)?;
                index.active = Some(previous);
                index.allow_reinstall = false;
            } else {
                index.active = None;
                index.allow_reinstall = true;
            }
            index.previous = None;
            save_index(&root, &index)?;
            prune(&root, &index);
            audit(
                profile,
                "Live Design",
                if str(p, "action") == "rollback" {
                    "Restored previous design revision"
                } else {
                    "Visual cache cleared"
                },
            );
            Ok(json!({"revision":index.active}))
        }
        _ => Err("Unknown Live Design action".into()),
    }
}

pub fn verify_folder(folder: &Path, public: &Path, key_id: &str) -> Result<Value> {
    let key =
        manifest::public_key(std::str::from_utf8(&bounded_file(public, 16384)?).map_err(err)?)?;
    let body = bounded_file(&folder.join("manifest.json"), ENVELOPE_LIMIT)?;
    let (manifest, _) = manifest::verify(&body, &[(key_id, key)])?;
    for asset in &manifest.assets {
        let file = folder.join(format!(
            "revisions/{}/assets/{}",
            manifest.revision, asset.file
        ));
        let bytes = bounded_file(&file, asset.size)?;
        manifest::check_image(asset, &bytes)?;
    }
    Ok(
        json!({"revision":manifest.revision,"themes":manifest.themes.len(),"assets":manifest.assets.len()}),
    )
}
