//! Card image URLs.
//!
//! Every printing's `image_uris` hold up to a dozen URLs that differ only in a
//! variant path and extension: `https://cards.scryfall.io/<path>/<side>/<a>/<b>/<id>.<ext>?<version>`.
//! Storing them verbatim costs ~1.3 KB per printing (~150 MB for Default Cards),
//! so ingest keeps only the version stamp and the face sides when, and only when,
//! every URL matches this template exactly. Anything else is stored in full, so
//! a change on Scryfall's side costs disk space, never correctness.

use std::collections::BTreeMap;

const HOST: &str = "https://cards.scryfall.io";

/// The image variants Scryfall serves: `(key, path, extension)`.
pub const VARIANTS: [(&str, &str, &str); 12] = [
    ("small", "small", "jpg"),
    ("normal", "normal", "jpg"),
    ("large", "large", "jpg"),
    ("png", "png", "png"),
    ("art_crop", "art_crop", "jpg"),
    ("border_crop", "border_crop", "jpg"),
    ("thumb", "thumb", "webp"),
    ("grid", "grid", "webp"),
    ("display", "display", "webp"),
    ("art", "art", "webp"),
    ("crop", "crop", "webp"),
    ("jpeg", "normal", "jpg"),
];

/// Compact form of one face's image URIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactFace {
    /// `front` or `back`.
    pub side: String,
    /// The cache-busting query string, which changes when Scryfall rescans (IMG-06).
    pub version: String,
}

/// Builds the URL for `variant` (an `image_uris` key such as `normal`).
pub fn url(scryfall_id: &str, side: &str, version: &str, variant: &str) -> Option<String> {
    let (_, path, ext) = VARIANTS.iter().find(|(k, _, _)| *k == variant)?;
    let mut chars = scryfall_id.chars();
    let (a, b) = (chars.next()?, chars.next()?);
    Some(format!(
        "{HOST}/{path}/{side}/{a}/{b}/{scryfall_id}.{ext}?{version}"
    ))
}

/// Returns the compact form if `uris` is exactly the known variant set and every
/// URL matches the template for `scryfall_id`.
pub fn compact_face(scryfall_id: &str, uris: &BTreeMap<String, String>) -> Option<CompactFace> {
    if uris.len() != VARIANTS.len() {
        return None;
    }
    let sample = uris.get("normal")?;
    let (rest, version) = sample.rsplit_once('?')?;
    let side = rest.split('/').nth(4)?;
    if side != "front" && side != "back" {
        return None;
    }
    for (key, _, _) in VARIANTS {
        if uris.get(key)? != &url(scryfall_id, side, version, key)? {
            return None;
        }
    }
    Some(CompactFace {
        side: side.to_owned(),
        version: version.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "d58d578c-a204-431b-bb00-568c2afff4f1";

    fn full(side: &str, version: &str) -> BTreeMap<String, String> {
        VARIANTS
            .iter()
            .map(|(k, _, _)| (k.to_string(), url(ID, side, version, k).unwrap()))
            .collect()
    }

    #[test]
    fn builds_known_urls() {
        assert_eq!(
            url(ID, "front", "1783905260", "jpeg").unwrap(),
            "https://cards.scryfall.io/normal/front/d/5/d58d578c-a204-431b-bb00-568c2afff4f1.jpg?1783905260"
        );
        assert!(url(ID, "front", "1", "hologram").is_none());
    }

    #[test]
    fn compacts_only_exact_matches() {
        let face = compact_face(ID, &full("back", "123")).unwrap();
        assert_eq!(face.side, "back");
        assert_eq!(face.version, "123");

        let mut extra = full("front", "1");
        extra.insert("hologram".into(), "https://x".into());
        assert!(compact_face(ID, &extra).is_none());

        let mut moved = full("front", "1");
        moved.insert(
            "small".into(),
            "https://img.example/small/front/d/5/x.jpg?1".into(),
        );
        assert!(compact_face(ID, &moved).is_none());

        let mut mixed = full("front", "1");
        mixed.insert("png".into(), url(ID, "front", "2", "png").unwrap());
        assert!(compact_face(ID, &mixed).is_none());

        assert!(compact_face("other-id", &full("front", "1")).is_none());
    }
}
