//! HTTP behavior against a local mock server; never the network (NET-01..03, DATA-01, DATA-02).
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers

use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flate2::Compression;
use flate2::write::GzEncoder;
use grimoire_core::CancelFlag;
use grimoire_db::CardStore;
use grimoire_scryfall::pipeline::{PipelineProgress, Step, install_latest};
use grimoire_scryfall::{ClientConfig, HostPolicy, NetError, ScryfallClient};
use wiremock::matchers::{header, header_exists, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(server: &MockServer) -> ScryfallClient {
    ScryfallClient::new(ClientConfig {
        api_base: server.uri(),
        user_agent: "Grimoire/test (+https://example.invalid)".into(),
        api_min_interval: Duration::from_millis(50),
        base_backoff: Duration::from_millis(10),
        hosts: HostPolicy::Any,
        ..ClientConfig::default()
    })
    .unwrap()
}

fn body(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[tokio::test]
async fn every_request_has_user_agent_and_accept() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/bulk-data"))
        .and(header(
            "user-agent",
            "Grimoire/test (+https://example.invalid)",
        ))
        .and(header("accept", "application/json"))
        .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"data":[]}"#))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/file.bin"))
        .and(header(
            "user-agent",
            "Grimoire/test (+https://example.invalid)",
        ))
        .and(header_exists("accept"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body(10)))
        .expect(1)
        .mount(&server)
        .await;
    let c = client(&server);
    c.api_get("/bulk-data").await.unwrap();
    let tmp = tempfile::tempdir().unwrap();
    c.download(
        &format!("{}/file.bin", server.uri()),
        &tmp.path().join("f"),
        &mut |_| {},
        &CancelFlag::new(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn api_calls_are_spaced_globally() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
        .mount(&server)
        .await;
    let c = client(&server);
    let started = Instant::now();
    let calls = (0..5).map(|_| {
        let c = c.clone();
        tokio::spawn(async move { c.api_get("/x").await.map(|_| Instant::now()) })
    });
    let mut times = Vec::new();
    for call in calls {
        times.push(call.await.unwrap().unwrap());
    }
    // Five calls at 50 ms spacing take at least 200 ms, even when issued at once
    // from different clones of the client.
    assert!(
        started.elapsed() >= Duration::from_millis(200),
        "{:?}",
        started.elapsed()
    );
    times.sort();
    for pair in times.windows(2) {
        assert!(
            pair[1] - pair[0] >= Duration::from_millis(40),
            "{:?}",
            pair[1] - pair[0]
        );
    }
}

#[tokio::test]
async fn retries_429_then_gives_up() {
    let server = MockServer::start().await;
    Mock::given(path("/busy"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(path("/busy"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
        .mount(&server)
        .await;
    Mock::given(path("/always-busy"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;
    let c = client(&server);
    c.api_get("/busy").await.unwrap();
    assert!(matches!(
        c.api_get("/always-busy").await,
        Err(NetError::RateLimited)
    ));
    let hits = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/always-busy")
        .count();
    assert_eq!(hits, 4, "one try plus three retries");
}

#[tokio::test]
async fn client_errors_are_not_retried() {
    let server = MockServer::start().await;
    Mock::given(path("/missing"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    let c = client(&server);
    assert!(matches!(
        c.api_get("/missing").await,
        Err(NetError::Status { .. })
    ));
}

#[tokio::test]
async fn scryfall_policy_refuses_other_hosts() {
    let c = ScryfallClient::new(ClientConfig::default()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let r = c
        .download(
            "https://example.com/evil.json",
            &tmp.path().join("x"),
            &mut |_| {},
            &CancelFlag::new(),
        )
        .await;
    assert!(matches!(r, Err(NetError::HostNotAllowed(_))));
}

#[tokio::test]
async fn download_reports_progress_and_writes_atomically() {
    let server = MockServer::start().await;
    let data = body(300_000);
    Mock::given(path("/big.bin"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(data.clone())
                .insert_header("etag", "\"v1\""),
        )
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("big.bin");
    let mut seen = Vec::new();
    let size = client(&server)
        .download(
            &format!("{}/big.bin", server.uri()),
            &dest,
            &mut |p| seen.push(p),
            &CancelFlag::new(),
        )
        .await
        .unwrap();
    assert_eq!(size, 300_000);
    assert_eq!(std::fs::read(&dest).unwrap(), data);
    let last = seen.last().unwrap();
    assert_eq!(last.bytes_done, 300_000);
    assert_eq!(last.bytes_total, Some(300_000));
    assert!(!tmp.path().join("big.bin.part").exists());
    assert!(!tmp.path().join("big.bin.part.json").exists());
}

fn write_partial(dest: &Path, url: &str, data: &[u8], etag: &str) {
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    std::fs::write(&part, data).unwrap();
    let mut meta = dest.as_os_str().to_owned();
    meta.push(".part.json");
    std::fs::write(
        &meta,
        serde_json::json!({"url": url, "etag": etag, "total": null}).to_string(),
    )
    .unwrap();
}

#[tokio::test]
async fn resumes_with_range_and_if_range() {
    let server = MockServer::start().await;
    let data = body(200_000);
    let half = 80_000;
    Mock::given(path("/resume.bin"))
        .and(header("range", format!("bytes={half}-").as_str()))
        .and(header("if-range", "\"v1\""))
        .respond_with(
            ResponseTemplate::new(206)
                .set_body_bytes(data[half..].to_vec())
                .insert_header(
                    "content-range",
                    format!("bytes {half}-{}/{}", data.len() - 1, data.len()).as_str(),
                )
                .insert_header("etag", "\"v1\""),
        )
        .expect(1)
        .mount(&server)
        .await;
    let url = format!("{}/resume.bin", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("resume.bin");
    write_partial(&dest, &url, &data[..half], "\"v1\"");
    let mut first = None;
    client(&server)
        .download(
            &url,
            &dest,
            &mut |p| {
                first.get_or_insert(p.bytes_done);
            },
            &CancelFlag::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        first,
        Some(half as u64),
        "progress starts where it left off"
    );
    assert_eq!(std::fs::read(&dest).unwrap(), data);
}

#[tokio::test]
async fn restarts_when_the_server_ignores_range() {
    let server = MockServer::start().await;
    let data = body(50_000);
    Mock::given(path("/changed.bin"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(data.clone())
                .insert_header("etag", "\"v2\""),
        )
        .mount(&server)
        .await;
    let url = format!("{}/changed.bin", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("changed.bin");
    write_partial(&dest, &url, b"stale bytes from an older file", "\"v1\"");
    client(&server)
        .download(&url, &dest, &mut |_| {}, &CancelFlag::new())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), data);
}

#[tokio::test]
async fn cancel_keeps_the_partial_file_for_resume() {
    let server = MockServer::start().await;
    let data = body(2_000_000);
    Mock::given(path("/slow.bin"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(data)
                .insert_header("etag", "\"v1\""),
        )
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("slow.bin");
    let cancel = CancelFlag::new();
    let c2 = cancel.clone();
    let r = client(&server)
        .download(
            &format!("{}/slow.bin", server.uri()),
            &dest,
            &mut move |p| {
                if p.bytes_done > 0 {
                    c2.cancel();
                }
            },
            &cancel,
        )
        .await;
    assert!(matches!(r, Err(NetError::Cancelled)));
    assert!(!dest.exists());
    assert!(tmp.path().join("slow.bin.part").exists());
    assert!(tmp.path().join("slow.bin.part.json").exists());
}

// ---------------------------------------------------------------------------
// End to end: first run and an update, against a mock Scryfall.

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

fn jsonl_gz(src: &Path) -> Vec<u8> {
    let values: Vec<serde_json::Value> =
        serde_json::from_slice(&std::fs::read(src).unwrap()).unwrap();
    let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
    for v in values {
        writeln!(enc, "{v}").unwrap();
    }
    enc.finish().unwrap()
}

async fn mock_scryfall(server: &MockServer, stamp: &str, updated_at: &str) {
    let cards = jsonl_gz(&fixture("bulk-sample.json"));
    let rulings = jsonl_gz(&fixture("rulings-sample.json"));
    let index = serde_json::json!({
        "object": "list",
        "data": [
            {"id": "a", "type": "default_cards", "updated_at": updated_at,
             "jsonl_download_uri": format!("{}/files/default-cards-{stamp}.jsonl.gz", server.uri()),
             "compressed_size": cards.len()},
            {"id": "b", "type": "rulings", "updated_at": updated_at,
             "jsonl_download_uri": format!("{}/files/rulings-{stamp}.jsonl.gz", server.uri()),
             "compressed_size": rulings.len()}
        ]
    });
    server.reset().await;
    Mock::given(path("/bulk-data"))
        .respond_with(ResponseTemplate::new(200).set_body_json(index))
        .mount(server)
        .await;
    Mock::given(path(format!("/files/default-cards-{stamp}.jsonl.gz")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(cards))
        .mount(server)
        .await;
    Mock::given(path(format!("/files/rulings-{stamp}.jsonl.gz")))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(rulings))
        .mount(server)
        .await;
    Mock::given(path("/sets"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(std::fs::read(fixture("sets-sample.json")).unwrap()),
        )
        .mount(server)
        .await;
}

#[tokio::test]
async fn first_run_and_update_end_to_end() {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(&tmp.path().join("carddata")).unwrap();
    let bulk = tmp.path().join("bulk");
    let c = client(&server);

    mock_scryfall(&server, "20261219220640", "2026-12-19T22:06:40.019+00:00").await;
    let steps = Arc::new(Mutex::new(Vec::new()));
    let s2 = steps.clone();
    let prov = install_latest(
        &c,
        &store,
        &bulk,
        Arc::new(move |p| {
            if let PipelineProgress::Step(step) = p {
                s2.lock().unwrap().push(step);
            }
        }),
        &CancelFlag::new(),
    )
    .await
    .unwrap();
    assert_eq!(prov.printing_count, 316);
    assert_eq!(prov.ruling_count, 903);
    assert_eq!(prov.updated_at.year(), 2026);
    assert!(prov.rulings_updated_at.is_some());
    assert_eq!(
        *steps.lock().unwrap(),
        vec![
            Step::FetchingIndex,
            Step::DownloadingCards,
            Step::DownloadingRulings,
            Step::FetchingSets,
            Step::Ingesting,
            Step::Finishing
        ]
    );
    let first = store.current_path().unwrap().unwrap();

    // A newer file appears: the update downloads it, swaps, and prunes old files.
    mock_scryfall(&server, "20261220220640", "2026-12-20T22:06:40.000+00:00").await;
    let prov2 = install_latest(&c, &store, &bulk, Arc::new(|_| {}), &CancelFlag::new())
        .await
        .unwrap();
    assert!(prov2.updated_at > prov.updated_at);
    let second = store.current_path().unwrap().unwrap();
    assert_ne!(first, second);
    store.sweep().unwrap();
    assert!(!first.exists());
    let mut names: Vec<String> = std::fs::read_dir(&bulk)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "default-cards-20261220220640.jsonl.gz",
            "rulings-20261220220640.jsonl.gz",
            "sets.json"
        ]
    );
}

#[tokio::test]
async fn failed_update_keeps_existing_data() {
    let server = MockServer::start().await;
    let tmp = tempfile::tempdir().unwrap();
    let store = CardStore::new(&tmp.path().join("carddata")).unwrap();
    let bulk = tmp.path().join("bulk");
    let c = client(&server);
    mock_scryfall(&server, "1", "2026-12-19T22:06:40Z").await;
    install_latest(&c, &store, &bulk, Arc::new(|_| {}), &CancelFlag::new())
        .await
        .unwrap();
    let before = store.current_path().unwrap();

    // The new cards file is corrupt.
    server.reset().await;
    Mock::given(path("/bulk-data"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"data": [
                {"id": "a", "type": "default_cards", "updated_at": "2026-12-21T00:00:00Z",
                 "jsonl_download_uri": format!("{}/files/default-cards-2.jsonl.gz", server.uri())}
            ]})),
        )
        .mount(&server)
        .await;
    Mock::given(path("/files/default-cards-2.jsonl.gz"))
        .respond_with(
            ResponseTemplate::new(200).set_body_bytes(b"{\"object\":\"card\",\"id\":".to_vec()),
        )
        .mount(&server)
        .await;
    Mock::given(path("/sets"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let err = install_latest(&c, &store, &bulk, Arc::new(|_| {}), &CancelFlag::new())
        .await
        .unwrap_err();
    assert!(!err.is_cancel());
    assert_eq!(store.current_path().unwrap(), before);
    assert_eq!(
        store
            .open_current()
            .unwrap()
            .unwrap()
            .counts()
            .unwrap()
            .printings,
        316
    );
}

/// Image/symbol fetches use the download pool, send the User-Agent, return the
/// content type and retry a 503 (NET-01, NET-03).
#[tokio::test]
async fn fetch_bytes_returns_content_type_and_retries() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/img.jpg"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/img.jpg"))
        .and(header(
            "user-agent",
            "Grimoire/test (+https://example.invalid)",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "image/jpeg; charset=binary")
                .set_body_bytes(body(64)),
        )
        .mount(&server)
        .await;
    let c = client(&server);
    let (bytes, content_type) = c
        .fetch_bytes(&format!("{}/img.jpg", server.uri()))
        .await
        .unwrap();
    assert_eq!(bytes, body(64));
    assert_eq!(content_type.as_deref(), Some("image/jpeg"));

    Mock::given(method("GET"))
        .and(path("/missing.jpg"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;
    let err = c
        .fetch_bytes(&format!("{}/missing.jpg", server.uri()))
        .await
        .unwrap_err();
    assert!(matches!(err, NetError::Status { .. }), "{err}");
}

#[tokio::test]
async fn fetch_bytes_refuses_other_hosts_by_default() {
    let c = ScryfallClient::new(ClientConfig::default()).unwrap();
    let err = c
        .fetch_bytes("https://example.com/x.jpg")
        .await
        .unwrap_err();
    assert!(matches!(err, NetError::HostNotAllowed(_)), "{err}");
}
