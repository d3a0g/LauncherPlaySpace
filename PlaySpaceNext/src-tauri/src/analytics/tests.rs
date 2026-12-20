//! All test profiles and network listeners are isolated. No production address
//! is used even when a test binary is built with an analytics endpoint.
use super::*;
use model::{BATCH, MAX_AGE, MAX_EVENTS};
use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};
use uuid::Uuid;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("ps-test-analytics-{}", Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn open(&self) -> Worker {
        Worker::open(self.0.clone(), Origin::Unknown, Instant::now(), None).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ui(w: &mut Worker, event: UiEvent) {
    w.observe(Kind::Ui(event), Instant::now())
}
fn kinds(w: &Worker) -> Vec<Kind> {
    w.data.queue.iter().map(|e| e.kind).collect()
}

#[test]
fn silent_before_opt_in_and_after_refusal() {
    let dir = Temp::new();
    let mut w = dir.open();
    assert!(!w.status().decided && w.status().installation_id.is_none());
    ui(&mut w, UiEvent::ApplicationError);
    ui(&mut w, UiEvent::LibraryOpened);
    assert!(!dir.0.join("analytics/state.dat").exists());
    w.act(Action::Consent(false, true)).unwrap();
    w.tick();
    w.close(false);
    assert!(w.data.batch().is_none() && w.upload.is_none() && !w.data.errors);
    drop(w);
    let status = dir.open().status();
    assert!(
        status.decided
            && !status.enabled
            && !status.errors
            && status.installation_id.is_none()
            && status.queued == 0
    );
}

#[test]
fn configuring_a_server_never_replays_local_only_events() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    ui(&mut w, UiEvent::ApplicationError);
    w.close(false);
    drop(w);
    let net = Transport::new("https://example.test", false);
    let mut w = Worker::open(dir.0.clone(), Origin::Existing, Instant::now(), net).unwrap();
    assert!(
        !w.data.enabled && !w.data.decided && w.data.identity.is_none() && w.data.queue.is_empty()
    );
    w.act(Action::Consent(true, false)).unwrap();
    w.close(false);
    drop(w);
    let other = Transport::new("https://other.invalid", false);
    let mut w = Worker::open(dir.0.clone(), Origin::Existing, Instant::now(), other).unwrap();
    assert!(matches!(w.act(Action::Delete), Err(UNCONFIGURED)));
    assert!(matches!(
        w.act(Action::Consent(true, false)),
        Err(UNCONFIGURED)
    ));
    assert!(!w.data.enabled && w.data.queue.is_empty());
}

#[test]
fn release_ipv4_default_port_and_strict_endpoint_spelling() {
    // RFC 5737 documentation address, used only for parsing. No connection.
    let expected = "https://192.0.2.31/api/v1/";
    for base in [
        "https://192.0.2.31",
        "https://192.0.2.31:443",
        "https://192.0.2.31/",
        "https://192.0.2.31:443/api/v1",
        expected,
    ] {
        let net = Transport::new(base, false).unwrap();
        assert_eq!(net.endpoint.as_str(), expected);
        assert_eq!(net.endpoint.port_or_known_default(), Some(443));
        assert_eq!(
            net.endpoint.join("events").unwrap().as_str(),
            format!("{expected}events")
        );
        assert_eq!(
            net.destination(),
            Transport::new(expected, false).unwrap().destination()
        );
    }
    assert!(Transport::new("https://example.test:8443", false).is_some());
    for invalid in [
        "http://192.0.2.31",
        "http://127.0.0.1:8080",
        "http://localhost",
        "https://token@192.0.2.31",
        "https://:token@192.0.2.31",
        "https://@192.0.2.31",
        "https://192.0.2.31?token=redacted",
        "https://192.0.2.31/api/v1/#token",
        "https://192.0.2.31/secret/../api/v1",
        "https://192.0.2.31/%2e%2e/",
        "https://192.0.2.31:0",
        "https://192.0.2.31:",
        "https://192.0.2.31:65536",
        "https://192.0.2.999",
        "https://192.0.2.031",
        "https://192.543",
        "https://0xc000021f",
        "https://3221226015",
        "https://%31%39%32.0.2.31",
        "https://192.0.2.31.",
        "https://192.0.\n2.31",
        " https://192.0.2.31",
        "https://192.0.2.31 ",
        r"https:\\192.0.2.31",
        "https://-bad.example",
        "https://bad_.example",
        "https://broken..example",
        "https:///",
    ] {
        assert!(Transport::new(invalid, false).is_none(), "{invalid:?}");
    }
}

fn tls_negative_checks(net: &Transport, ids: &[model::Id], packet: &Value, id: &model::Identity) {
    let mut untrusted = net.clone();
    untrusted.test_ca = None;
    let mut wrong_name = net.clone();
    wrong_name.endpoint.set_host(Some("localhost")).unwrap();
    for (transport, cause) in [
        (untrusted, "UnknownIssuer"),
        (wrong_name, "NotValidForName"),
    ] {
        let err = tauri::async_runtime::block_on(async {
            transport
                .client()
                .unwrap()
                .get(transport.endpoint.clone())
                .send()
                .await
        })
        .unwrap_err();
        assert!(
            err.is_connect() && format!("{err:?}").contains(cause),
            "expected rustls {cause}"
        );
        assert_eq!(
            tauri::async_runtime::block_on(transport.post(packet, ids.len())),
            Receipt::Retry
        );
        assert!(matches!(
            tauri::async_runtime::block_on(transport.delete(id)),
            Err(UNAVAILABLE)
        ));
        println!("TLS {cause}: connection refused before HTTP, POST and DELETE blocked");
    }
    // Loopback fixture replies 307 to POST and 308 to DELETE. Neither may
    // be followed, even on the same origin with a valid certificate.
    let mut redirects = net.clone();
    redirects.endpoint.set_path("/redirect-probe/");
    assert_eq!(
        tauri::async_runtime::block_on(redirects.post(packet, ids.len())),
        Receipt::Retry
    );
    assert!(matches!(
        tauri::async_runtime::block_on(redirects.delete(id)),
        Err(UNAVAILABLE)
    ));
}

#[test]
#[ignore = "requires an isolated PlaySpace Analytics test API on localhost"]
fn fastapi_end_to_end() {
    let port = std::env::var("PLAYSPACE_TEST_INGEST_PORT")
        .unwrap()
        .parse::<u16>()
        .unwrap();
    assert!(port > 1024 && !(8841..=8843).contains(&port));
    let net = if let Some(path) = std::env::var_os("PLAYSPACE_TEST_INGEST_CA") {
        let mut net = Transport::new(&format!("https://127.0.0.1:{port}"), false).unwrap();
        net.test_ca = Some(reqwest::Certificate::from_pem(&fs::read(path).unwrap()).unwrap());
        net
    } else {
        Transport::new(&format!("http://127.0.0.1:{port}"), true).unwrap()
    };
    let dir = Temp::new();
    let mut w = Worker::open(
        dir.0.clone(),
        Origin::New,
        Instant::now(),
        Some(net.clone()),
    )
    .unwrap();
    w.act(Action::Consent(true, true)).unwrap();
    w.close(false);
    drop(w);
    let mut w = Worker::open(
        dir.0.clone(),
        Origin::Existing,
        Instant::now(),
        Some(net.clone()),
    )
    .unwrap();
    use UiEvent::*;
    for event in [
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
    ] {
        ui(&mut w, event);
    }
    use NativeEvent::*;
    for native in [
        GameLaunchStarted,
        GameLaunchSuccess,
        GameLaunchFailed,
        PerformanceRecordingStarted,
        DoctorScanCompleted,
    ] {
        w.observe(Kind::Native(native), Instant::now());
    }
    for kind in [Kind::Heartbeat, Kind::Updated, Kind::Crash] {
        w.observe(kind, Instant::now());
    }
    for (fault, _, _) in FAULTS {
        w.observe(Kind::Failure(fault), Instant::now());
    }
    let mut names = std::collections::BTreeSet::new();
    let (first_ids, first) = w.data.batch().unwrap();
    if net.test_ca.is_some() {
        tls_negative_checks(&net, &first_ids, &first, w.data.identity.as_ref().unwrap());
    }
    let mut n = 0;
    while let Some((ids, packet)) = w.data.batch() {
        n += ids.len();
        for event in packet["events"].as_array().unwrap() {
            names.insert(event["event_type"].as_str().unwrap().to_string());
        }
        for _ in 0..2 {
            let ack = tauri::async_runtime::block_on(net.post(&packet, ids.len()));
            assert_eq!(ack, Receipt::Accepted);
        }
        w.ack(&ids, Receipt::Accepted);
    }
    assert_eq!(names.len(), 33);
    println!(
        "{} event types, {} events, duplicate replay accepted",
        names.len(),
        n
    );
    // A deliberately invalid test-only value is never produced in the app.
    // Verify that the server rejects the entire POST and both neighbours
    // make it through the worker's bounded split-and-retry procedure.
    ui(&mut w, PerformanceOpened);
    w.observe(Kind::Ready(3_600_001), Instant::now());
    ui(&mut w, DoctorOpened);
    for (size, outcome) in [
        (3, Receipt::InvalidBatch),
        (1, Receipt::Accepted),
        (2, Receipt::InvalidBatch),
        (1, Receipt::InvalidBatch),
        (1, Receipt::Accepted),
    ] {
        let (ids, packet) = w.data.batch().unwrap();
        assert_eq!(ids.len(), size);
        let ack = tauri::async_runtime::block_on(net.post(&packet, ids.len()));
        assert_eq!(ack, outcome);
        let previous = Instant::now();
        w.ack(&ids, ack);
        assert!(w.send_due >= previous + FLUSH);
    }
    assert!(w.data.queue.is_empty() && w.data.parts.is_empty());
    println!("422 isolated one rejected event and preserved both neighbours");

    let mut wrong_binding = first.clone();
    wrong_binding["deletion_hash"] = Value::String("0".repeat(64));
    let mut changed_replay = first.clone();
    changed_replay["events"][0]["params"]["origin"] = Value::String("existing".into());
    for bad in [&wrong_binding, &changed_replay] {
        assert_eq!(
            tauri::async_runtime::block_on(net.post(bad, first_ids.len())),
            Receipt::IdentityConflict
        );
    }
    w.ack(&first_ids, Receipt::IdentityConflict);
    assert!(matches!(w.act(Action::Consent(true, false)), Err(CONFLICT)));
    println!("403 and 409 stopped collection, reset required before opt-in");
    let status = w.act(Action::Delete).unwrap();
    assert!(!status.enabled && status.installation_id.is_none() && !w.data.identity_conflict);
    assert_eq!(
        tauri::async_runtime::block_on(net.post(&first, first_ids.len())),
        Receipt::Deleted
    );
    println!("DPAPI deletion credential accepted, replay rejected after deletion");
}

const FAULTS: [(Fault, &str, &str); 7] = [
    (Fault::LibraryWrite, "library", "io"),
    (Fault::WorkshopInstall, "workshop", "unknown"),
    (Fault::UpdaterInstall, "updater", "unknown"),
    (Fault::DoctorScan, "doctor", "panic"),
    (Fault::DoctorWrite, "doctor", "io"),
    (Fault::PerformanceWrite, "performance", "io"),
    (Fault::BackupWrite, "backup", "io"),
];

#[test]
fn component_failures_are_closed_codes_and_require_separate_consent() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    for (fault, _, _) in FAULTS {
        w.observe(Kind::Failure(fault), Instant::now());
    }
    assert_eq!(w.status().queued, 2);
    w.act(Action::Consent(true, true)).unwrap();
    for (fault, component, code) in FAULTS {
        w.observe(Kind::Failure(fault), Instant::now());
        let batch = w.data.batch().unwrap().1;
        let event = batch["events"].as_array().unwrap().last().unwrap();
        assert_eq!(event["event_type"], "application_error");
        assert_eq!(
            event["params"],
            serde_json::json!({"component":component,"code":code})
        );
    }
    w.act(Action::Consent(true, false)).unwrap();
    assert!(!w
        .data
        .batch()
        .unwrap()
        .1
        .to_string()
        .contains("application_error"));
}

#[test]
fn activation_reset_and_delete_failure_preserve_control() {
    let dir = Temp::new();
    let mut w = dir.open();
    let status = w.act(Action::Consent(true, false)).unwrap();
    let id = status.installation_id.unwrap();
    assert_eq!(Uuid::parse_str(&id).unwrap().get_version_num(), 4);
    ui(&mut w, UiEvent::AppReady);
    ui(&mut w, UiEvent::ApplicationError);
    assert!(kinds(&w) == [Kind::First(Origin::Unknown), Kind::Session(false)]);
    w.act(Action::Consent(true, true)).unwrap();
    ui(&mut w, UiEvent::ApplicationError);
    assert!(kinds(&w).contains(&Kind::Ui(UiEvent::ApplicationError)));
    w.act(Action::Consent(true, false)).unwrap();
    assert!(!kinds(&w).contains(&Kind::Ui(UiEvent::ApplicationError)));
    let next = w.act(Action::Reset).unwrap().installation_id.unwrap();
    assert_ne!(id, next);
    assert!(kinds(&w) == [Kind::First(Origin::Existing), Kind::Session(false)]);
    assert_eq!(w.act(Action::Clear).unwrap().queued, 0);
    assert!(matches!(w.act(Action::Delete), Err(UNCONFIGURED)));
    assert_eq!(w.status().installation_id.as_deref(), Some(next.as_str()));
    assert!(!w.data.enabled && w.data.queue.is_empty());
    assert!(w.act(Action::Reset).unwrap().installation_id.is_none());
}

#[test]
fn restart_keeps_installation_and_pending_ids_but_changes_session() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    let (ids, packet) = w.data.batch().unwrap();
    let id = w.status().installation_id.unwrap();
    let secret = w.data.identity.as_ref().unwrap().deletion_secret();
    assert_eq!(secret.len(), 64);
    assert!(!packet.to_string().contains(secret.as_str()));
    assert!(!serde_json::to_string(&w.status())
        .unwrap()
        .contains(secret.as_str()));
    let disk = fs::read(dir.0.join("analytics/state.dat")).unwrap();
    assert!(!String::from_utf8_lossy(&disk).contains(&id));
    assert!(!disk.windows(secret.len()).any(|s| s == secret.as_bytes()));
    let session = w.session.as_ref().unwrap().id;
    w.close(false);
    drop(w);
    let mut w = dir.open();
    assert_eq!(w.status().installation_id.unwrap(), id);
    assert_ne!(w.session.as_ref().unwrap().id, session);
    assert!(w.data.batch().unwrap().0.starts_with(&ids));
    ui(&mut w, UiEvent::AppReady);
    ui(&mut w, UiEvent::AppReady);
    w.close(true);
    let all = kinds(&w);
    assert_eq!(
        all.iter().filter(|e| matches!(e, Kind::First(_))).count(),
        1
    );
    assert_eq!(
        all.iter().filter(|e| matches!(e, Kind::Ready(_))).count(),
        1
    );
    assert!(
        all.contains(&Kind::Started) && all.contains(&Kind::Closed) && all.contains(&Kind::Crash)
    );
    assert!(!all.contains(&Kind::Updated));
    let payload = w.data.batch().unwrap().1;
    let events = payload["events"].as_array().unwrap();
    assert_eq!(events.last().unwrap()["event_type"], "application_crash");
    assert_eq!(events.last().unwrap()["params"]["code"], "panic");
    for event in events {
        assert_eq!(event["event_version"], 1);
        assert!(event["timestamp"].as_str().unwrap().ends_with('Z'));
        assert!(event["params"].is_object());
        for key in ["installation_id", "session_id", "event_id"] {
            assert_eq!(
                Uuid::parse_str(event[key].as_str().unwrap())
                    .unwrap()
                    .get_version_num(),
                4
            );
        }
    }
}

#[test]
fn failed_queue_rewrite_does_not_revive_withdrawn_consent() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(dir.0.join("analytics/state.dat"))
        .unwrap();
    assert!(matches!(w.act(Action::Consent(false, false)), Err(STORAGE)));
    drop(lock);
    drop(w);
    let w = dir.open();
    assert!(!w.data.enabled && !w.data.errors && w.session.is_none());
    assert!(w.data.queue.is_empty() && w.data.identity.is_some());
}

#[test]
fn old_profile_is_existing_never_new_and_version_transition_is_counted_once() {
    let dir = Temp::new();
    let marker = dir.0.join("playspace-install-origin.txt");
    let profile = dir.0.join("profile");
    assert!(storage::origin(&profile, None) == Origin::Unknown);
    fs::write(&marker, b"new:2.4.0").unwrap();
    assert!(storage::origin(&profile, Some(&marker)) == Origin::Unknown);
    fs::write(&marker, format!("new:{}", model::VERSION)).unwrap();
    assert!(storage::origin(&profile, Some(&marker)) == Origin::New);
    fs::create_dir(&profile).unwrap();
    let prefs = profile.join("preferences.json");
    fs::write(&prefs, br#"{"Language":"en","OfflineMode":true}"#).unwrap();
    let original = fs::read(&prefs).unwrap();
    let origin = storage::origin(&profile, Some(&marker));
    assert!(origin == Origin::Existing);
    let mut w = Worker::open(profile.clone(), origin, Instant::now(), None).unwrap();
    assert!(w.data.identity.is_none() && w.data.queue.is_empty());
    w.act(Action::Consent(true, false)).unwrap();
    assert!(kinds(&w).contains(&Kind::First(Origin::Existing)));
    // A future update can only be counted when there was prior consent.
    w.data.previous = Some([2, 4, 0]);
    w.persist().unwrap();
    drop(w);
    for _ in 0..2 {
        let w = Worker::open(profile.clone(), origin, Instant::now(), None).unwrap();
        assert_eq!(
            kinds(&w)
                .iter()
                .filter(|k| matches!(k, Kind::Updated))
                .count(),
            1
        );
        assert_eq!(
            kinds(&w)
                .iter()
                .filter(|k| matches!(k, Kind::First(_)))
                .count(),
            1
        );
    }
    assert_eq!(fs::read(&prefs).unwrap(), original);
}

#[test]
fn bounded_offline_queue_expiration_identity_and_partial_ack() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    let (old, _) = w.data.batch().unwrap();
    for _ in 0..(MAX_EVENTS * 3) {
        ui(&mut w, UiEvent::LibraryOpened)
    }
    assert_eq!(w.data.queue.len(), MAX_EVENTS);
    assert!(matches!(w.data.queue.front().unwrap().kind, Kind::First(_)));
    w.persist().unwrap();
    assert!(
        fs::metadata(dir.0.join("analytics/state.dat"))
            .unwrap()
            .len()
            < storage::MAX_BYTES as u64
    );
    let (ids, packet) = w.data.batch().unwrap();
    assert_eq!(ids.len(), BATCH);
    assert!(packet.to_string().len() < 64 * 1024);
    // A known ack may arrive after pressure replaced a non-first event.
    w.ack(&old, Receipt::Accepted);
    assert_eq!(w.data.queue.len(), MAX_EVENTS - 1);
    w.ack(&old, Receipt::Accepted);
    assert_eq!(w.data.queue.len(), MAX_EVENTS - 1);
    w.data.queue[0].timestamp -= 1000 * (MAX_AGE + 3600);
    w.data.expire();
    assert_eq!(w.data.queue.len(), MAX_EVENTS - 2);
}

#[test]
fn no_idle_heartbeat_and_no_cross_consent_activity() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    w.beat(w.next_beat);
    assert!(!kinds(&w).contains(&Kind::Heartbeat));
    w.activity = Some(w.next_beat - Duration::from_secs(60));
    w.beat(w.next_beat);
    w.beat(w.next_beat);
    assert_eq!(
        kinds(&w)
            .iter()
            .filter(|k| matches!(k, Kind::Heartbeat))
            .count(),
        1
    );
    let epoch = w.epoch;
    w.act(Action::Consent(false, false)).unwrap();
    w.beat(w.next_beat);
    assert!(epoch != w.epoch && w.data.queue.is_empty() && w.session.is_none());
}

#[test]
fn closed_allowlist_endpoint_and_corrupted_dpapi_fail_closed() {
    for raw in [
        r#""session_started""#,
        r#""app_first_seen""#,
        r#""application_crash""#,
        r#""foo""#,
        r#"{"event":"settings_opened","path":"c:/redacted"}"#,
        r#""https://localhost/""#,
    ] {
        assert!(serde_json::from_str::<UiEvent>(raw).is_err());
    }
    for uri in [
        "http://localhost:8500",
        "http://127.0.0.1:8500",
        "http://[::1]:8500",
    ] {
        assert!(Transport::new(uri, false).is_none());
        assert!(Transport::new(uri, true).is_some());
    }
    for uri in [
        "http://example.test",
        "https://a@example.test",
        "https://example.test?data=x",
        "https://example.test/foo",
        "file://host/a",
    ] {
        assert!(Transport::new(uri, true).is_none());
    }
    assert!(Transport::new("https://example.test/api/v1", false).is_some());
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    assert!(Files::open(&dir.0).is_err());
    drop(w);
    let path = dir.0.join("analytics/state.dat");
    let mut bytes = fs::read(&path).unwrap();
    let i = bytes.len() / 2;
    bytes[i] ^= 0x40;
    fs::write(&path, bytes).unwrap();
    assert!(Files::open(&dir.0).unwrap().load().is_err());
}

fn local_reply(
    status: &'static str,
    body: &'static str,
) -> (Transport, thread::JoinHandle<(String, String)>) {
    let listen = TcpListener::bind("127.0.0.1:0").unwrap();
    let t = Transport::new(&format!("http://{}", listen.local_addr().unwrap()), true).unwrap();
    let handler = thread::spawn(move || {
        let (mut client, _) = listen.accept().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&client);
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                break;
            }
            headers.push_str(&line);
        }
        let length = headers
            .lines()
            .find_map(|s| {
                s.to_ascii_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|v| v.parse::<usize>().ok())
            })
            .unwrap_or_default();
        let mut bytes = vec![0; length];
        reader.read_exact(&mut bytes).unwrap();
        write!(
            client,
            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        (headers, String::from_utf8(bytes).unwrap())
    });
    (t, handler)
}
#[test]
fn loopback_ack_duplicate_and_delete_authorization() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    let (ids, packet) = w.data.batch().unwrap();
    for (response, expected) in [
        (r#"{"accepted":2,"duplicates":0}"#, Receipt::Accepted),
        (r#"{"accepted":0,"duplicates":2}"#, Receipt::Accepted),
        (r#"{"accepted":1,"duplicates":0}"#, Receipt::Retry),
    ] {
        let (net, inspect) = local_reply("200 OK", response);
        assert_eq!(
            tauri::async_runtime::block_on(net.post(&packet, ids.len())),
            expected
        );
        let (headers, sent) = inspect.join().unwrap();
        assert!(headers.starts_with("POST /api/v1/events "));
        assert!(!headers.to_lowercase().contains("authorization:"));
        assert_eq!(serde_json::from_str::<Value>(&sent).unwrap(), packet);
    }
    let id = w.data.identity.as_ref().unwrap();
    let path = format!("DELETE /api/v1/installations/{} ", id.public_id());
    let secret = id.deletion_secret();
    let (net, inspect) = local_reply("204 No Content", "");
    w.data.destination = Some(net.destination());
    w.transport = Some(net);
    let status = w.act(Action::Delete).unwrap();
    let (headers, body) = inspect.join().unwrap();
    assert!(headers.starts_with(&path));
    assert!(headers
        .to_ascii_lowercase()
        .contains(&format!("authorization: bearer {}", secret.as_str())));
    assert!(body.is_empty() && !status.enabled && status.installation_id.is_none());
    drop(w);
    assert!(dir.open().data.identity.is_none());
}

#[test]
fn identity_conflict_stays_off_across_restarts_until_explicit_reset() {
    for status in ["403 Forbidden", "409 Conflict"] {
        let dir = Temp::new();
        let (net, inspect) = local_reply(status, "untrusted diagnostic text");
        let open = || {
            Worker::open(
                dir.0.clone(),
                Origin::Existing,
                Instant::now(),
                Some(net.clone()),
            )
            .unwrap()
        };
        let mut w = open();
        let id = w
            .act(Action::Consent(true, true))
            .unwrap()
            .installation_id
            .unwrap();
        let key = w.data.identity.as_ref().unwrap().deletion_secret();
        let (ids, packet) = w.data.batch().unwrap();
        let ack = tauri::async_runtime::block_on(net.post(&packet, ids.len()));
        inspect.join().unwrap();
        assert_eq!(ack, Receipt::IdentityConflict);
        w.ack(&ids, ack);
        assert!(!w.data.enabled && !w.data.errors && w.session.is_none());
        drop(w);
        let mut w = open();
        assert!(w.data.identity_conflict);
        assert_eq!(w.status().installation_id.as_deref(), Some(id.as_str()));
        assert!(w.data.identity.as_ref().unwrap().deletion_secret().as_str() == key.as_str());
        assert!(matches!(w.act(Action::Consent(true, true)), Err(CONFLICT)));
        ui(&mut w, UiEvent::LibraryOpened);
        w.send_due = Instant::now();
        w.tick();
        assert!(w.data.queue.is_empty() && w.upload.is_none() && w.session.is_none());
        w.act(Action::Clear).unwrap();
        assert!(matches!(w.act(Action::Consent(true, false)), Err(CONFLICT)));
        w.act(Action::Reset).unwrap();
        assert!(w.data.identity.is_none() && !w.data.identity_conflict && !w.data.enabled);
        assert_ne!(
            w.act(Action::Consent(true, false))
                .unwrap()
                .installation_id
                .unwrap(),
            id
        );
    }
}

#[test]
fn invalid_batch_splits_only_the_rejected_prefix_and_survives_restart() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    for _ in 2..(BATCH + 4) {
        ui(&mut w, UiEvent::LibraryOpened);
    }
    let original = w.data.queue.iter().map(|e| e.id).collect::<Vec<_>>();
    let bad_id = original[BATCH - 2];
    let (ids, packet) = w.data.batch().unwrap();
    for (status, result) in [
        ("429 Too Many Requests", Receipt::Retry),
        ("503 Service Unavailable", Receipt::Retry),
        ("422 Unprocessable Entity", Receipt::InvalidBatch),
    ] {
        let (net, inspect) = local_reply(status, "invalid response ignored");
        let ack = tauri::async_runtime::block_on(net.post(&packet, ids.len()));
        inspect.join().unwrap();
        assert_eq!(ack, result);
        w.ack(&ids, ack);
        assert_eq!(w.data.queue.len(), original.len());
        if status.starts_with("422") {
            assert_eq!(w.data.batch().unwrap().0.len(), BATCH / 2);
        } else {
            assert_eq!(w.data.batch().unwrap().0, ids);
        }
    }
    w.persist().unwrap();
    drop(w);
    let mut w = dir.open();
    assert_eq!(w.data.batch().unwrap().0, original[..BATCH / 2]);
    let all = w.data.queue.iter().map(|e| e.id).collect::<Vec<_>>();
    let mut accepted = vec![];
    let mut rejected = vec![];
    let mut sends = 0;
    while let Some((ids, _)) = w.data.batch() {
        sends += 1;
        assert!(
            sends <= 12,
            "one rejection should take only a logarithmic number of splits"
        );
        let start = Instant::now();
        if ids.contains(&bad_id) {
            if ids.len() == 1 {
                rejected.push(ids[0]);
            }
            w.ack(&ids, Receipt::InvalidBatch);
        } else {
            accepted.extend_from_slice(&ids);
            w.ack(&ids, Receipt::Accepted);
        }
        assert!(w.send_due >= start + FLUSH);
    }
    assert_eq!(rejected, [bad_id]);
    assert_eq!(
        accepted,
        all.into_iter()
            .filter(|id| id != &bad_id)
            .collect::<Vec<_>>()
    );
    assert!(w.data.parts.is_empty() && w.data.enabled);
}

#[test]
fn rejected_ids_never_evict_replacements_or_bypass_revocation() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    let (ids, _) = w.data.batch().unwrap();
    w.ack(&ids, Receipt::InvalidBatch);
    let (single, _) = w.data.batch().unwrap();
    assert_eq!(single.len(), 1);
    w.data.queue.pop_front();
    ui(&mut w, UiEvent::LibraryOpened);
    let preserved = kinds(&w);
    w.ack(&single, Receipt::InvalidBatch);
    assert!(kinds(&w) == preserved);
    for delay in [40, 60, 60] {
        let before = Instant::now();
        let (ids, _) = w.data.batch().unwrap();
        w.ack(&ids[..1], Receipt::InvalidBatch);
        assert!(w.send_due >= before + Duration::from_secs(delay));
        assert!(w.send_due <= Instant::now() + Duration::from_secs(60));
        ui(&mut w, UiEvent::LibraryOpened);
    }
    let (ids, _) = w.data.batch().unwrap();
    w.ack(&ids, Receipt::InvalidBatch);
    assert!(!w.data.parts.is_empty());
    w.act(Action::Consent(false, false)).unwrap();
    assert!(w.data.parts.is_empty() && w.data.batch().is_none());
    drop(w);
    let w = dir.open();
    assert!(!w.data.enabled && w.data.parts.is_empty());
}

#[test]
fn offline_and_unavailable_server_backoff_survives_restart() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, false)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let transport =
        Transport::new(&format!("http://{}", listener.local_addr().unwrap()), true).unwrap();
    drop(listener);
    w.transport = Some(transport.clone());
    fs::write(dir.0.join("preferences.json"), br#"{"OfflineMode":true}"#).unwrap();
    w.send_due = Instant::now();
    w.tick();
    assert!(w.upload.is_none() && w.data.failures == 1);
    fs::write(dir.0.join("preferences.json"), b"{}").unwrap();
    w.send_due = Instant::now();
    w.tick();
    assert!(w.upload.is_some());
    let start = Instant::now();
    while w.upload.is_some() && start.elapsed() < Duration::from_secs(6) {
        thread::sleep(Duration::from_millis(20));
        w.tick();
    }
    assert!(w.upload.is_none() && w.data.failures == 2);
    assert!(w.send_due.saturating_duration_since(Instant::now()) >= Duration::from_secs(35));
    let (ids, _) = w.data.batch().unwrap();
    w.close(false);
    drop(w);
    let w = dir.open();
    assert!(w.data.batch().unwrap().0.starts_with(&ids));
    assert!(w.send_due.saturating_duration_since(Instant::now()) > Duration::from_secs(25));
}

#[test]
fn revocation_aborts_pending_request_and_clears_durable_events() {
    let dir = Temp::new();
    let mut w = dir.open();
    w.act(Action::Consent(true, true)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    w.transport = Transport::new(&format!("http://{}", listener.local_addr().unwrap()), true);
    w.send_due = Instant::now();
    w.tick();
    assert!(w.upload.is_some());
    let abort = w.upload.as_ref().unwrap().task.inner().abort_handle();
    w.act(Action::Consent(false, false)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !abort.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(abort.is_finished() && w.upload.is_none());
    assert!(w.data.queue.is_empty() && w.data.batch().is_none());
    drop(w);
    let w = dir.open();
    assert!(!w.data.enabled && w.data.queue.is_empty() && w.session.is_none());
}
