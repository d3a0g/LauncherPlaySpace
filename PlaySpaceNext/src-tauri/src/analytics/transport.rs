use super::{model::Identity, Result, INVALID, UNAVAILABLE};
use reqwest::{Client, StatusCode, Url};
use serde::Deserialize;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Transport {
    pub endpoint: Url,
    #[cfg(test)]
    pub test_ca: Option<reqwest::Certificate>,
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
        // URL parsing normally rewrites shorthand/octal IPs, backslashes,
        // dot-segments and whitespace. A mistyped build setting must not
        // silently select another destination or discard part of a URL.
        let host = endpoint.host_str()?;
        let port = endpoint.port_or_known_default()?;
        let (scheme, rest) = base.split_once("://")?;
        let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        if !scheme.eq_ignore_ascii_case(endpoint.scheme())
            || port == 0
            || !(authority.eq_ignore_ascii_case(host)
                || authority.eq_ignore_ascii_case(&format!("{host}:{port}")))
            || !matches!(path, "" | "/" | "/api/v1" | "/api/v1/")
        {
            return None;
        }
        if !host.starts_with('[')
            && (host.len() > 253
                || host.split('.').any(|label| {
                    label.is_empty()
                        || label.len() > 63
                        || label.starts_with('-')
                        || label.ends_with('-')
                        || !label
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                }))
        {
            return None;
        }
        let local = debug
            && endpoint.scheme() == "http"
            && matches!(
                endpoint.host_str(),
                Some("127.0.0.1" | "[::1]" | "localhost")
            );
        if (!local && endpoint.scheme() != "https")
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || endpoint.query().is_some()
            || endpoint.fragment().is_some()
            || !matches!(endpoint.path(), "/" | "/api/v1" | "/api/v1/")
        {
            return None;
        }
        endpoint.set_path("/api/v1/");
        Some(Self {
            endpoint,
            #[cfg(test)]
            test_ca: None,
        })
    }
    pub(super) fn client(&self) -> Result<Client> {
        // No cookies, proxy discovery, redirects, automatic decompression,
        // embedding webview state, or fallback to an unrelated service.
        let builder = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .no_gzip()
            .no_brotli()
            .no_deflate()
            .no_zstd()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(8));
        #[cfg(test)]
        let builder = if let Some(ca) = &self.test_ca {
            // The test runner creates a private, ephemeral CA. No system
            // trust store changes, DNS, name bypass or certificate bypass.
            assert_eq!(self.endpoint.scheme(), "https");
            assert!(matches!(
                self.endpoint.host_str(),
                Some("127.0.0.1" | "localhost")
            ));
            let port = self.endpoint.port().unwrap();
            builder
                .resolve("localhost", ([127, 0, 0, 1], port).into())
                .tls_built_in_root_certs(false)
                .add_root_certificate(ca.clone())
        } else {
            builder
        };
        builder.build().map_err(|_| UNAVAILABLE)
    }
    async fn transmit(&self, bytes: Vec<u8>, n: usize) -> Result<Receipt> {
        if bytes.len() > 64 * 1024 || n == 0 || n > super::model::BATCH {
            return Err(INVALID);
        }
        let target = self.endpoint.join("events").map_err(|_| INVALID)?;
        let mut response = self
            .client()?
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
        let response = self
            .client()?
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
