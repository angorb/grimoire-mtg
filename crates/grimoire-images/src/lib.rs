//! On-disk image cache (IMG-01..04, IMG-07).
//!
//! Files live under the cache directory, named by a hash of their key and
//! sharded into 256 folders. A small SQLite index records size, content type,
//! last access and pins, so eviction (least recently used, never pinned) needs
//! no directory scan. Downloading is not done here: callers fetch through the
//! shared Scryfall client and hand the bytes to [`ImageCache::put`].

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension, params};
use time::OffsetDateTime;

mod thumb;
pub use thumb::{THUMB_WIDTH, ThumbError, Thumbnail, make_thumbnail};

/// Card image sizes as Scryfall names them (IMG-03), plus `thumb`: a grid
/// thumbnail made locally from `normal`, never downloaded (M7, NFR-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageSize {
    Small,
    Normal,
    Large,
    Png,
    ArtCrop,
    Thumb,
}

impl ImageSize {
    pub fn as_str(self) -> &'static str {
        match self {
            ImageSize::Small => "small",
            ImageSize::Normal => "normal",
            ImageSize::Large => "large",
            ImageSize::Png => "png",
            ImageSize::ArtCrop => "art_crop",
            ImageSize::Thumb => "thumb",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "small" => ImageSize::Small,
            "normal" => ImageSize::Normal,
            "large" => ImageSize::Large,
            "png" => ImageSize::Png,
            "art_crop" => ImageSize::ArtCrop,
            "thumb" => ImageSize::Thumb,
            _ => return None,
        })
    }
}

/// What an image is: a card face at a size, a mana symbol, or a set symbol.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageKey {
    /// Printing (Scryfall ID) + size + face (IMG-01).
    Card {
        printing_id: String,
        size: ImageSize,
        face: u8,
    },
    /// A symbol from `/symbology`, e.g. `{W/U}` (IMG-07).
    Symbol(String),
    /// A set symbol by set code (IMG-07).
    Set(String),
}

impl ImageKey {
    /// Stable text form used as the cache key and in `grimoire-img://` URLs:
    /// `card/<id>/<size>/<face>`, `symbol/<symbol>`, `set/<code>`.
    pub fn to_path(&self) -> String {
        match self {
            ImageKey::Card {
                printing_id,
                size,
                face,
            } => format!("card/{printing_id}/{}/{face}", size.as_str()),
            ImageKey::Symbol(s) => format!("symbol/{s}"),
            ImageKey::Set(code) => format!("set/{code}"),
        }
    }

    /// Parses the text form (already percent-decoded). Rejects anything that
    /// does not look like a Scryfall ID, symbol or set code.
    pub fn parse(path: &str) -> Option<Self> {
        let path = path.trim_start_matches('/');
        let (kind, rest) = path.split_once('/')?;
        match kind {
            "card" => {
                let mut parts = rest.split('/');
                let id = parts.next()?;
                let size = ImageSize::parse(parts.next()?)?;
                let face: u8 = parts.next()?.parse().ok()?;
                if parts.next().is_some()
                    || id.len() != 36
                    || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
                    || face > 3
                {
                    return None;
                }
                Some(ImageKey::Card {
                    printing_id: id.to_ascii_lowercase(),
                    size,
                    face,
                })
            }
            "symbol" => {
                let inner = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}'));
                let ok = inner.is_some_and(|i| {
                    !i.is_empty()
                        && i.len() <= 12
                        && i.chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '½' | '∞'))
                });
                ok.then(|| ImageKey::Symbol(rest.to_owned()))
            }
            "set" => {
                let ok = !rest.is_empty()
                    && rest.len() <= 8
                    && rest.chars().all(|c| c.is_ascii_alphanumeric());
                ok.then(|| ImageKey::Set(rest.to_ascii_lowercase()))
            }
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> ImageError + '_ {
    move |source| ImageError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// A cached image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedImage {
    pub bytes: Vec<u8>,
    pub content_type: String,
}

/// Cache usage, for the settings screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheUsage {
    pub files: u64,
    pub bytes: u64,
    pub pinned_bytes: u64,
}

/// 64-bit FNV-1a; stable across versions and platforms (file names depend on it).
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn extension(content_type: &str) -> &'static str {
    match content_type {
        "image/png" => "png",
        "image/svg+xml" => "svg",
        "image/webp" => "webp",
        _ => "jpg",
    }
}

fn now() -> i64 {
    i64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}

const INDEX_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS images (
    key          TEXT PRIMARY KEY NOT NULL,
    file         TEXT NOT NULL,
    content_type TEXT NOT NULL,
    size         INTEGER NOT NULL,
    last_access  INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS images_lru ON images (last_access);
CREATE TABLE IF NOT EXISTS pins (
    key   TEXT NOT NULL,
    owner TEXT NOT NULL,
    PRIMARY KEY (key, owner)
) STRICT, WITHOUT ROWID;
";

/// The image cache. Safe to share between threads.
pub struct ImageCache {
    dir: PathBuf,
    index: Mutex<Connection>,
    cap_bytes: AtomicU64,
}

impl ImageCache {
    /// Opens (or creates) a cache in `dir` with a size cap.
    pub fn open(dir: &Path, cap_bytes: u64) -> Result<Self, ImageError> {
        std::fs::create_dir_all(dir).map_err(io_err(dir))?;
        let conn = Connection::open(dir.join("index.sqlite"))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 2000;",
        )?;
        conn.execute_batch(INDEX_SCHEMA)?;
        Ok(ImageCache {
            dir: dir.to_path_buf(),
            index: Mutex::new(conn),
            cap_bytes: AtomicU64::new(cap_bytes),
        })
    }

    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic while holding the lock leaves the index usable (SQLite is
        // transactional), so recover the guard instead of failing forever.
        self.index.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn file_name(key: &str, content_type: &str) -> String {
        let hash = format!("{:016x}", fnv1a(key));
        format!("{}/{hash}.{}", &hash[..2], extension(content_type))
    }

    /// Returns a cached image and marks it recently used.
    pub fn get(&self, key: &ImageKey) -> Result<Option<CachedImage>, ImageError> {
        let key = key.to_path();
        let row: Option<(String, String)> = {
            let conn = self.conn();
            let row = conn
                .query_row(
                    "SELECT file, content_type FROM images WHERE key = ?1",
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if row.is_some() {
                conn.execute(
                    "UPDATE images SET last_access = ?2 WHERE key = ?1",
                    params![key, now()],
                )?;
            }
            row
        };
        let Some((file, content_type)) = row else {
            return Ok(None);
        };
        let path = self.dir.join(&file);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(CachedImage {
                bytes,
                content_type,
            })),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Deleted behind our back: forget it.
                self.conn()
                    .execute("DELETE FROM images WHERE key = ?1", [&key])?;
                Ok(None)
            }
            Err(err) => Err(io_err(&path)(err)),
        }
    }

    /// Stores an image (written to a temporary file and renamed, so readers
    /// never see a partial file), then evicts down to the cap.
    pub fn put(&self, key: &ImageKey, bytes: &[u8], content_type: &str) -> Result<(), ImageError> {
        let key = key.to_path();
        let file = Self::file_name(&key, content_type);
        let path = self.dir.join(&file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        let tmp = path.with_extension(format!("{}.tmp", fnv1a(&format!("{key}{}", now()))));
        std::fs::write(&tmp, bytes).map_err(io_err(&tmp))?;
        std::fs::rename(&tmp, &path).map_err(io_err(&path))?;
        self.conn().execute(
            "INSERT INTO images (key, file, content_type, size, last_access)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (key) DO UPDATE SET file = excluded.file,
                 content_type = excluded.content_type, size = excluded.size,
                 last_access = excluded.last_access",
            params![
                key,
                file,
                content_type,
                i64::try_from(bytes.len()).unwrap_or(i64::MAX),
                now()
            ],
        )?;
        self.evict()?;
        Ok(())
    }

    /// Removes least recently used, unpinned images until the cache is under
    /// its cap (IMG-02). Returns how many were removed.
    pub fn evict(&self) -> Result<usize, ImageError> {
        let cap = i64::try_from(self.cap_bytes.load(Ordering::Relaxed)).unwrap_or(i64::MAX);
        let victims: Vec<(String, String, i64)> = {
            let conn = self.conn();
            let total: i64 =
                conn.query_row("SELECT COALESCE(SUM(size), 0) FROM images", [], |r| {
                    r.get(0)
                })?;
            if total <= cap {
                return Ok(0);
            }
            let mut over = total - cap;
            let mut stmt = conn.prepare(
                "SELECT key, file, size FROM images
                 WHERE key NOT IN (SELECT key FROM pins)
                 ORDER BY last_access, key",
            )?;
            let mut rows = stmt.query([])?;
            let mut out = Vec::new();
            while over > 0 {
                let Some(r) = rows.next()? else { break };
                let size: i64 = r.get(2)?;
                out.push((r.get(0)?, r.get(1)?, size));
                over -= size;
            }
            out
        };
        for (key, file, _) in &victims {
            let path = self.dir.join(file);
            if let Err(err) = std::fs::remove_file(&path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %path.display(), %err, "could not evict cached image");
                continue;
            }
            self.conn()
                .execute("DELETE FROM images WHERE key = ?1", [key])?;
        }
        Ok(victims.len())
    }

    /// Changes the cap and evicts if needed.
    pub fn set_cap(&self, cap_bytes: u64) -> Result<(), ImageError> {
        self.cap_bytes.store(cap_bytes, Ordering::Relaxed);
        self.evict().map(|_| ())
    }

    /// Pins images for an owner (e.g. a deck) so they are never evicted (IMG-04).
    /// Replaces the owner's previous pins.
    pub fn set_pins(&self, owner: &str, keys: &[ImageKey]) -> Result<(), ImageError> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM pins WHERE owner = ?1", [owner])?;
        {
            let mut stmt = tx.prepare("INSERT OR IGNORE INTO pins (key, owner) VALUES (?1, ?2)")?;
            for key in keys {
                stmt.execute(params![key.to_path(), owner])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Drops all of an owner's pins.
    pub fn clear_pins(&self, owner: &str) -> Result<(), ImageError> {
        self.set_pins(owner, &[])
    }

    pub fn usage(&self) -> Result<CacheUsage, ImageError> {
        let conn = self.conn();
        let (files, bytes): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM images",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let pinned: i64 = conn.query_row(
            "SELECT COALESCE(SUM(size), 0) FROM images WHERE key IN (SELECT key FROM pins)",
            [],
            |r| r.get(0),
        )?;
        let u = |v: i64| u64::try_from(v).unwrap_or(0);
        Ok(CacheUsage {
            files: u(files),
            bytes: u(bytes),
            pinned_bytes: u(pinned),
        })
    }

    /// Deletes every unpinned image.
    pub fn clear(&self) -> Result<(), ImageError> {
        let cap = self.cap_bytes.swap(0, Ordering::Relaxed);
        let result = self.evict();
        self.cap_bytes.store(cap, Ordering::Relaxed);
        result.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0000579f-7b35-4ed3-b44c-db2a538066fe";

    fn card(id_suffix: u8, size: ImageSize) -> ImageKey {
        ImageKey::Card {
            printing_id: format!("{}{id_suffix:02x}", &ID[..34]),
            size,
            face: 0,
        }
    }

    #[test]
    fn keys_round_trip() {
        for key in [
            ImageKey::Card {
                printing_id: ID.into(),
                size: ImageSize::Normal,
                face: 1,
            },
            ImageKey::Card {
                printing_id: ID.into(),
                size: ImageSize::Thumb,
                face: 0,
            },
            ImageKey::Symbol("{W/U}".into()),
            ImageKey::Symbol("{½}".into()),
            ImageKey::Set("mh3".into()),
        ] {
            assert_eq!(
                ImageKey::parse(&key.to_path()),
                Some(key.clone()),
                "{key:?}"
            );
        }
        assert_eq!(
            ImageKey::parse(&format!("/card/{ID}/small/0")),
            Some(ImageKey::Card {
                printing_id: ID.into(),
                size: ImageSize::Small,
                face: 0
            })
        );
    }

    #[test]
    fn rejects_bad_keys() {
        for bad in [
            "",
            "card",
            "card/../../etc/passwd/normal/0",
            &format!("card/{ID}/huge/0"),
            &format!("card/{ID}/normal/9"),
            &format!("card/{ID}/normal/0/extra"),
            "symbol/W",
            "symbol/{../../x}/{}",
            "set/../x",
            "set/",
            "other/x",
        ] {
            assert_eq!(ImageKey::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn put_get_and_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 1 << 20).unwrap();
        let key = card(1, ImageSize::Normal);
        assert_eq!(cache.get(&key).unwrap(), None);
        cache.put(&key, b"jpeg bytes", "image/jpeg").unwrap();
        let got = cache.get(&key).unwrap().unwrap();
        assert_eq!(got.bytes, b"jpeg bytes");
        assert_eq!(got.content_type, "image/jpeg");
        cache.put(&key, b"newer", "image/jpeg").unwrap();
        assert_eq!(cache.get(&key).unwrap().unwrap().bytes, b"newer");
        assert_eq!(cache.usage().unwrap().files, 1);
        // Survives reopening.
        drop(cache);
        let cache = ImageCache::open(dir.path(), 1 << 20).unwrap();
        assert_eq!(cache.get(&key).unwrap().unwrap().bytes, b"newer");
    }

    #[test]
    fn evicts_least_recently_used_first() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 30).unwrap();
        let (a, b, c) = (
            card(1, ImageSize::Small),
            card(2, ImageSize::Small),
            card(3, ImageSize::Small),
        );
        cache.put(&a, &[0; 10], "image/jpeg").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        cache.put(&b, &[0; 10], "image/jpeg").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        cache.get(&a).unwrap(); // a is now newer than b
        std::thread::sleep(std::time::Duration::from_millis(3));
        cache.put(&c, &[0; 15], "image/jpeg").unwrap(); // 35 > 30: evict b
        assert!(cache.get(&a).unwrap().is_some());
        assert!(cache.get(&b).unwrap().is_none());
        assert!(cache.get(&c).unwrap().is_some());
        assert!(cache.usage().unwrap().bytes <= 30);
    }

    #[test]
    fn pinned_images_are_never_evicted() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 25).unwrap();
        let (a, b, c) = (
            card(1, ImageSize::Small),
            card(2, ImageSize::Small),
            card(3, ImageSize::Small),
        );
        cache.put(&a, &[0; 10], "image/jpeg").unwrap();
        cache.set_pins("deck-1", std::slice::from_ref(&a)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        cache.put(&b, &[0; 10], "image/jpeg").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        cache.put(&c, &[0; 10], "image/jpeg").unwrap();
        assert!(cache.get(&a).unwrap().is_some(), "pinned");
        assert!(cache.get(&b).unwrap().is_none(), "oldest unpinned");
        assert_eq!(cache.usage().unwrap().pinned_bytes, 10);
        cache.clear().unwrap();
        assert!(cache.get(&a).unwrap().is_some());
        assert!(cache.get(&c).unwrap().is_none());
        cache.clear_pins("deck-1").unwrap();
        cache.clear().unwrap();
        assert_eq!(cache.usage().unwrap().files, 0);
    }

    #[test]
    fn lowering_the_cap_evicts() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 100).unwrap();
        for i in 0..5 {
            cache
                .put(&card(i, ImageSize::Small), &[0; 10], "image/jpeg")
                .unwrap();
        }
        cache.set_cap(20).unwrap();
        assert!(cache.usage().unwrap().bytes <= 20);
    }

    #[test]
    fn missing_files_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let cache = ImageCache::open(dir.path(), 100).unwrap();
        let key = ImageKey::Set("mh3".into());
        cache.put(&key, b"<svg/>", "image/svg+xml").unwrap();
        let file = dir
            .path()
            .join(ImageCache::file_name(&key.to_path(), "image/svg+xml"));
        assert!(file.ends_with(file.file_name().unwrap()));
        assert_eq!(file.extension().unwrap(), "svg");
        std::fs::remove_file(&file).unwrap();
        assert_eq!(cache.get(&key).unwrap(), None);
        assert_eq!(cache.usage().unwrap().files, 0);
    }

    #[test]
    fn hash_is_stable() {
        // File names must not change between versions.
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), 0xaf63_dc4c_8601_ec8c);
    }
}
