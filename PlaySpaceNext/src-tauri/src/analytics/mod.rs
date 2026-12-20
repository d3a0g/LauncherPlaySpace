//! Optional, isolated telemetry. The worker is the sole writer to the profile;
//! no network or disk operation is performed by the WebView event handlers.
mod model;
mod storage;
#[cfg(test)]
mod tests;
mod transport;

use crate::common;
use chrono::Utc;
pub(crate) use model::{Fault, NativeEvent, UiEvent};
use model::{Id, Kind, Origin, Session, Stored};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
        OnceLock,
    },
    time::{Duration, Instant},
};
use storage::Files;
use tokio::sync::oneshot;
use transport::{Receipt, Transport};

const UNAVAILABLE: &str = "analytics_unavailable";
const INVALID: &str = "analytics_invalid";
const STORAGE: &str = "analytics_storage";
const UNCONFIGURED: &str = "analytics_not_configured";
const CONFLICT: &str = "analytics_identity_conflict";
const FLUSH: Duration = Duration::from_secs(10);
const WRITE: Duration = Duration::from_millis(250);
const ACTIVE: Duration = Duration::from_secs(150);
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    decided: bool,
    enabled: bool,
    errors: bool,
    queued: usize,
    configured: bool,
    installation_id: Option<String>,
}

enum Action {
    Status,
    Consent(bool, bool),
    Clear,
    Delete,
    Reset,
}
enum Message {
    Request(Action, oneshot::Sender<Result<Status>>),
    Observe(u64, Kind, Instant),
    Activity(u64),
    Close(bool, SyncSender<()>),
}

struct Upload {
    task: tauri::async_runtime::JoinHandle<()>,
    ids: Vec<Id>,
    receipt: Receiver<Receipt>,
}
impl Drop for Upload {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Worker {
    profile: PathBuf,
    files: Files,
    data: Stored,
    origin: Origin,
    session: Option<Session>,
    launch: Instant,
    epoch: u64,
    activity: Option<Instant>,
    heartbeat: Duration,
    next_beat: Instant,
    transport: Option<Transport>,
    upload: Option<Upload>,
    write_due: Option<Instant>,
    send_due: Instant,
    sweep_due: Instant,
}

impl Worker {
    fn open(
        profile: PathBuf,
        origin: Origin,
        launch: Instant,
        transport: Option<Transport>,
    ) -> Result<Self> {
        let files = Files::open(&profile)?;
        let mut data = files.load()?;
        let destination = transport.as_ref().map(Transport::destination);
        if data.identity.is_some() && data.destination != destination {
            // A local-only preview must never silently become remote telemetry
            // on upgrade. Keep existing server credentials for explicit reset
            // or deletion with a build configured for that same site.
            if data.destination.is_none() {
                data = Stored::default();
            } else {
                data.enabled = false;
                data.errors = false;
                data.previous = None;
                data.queue.clear();
            }
            files.save(&data)?;
        }
        let session = if data.enabled {
            Some(data.start(origin, true)?)
        } else {
            None
        };
        let now = Instant::now();
        let heartbeat = Duration::from_secs(
            option_env!("PLAYSPACE_ANALYTICS_HEARTBEAT_SECONDS")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(120)
                .clamp(60, 900),
        );
        let delay = data
            .not_before
            .saturating_sub(Utc::now().timestamp())
            .clamp(0, 3600) as u64;
        let mut worker = Self {
            profile,
            files,
            data,
            origin,
            session,
            launch,
            epoch: 1,
            activity: None,
            heartbeat,
            next_beat: now + heartbeat,
            transport,
            upload: None,
            write_due: None,
            send_due: now + FLUSH.max(Duration::from_secs(delay)),
            sweep_due: now + Duration::from_secs(3600),
        };
        if worker.data.enabled {
            worker.persist()?;
        }
        Ok(worker)
    }

    fn status(&self) -> Status {
        Status {
            decided: self.data.decided,
            enabled: self.data.enabled,
            errors: self.data.errors,
            queued: self.data.queue.len(),
            configured: self.transport.is_some(),
            installation_id: self
                .data
                .identity
                .as_ref()
                .map(|id| id.public_id().to_string()),
        }
    }

    fn dirty(&mut self) {
        self.write_due.get_or_insert_with(|| Instant::now() + WRITE);
    }

    fn persist(&mut self) -> Result<()> {
        self.write_due = None;
        if self.files.save(&self.data).is_err() {
            // Fail closed on storage error. No transmission if current consent
            // could not be committed locally. Surface the error to the settings UI.
            self.stop();
            self.files.invalidate();
            self.data.enabled = false;
            self.data.errors = false;
            self.data.queue.clear();
            self.session = None;
            return Err(STORAGE);
        }
        Ok(())
    }
    fn stop(&mut self) {
        self.upload = None;
        self.epoch = self.epoch.wrapping_add(1).max(1);
        self.activity = None;
        self.next_beat = Instant::now() + self.heartbeat;
    }
    fn clear(&mut self) {
        self.data.queue.clear();
        self.data.parts.clear();
        self.data.failures = 0;
        self.data.not_before = 0;
        self.send_due = Instant::now() + FLUSH;
    }

    fn configure(&mut self, enabled: bool, errors: bool, reset: bool) -> Result<()> {
        if enabled && !reset && self.data.identity_conflict {
            return Err(CONFLICT);
        }
        let destination = self.transport.as_ref().map(Transport::destination);
        if enabled && !reset && self.data.identity.is_some() && self.data.destination != destination
        {
            return Err(UNCONFIGURED);
        }
        if enabled && !reset && self.data.enabled && self.data.errors == errors {
            return Ok(());
        }
        self.stop();
        self.files.invalidate();
        if let Some(session) = self.session.take() {
            if enabled && !reset {
                self.data.end(&session);
            }
        }
        if reset || !enabled {
            self.clear();
        }
        if reset {
            self.data.identity = None;
            self.data.identity_conflict = false;
            self.origin = Origin::Existing;
        }
        self.data.decided = true;
        self.data.enabled = enabled;
        self.data.errors = enabled && errors;
        self.data.expire();
        if enabled {
            self.data.destination = destination;
            self.session = match self.data.start(self.origin, false) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.data.enabled = false;
                    self.data.errors = false;
                    self.persist()?;
                    return Err(e);
                }
            };
            self.origin = Origin::Existing;
        } else {
            self.data.previous = None;
        }
        self.persist()
    }

    fn online(&self) -> bool {
        common::prefs(&self.profile).is_ok_and(|prefs| prefs["OfflineMode"] == false)
    }

    fn act(&mut self, action: Action) -> Result<Status> {
        match action {
            Action::Status => {}
            Action::Consent(enabled, errors) => self.configure(enabled, errors, false)?,
            Action::Clear => {
                self.stop();
                self.clear();
                self.persist()?;
            }
            Action::Reset => self.configure(self.data.enabled, self.data.errors, true)?,
            Action::Delete => {
                // Disable and commit first. Preserve credentials on network
                // failure so a subsequent explicit deletion can be retried.
                self.configure(false, false, false)?;
                if let Some(id) = &self.data.identity {
                    let transport = self.transport.as_ref().ok_or(UNCONFIGURED)?;
                    if self.data.destination != Some(transport.destination()) {
                        return Err(UNCONFIGURED);
                    }
                    if !self.online() {
                        return Err(UNAVAILABLE);
                    }
                    tauri::async_runtime::block_on(transport.delete(id))?;
                    self.data.identity = None;
                    self.data.identity_conflict = false;
                    self.origin = Origin::Existing;
                    self.persist()?;
                }
            }
        }
        Ok(self.status())
    }
    fn observe(&mut self, kind: Kind, at: Instant) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !self.data.enabled || kind.diagnostic() && !self.data.errors {
            return;
        }
        let kind = if kind == Kind::Ui(UiEvent::AppReady) {
            if !session.ready_possible {
                return;
            }
            session.ready_possible = false;
            Kind::Ready(
                at.saturating_duration_since(self.launch)
                    .as_millis()
                    .min(3_600_000) as u32,
            )
        } else {
            kind
        };
        self.data.push(session, kind);
        self.dirty();
    }

    fn beat(&mut self, now: Instant) {
        if now >= self.next_beat {
            self.next_beat = now + self.heartbeat;
            if self
                .activity
                .take()
                .is_some_and(|t| now.saturating_duration_since(t) < ACTIVE)
            {
                self.observe(Kind::Heartbeat, now);
            }
        }
    }

    fn retry(&mut self, ceiling: u64) {
        self.data.failures = self.data.failures.saturating_add(1);
        let backoff = (10u64 << self.data.failures.min(9)).min(ceiling);
        self.data.not_before = Utc::now().timestamp() + backoff as i64;
        self.send_due = Instant::now() + Duration::from_secs(backoff);
        self.dirty();
    }

    fn ack(&mut self, ids: &[Id], outcome: Receipt) {
        match outcome {
            Receipt::Accepted => {
                // Queue pressure may have evicted an event while the request
                // was pending. Never remove by count or index.
                self.data.queue.retain(|e| !ids.contains(&e.id));
                self.data.parts.pop();
                if self.data.queue.is_empty() {
                    self.data.parts.clear();
                }
                self.data.failures = 0;
                self.data.not_before = 0;
                self.send_due = Instant::now() + FLUSH;
                self.dirty();
            }
            Receipt::Retry => self.retry(3600),
            Receipt::IdentityConflict => {
                // Stop both capture and retry. Keep the original credentials
                // for a user-initiated DELETE. Only DELETE or reset lifts this.
                self.data.identity_conflict = true;
                let _ = self.configure(false, false, false);
            }
            Receipt::InvalidBatch => {
                // The server rejects the entire batch and does not return
                // untrusted event details. Bisect in FIFO order, once per
                // regular send interval. Discard only an individually
                // rejected ID, never the newest occupant of a queue slot.
                self.data.parts.pop();
                if ids.len() > 1 {
                    let left = ids.len() / 2;
                    self.data.parts.push((ids.len() - left) as u8);
                    self.data.parts.push(left as u8);
                    self.send_due = Instant::now() + FLUSH;
                    self.dirty();
                } else {
                    self.data.queue.retain(|e| !ids.contains(&e.id));
                    if self.data.queue.is_empty() {
                        self.data.parts.clear();
                    }
                    // Bound successive invalid records without imposing
                    // hour-long transport outages on the next valid event.
                    self.retry(60);
                }
            }
            Receipt::Deleted => {
                // Do not automatically create a new identity for a server
                // tombstone, even if an old profile backup was restored.
                let _ = self.configure(false, false, true);
            }
        }
    }

    fn tick(&mut self) -> Duration {
        let now = Instant::now();
        let mut next = now + Duration::from_secs(3600);
        if self.session.is_some() {
            self.beat(now);
            if self.activity.is_some() {
                next = next.min(self.next_beat);
            }
        }
        if now >= self.sweep_due {
            if self.data.expire() {
                self.dirty();
            }
            self.sweep_due = now + Duration::from_secs(3600);
        }
        next = next.min(self.sweep_due);
        if let Some(due) = self.write_due {
            if now >= due {
                let _ = self.persist();
            } else {
                next = next.min(due);
            }
        }
        if let Some(upload) = self.upload.as_ref() {
            let outcome = match upload.receipt.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Disconnected) => Some(Receipt::Retry),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(outcome) = outcome {
                if let Some(upload) = self.upload.take() {
                    self.ack(&upload.ids, outcome);
                }
            }
        }
        if self.data.enabled
            && self.upload.is_none()
            && self.transport.is_some()
            && !self.data.queue.is_empty()
        {
            if now >= self.send_due {
                if self.data.expire() {
                    self.dirty();
                }
                if !self.online() {
                    self.retry(3600);
                } else if let (Some((ids, batch)), Some(transport)) =
                    (self.data.batch(), self.transport.clone())
                {
                    let n = ids.len();
                    let (tx, receipt) = mpsc::sync_channel(1);
                    let task = tauri::async_runtime::spawn(async move {
                        let outcome = transport.post(&batch, n).await;
                        let _ = tx.try_send(outcome);
                    });
                    self.upload = Some(Upload { task, ids, receipt });
                }
            }
            if self.upload.is_none() && !self.data.queue.is_empty() {
                next = next.min(self.send_due);
            }
        }
        if self.upload.is_some() {
            next = next.min(now + Duration::from_secs(1));
        }
        if let Some(t) = self.write_due {
            next = next.min(t);
        }
        next.saturating_duration_since(now)
    }

    fn close(&mut self, crash: bool) {
        self.stop();
        if let Some(session) = self.session.take() {
            if crash {
                if self.data.errors {
                    self.data.push(&session, Kind::Crash);
                }
            } else {
                self.data.push(&session, Kind::Closed);
                self.data.end(&session);
            }
            let _ = self.persist();
        }
    }
    fn publish_epoch(&self) {
        EPOCH.store(
            if self.session.is_some() {
                self.epoch
            } else {
                0
            },
            Ordering::Release,
        );
    }
    fn run(mut self, inbox: Receiver<Message>) {
        loop {
            let wait = self.tick();
            self.publish_epoch();
            match inbox.recv_timeout(wait) {
                Ok(Message::Request(action, tx)) => {
                    let result = self.act(action);
                    self.publish_epoch();
                    let _ = tx.send(result);
                }
                Ok(Message::Observe(epoch, kind, at)) if epoch == self.epoch => {
                    self.observe(kind, at)
                }
                Ok(Message::Activity(epoch)) if epoch == self.epoch => {
                    self.activity = Some(Instant::now())
                }
                Ok(Message::Close(crashed, tx)) => {
                    self.close(crashed);
                    EPOCH.store(0, Ordering::Release);
                    let _ = tx.try_send(());
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => (),
            }
        }
    }
}

static INBOX: OnceLock<SyncSender<Message>> = OnceLock::new();
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub(crate) struct InitialOrigin(Option<(PathBuf, Origin)>);
pub(crate) fn initial_origin(path: Option<PathBuf>) -> InitialOrigin {
    InitialOrigin(
        path.filter(|_| {
            !cfg!(debug_assertions) && std::env::var_os("PLAYSPACE_NEXT_PROFILE").is_none()
        })
        .map(|p| {
            let o = storage::detect(&p);
            (p, o)
        }),
    )
}
pub(crate) fn init(profile: &Path, launch: Instant, initial: InitialOrigin) {
    let origin = initial
        .0
        .filter(|(p, _)| p == profile)
        .map(|(_, o)| o)
        .unwrap_or_else(|| storage::origin(profile, None));
    let path = profile.to_path_buf();
    let (tx, rx) = mpsc::sync_channel(128);
    if INBOX.set(tx).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("PlaySpace statistics".into())
        .spawn(
            move || match Worker::open(path, origin, launch, Transport::from_build()) {
                Ok(worker) => worker.run(rx),
                Err(_) => {
                    while let Ok(message) = rx.recv() {
                        match message {
                            Message::Request(_, result) => {
                                let _ = result.send(Err(STORAGE));
                            }
                            Message::Close(_, ack) => {
                                let _ = ack.try_send(());
                                break;
                            }
                            _ => (),
                        }
                    }
                }
            },
        );
}

pub(crate) fn shutdown(crash: bool) {
    if let Some(inbox) = INBOX.get() {
        let (tx, rx) = mpsc::sync_channel(1);
        if inbox.try_send(Message::Close(crash, tx)).is_ok() {
            // Never wait on the network during shutdown. The encrypted
            // final batch can be retried at the next opted-in launch.
            let _ = rx.recv_timeout(Duration::from_millis(450));
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Scope(u64);
impl Scope {
    pub fn current() -> Self {
        Self(EPOCH.load(Ordering::Acquire))
    }
    fn emit(self, event: Kind) {
        if self.0 != 0 {
            if let Some(inbox) = INBOX.get() {
                let _ = inbox.try_send(Message::Observe(self.0, event, Instant::now()));
            }
        }
    }
    pub fn native(self, event: NativeEvent) {
        self.emit(Kind::Native(event));
    }
    pub fn failure(self, fault: Fault) {
        self.emit(Kind::Failure(fault));
    }
}
async fn command(action: Action) -> Result<Status> {
    let inbox = INBOX.get().ok_or(UNAVAILABLE)?;
    let (tx, rx) = oneshot::channel();
    if let Err(e) = inbox.try_send(Message::Request(action, tx)) {
        let message = match e {
            mpsc::TrySendError::Full(m) => m,
            mpsc::TrySendError::Disconnected(_) => return Err(UNAVAILABLE),
        };
        tauri::async_runtime::spawn_blocking(move || inbox.send(message))
            .await
            .map_err(|_| UNAVAILABLE)?
            .map_err(|_| UNAVAILABLE)?;
    }
    rx.await.map_err(|_| UNAVAILABLE)?
}
#[tauri::command]
pub(crate) async fn analytics_status() -> Result<Status> {
    command(Action::Status).await
}
#[tauri::command]
pub(crate) async fn analytics_consent(enabled: bool, errors: bool) -> Result<Status> {
    command(Action::Consent(enabled, errors)).await
}
#[tauri::command]
pub(crate) async fn analytics_clear_queue() -> Result<Status> {
    command(Action::Clear).await
}
#[tauri::command]
pub(crate) async fn analytics_delete_data() -> Result<Status> {
    command(Action::Delete).await
}
#[tauri::command]
pub(crate) async fn analytics_reset_id() -> Result<Status> {
    command(Action::Reset).await
}
#[tauri::command]
pub(crate) fn analytics_track(event: UiEvent) {
    Scope::current().emit(Kind::Ui(event))
}
#[tauri::command]
pub(crate) fn analytics_activity() {
    let scope = Scope::current();
    if scope.0 != 0 {
        if let Some(inbox) = INBOX.get() {
            let _ = inbox.try_send(Message::Activity(scope.0));
        }
    }
}
