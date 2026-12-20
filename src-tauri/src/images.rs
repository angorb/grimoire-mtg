//! `gimg://` protocol: card images and symbols from the local cache, downloaded
//! through the shared Scryfall client on a miss (IMG-01..03, IMG-07, IMG-08).
//!
//! URLs are `gimg://localhost/<key>` (`http://gimg.localhost/<key>` on Windows),
//! with `<key>` as `grimoire_images::ImageKey::to_path` writes it and
//! percent-encoded. Images are served exactly as Scryfall sends them (IMG-08).
//! Any failure is a 404, and the UI shows its text placeholder (NET-05).

use std::borrow::Cow;

use grimoire_images::{CachedImage, ImageCache, ImageKey};
use tauri::http::{Response, StatusCode, header};
use tauri::{AppHandle, Manager, UriSchemeResponder};

use crate::state::AppState;

pub const SCHEME: &str = "gimg";

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = s.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn respond(responder: UriSchemeResponder, status: StatusCode, image: Option<CachedImage>) {
    let builder = Response::builder()
        .status(status)
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    let response = match image {
        Some(img) => builder
            .header(header::CONTENT_TYPE, img.content_type)
            // Keys include the printing; a rescan (IMG-06) is a new download
            // after a cache clear, so a long browser cache is safe.
            .header(header::CACHE_CONTROL, "max-age=604800, immutable")
            .body(img.bytes),
        None => builder.body(Vec::new()),
    };
    match response {
        Ok(r) => responder.respond(r),
        Err(err) => tracing::warn!(%err, "could not build image response"),
    }
}

/// Where to download a key from, using the open card database.
fn source_url(state: &AppState, key: &ImageKey) -> Option<String> {
    let guard = state.card_db.lock().ok()?;
    let db = guard.as_ref()?;
    let found = match key {
        ImageKey::Card {
            printing_id,
            size,
            face,
        } => grimoire_scryfall::images::printing_url(
            db,
            printing_id,
            size.as_str(),
            usize::from(*face),
        ),
        ImageKey::Symbol(symbol) => grimoire_scryfall::images::symbol_url(db, symbol),
        ImageKey::Set(code) => grimoire_scryfall::images::set_icon_url(db, code),
    };
    found
        .map_err(|err| tracing::warn!(%err, ?key, "image URL lookup failed"))
        .ok()
        .flatten()
}

fn guess_content_type(key: &ImageKey, url: &str) -> &'static str {
    match key {
        ImageKey::Symbol(_) | ImageKey::Set(_) => "image/svg+xml",
        ImageKey::Card { .. } if url.contains(".png") => "image/png",
        ImageKey::Card { .. } => "image/jpeg",
    }
}

async fn load(app: &AppHandle, key: &ImageKey) -> Option<CachedImage> {
    let state = app.state::<AppState>();
    let cache: &ImageCache = &state.images;
    match cache.get(key) {
        Ok(Some(hit)) => return Some(hit),
        Ok(None) => {}
        Err(err) => tracing::warn!(%err, "image cache read failed"),
    }
    let url = source_url(&state, key)?;
    let (bytes, content_type) = match state.client.fetch_bytes(&url).await {
        Ok(v) => v,
        Err(err) => {
            tracing::debug!(%err, %url, "image download failed");
            return None;
        }
    };
    let content_type = content_type
        .filter(|t| t.starts_with("image/"))
        .unwrap_or_else(|| guess_content_type(key, &url).to_owned());
    if let Err(err) = cache.put(key, &bytes, &content_type) {
        tracing::warn!(%err, "could not cache image");
    }
    Some(CachedImage {
        bytes,
        content_type,
    })
}

/// The protocol handler registered with Tauri.
pub fn handle(app: AppHandle, path: Cow<'_, str>, responder: UriSchemeResponder) {
    let key = percent_decode(&path).and_then(|p| ImageKey::parse(&p));
    let Some(key) = key else {
        respond(responder, StatusCode::BAD_REQUEST, None);
        return;
    };
    tauri::async_runtime::spawn(async move {
        match load(&app, &key).await {
            Some(img) => respond(responder, StatusCode::OK, Some(img)),
            None => respond(responder, StatusCode::NOT_FOUND, None),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_paths_from_the_webview() {
        assert_eq!(
            percent_decode("/symbol%2F%7BW%2FU%7D").as_deref(),
            Some("/symbol/{W/U}")
        );
        assert_eq!(percent_decode("/set/mh3").as_deref(), Some("/set/mh3"));
        assert_eq!(percent_decode("%C2%BD").as_deref(), Some("½"));
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%2"), None);
    }
}
