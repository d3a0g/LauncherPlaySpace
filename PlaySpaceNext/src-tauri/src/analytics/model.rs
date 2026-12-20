//! Only closed Rust types cross the telemetry boundary. Never derive payloads
//! from a command's result, exception, file, current page or user-entered text.
use super::{Result, STORAGE};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::time::Instant;
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(super) const MAX_EVENTS: usize = 512;
pub(super) const MAX_AGE: i64 = 7 * 86400;
pub(super) const BATCH: usize = 25;
pub(super) type Id = [u8; 16];
fn id() -> Id {
    *Uuid::new_v4().as_bytes()
}
fn version() -> [u32; 3] {
    let mut result = [0; 3];
    for (x, v) in result.iter_mut().zip(VERSION.split('.')) {
        *x = v.parse().unwrap_or_default();
    }
    result
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Origin {
    New,
    Existing,
    Unknown,
}

// Only this enum is accepted from the webview. Lifecycle, native outcomes and
// technical error codes cannot be supplied by a frontend command.
#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum UiEvent {
    AppReady,
    UpdateAvailable,
    UpdateStarted,
    UpdateFailed,
    LibraryOpened,
    GameImportCompleted,
    WorkshopOpened,
    ModInstallCompleted,
    ModInstallFailed,
    ModBuildExported,
    ModBuildImported,
    PerformanceOpened,
    PerformanceComparisonOpened,
    DoctorOpened,
    BackupCreated,
    BackupRestored,
    SettingsOpened,
    ThemeChanged,
    LiveDesignApplied,
    ApplicationError,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NativeEvent {
    GameLaunchStarted,
    GameLaunchSuccess,
    GameLaunchFailed,
    PerformanceRecordingStarted,
    DoctorScanCompleted,
}

// Never accept a component, code, error or message from IPC. Each variant
// represents a particular failed operation at a native instrumentation point.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Fault {
    LibraryWrite,
    WorkshopInstall,
    UpdaterInstall,
    BackupWrite,
    DoctorScan,
    DoctorWrite,
    PerformanceWrite,
}
impl Fault {
    fn fields(self) -> (&'static str, &'static str) {
        match self {
            Self::LibraryWrite => ("library", "io"),
            Self::WorkshopInstall => ("workshop", "unknown"),
            Self::UpdaterInstall => ("updater", "unknown"),
            Self::BackupWrite => ("backup", "io"),
            Self::DoctorScan => ("doctor", "panic"),
            Self::DoctorWrite => ("doctor", "io"),
            Self::PerformanceWrite => ("performance", "io"),
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Kind {
    First(Origin),
    Started,
    Ready(u32),
    Closed,
    Session(bool),
    End(u32),
    Heartbeat,
    Updated,
    Crash,
    Failure(Fault),
    Native(NativeEvent),
    Ui(UiEvent),
}

impl Kind {
    pub fn diagnostic(self) -> bool {
        matches!(
            self,
            Self::Crash | Self::Failure(_) | Self::Ui(UiEvent::ApplicationError)
        )
    }
    fn parts(self) -> (Value, Value) {
        use Kind::*;
        match self {
            First(origin) => (json!("app_first_seen"), json!({"origin":origin})),
            Started => (json!("app_started"), json!({})),
            Ready(ms) => (json!("app_ready"), json!({"startup_ms":ms})),
            Closed => (json!("app_closed"), json!({})),
            Session(errors) => (json!("session_started"), json!({"diagnostics":errors})),
            End(s) => (json!("session_ended"), json!({"duration_s":s})),
            Heartbeat => (json!("session_heartbeat"), json!({})),
            Updated => (json!("update_completed"), json!({})),
            Crash => (
                json!("application_crash"),
                json!({"component":"app","code":"panic"}),
            ),
            Ui(UiEvent::ApplicationError) => (
                json!("application_error"),
                json!({"component":"app","code":"unexpected"}),
            ),
            Failure(fault) => {
                let (component, code) = fault.fields();
                (
                    json!("application_error"),
                    json!({"component":component,"code":code}),
                )
            }
            Ui(name) => (json!(name), json!({})),
            Native(name) => (json!(name), json!({})),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Identity {
    pub id: Id,
    // Persisted only inside the current user's DPAPI envelope. The server
    // normally receives only the hash. It never goes to the UI.
    secret: [u8; 32],
}
impl Drop for Identity {
    fn drop(&mut self) {
        self.secret.zeroize()
    }
}
impl Identity {
    fn create() -> Result<Self> {
        let mut identity = Self {
            id: id(),
            secret: [0; 32],
        };
        getrandom::fill(&mut identity.secret).map_err(|_| STORAGE)?;
        Ok(identity)
    }
    pub fn public_id(&self) -> Uuid {
        Uuid::from_bytes(self.id)
    }
    pub fn deletion_secret(&self) -> Zeroizing<String> {
        use std::fmt::Write;
        let mut hex = Zeroizing::new(String::with_capacity(64));
        for b in self.secret.iter() {
            let _ = write!(hex, "{b:02x}");
        }
        hex
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Event {
    pub id: Id,
    pub session: Id,
    pub kind: Kind,
    pub timestamp: i64,
    version: [u32; 3],
}

impl Event {
    fn wire(&self, identity: Uuid) -> Value {
        let (name, params) = self.kind.parts();
        let [a, b, c] = self.version;
        let timestamp = chrono::DateTime::from_timestamp_millis(self.timestamp)
            .expect("validated queue timestamp")
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        json!({
            "event_id":Uuid::from_bytes(self.id).to_string(),
            "installation_id":identity.to_string(),
            "session_id":Uuid::from_bytes(self.session).to_string(),
            "event_type":name,"event_version":1,
            "app_version":format!("{a}.{b}.{c}"),"timestamp":timestamp,"params":params
        })
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Stored {
    pub decided: bool,
    pub enabled: bool,
    pub errors: bool,
    pub identity: Option<Identity>,
    // Bind opt-in and deletion credentials to the configured collection site.
    // A localhost test build can never silently start sending to production.
    pub destination: Option<[u8; 32]>,
    pub queue: VecDeque<Event>,
    pub previous: Option<[u32; 3]>,
    pub failures: u8,
    pub not_before: i64,
    // Missing in earlier preview states. A conflict never silently rotates an ID.
    #[serde(default)]
    pub identity_conflict: bool,
    // LIFO stack of prefix lengths for a rejected batch. No diagnostic
    // response body, raw event material or additional identifier is stored.
    #[serde(default)]
    pub parts: Vec<u8>,
}
pub(super) struct Session {
    pub id: Id,
    pub began: Instant,
    pub ready_possible: bool,
}

impl Stored {
    pub fn start(&mut self, origin: Origin, launch: bool) -> Result<Session> {
        let first = self.identity.is_none();
        if first {
            self.identity = Some(Identity::create()?);
        }
        let session = Session {
            id: id(),
            began: Instant::now(),
            ready_possible: launch,
        };
        if first {
            self.push(&session, Kind::First(origin));
        }
        if launch {
            self.push(&session, Kind::Started);
            if self.previous.is_some_and(|old| old < version()) {
                self.push(&session, Kind::Updated);
            }
        }
        self.previous = Some(version());
        self.push(&session, Kind::Session(self.errors));
        Ok(session)
    }
    pub fn end(&mut self, session: &Session) {
        self.push(
            session,
            Kind::End(session.began.elapsed().as_secs().min(604_800) as u32),
        );
    }
    pub fn expire(&mut self) -> bool {
        let now = Utc::now().timestamp_millis();
        let before = self.queue.len();
        self.queue.retain(|e| {
            self.enabled
                && (!e.kind.diagnostic() || self.errors)
                && e.timestamp >= now - MAX_AGE * 1_000
                && e.timestamp <= now + 60_000
                && !matches!(e.kind, Kind::Ui(UiEvent::AppReady))
        });
        while self.queue.len() > MAX_EVENTS {
            self.queue.pop_front();
        }
        if self.queue.is_empty() {
            self.parts.clear();
        }
        self.queue.len() != before
    }
    pub fn push(&mut self, session: &Session, kind: Kind) {
        if !self.enabled || (kind.diagnostic() && !self.errors) {
            return;
        }
        self.expire();
        if self.queue.len() >= MAX_EVENTS {
            // Preserve first-seen attribution while the queue is offline and full.
            let i = usize::from(matches!(
                self.queue.front().map(|e| e.kind),
                Some(Kind::First(_))
            ));
            self.queue.remove(i);
        }
        self.queue.push_back(Event {
            id: id(),
            session: session.id,
            kind,
            timestamp: Utc::now().timestamp_millis(),
            version: version(),
        });
    }
    pub fn batch(&self) -> Option<(Vec<Id>, Value)> {
        if !self.enabled || self.identity_conflict || self.queue.is_empty() {
            return None;
        }
        let identity = self.identity.as_ref()?;
        let hash = format!(
            "{:x}",
            Sha256::digest(identity.deletion_secret().as_bytes())
        );
        let mut events = Vec::new();
        let mut ids = Vec::new();
        let limit = self
            .parts
            .last()
            .map_or(BATCH, |&n| usize::from(n).clamp(1, BATCH));
        for e in self.queue.iter().take(limit) {
            if e.kind.diagnostic() && !self.errors {
                continue;
            }
            events.push(e.wire(identity.public_id()));
            ids.push(e.id);
        }
        if ids.is_empty() {
            return None;
        }
        Some((
            ids,
            json!({"installation_id":identity.public_id().to_string(),"deletion_hash":hash,"events":events}),
        ))
    }
}
