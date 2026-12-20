//! The one HTTP client every Grimoire network call goes through.
//!
//! - NET-01: descriptive `User-Agent` and an `Accept` header on every request.
//! - NET-02: calls to the API host are spaced at least `api_min_interval` apart
//!   across the whole app (default 100 ms, i.e. ≤ 10 req/s); 429 and 5xx answers
//!   are retried with backoff, honoring `Retry-After`.
//! - NET-03: file downloads share a bounded pool (default 6 at a time).
//! - Requests only go to allowed hosts, so a bad URL in data can never make the
//!   app fetch from somewhere else.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use grimoire_core::CancelFlag;
use reqwest::header::{self, HeaderValue};
use reqwest::{Response, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex, Semaphore};
use tokio::time::Instant;

/// Which hosts requests may go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostPolicy {
    /// `api.scryfall.com` and `*.scryfall.io` over HTTPS.
    Scryfall,
    /// Anything (tests against a local server).
    Any,
}

/// Client settings. [`ClientConfig::default`] is what the app uses.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub api_base: String,
    pub user_agent: String,
    pub api_min_interval: Duration,
    pub download_concurrency: usize,
    pub max_retries: u32,
    /// First backoff when the server gives no `Retry-After`; doubles per retry.
    pub base_backoff: Duration,
    pub hosts: HostPolicy,
    pub connect_timeout: Duration,
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            api_base: "https://api.scryfall.com".into(),
            user_agent: crate::user_agent(),
            api_min_interval: Duration::from_millis(100),
            download_concurrency: 6,
            max_retries: 3,
            base_backoff: Duration::from_secs(1),
            hosts: HostPolicy::Scryfall,
            connect_timeout: Duration::from_secs(20),
        }
    }
}

/// Network errors.
#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("network request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("{url} answered {status}")]
    Status { url: String, status: StatusCode },
    #[error("refusing to contact {0}: not a Scryfall host")]
    HostNotAllowed(String),
    #[error("Scryfall is rate limiting requests; try again in a minute")]
    RateLimited,
    #[error("unexpected response from {url}: {source}")]
    Json {
        url: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("file error on {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("download of {url} stopped early ({got} of {expected} bytes)")]
    Incomplete {
        url: String,
        got: u64,
        expected: u64,
    },
    #[error("download cancelled")]
    Cancelled,
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> NetError + '_ {
    move |source| NetError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Download progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
}

/// Saved next to a partial download so it can be resumed safely.
#[derive(Debug, Serialize, Deserialize)]
struct PartMeta {
    url: String,
    etag: Option<String>,
    total: Option<u64>,
}

struct Inner {
    http: reqwest::Client,
    cfg: ClientConfig,
    next_api_slot: Mutex<Instant>,
    downloads: Semaphore,
}

/// The shared client. Cheap to clone; clones share the rate limiter and pool.
#[derive(Clone)]
pub struct ScryfallClient {
    inner: Arc<Inner>,
}

impl ScryfallClient {
    pub fn new(cfg: ClientConfig) -> Result<Self, NetError> {
        let http = reqwest::Client::builder()
            .user_agent(&cfg.user_agent)
            .connect_timeout(cfg.connect_timeout)
            .build()?;
        Ok(ScryfallClient {
            inner: Arc::new(Inner {
                http,
                next_api_slot: Mutex::new(Instant::now()),
                downloads: Semaphore::new(cfg.download_concurrency.max(1)),
                cfg,
            }),
        })
    }

    pub fn config(&self) -> &ClientConfig {
        &self.inner.cfg
    }

    fn check_host(&self, url: &str) -> Result<reqwest::Url, NetError> {
        let parsed =
            reqwest::Url::parse(url).map_err(|_| NetError::HostNotAllowed(url.to_owned()))?;
        if self.inner.cfg.hosts == HostPolicy::Any {
            return Ok(parsed);
        }
        let host = parsed.host_str().unwrap_or_default();
        let ok = parsed.scheme() == "https"
            && (host == "api.scryfall.com" || host.ends_with(".scryfall.io"));
        if ok {
            Ok(parsed)
        } else {
            Err(NetError::HostNotAllowed(host.to_owned()))
        }
    }

    /// Waits for this request's turn under the global API spacing (NET-02).
    async fn api_slot(&self) {
        let wait_until = {
            let mut next = self.inner.next_api_slot.lock().await;
            let now = Instant::now();
            let slot = (*next).max(now);
            *next = slot + self.inner.cfg.api_min_interval;
            slot
        };
        tokio::time::sleep_until(wait_until).await;
    }

    /// GETs an API path (e.g. `/bulk-data`), rate limited and retried.
    pub async fn api_get(&self, path: &str) -> Result<Response, NetError> {
        let url = format!("{}{}", self.inner.cfg.api_base, path);
        let url = self.check_host(&url)?;
        let mut attempt = 0;
        loop {
            self.api_slot().await;
            let resp = self
                .inner
                .http
                .get(url.clone())
                .header(header::ACCEPT, HeaderValue::from_static("application/json"))
                .send()
                .await?;
            let status = resp.status();
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if !retryable {
                if status.is_success() {
                    return Ok(resp);
                }
                return Err(NetError::Status {
                    url: url.to_string(),
                    status,
                });
            }
            if attempt >= self.inner.cfg.max_retries {
                return Err(if status == StatusCode::TOO_MANY_REQUESTS {
                    NetError::RateLimited
                } else {
                    NetError::Status {
                        url: url.to_string(),
                        status,
                    }
                });
            }
            let delay = retry_after(&resp)
                .unwrap_or_else(|| self.inner.cfg.base_backoff * 2u32.saturating_pow(attempt));
            tracing::warn!(%url, %status, ?delay, attempt, "retrying Scryfall request");
            // Push back everyone else too: a 429 applies to the whole app.
            {
                let mut next = self.inner.next_api_slot.lock().await;
                *next = (*next).max(Instant::now() + delay);
            }
            attempt += 1;
        }
    }

    /// GETs an API path and decodes JSON.
    pub async fn api_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, NetError> {
        let resp = self.api_get(path).await?;
        let url = resp.url().to_string();
        let bytes = resp.bytes().await?;
        serde_json::from_slice(&bytes).map_err(|source| NetError::Json { url, source })
    }

    /// GETs a small file (card image, symbol SVG) through the download pool
    /// (NET-03). Only Scryfall's file hosts are allowed. Retries 429 and 5xx
    /// with backoff. Returns the body and its content type.
    pub async fn fetch_bytes(&self, url: &str) -> Result<(Vec<u8>, Option<String>), NetError> {
        let parsed = self.check_host(url)?;
        let mut attempt = 0;
        loop {
            let resp = {
                let _permit = self
                    .inner
                    .downloads
                    .acquire()
                    .await
                    .map_err(|_| NetError::Cancelled)?;
                let resp = self
                    .inner
                    .http
                    .get(parsed.clone())
                    .header(header::ACCEPT, HeaderValue::from_static("*/*"))
                    .send()
                    .await?;
                let status = resp.status();
                if status.is_success() {
                    let content_type = resp
                        .headers()
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(|v| v.split(';').next().unwrap_or(v).trim().to_owned());
                    let bytes = resp.bytes().await?;
                    return Ok((bytes.to_vec(), content_type));
                }
                resp
            };
            let status = resp.status();
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if !retryable || attempt >= self.inner.cfg.max_retries {
                return Err(if status == StatusCode::TOO_MANY_REQUESTS {
                    NetError::RateLimited
                } else {
                    NetError::Status {
                        url: url.to_owned(),
                        status,
                    }
                });
            }
            let delay = retry_after(&resp)
                .unwrap_or_else(|| self.inner.cfg.base_backoff * 2u32.saturating_pow(attempt));
            tracing::debug!(%url, %status, ?delay, attempt, "retrying file request");
            tokio::time::sleep(delay).await;
            attempt += 1;
        }
    }

    /// Downloads `url` to `dest`, reporting progress and resuming a previous
    /// partial download when the server allows it (HTTP Range + `If-Range`).
    ///
    /// The file is written to `<dest>.part` and renamed on completion, so `dest`
    /// only ever holds complete files. On cancel or error the partial file is
    /// kept for the next attempt. Returns the file size.
    pub async fn download(
        &self,
        url: &str,
        dest: &Path,
        progress: &mut (dyn FnMut(DownloadProgress) + Send),
        cancel: &CancelFlag,
    ) -> Result<u64, NetError> {
        let parsed = self.check_host(url)?;
        if let Ok(meta) = tokio::fs::metadata(dest).await {
            progress(DownloadProgress {
                bytes_done: meta.len(),
                bytes_total: Some(meta.len()),
            });
            return Ok(meta.len());
        }
        let _permit = self
            .inner
            .downloads
            .acquire()
            .await
            .map_err(|_| NetError::Cancelled)?;

        let part = with_suffix(dest, ".part");
        let meta_path = with_suffix(dest, ".part.json");
        let previous: Option<PartMeta> = tokio::fs::read(&meta_path)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|m: &PartMeta| m.url == url);
        let have = match (&previous, tokio::fs::metadata(&part).await) {
            (Some(m), Ok(md)) if m.etag.is_some() => md.len(),
            _ => 0,
        };

        let mut req = self
            .inner
            .http
            .get(parsed)
            .header(header::ACCEPT, HeaderValue::from_static("*/*"));
        if have > 0
            && let Some(etag) = previous.as_ref().and_then(|m| m.etag.as_deref())
        {
            req = req
                .header(header::RANGE, format!("bytes={have}-"))
                .header(header::IF_RANGE, etag);
        }
        let resp = req.send().await?;
        let status = resp.status();

        if status == StatusCode::RANGE_NOT_SATISFIABLE
            && previous.as_ref().and_then(|m| m.total) == Some(have)
        {
            // Already complete; only the rename was missing.
            return finish(&part, &meta_path, dest, have).await;
        }
        let resuming = status == StatusCode::PARTIAL_CONTENT && have > 0;
        if !status.is_success() || (status == StatusCode::PARTIAL_CONTENT && !resuming) {
            // A stale partial file can make the server refuse the range; drop it.
            let _ = tokio::fs::remove_file(&part).await;
            let _ = tokio::fs::remove_file(&meta_path).await;
            return Err(NetError::Status {
                url: url.to_owned(),
                status,
            });
        }
        let start = if resuming { have } else { 0 };
        let total = resp.content_length().map(|n| n + start);
        let etag = resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let meta = PartMeta {
            url: url.to_owned(),
            etag,
            total,
        };
        let meta_json = serde_json::to_vec(&meta).map_err(|source| NetError::Json {
            url: url.to_owned(),
            source,
        })?;
        tokio::fs::write(&meta_path, meta_json)
            .await
            .map_err(io_err(&meta_path))?;

        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resuming)
            .truncate(!resuming)
            .open(&part)
            .await
            .map_err(io_err(&part))?;
        if resuming {
            tracing::info!(url, from = start, "resuming download");
        }

        let mut done = start;
        progress(DownloadProgress {
            bytes_done: done,
            bytes_total: total,
        });
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            if cancel.is_cancelled() {
                file.flush().await.map_err(io_err(&part))?;
                return Err(NetError::Cancelled);
            }
            let chunk = chunk?;
            file.write_all(&chunk).await.map_err(io_err(&part))?;
            done += chunk.len() as u64;
            progress(DownloadProgress {
                bytes_done: done,
                bytes_total: total,
            });
        }
        file.flush().await.map_err(io_err(&part))?;
        file.sync_all().await.map_err(io_err(&part))?;
        drop(file);
        if let Some(expected) = total
            && done != expected
        {
            return Err(NetError::Incomplete {
                url: url.to_owned(),
                got: done,
                expected,
            });
        }
        finish(&part, &meta_path, dest, done).await
    }
}

async fn finish(part: &Path, meta: &Path, dest: &Path, size: u64) -> Result<u64, NetError> {
    tokio::fs::rename(part, dest).await.map_err(io_err(dest))?;
    let _ = tokio::fs::remove_file(meta).await;
    Ok(size)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// `Retry-After` in seconds (the HTTP-date form is rare enough to ignore).
fn retry_after(resp: &Response) -> Option<Duration> {
    resp.headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(|s| Duration::from_secs(s.min(120)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scryfall_host_policy() {
        let c = ScryfallClient::new(ClientConfig::default()).unwrap();
        assert!(c.check_host("https://api.scryfall.com/bulk-data").is_ok());
        assert!(c.check_host("https://data.scryfall.io/x.json.gz").is_ok());
        assert!(
            c.check_host("https://cards.scryfall.io/small/x.jpg")
                .is_ok()
        );
        assert!(c.check_host("http://data.scryfall.io/x").is_err());
        assert!(c.check_host("https://scryfall.io.evil.example/x").is_err());
        assert!(c.check_host("https://evilscryfall.io/x").is_err());
        assert!(c.check_host("not a url").is_err());
    }
}
