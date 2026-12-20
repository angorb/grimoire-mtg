//! Streaming record reader for Scryfall bulk files (DATA-03).
//!
//! Accepts any combination of gzip / plain and JSON array / JSON Lines, and hands
//! each record's raw JSON text to a callback one at a time, so memory use does
//! not grow with the file size.

use std::fmt;
use std::io::{BufRead, BufReader, Read};

use flate2::bufread::MultiGzDecoder;
use serde::de::{self, DeserializeSeed, SeqAccess, Visitor};
use serde_json::value::RawValue;

/// Errors while reading records.
#[derive(Debug, thiserror::Error)]
pub enum RecordError<E: std::error::Error + 'static> {
    #[error("could not read the bulk file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the bulk file is not valid JSON: {0}")]
    Json(#[source] serde_json::Error),
    #[error("the bulk file is neither a JSON array nor JSON Lines")]
    UnknownFormat,
    #[error(transparent)]
    Callback(E),
}

const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// Calls `each` with the raw JSON of every record in `reader`. Returns the
/// number of records read.
pub fn for_each_record<R, E, F>(reader: R, mut each: F) -> Result<u64, RecordError<E>>
where
    R: Read,
    E: std::error::Error + 'static,
    F: FnMut(&str) -> Result<(), E>,
{
    let mut buffered = BufReader::with_capacity(256 * 1024, reader);
    let is_gzip = buffered.fill_buf()?.starts_with(&GZIP_MAGIC);
    if is_gzip {
        let decoder = MultiGzDecoder::new(buffered);
        read_plain(BufReader::with_capacity(256 * 1024, decoder), &mut each)
    } else {
        read_plain(buffered, &mut each)
    }
}

fn read_plain<R, E, F>(mut reader: R, each: &mut F) -> Result<u64, RecordError<E>>
where
    R: BufRead,
    E: std::error::Error + 'static,
    F: FnMut(&str) -> Result<(), E>,
{
    // Skip a UTF-8 BOM and leading whitespace, then decide on the shape.
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok(0);
        }
        if buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
            reader.consume(3);
            continue;
        }
        match buf.iter().position(|b| !b.is_ascii_whitespace()) {
            Some(i) => {
                let first = buf[i];
                reader.consume(i);
                return match first {
                    b'[' => read_array(reader, each),
                    b'{' => read_lines(reader, each),
                    _ => Err(RecordError::UnknownFormat),
                };
            }
            None => {
                let n = buf.len();
                reader.consume(n);
            }
        }
    }
}

fn read_lines<R, E, F>(mut reader: R, each: &mut F) -> Result<u64, RecordError<E>>
where
    R: BufRead,
    E: std::error::Error + 'static,
    F: FnMut(&str) -> Result<(), E>,
{
    let mut line = String::with_capacity(16 * 1024);
    let mut count = 0;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(count);
        }
        let record = line.trim();
        if record.is_empty() {
            continue;
        }
        // Validate before handing on, so a truncated last line is an error,
        // not a silently skipped record.
        if let Err(e) = serde_json::from_str::<&RawValue>(record) {
            return Err(RecordError::Json(e));
        }
        each(record).map_err(RecordError::Callback)?;
        count += 1;
    }
}

fn read_array<R, E, F>(reader: R, each: &mut F) -> Result<u64, RecordError<E>>
where
    R: BufRead,
    E: std::error::Error + 'static,
    F: FnMut(&str) -> Result<(), E>,
{
    let mut de = serde_json::Deserializer::from_reader(reader);
    let mut failure: Option<E> = None;
    let seed = ArraySeed {
        each,
        failure: &mut failure,
    };
    let result = seed.deserialize(&mut de).and_then(|n| de.end().map(|()| n));
    match (result, failure) {
        (_, Some(e)) => Err(RecordError::Callback(e)),
        (Ok(n), None) => Ok(n),
        (Err(e), None) => Err(RecordError::Json(e)),
    }
}

/// Visits a JSON array element by element without collecting it.
struct ArraySeed<'f, F, E> {
    each: &'f mut F,
    failure: &'f mut Option<E>,
}

impl<'de, F, E> DeserializeSeed<'de> for ArraySeed<'_, F, E>
where
    F: FnMut(&str) -> Result<(), E>,
{
    type Value = u64;

    fn deserialize<D: de::Deserializer<'de>>(self, deserializer: D) -> Result<u64, D::Error> {
        deserializer.deserialize_seq(self)
    }
}

impl<'de, F, E> Visitor<'de> for ArraySeed<'_, F, E>
where
    F: FnMut(&str) -> Result<(), E>,
{
    type Value = u64;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON array of Scryfall objects")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<u64, A::Error> {
        let mut count = 0;
        while let Some(raw) = seq.next_element::<Box<RawValue>>()? {
            if let Err(e) = (self.each)(raw.get()) {
                *self.failure = Some(e);
                return Err(de::Error::custom("record callback failed"));
            }
            count += 1;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::convert::Infallible;
    use std::io::Write;

    fn collect(bytes: &[u8]) -> Result<Vec<String>, RecordError<Infallible>> {
        let mut out = Vec::new();
        for_each_record(bytes, |r| {
            out.push(r.to_owned());
            Ok::<_, Infallible>(())
        })?;
        Ok(out)
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut enc = GzEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(bytes).unwrap();
        enc.finish().unwrap()
    }

    const ARRAY: &[u8] = b"\xEF\xBB\xBF \n[ {\"a\":1},\n{\"b\":[2,{\"c\":\"]\"}]} ]\n";
    const LINES: &[u8] = b"{\"a\":1}\n\n{\"b\":[2,{\"c\":\"]\"}]}\n";

    #[test]
    fn reads_array_and_lines_identically() {
        let expected = vec![r#"{"a":1}"#.to_owned(), r#"{"b":[2,{"c":"]"}]}"#.to_owned()];
        assert_eq!(collect(ARRAY).unwrap(), expected);
        assert_eq!(collect(LINES).unwrap(), expected);
        assert_eq!(collect(&gzip(ARRAY)).unwrap(), expected);
        assert_eq!(collect(&gzip(LINES)).unwrap(), expected);
    }

    #[test]
    fn empty_inputs() {
        assert!(collect(b"").unwrap().is_empty());
        assert!(collect(b"[]").unwrap().is_empty());
        assert!(collect(b"  \n ").unwrap().is_empty());
    }

    #[test]
    fn truncated_inputs_are_errors() {
        assert!(matches!(
            collect(b"[{\"a\":1},{\"b\""),
            Err(RecordError::Json(_))
        ));
        assert!(matches!(
            collect(b"{\"a\":1}\n{\"b\""),
            Err(RecordError::Json(_))
        ));
        let gz = gzip(ARRAY);
        assert!(collect(&gz[..gz.len() / 2]).is_err());
    }

    #[test]
    fn trailing_garbage_after_array_is_an_error() {
        assert!(matches!(
            collect(b"[{\"a\":1}] x"),
            Err(RecordError::Json(_))
        ));
    }

    #[test]
    fn unknown_shape() {
        assert!(matches!(
            collect(b"<xml/>"),
            Err(RecordError::UnknownFormat)
        ));
    }

    #[derive(Debug, thiserror::Error)]
    #[error("stop")]
    struct Stop;

    #[test]
    fn callback_errors_stop_reading() {
        let mut seen = 0;
        let r = for_each_record(ARRAY, |_| {
            seen += 1;
            Err::<(), _>(Stop)
        });
        assert!(matches!(r, Err(RecordError::Callback(Stop))));
        assert_eq!(seen, 1);
        seen = 0;
        let r = for_each_record(LINES, |_| {
            seen += 1;
            Err::<(), _>(Stop)
        });
        assert!(matches!(r, Err(RecordError::Callback(Stop))));
        assert_eq!(seen, 1);
    }
}
