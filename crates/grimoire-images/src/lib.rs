//! On-disk image cache (IMG-01..04). Download, LRU and pinning arrive in M2.

use std::path::PathBuf;

/// Image size as Scryfall names it (IMG-03).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageSize {
    Small,
    Normal,
    Large,
    Png,
    ArtCrop,
}

impl ImageSize {
    fn as_str(self) -> &'static str {
        match self {
            ImageSize::Small => "small",
            ImageSize::Normal => "normal",
            ImageSize::Large => "large",
            ImageSize::Png => "png",
            ImageSize::ArtCrop => "art_crop",
        }
    }
}

/// Cache key: printing ID + size + face (IMG-01).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub printing_id: String,
    pub size: ImageSize,
    pub face: u8,
}

impl ImageKey {
    /// Relative path inside the image cache, sharded by the ID's first two characters.
    pub fn relative_path(&self) -> PathBuf {
        let shard: String = self.printing_id.chars().take(2).collect();
        let ext = if self.size == ImageSize::Png {
            "png"
        } else {
            "jpg"
        };
        PathBuf::from(shard).join(format!(
            "{}-{}-{}.{ext}",
            self.printing_id,
            self.size.as_str(),
            self.face
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_path_is_sharded_and_unique_per_face() {
        let key = ImageKey {
            printing_id: "abcd-1234".into(),
            size: ImageSize::Normal,
            face: 1,
        };
        assert_eq!(
            key.relative_path(),
            PathBuf::from("ab").join("abcd-1234-normal-1.jpg")
        );
    }
}
