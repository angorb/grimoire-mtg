//! The card database: derived from Scryfall bulk data, rebuilt on every update
//! and swapped in atomically (DATA-04, DATA-05).
//!
//! It is never migrated. Its schema version lives in `PRAGMA user_version`; a
//! file with a different version is treated as absent and rebuilt.

mod builder;
mod lookup;
mod raw;
mod read;
mod schema;
mod store;

pub use builder::{
    BuiltDb, CardDbBuilder, NewCard, NewFace, NewPrinting, NewRuling, NewSet, NewSymbol, TagInput,
};
pub use lookup::{CardDisplay, CardName, NamedCard, PrintingInfo, TaggedCard, image_face_count};
pub use raw::RAW_ENCODING;
pub use read::{CardCounts, CardDb};
pub use schema::CARD_SCHEMA_VERSION;
pub use store::CardStore;
