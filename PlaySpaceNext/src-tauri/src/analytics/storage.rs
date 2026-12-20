//! Windows user-bound, integrity-protected state. A lock keeps a second launcher
//! from sending a stale queue or overwriting another process's consent decision.
use super::{
    model::{Origin, Stored, VERSION},
    Result, STORAGE,
};
use crate::common;
use std::{
    fs::{self, File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    ptr,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};
pub(super) const MAX_BYTES: usize = 512 * 1024;

fn dpapi(input: &[u8], seal: bool) -> Result<Zeroizing<Vec<u8>>> {
    if input.is_empty() || input.len() > MAX_BYTES {
        return Err(STORAGE);
    }
    let mut tag = *b"PlaySpace:analytics:1";
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: tag.len() as u32,
        pbData: tag.as_mut_ptr(),
    };
    let source = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: DPAPI reads source and entropy during this call. On success
    // it returns a LocalAlloc buffer, which is cleared and freed exactly once.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &source,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &source,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(STORAGE);
        }
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let result = if buf.is_empty() || buf.len() > MAX_BYTES {
            Err(STORAGE)
        } else {
            Ok(Zeroizing::new(buf.to_vec()))
        };
        buf.zeroize();
        LocalFree(out.pbData.cast());
        result
    }
}

pub(super) fn origin(profile: &Path, marker: Option<&Path>) -> Origin {
    // All checks are local presence tests. No game list, file contents or
    // installation directory is part of an analytics event.
    if [
        "preferences.json",
        "games.json",
        "client-version.txt",
        "analytics/state.dat",
    ]
    .iter()
    .any(|name| profile.join(name).is_file())
    {
        return Origin::Existing;
    }
    let empty = match fs::read_dir(profile) {
        Ok(mut d) => d.next().is_none(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    let Some(path) = marker else {
        return Origin::Unknown;
    };
    if common::no_links(path).is_err()
        || !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 64)
    {
        return Origin::Unknown;
    }
    match fs::read(path) {
        Ok(v) if v == format!("existing:{VERSION}").as_bytes() => Origin::Existing,
        Ok(v) if empty && v == format!("new:{VERSION}").as_bytes() => Origin::New,
        _ => Origin::Unknown,
    }
}

pub(super) fn detect(profile: &Path) -> Origin {
    let path = std::env::current_exe()
        .ok()
        .filter(|exe| {
            !cfg!(debug_assertions)
                && std::env::var_os("PLAYSPACE_NEXT_PROFILE").is_none()
                && exe
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("LauncherPlaySpace.exe"))
        })
        .map(|exe| exe.with_file_name("playspace-install-origin.txt"));
    origin(profile, path.as_deref())
}

pub(super) struct Files {
    _lock: File,
    path: PathBuf,
}
impl Files {
    // A positive grant is invalidated before changing consent. If the
    // encrypted queue then cannot be rewritten (e.g. disk full), the old
    // on-disk grant alone must not silently re-enable tracking on restart.
    fn grant(&self) -> PathBuf {
        self.path.with_file_name("consent.granted")
    }

    pub fn invalidate(&self) {
        let path = self.grant();
        if common::no_links(&path).is_ok() {
            let _ = fs::remove_file(path);
        }
    }

    pub fn open(profile: &Path) -> Result<Self> {
        let dir = profile.join("analytics");
        let lock = dir.join("session.lock");
        common::no_links(&lock).map_err(|_| STORAGE)?;
        fs::create_dir_all(&dir).map_err(|_| STORAGE)?;
        common::no_links(&lock).map_err(|_| STORAGE)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(lock)
            .map_err(|_| STORAGE)?;
        // This contains only the product version, no ID or timestamp. It is
        // also present if the user dismisses the first-run prompt.
        let version = profile.join("client-version.txt");
        if !version.exists() {
            let _ = common::atomic(&version, VERSION.as_bytes());
        }
        Ok(Self {
            _lock: file,
            path: dir.join("state.dat"),
        })
    }

    pub fn load(&self) -> Result<Stored> {
        common::no_links(&self.path).map_err(|_| STORAGE)?;
        match fs::metadata(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Stored::default()),
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES as u64 => (),
            _ => return Err(STORAGE),
        }
        let clear = dpapi(&fs::read(&self.path).map_err(|_| STORAGE)?, false)?;
        let mut stored: Stored = serde_json::from_slice(&clear).map_err(|_| STORAGE)?;
        if stored.enabled
            && (!stored.decided || stored.identity.is_none() || stored.identity_conflict)
            || stored.errors && !stored.enabled
        {
            return Err(STORAGE);
        }
        if stored.enabled && !self.grant().is_file() {
            stored.enabled = false;
            stored.errors = false;
            stored.previous = None;
        }
        stored.expire();
        Ok(stored)
    }

    pub fn save(&self, value: &Stored) -> Result<()> {
        let clear = Zeroizing::new(serde_json::to_vec(value).map_err(|_| STORAGE)?);
        let bytes = dpapi(&clear, true)?;
        common::atomic(&self.path, &bytes).map_err(|_| STORAGE)?;
        if value.enabled && !self.grant().is_file() {
            common::atomic(&self.grant(), b"1").map_err(|_| STORAGE)?;
        }
        Ok(())
    }
}
