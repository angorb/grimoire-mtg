//! Compact storage for each printing's raw Scryfall JSON (DATA-04).
//!
//! Records are compressed one by one (so any single record can be read without
//! touching the rest) with raw DEFLATE primed by a preset dictionary of typical
//! Scryfall JSON. The dictionary supplies the shared structure that per-record
//! compression would otherwise miss: about 7× smaller instead of about 3×.
//!
//! Dictionaries are append-only: a database records which one it used in
//! `meta.raw_encoding`, and every dictionary ever shipped stays decodable.

use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};

use crate::DbError;

/// Encoding name stored in `meta.raw_encoding` for databases written by this build.
pub const RAW_ENCODING: &str = "deflate-dict-1";

/// Dictionary 1: real Scryfall card objects, most typical last (max 32 KiB).
const DICTIONARY_1: &[u8] = include_bytes!("raw-dictionary.bin");

fn dictionary(encoding: &str) -> Option<&'static [u8]> {
    match encoding {
        RAW_ENCODING => Some(DICTIONARY_1),
        _ => None,
    }
}

fn codec_err(e: impl std::fmt::Display) -> DbError {
    DbError::RawCodec(e.to_string())
}

/// Reusable compressor.
pub(crate) struct RawEncoder {
    compress: Compress,
    out: Vec<u8>,
}

impl RawEncoder {
    pub(crate) fn new() -> Self {
        RawEncoder {
            compress: Compress::new(Compression::new(6), false),
            out: Vec::with_capacity(16 * 1024),
        }
    }

    /// Compresses one record. The returned slice is valid until the next call.
    pub(crate) fn encode(&mut self, input: &[u8]) -> Result<&[u8], DbError> {
        self.compress.reset();
        self.compress
            .set_dictionary(DICTIONARY_1)
            .map_err(codec_err)?;
        self.out.clear();
        self.out.reserve(input.len() / 2 + 64);
        loop {
            let consumed = usize::try_from(self.compress.total_in()).unwrap_or(usize::MAX);
            let rest = input.get(consumed..).unwrap_or_default();
            match self
                .compress
                .compress_vec(rest, &mut self.out, FlushCompress::Finish)
                .map_err(codec_err)?
            {
                Status::StreamEnd => return Ok(&self.out),
                Status::Ok | Status::BufError => self.out.reserve(self.out.capacity().max(1024)),
            }
        }
    }
}

/// Decompresses one record written with `encoding`.
pub(crate) fn decode(encoding: &str, data: &[u8]) -> Result<String, DbError> {
    if encoding == "json" {
        return String::from_utf8(data.to_vec()).map_err(codec_err);
    }
    let dict = dictionary(encoding)
        .ok_or_else(|| DbError::RawCodec(format!("unknown raw encoding '{encoding}'")))?;
    let mut d = Decompress::new(false);
    d.set_dictionary(dict).map_err(codec_err)?;
    let mut out = Vec::with_capacity(data.len() * 8);
    loop {
        let consumed = usize::try_from(d.total_in()).unwrap_or(usize::MAX);
        let rest = data.get(consumed..).unwrap_or_default();
        match d
            .decompress_vec(rest, &mut out, FlushDecompress::Finish)
            .map_err(codec_err)?
        {
            Status::StreamEnd => break,
            Status::Ok | Status::BufError => {
                if rest.is_empty() && out.len() < out.capacity() {
                    return Err(DbError::RawCodec("truncated raw record".into()));
                }
                out.reserve(out.capacity().max(1024));
            }
        }
    }
    String::from_utf8(out).map_err(codec_err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_shrinks_typical_json() {
        let record = br#"{"object":"card","id":"bd8fa327-dd41-4737-8f19-2cf5eb1f7cdd","oracle_id":"6ad8011d-3471-4369-9d68-b264cc027487","name":"Sol Ring","lang":"en","layout":"normal","mana_cost":"{1}","cmc":1.0,"type_line":"Artifact","oracle_text":"{T}: Add {C}{C}.","colors":[],"color_identity":[],"keywords":[],"legalities":{"standard":"not_legal","commander":"legal"},"games":["paper"],"reserved":false,"set":"cmr","rarity":"uncommon"}"#;
        let mut enc = RawEncoder::new();
        let packed = enc.encode(record).unwrap().to_vec();
        assert!(
            packed.len() * 3 < record.len(),
            "{} vs {}",
            packed.len(),
            record.len()
        );
        assert_eq!(decode(RAW_ENCODING, &packed).unwrap().as_bytes(), record);
        // The encoder is reusable.
        let again = enc.encode(b"{}").unwrap().to_vec();
        assert_eq!(decode(RAW_ENCODING, &again).unwrap(), "{}");
    }

    #[test]
    fn plain_json_and_unknown_encodings() {
        assert_eq!(decode("json", b"{\"a\":1}").unwrap(), "{\"a\":1}");
        assert!(decode("brotli-9", b"x").is_err());
        assert!(decode(RAW_ENCODING, b"\xff\xff").is_err());
    }
}
