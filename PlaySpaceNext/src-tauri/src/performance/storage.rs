use crate::common::{atomic, err, no_links, Result};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static HISTORY: Mutex<()> = Mutex::new(());
const RECORD_LIMIT: u64 = 512 * 1024;
const MAX_RECORDS: usize = 512;

#[derive(Clone, Copy)]
pub enum Collection {
    Sessions,
    Diagnoses,
}

impl Collection {
    fn path(self, profile: &Path) -> PathBuf {
        profile.join(match self {
            Self::Sessions => "performance/sessions",
            Self::Diagnoses => "performance/diagnoses",
        })
    }

    fn file(self, profile: &Path, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err("Invalid record ID".into());
        }
        let path = self.path(profile).join(format!("{id}.json"));
        no_links(&path)?;
        Ok(path)
    }

    pub fn read<T: DeserializeOwned>(self, profile: &Path, id: &str) -> Result<T> {
        read_limited(&self.file(profile, id)?, RECORD_LIMIT)
    }

    pub fn list<T: DeserializeOwned>(
        self,
        profile: &Path,
        accept: impl Fn(&T) -> bool,
    ) -> Result<(Vec<T>, usize)> {
        let _guard = HISTORY.lock().map_err(err)?;
        let mut records = Vec::new();
        let mut skipped = 0;
        for (path, _, _) in self.files(profile)?.into_iter().take(MAX_RECORDS) {
            match read_limited::<T>(&path, RECORD_LIMIT) {
                Ok(record) if accept(&record) => records.push(record),
                _ => skipped += 1,
            }
        }
        Ok((records, skipped))
    }

    pub fn save<T: Serialize>(
        self,
        profile: &Path,
        id: &str,
        record: &T,
        days: u32,
        max_bytes: u64,
    ) -> Result<()> {
        let _guard = HISTORY.lock().map_err(err)?;
        let path = self.file(profile, id)?;
        let bytes = serde_json::to_vec(record).map_err(err)?;
        if bytes.len() as u64 > RECORD_LIMIT {
            return Err("Record exceeds the storage limit".into());
        }
        atomic(&path, &bytes)?;
        self.prune_inner(profile, days, max_bytes)
    }

    pub fn prune(self, profile: &Path, days: u32, max_bytes: u64) -> Result<()> {
        let _guard = HISTORY.lock().map_err(err)?;
        self.prune_inner(profile, days, max_bytes)
    }

    fn prune_inner(self, profile: &Path, days: u32, max_bytes: u64) -> Result<()> {
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(days));
        let mut size = 0u64;
        for (index, (path, modified, bytes)) in self.files(profile)?.into_iter().enumerate() {
            if index >= MAX_RECORDS || modified < cutoff || size.saturating_add(bytes) > max_bytes {
                fs::remove_file(path).map_err(err)?;
            } else {
                size += bytes;
            }
        }
        Ok(())
    }

    pub fn remove(self, profile: &Path, id: &str) -> Result<()> {
        let _guard = HISTORY.lock().map_err(err)?;
        fs::remove_file(self.file(profile, id)?).map_err(err)
    }

    pub fn clear(self, profile: &Path) -> Result<()> {
        let _guard = HISTORY.lock().map_err(err)?;
        for (path, _, _) in self.files(profile)? {
            fs::remove_file(path).map_err(err)?;
        }
        Ok(())
    }

    fn files(self, profile: &Path) -> Result<Vec<(PathBuf, DateTime<Utc>, u64)>> {
        let dir = self.path(profile);
        no_links(&dir)?;
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(err(error)),
        };
        let mut files = Vec::new();
        for entry in entries.take(MAX_RECORDS * 4).flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json")
                || !path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(valid_id)
                || no_links(&path).is_err()
            {
                continue;
            }
            if let Ok(meta) = path.metadata() {
                if meta.is_file() {
                    let modified = meta
                        .modified()
                        .map(DateTime::<Utc>::from)
                        .unwrap_or_default();
                    files.push((path, modified, meta.len()));
                }
            }
        }
        files.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(files)
    }
}

pub fn valid_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub fn read_limited<T: DeserializeOwned>(path: &Path, limit: u64) -> Result<T> {
    no_links(path)?;
    let file = File::open(path).map_err(err)?;
    if !file.metadata().map_err(err)?.is_file() {
        return Err("Invalid record file".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(err)?;
    if bytes.len() as u64 > limit {
        return Err("Record exceeds the storage limit".into());
    }
    serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes)).map_err(err)
}

pub fn export(path: &Path, extension: &str, bytes: &[u8]) -> Result<()> {
    path.parent().ok_or("Invalid export location")?;
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(extension))
    {
        return Err("Invalid export location or extension".into());
    }
    no_links(path)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| -> String {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                "Choose a new file name for the export".into()
            } else {
                "Could not create the export file".into()
            }
        })?;
    if file.write_all(bytes).and_then(|_| file.sync_all()).is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return Err("Could not write the export file".into());
    }
    Ok(())
}

pub fn csv_field(value: &str) -> String {
    let first = value.trim_start().chars().next();
    let prefix =
        if matches!(first, Some('=' | '+' | '-' | '@')) || value.starts_with(['\t', '\r', '\n']) {
            "'"
        } else {
            ""
        };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

pub fn label(value: &str) -> String {
    // User-controlled names can contain credentials or an absolute path.
    if value.contains('\\') || value.contains("://") || value.contains('@') {
        return String::new();
    }
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::id;
    use serde_json::json;

    #[test]
    fn history_rejects_bad_ids_and_limits_bytes_and_corruption() {
        let profile = std::env::temp_dir().join(format!("ps24-history-{}", id()));
        let records = Collection::Sessions;
        assert!(records.file(&profile, "../escape").is_err());
        let a = id();
        let b = id();
        let value = json!({"schema": 1, "data": "x".repeat(900)});
        records.save(&profile, &a, &value, 30, 4096).unwrap();
        records.save(&profile, &b, &value, 30, 1200).unwrap();
        assert_eq!(
            records
                .list::<serde_json::Value>(&profile, |_| true)
                .unwrap()
                .0
                .len(),
            1
        );
        let bad = records.file(&profile, &id()).unwrap();
        fs::write(&bad, b"{").unwrap();
        assert_eq!(
            records
                .list::<serde_json::Value>(&profile, |_| true)
                .unwrap()
                .1,
            1
        );
        records.clear(&profile).unwrap();
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn csv_escapes_text_and_export_never_overwrites() {
        assert_eq!(csv_field(" =A1"), "\"' =A1\"");
        assert_eq!(csv_field("a,\"b\""), "\"a,\"\"b\"\"\"");
        let path = std::env::temp_dir().join(format!("ps24-{}.json", id()));
        export(&path, "json", b"first").unwrap();
        assert!(export(&path, "json", b"second").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"first");
        fs::remove_file(path).unwrap();
    }
}
