//! Card database schema (DATA-04).
//!
//! Colors are 5-bit masks (see `grimoire_core::ColorSet`) so identity checks are
//! one bitwise test. List-valued fields (keywords, finishes…) are JSON arrays.
//! Secondary indexes and the FTS index are built after the bulk load, which is
//! much faster than maintaining them row by row.

/// Bump whenever the schema or the meaning of a column changes; existing card
/// databases are then rebuilt from bulk data.
pub const CARD_SCHEMA_VERSION: i64 = 1;

pub(crate) const CREATE_TABLES: &str = r#"
CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE sets (
    code            TEXT PRIMARY KEY NOT NULL,
    scryfall_id     TEXT,
    name            TEXT NOT NULL,
    set_type        TEXT,
    released_at     TEXT,
    card_count      INTEGER,
    parent_set_code TEXT,
    block           TEXT,
    icon_svg_uri    TEXT,
    digital         INTEGER NOT NULL DEFAULT 0
) STRICT;

-- One row per Oracle card.
CREATE TABLE cards (
    id              INTEGER PRIMARY KEY,
    oracle_id       TEXT NOT NULL UNIQUE,
    name            TEXT NOT NULL,
    layout          TEXT NOT NULL,
    mana_cost       TEXT,
    cmc             REAL NOT NULL,
    type_line       TEXT NOT NULL,
    oracle_text     TEXT,
    colors          INTEGER NOT NULL,
    color_identity  INTEGER NOT NULL,
    color_indicator INTEGER,
    keywords        TEXT NOT NULL,
    produced_mana   TEXT,
    power           TEXT,
    toughness       TEXT,
    loyalty         TEXT,
    defense         TEXT,
    hand_modifier   TEXT,
    life_modifier   TEXT,
    reserved        INTEGER NOT NULL,
    game_changer    INTEGER NOT NULL,
    edhrec_rank     INTEGER
) STRICT;

-- Only legal / restricted / banned rows; no row means not legal.
CREATE TABLE card_legalities (
    card_id INTEGER NOT NULL REFERENCES cards (id),
    format  TEXT NOT NULL,
    status  TEXT NOT NULL,
    PRIMARY KEY (card_id, format)
) STRICT, WITHOUT ROWID;

-- Faces of multi-face cards (split, flip, transform, MDFC, adventure, meld…).
CREATE TABLE faces (
    card_id         INTEGER NOT NULL REFERENCES cards (id),
    face_index      INTEGER NOT NULL,
    name            TEXT NOT NULL,
    mana_cost       TEXT,
    type_line       TEXT,
    oracle_text     TEXT,
    colors          INTEGER,
    color_indicator INTEGER,
    power           TEXT,
    toughness       TEXT,
    loyalty         TEXT,
    defense         TEXT,
    PRIMARY KEY (card_id, face_index)
) STRICT, WITHOUT ROWID;

-- One row per Scryfall card object (printing).
CREATE TABLE printings (
    id               INTEGER PRIMARY KEY,
    scryfall_id      TEXT NOT NULL UNIQUE,
    card_id          INTEGER NOT NULL REFERENCES cards (id),
    set_code         TEXT NOT NULL,
    collector_number TEXT NOT NULL,
    lang             TEXT NOT NULL,
    rarity           TEXT NOT NULL,
    artist           TEXT,
    released_at      TEXT NOT NULL,
    image_status     TEXT,
    -- Compact image URLs (see grimoire_scryfall::images): the version stamp and
    -- the side of each face, e.g. "front,back". NULL when there are no images.
    image_version    TEXT,
    image_sides      TEXT,
    -- Full JSON array of image_uris objects by face, only when the URLs did not
    -- fit the compact template.
    image_uris       TEXT,
    price_usd        REAL,
    price_usd_foil   REAL,
    price_usd_etched REAL,
    finishes         TEXT NOT NULL,
    frame            TEXT,
    frame_effects    TEXT,
    border_color     TEXT,
    promo_types      TEXT,
    security_stamp   TEXT,
    watermark        TEXT,
    full_art         INTEGER NOT NULL,
    textless         INTEGER NOT NULL,
    promo            INTEGER NOT NULL,
    reprint          INTEGER NOT NULL,
    digital          INTEGER NOT NULL,
    oversized        INTEGER NOT NULL,
    variation        INTEGER NOT NULL,
    booster          INTEGER NOT NULL,
    games            TEXT NOT NULL,
    flavor_text      TEXT,
    illustration_id  TEXT,
    printed_name     TEXT,
    arena_id         INTEGER,
    mtgo_id          INTEGER,
    tcgplayer_id     INTEGER,
    cardmarket_id    INTEGER
) STRICT;

-- The full Scryfall JSON of each printing, for fields not modeled yet.
-- `encoding` in meta (`raw_encoding`) says how `data` is stored.
CREATE TABLE printings_raw (
    printing_id INTEGER PRIMARY KEY REFERENCES printings (id),
    data        BLOB NOT NULL
) STRICT;

CREATE TABLE rulings (
    oracle_id    TEXT NOT NULL,
    source       TEXT NOT NULL,
    published_at TEXT NOT NULL,
    comment      TEXT NOT NULL
) STRICT;

-- Contentless FTS5 index over names, type lines and Oracle text. rowid = cards.id.
-- Prefix indexes make type-ahead name search cheap.
CREATE VIRTUAL TABLE card_search USING fts5 (
    name,
    type_line,
    oracle_text,
    content = '',
    tokenize = 'unicode61 remove_diacritics 2',
    prefix = '2 3'
);
"#;

/// Built after the bulk load.
pub(crate) const CREATE_INDEXES: &str = r#"
CREATE INDEX printings_card ON printings (card_id);
CREATE INDEX printings_set ON printings (set_code, collector_number);
CREATE INDEX cards_name ON cards (name COLLATE NOCASE);
CREATE INDEX cards_cmc ON cards (cmc);
CREATE INDEX legalities_format ON card_legalities (format, status, card_id);
CREATE INDEX rulings_oracle ON rulings (oracle_id);

INSERT INTO card_search (rowid, name, type_line, oracle_text)
SELECT c.id,
       c.name,
       c.type_line,
       COALESCE(
           c.oracle_text,
           (SELECT group_concat(f.oracle_text, char(10)) FROM faces f WHERE f.card_id = c.id)
       )
FROM cards c;
INSERT INTO card_search (card_search) VALUES ('optimize');
ANALYZE;
"#;
