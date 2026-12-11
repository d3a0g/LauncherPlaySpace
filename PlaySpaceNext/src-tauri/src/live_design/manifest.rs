use crate::common::{err, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, NaiveDate, Utc};
use image::{codecs::webp::WebPDecoder, ImageFormat, ImageReader, Limits};
use rsa::{
    pkcs1v15, pkcs8::DecodePublicKey, signature::Verifier, traits::PublicKeyParts, RsaPublicKey,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, io::Cursor};

pub const ENVELOPE_LIMIT: u64 = 192 * 1024;
pub const ASSET_LIMIT: u64 = 2 * 1024 * 1024;
pub const PACKAGE_LIMIT: u64 = 12 * 1024 * 1024;
pub const CHANNEL: &str = "stable";
pub const DOMAIN: &[u8] = b"PlaySpaceLiveDesign/v1\n";
pub const THEMES: &[&str] = &[
    "classic",
    "winter",
    "new-year",
    "christmas",
    "spring",
    "summer",
    "autumn",
    "halloween",
    "easter",
    "space",
    "anniversary",
];
pub const HOLIDAYS: &[&str] = &[
    "new-year",
    "christmas",
    "easter",
    "halloween",
    "space",
    "anniversary",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Envelope {
    key_id: String,
    payload: String,
    signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Localized {
    pub ru: String,
    pub en: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Manifest {
    pub schema_version: u32,
    pub channel: String,
    pub revision: u64,
    pub published_at: DateTime<Utc>,
    pub min_client: String,
    pub max_client: Option<String>,
    pub requires: Vec<String>,
    pub changelog: Localized,
    pub assets: Vec<Asset>,
    pub themes: Vec<Theme>,
    pub calendar: Vec<Rule>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Theme {
    pub id: String,
    pub version: u32,
    pub background: Option<String>,
    pub banner: Option<String>,
    pub decoration: Option<String>,
    pub accent: Option<String>,
    pub light: Option<u16>,
    pub density: Option<u16>,
    pub variant: Option<String>,
    pub headline: Option<Localized>,
    pub description: Option<Localized>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub theme: String,
    pub start: String,
    pub end: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    pub priority: u8,
}

pub fn public_key(encoded: &str) -> Result<RsaPublicKey> {
    let bytes = STANDARD.decode(encoded.trim()).map_err(err)?;
    let key = RsaPublicKey::from_public_key_der(&bytes).map_err(err)?;
    if !(2048..=4096).contains(&key.n().bits()) {
        return Err("Invalid Live Design key".into());
    }
    Ok(key)
}

pub fn verify(bytes: &[u8], keys: &[(&str, RsaPublicKey)]) -> Result<(Manifest, String)> {
    if bytes.len() as u64 > ENVELOPE_LIMIT {
        return Err("Live Design manifest exceeds the size limit".into());
    }
    let signed: Envelope =
        serde_json::from_slice(bytes).map_err(|_| "Invalid Live Design envelope")?;
    let key = keys
        .iter()
        .find(|(id, _)| id == &signed.key_id)
        .ok_or("Unknown Live Design key")?;
    let payload = STANDARD
        .decode(signed.payload)
        .map_err(|_| "Invalid Live Design payload")?;
    let signature = STANDARD
        .decode(signed.signature)
        .map_err(|_| "Invalid Live Design signature")?;
    let mut message = DOMAIN.to_vec();
    message.extend_from_slice(&payload);
    let signature = pkcs1v15::Signature::try_from(signature.as_slice())
        .map_err(|_| "Invalid Live Design signature")?;
    pkcs1v15::VerifyingKey::<Sha256>::new(key.1.clone())
        .verify(&message, &signature)
        .map_err(|_| "Invalid Live Design signature")?;
    let manifest: Manifest =
        serde_json::from_slice(&payload).map_err(|_| "Invalid Live Design manifest")?;
    manifest.validate(env!("CARGO_PKG_VERSION"), Utc::now())?;
    Ok((manifest, format!("{:x}", Sha256::digest(&payload))))
}

pub fn version(value: &str) -> Result<[u32; 3]> {
    let mut parts = value.split('.');
    let mut version = [0; 3];
    for component in &mut version {
        let part = parts.next().ok_or("Invalid Live Design version")?;
        if part.is_empty() || part.len() > 5 || !part.bytes().all(|c| c.is_ascii_digit()) {
            return Err("Invalid Live Design version".into());
        }
        *component = part.parse().map_err(err)?;
    }
    if parts.next().is_some() {
        return Err("Invalid Live Design version".into());
    }
    Ok(version)
}

pub fn month_day(value: &str) -> bool {
    value.len() == 5
        && value.as_bytes()[2] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 2 || c.is_ascii_digit())
        && NaiveDate::parse_from_str(&format!("2000-{value}"), "%Y-%m-%d").is_ok()
}

fn plain(text: &Localized, limit: usize) -> bool {
    [&text.ru, &text.en].into_iter().all(|s| {
        !s.trim().is_empty()
            && s.chars().count() <= limit
            && !s.chars().any(|c| c.is_control() && c != '\n')
    })
}

pub fn file_name(value: &str) -> bool {
    let Some(stem) = value.strip_suffix(".webp") else {
        return false;
    };
    let reserved = [
        "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
        "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
    ];
    (1..=64).contains(&stem.len())
        && stem.as_bytes()[0].is_ascii_alphanumeric()
        && stem
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !reserved.contains(&stem)
}

fn valid_accent(value: &str) -> bool {
    let Some(color) = value.strip_prefix('#') else {
        return false;
    };
    if color.len() != 6 || !color.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    let rgb = u32::from_str_radix(color, 16).unwrap_or_default();
    let linear = |byte: u32| {
        let srgb = byte as f64 / 255.0;
        if srgb <= 0.04045 {
            srgb / 12.92
        } else {
            ((srgb + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb >> 16) + 0.7152 * linear((rgb >> 8) & 255) + 0.0722 * linear(rgb & 255)
        >= 0.37
}

impl Manifest {
    pub fn validate(&self, client: &str, now: DateTime<Utc>) -> Result<()> {
        if self.schema_version != 1
            || self.channel != CHANNEL
            || !(1..=1_000_000_000).contains(&self.revision)
            || self.published_at.timestamp() < 1_577_836_800
            || self.published_at > now + chrono::Duration::days(1)
            || self.themes.len() > THEMES.len()
            || self.assets.len() > 24
            || self.calendar.len() > 64
            || self.themes.is_empty() && self.calendar.is_empty()
            || !plain(&self.changelog, 1000)
        {
            return Err("Invalid Live Design manifest".into());
        }
        let current = version(client)?;
        let min = version(&self.min_client)?;
        let max = self.max_client.as_deref().map(version).transpose()?;
        if current < min
            || max.is_some_and(|max| max < min || current > max)
            || self.requires.len() > 2
            || self.requires.iter().any(|dependency| {
                !matches!(dependency.as_str(), "atmosphere-v1" | "banner-variants-v1")
            })
        {
            return Err("Live Design package is incompatible".into());
        }
        let mut files = BTreeSet::new();
        let mut total = 0;
        for asset in &self.assets {
            if !file_name(&asset.file)
                || !files.insert(asset.file.as_str())
                || !(1..=ASSET_LIMIT).contains(&asset.size)
                || asset.sha256.len() != 64
                || !asset
                    .sha256
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            {
                return Err("Invalid Live Design asset".into());
            }
            total += asset.size;
        }
        if total > PACKAGE_LIMIT {
            return Err("Live Design package exceeds the size limit".into());
        }
        let mut ids = BTreeSet::new();
        let mut used = BTreeSet::new();
        for theme in &self.themes {
            if !THEMES.contains(&theme.id.as_str())
                || !ids.insert(&theme.id)
                || theme.version == 0
                || theme
                    .accent
                    .as_deref()
                    .is_some_and(|color| !valid_accent(color))
                || theme.light.is_some_and(|v| v > 100)
                || theme.density.is_some_and(|v| v > 125)
                || theme
                    .variant
                    .as_deref()
                    .is_some_and(|v| !matches!(v, "compact" | "wide"))
                || theme.headline.as_ref().is_some_and(|v| !plain(v, 120))
                || theme.description.as_ref().is_some_and(|v| !plain(v, 240))
            {
                return Err("Invalid Live Design theme".into());
            }
            for resource in [&theme.background, &theme.banner, &theme.decoration]
                .into_iter()
                .flatten()
            {
                if !files.contains(resource.as_str()) {
                    return Err("Missing Live Design asset reference".into());
                }
                used.insert(resource.as_str());
            }
        }
        if files != used {
            return Err("Unreferenced Live Design asset".into());
        }
        for rule in &self.calendar {
            if rule.theme == "classic"
                || !THEMES.contains(&rule.theme.as_str())
                || rule.priority > 100
                || !month_day(&rule.start)
                || !month_day(&rule.end)
                || rule.year.is_some_and(|year| !(2020..=2100).contains(&year))
                || rule
                    .region
                    .as_deref()
                    .is_some_and(|region| !matches!(region, "western" | "orthodox"))
                || rule.theme == "anniversary" && rule.year.is_none()
            {
                return Err("Invalid Live Design calendar rule".into());
            }
        }
        Ok(())
    }
}

pub fn check_bytes(asset: &Asset, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 != asset.size || format!("{:x}", Sha256::digest(bytes)) != asset.sha256 {
        return Err("Live Design asset hash or size mismatch".into());
    }
    Ok(())
}

pub fn check_image(asset: &Asset, bytes: &[u8]) -> Result<()> {
    check_bytes(asset, bytes)?;
    let decoder =
        WebPDecoder::new(Cursor::new(bytes)).map_err(|_| "Invalid Live Design WebP image")?;
    if decoder.has_animation() {
        return Err("Animated Live Design images are not supported".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::WebP);
    let mut limits = Limits::default();
    limits.max_image_width = Some(2560);
    limits.max_image_height = Some(1600);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| "Invalid or oversized Live Design WebP image")?;
    Ok(())
}
