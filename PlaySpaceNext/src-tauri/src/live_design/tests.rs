use super::*;
use image::{DynamicImage, ImageFormat};
use rsa::{
    pkcs1v15::SigningKey,
    signature::{SignatureEncoding, Signer},
    RsaPrivateKey,
};
use sha2::{Digest, Sha256};
use std::{io::Cursor, sync::OnceLock};

fn key() -> &'static RsaPrivateKey {
    static KEY: OnceLock<RsaPrivateKey> = OnceLock::new();
    KEY.get_or_init(|| RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048).unwrap())
}
fn keyring() -> [(&'static str, RsaPublicKey); 1] {
    [("test", key().to_public_key())]
}
fn image() -> Vec<u8> {
    let mut output = Cursor::new(Vec::new());
    DynamicImage::new_rgba8(16, 16)
        .write_to(&mut output, ImageFormat::WebP)
        .unwrap();
    output.into_inner()
}
fn payload(number: u64, bytes: &[u8]) -> Value {
    json!({
        "schemaVersion":1,"channel":"stable","revision":number,"publishedAt":"2026-03-01T10:00:00Z",
        "minClient":"2.4.0","maxClient":null,"requires":["atmosphere-v1"],
        "changelog":{"ru":"Новый фон","en":"New background"},
        "themes":[{"id":"new-year","version":number,"background":"winter.webp","accent":"#bf9aff"}],
        "assets":[{"file":"winter.webp","size":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))}],
        "calendar":[{"theme":"new-year","start":"12-03","end":"01-04","year":2026,"priority":70}]
    })
}
fn signed(payload: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(payload).unwrap();
    let mut message = manifest::DOMAIN.to_vec();
    message.extend_from_slice(&bytes);
    let signature = SigningKey::<Sha256>::new(key().clone()).sign(&message);
    serde_json::to_vec(&json!({"keyId":"test","payload":STANDARD.encode(bytes),
        "signature":STANDARD.encode(signature.to_bytes())}))
    .unwrap()
}
fn profile() -> PathBuf {
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("target/native-tests/live-design-{}", id()));
    fs::create_dir_all(&root).unwrap();
    root
}
fn install_fixture(profile: &Path, number: u64, bytes: &[u8]) -> Result<Value> {
    install(
        profile,
        &signed(&payload(number, bytes)),
        &keyring(),
        &downloads::begin("Live Design fixture"),
        |_, _| Ok(bytes.to_vec()),
    )
}

#[test]
fn signed_packages_and_schema_constraints() {
    let mut value = payload(1, &image());
    let bytes = signed(&value);
    assert!(manifest::verify(&bytes, &keyring()).is_ok());
    assert!(manifest::verify(&bytes, &[]).is_err());
    let mut envelope: Value = serde_json::from_slice(&bytes).unwrap();
    value["revision"] = json!(2);
    envelope["payload"] = json!(STANDARD.encode(serde_json::to_vec(&value).unwrap()));
    assert!(manifest::verify(&serde_json::to_vec(&envelope).unwrap(), &keyring()).is_err());
    for (field, invalid) in [
        ("schemaVersion", json!(2)),
        ("minClient", json!("9.0.0")),
        ("maxClient", json!("2.3.0")),
        ("requires", json!(["native-plugins"])),
        ("channel", json!("core")),
        ("revision", json!(0)),
        (
            "assets",
            json!([{"file":"../winter.webp","size":10,"sha256":"0".repeat(64)}]),
        ),
        (
            "calendar",
            json!([{"theme":"anniversary","start":"12-01","end":"12-01","priority":70}]),
        ),
        (
            "themes",
            json!([{"id":"winter","version":1,"background":"winter.webp","html":"<script/>"}]),
        ),
    ] {
        let mut value = value.clone();
        value[field] = invalid;
        assert!(
            manifest::verify(&signed(&value), &keyring()).is_err(),
            "{field}"
        );
    }
}
#[test]
fn cached_installation_rolls_back_corruption_offline_without_retrying() {
    let root = profile();
    let bytes = image();
    assert_eq!(
        install_fixture(&root, 1, &bytes).unwrap()["state"],
        "installed"
    );
    assert_eq!(
        install_fixture(&root, 2, &bytes).unwrap()["state"],
        "installed"
    );
    let store = directory(&root);
    let index = current_index(&store).unwrap();
    assert_eq!((index.active, index.previous), (Some(2), Some(1)));
    fs::write(revision(&store, 2).join("winter.webp"), b"broken").unwrap();
    write(&root.join("preferences.json"), &json!({"OfflineMode":true})).unwrap();
    let state = status(&root, &keyring()).unwrap();
    assert_eq!(state["revision"], 1);
    assert_eq!(state["offline"], true);
    assert_eq!(sync(&root, &keyring(), false).unwrap()["state"], "offline");
    assert_eq!(
        install_fixture(&root, 2, &bytes).unwrap()["state"],
        "current"
    );
    assert_eq!(current_index(&store).unwrap().active, Some(1));
}
#[test]
fn failed_cancelled_and_incomplete_installations_keep_index() {
    let root = profile();
    let bytes = image();
    install_fixture(&root, 1, &bytes).unwrap();
    let store = directory(&root);
    let before = current_index(&store).unwrap();
    let response = signed(&payload(2, &bytes));
    let job = downloads::begin("Test cancellation");
    assert!(install(&root, &response, &keyring(), &job, |_, _| Ok(vec![
        0;
        bytes
            .len(
            )
    ]))
    .is_err());
    assert_eq!(current_index(&store).unwrap(), before);
    assert!(!revision(&store, 2).exists());
    downloads::cancel(&job);
    let cancelled = install(&root, &response, &keyring(), &job, |_, _| {
        panic!("Cancelled package fetched")
    });
    assert_eq!(cancelled.unwrap_err(), "Cancelled");
    assert_eq!(current_index(&store).unwrap(), before);
    assert_eq!(fs::read_dir(&store).unwrap().count(), 2);
}
#[test]
fn image_limits_and_unsigned_assets_are_rejected() {
    let bytes = image();
    let payload = payload(1, &bytes);
    let asset: Asset = serde_json::from_value(payload["assets"][0].clone()).unwrap();
    assert!(manifest::check_image(&asset, &bytes).is_ok());
    assert!(manifest::check_image(&asset, b"<svg></svg>").is_err());
    let fake = b"<svg></svg>";
    let ext = Asset {
        file: "winter.webp".into(),
        size: fake.len() as u64,
        sha256: format!("{:x}", Sha256::digest(fake)),
    };
    assert!(manifest::check_image(&ext, fake).is_err());
    assert!(!manifest::file_name("con.webp"));
    assert!(!manifest::file_name("theme.webp:stream"));
    assert!(!manifest::month_day("02-30"));
    assert!(manifest::month_day("02-29"));
}
