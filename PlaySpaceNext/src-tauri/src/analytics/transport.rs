use super::{model::Identity, Result, INVALID, UNAVAILABLE};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Transport {
    pub endpoint: Url,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Receipt {
    Accepted,
    Deleted,
    IdentityConflict,
    InvalidBatch,
    Retry,
}

#[derive(Deserialize)]
struct Ack {
    accepted: usize,
    duplicates: usize,
}

impl Transport {
    pub fn destination(&self) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(self.endpoint.as_str().as_bytes()).into()
    }
    pub fn from_build() -> Option<Self> {
        Self::new(
            option_env!("PLAYSPACE_ANALYTICS_URL")?,
            cfg!(debug_assertions),
        )
    }
    pub fn new(base: &str, debug: bool) -> Option<Self> {
        let mut endpoint = Url::parse(base).ok()?;
        let local = debug
            && endpoint.scheme() == "http"
            && matches!(
                endpoint.host_str(),
                Some("127.0.0.1" | "[::1]" | "localhost")
            );
        if endpoint.host_str().is_none()
            || (!local && endpoint.scheme() != "https")
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !matches!(endpoint.path(), "/" | "/api/v1" | "/api/v1/")
        {
            return None;
        }
        endpoint.set_path("/api/v1/");
        Some(Self { endpoint })
    }
    fn client() -> Result<Client> {
        // No cookies, proxy discovery, redirects, automatic decompression,
        // embedding webview state, or fallback to an unrelated service.
        Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| UNAVAILABLE)
    }
    async fn transmit(&self, bytes: Vec<u8>, n: usize) -> Result<Receipt> {
        if bytes.len() > 64 * 1024 || n == 0 || n > super::model::BATCH {
            return Err(INVALID);
        }
        let target = self.endpoint.join("events").map_err(|_| INVALID)?;
        let mut response = Self::client()?
            .post(target)
            .header("Content-Type", "application/json")
            .body(bytes)
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        match response.status() {
            StatusCode::GONE => return Ok(Receipt::Deleted),
            StatusCode::FORBIDDEN | StatusCode::CONFLICT => return Ok(Receipt::IdentityConflict),
            StatusCode::UNPROCESSABLE_ENTITY => return Ok(Receipt::InvalidBatch),
            StatusCode::OK => (),
            _ => return Err(UNAVAILABLE),
        }
        let mut buf = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| UNAVAILABLE)? {
            if buf.len() + chunk.len() > 2048 {
                return Err(UNAVAILABLE);
            }
            buf.extend_from_slice(&chunk);
        }
        let ack: Ack = serde_json::from_slice(&buf).map_err(|_| UNAVAILABLE)?;
        if ack.accepted.checked_add(ack.duplicates) != Some(n) {
            return Err(UNAVAILABLE);
        }
        Ok(Receipt::Accepted)
    }
    pub async fn post(&self, payload: &serde_json::Value, n: usize) -> Receipt {
        let Ok(body) = serde_json::to_vec(payload) else {
            return Receipt::Retry;
        };
        self.transmit(body, n).await.unwrap_or(Receipt::Retry)
    }
    pub async fn delete(&self, id: &Identity) -> Result<()> {
        let target = self
            .endpoint
            .join(&format!("installations/{}", id.public_id()))
            .map_err(|_| INVALID)?;
        let secret = id.deletion_secret();
        let response = Self::client()?
            .delete(target)
            .bearer_auth(secret.as_str())
            .send()
            .await
            .map_err(|_| UNAVAILABLE)?;
        if response.status() != StatusCode::NO_CONTENT {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }
}
