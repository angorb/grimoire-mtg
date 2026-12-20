//! Bulk loading a fresh card database.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use grimoire_core::types::{can_be_commander, is_extra, parse_type_line, stat_value};
use grimoire_core::{ColorSet, DataProvenance};
use rusqlite::{Connection, params};

use super::raw::{RAW_ENCODING, RawEncoder};
use super::schema::{CARD_SCHEMA_VERSION, CREATE_INDEXES, CREATE_TABLES};
use crate::DbError;

/// A set row.
#[derive(Debug, Clone, Default)]
pub struct NewSet<'a> {
    pub code: &'a str,
    pub scryfall_id: Option<&'a str>,
    pub name: &'a str,
    pub set_type: Option<&'a str>,
    pub released_at: Option<&'a str>,
    pub card_count: Option<i64>,
    pub parent_set_code: Option<&'a str>,
    pub block: Option<&'a str>,
    pub icon_svg_uri: Option<&'a str>,
    pub digital: bool,
}

/// An Oracle card row, with its legalities.
#[derive(Debug, Clone, Default)]
pub struct NewCard<'a> {
    pub oracle_id: &'a str,
    pub name: &'a str,
    pub layout: &'a str,
    pub mana_cost: Option<&'a str>,
    pub cmc: f64,
    pub type_line: &'a str,
    pub oracle_text: Option<&'a str>,
    pub colors: ColorSet,
    pub color_identity: ColorSet,
    pub color_indicator: Option<ColorSet>,
    /// JSON array.
    pub keywords: &'a str,
    /// JSON array.
    pub produced_mana: Option<&'a str>,
    pub power: Option<&'a str>,
    pub toughness: Option<&'a str>,
    pub loyalty: Option<&'a str>,
    pub defense: Option<&'a str>,
    pub hand_modifier: Option<&'a str>,
    pub life_modifier: Option<&'a str>,
    pub reserved: bool,
    pub game_changer: bool,
    pub edhrec_rank: Option<i64>,
    /// `(format key, status)` pairs as Scryfall names them. `not_legal` entries
    /// are not stored: a missing row means not legal.
    pub legalities: Vec<(&'a str, &'a str)>,
}

/// One face of a multi-face card.
#[derive(Debug, Clone, Default)]
pub struct NewFace<'a> {
    pub name: &'a str,
    pub mana_cost: Option<&'a str>,
    pub type_line: Option<&'a str>,
    pub oracle_text: Option<&'a str>,
    pub colors: Option<ColorSet>,
    pub color_indicator: Option<ColorSet>,
    pub power: Option<&'a str>,
    pub toughness: Option<&'a str>,
    pub loyalty: Option<&'a str>,
    pub defense: Option<&'a str>,
}

/// A printing row.
#[derive(Debug, Clone, Default)]
pub struct NewPrinting<'a> {
    pub scryfall_id: &'a str,
    pub set_code: &'a str,
    pub collector_number: &'a str,
    pub lang: &'a str,
    pub rarity: &'a str,
    pub artist: Option<&'a str>,
    pub released_at: &'a str,
    pub image_status: Option<&'a str>,
    /// Image version stamp, when the URLs are stored compactly.
    pub image_version: Option<&'a str>,
    /// Comma-separated face sides, when the URLs are stored compactly.
    pub image_sides: Option<&'a str>,
    /// Full JSON array of image URI objects by face, when they are not compact.
    pub image_uris: Option<&'a str>,
    pub price_usd: Option<f64>,
    pub price_usd_foil: Option<f64>,
    pub price_usd_etched: Option<f64>,
    /// JSON array.
    pub finishes: &'a str,
    pub frame: Option<&'a str>,
    /// JSON array.
    pub frame_effects: Option<&'a str>,
    pub border_color: Option<&'a str>,
    /// JSON array.
    pub promo_types: Option<&'a str>,
    pub security_stamp: Option<&'a str>,
    pub watermark: Option<&'a str>,
    pub full_art: bool,
    pub textless: bool,
    pub promo: bool,
    pub reprint: bool,
    pub digital: bool,
    pub oversized: bool,
    pub variation: bool,
    pub booster: bool,
    /// JSON array.
    pub games: &'a str,
    pub flavor_text: Option<&'a str>,
    pub illustration_id: Option<&'a str>,
    pub printed_name: Option<&'a str>,
    pub arena_id: Option<i64>,
    pub mtgo_id: Option<i64>,
    pub tcgplayer_id: Option<i64>,
    pub cardmarket_id: Option<i64>,
}

/// A ruling row.
#[derive(Debug, Clone, Default)]
pub struct NewRuling<'a> {
    pub oracle_id: &'a str,
    pub source: &'a str,
    pub published_at: &'a str,
    pub comment: &'a str,
}

/// A symbol from `GET /symbology`, e.g. `{W}` or `{2/U}`.
#[derive(Debug, Clone, Default)]
pub struct NewSymbol<'a> {
    pub symbol: &'a str,
    pub english: Option<&'a str>,
    pub svg_uri: Option<&'a str>,
    pub mana_value: Option<f64>,
    pub colors: ColorSet,
}

/// A finished, closed database file ready to be committed by
/// [`CardStore::commit`](super::CardStore::commit).
#[derive(Debug)]
pub struct BuiltDb {
    pub(crate) path: PathBuf,
    pub provenance: DataProvenance,
}

/// Writes a new card database file. Dropping the builder without calling
/// [`CardDbBuilder::finish`] deletes the partial file.
pub struct CardDbBuilder {
    conn: Option<Connection>,
    path: PathBuf,
    raw: RefCell<RawEncoder>,
    indexed: bool,
}

/// One card as the tagger needs it (SYN-01).
#[derive(Debug, Clone)]
pub struct TagInput {
    pub card_id: i64,
    pub name: String,
    pub layout: String,
    pub type_line: String,
    /// Oracle text of every face.
    pub text: String,
    pub keywords: Vec<String>,
}

impl CardDbBuilder {
    /// Creates a new database at `path` (which must not exist) tuned for bulk
    /// loading. Durability is irrelevant here: a crash just means the file is
    /// discarded and rebuilt, so journaling and syncing are off until `finish`.
    pub fn create(path: &Path) -> Result<Self, DbError> {
        if path.exists() {
            std::fs::remove_file(path).map_err(|source| DbError::Io {
                path: path.to_path_buf(),
                source,
            })?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA page_size = 8192;
             PRAGMA journal_mode = OFF;
             PRAGMA synchronous = OFF;
             PRAGMA locking_mode = EXCLUSIVE;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -65536;",
        )?;
        conn.set_prepared_statement_cache_capacity(32);
        conn.execute_batch(CREATE_TABLES)?;
        conn.execute_batch("BEGIN")?;
        conn.execute(
            "INSERT INTO meta (key, value) VALUES ('raw_encoding', ?1)",
            [RAW_ENCODING],
        )?;
        Ok(CardDbBuilder {
            conn: Some(conn),
            path: path.to_path_buf(),
            raw: RefCell::new(RawEncoder::new()),
            indexed: false,
        })
    }

    /// Builds the indexes and derived columns. `finish` does this if it
    /// hasn't been done; call it first to read `tag_inputs`.
    pub fn build_indexes(&mut self) -> Result<(), DbError> {
        if !self.indexed {
            self.conn()?.execute_batch(CREATE_INDEXES)?;
            self.indexed = true;
        }
        Ok(())
    }

    /// Every card for the tagger, and every type line (cards and faces) for
    /// the list of creature types. Call after `build_indexes`.
    pub fn tag_inputs(&self) -> Result<(Vec<TagInput>, Vec<String>), DbError> {
        let conn = self.conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, name, layout, type_line, COALESCE(all_text, ''), keywords FROM cards",
        )?;
        let cards = stmt
            .query_map([], |r| {
                let keywords: String = r.get(5)?;
                Ok(TagInput {
                    card_id: r.get(0)?,
                    name: r.get(1)?,
                    layout: r.get(2)?,
                    type_line: r.get(3)?,
                    text: r.get(4)?,
                    keywords: serde_json::from_str(&keywords).unwrap_or_default(),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut stmt = conn.prepare(
            "SELECT type_line FROM cards UNION SELECT type_line FROM faces WHERE type_line IS NOT NULL",
        )?;
        let lines = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok((cards, lines))
    }

    /// Stores the tagger's output, the tags' labels and kinds, and the
    /// fingerprint of the rules used.
    pub fn store_tags(
        &self,
        tags: &[(i64, Vec<String>)],
        info: &[(&str, &str, &str)],
        rules: &str,
    ) -> Result<(), DbError> {
        let conn = self.conn()?;
        {
            let mut stmt = conn.prepare(
                "INSERT OR REPLACE INTO tag_info (tag, label, kind) VALUES (?1, ?2, ?3)",
            )?;
            for (tag, label, kind) in info {
                stmt.execute(params![tag, label, kind])?;
            }
        }
        {
            let mut stmt =
                conn.prepare("INSERT OR IGNORE INTO card_tags (card_id, tag) VALUES (?1, ?2)")?;
            for (id, list) in tags {
                for tag in list {
                    stmt.execute(params![id, tag])?;
                }
            }
        }
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS tags_name ON card_tags (tag, card_id); ANALYZE card_tags;",
        )?;
        self.set_meta("tag_rules", rules)
    }

    fn conn(&self) -> Result<&Connection, DbError> {
        self.conn
            .as_ref()
            .ok_or(DbError::Sqlite(rusqlite::Error::InvalidQuery))
    }

    /// Inserts or updates a set. A later insert with more detail (from the
    /// `/sets` list) fills in fields an earlier one (derived from a card) lacked.
    pub fn upsert_set(&self, s: &NewSet<'_>) -> Result<(), DbError> {
        self.conn()?
            .prepare_cached(
                "INSERT INTO sets (code, scryfall_id, name, set_type, released_at, card_count,
                                   parent_set_code, block, icon_svg_uri, digital)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (code) DO UPDATE SET
                     scryfall_id     = COALESCE(excluded.scryfall_id, scryfall_id),
                     name            = excluded.name,
                     set_type        = COALESCE(excluded.set_type, set_type),
                     released_at     = COALESCE(excluded.released_at, released_at),
                     card_count      = COALESCE(excluded.card_count, card_count),
                     parent_set_code = COALESCE(excluded.parent_set_code, parent_set_code),
                     block           = COALESCE(excluded.block, block),
                     icon_svg_uri    = COALESCE(excluded.icon_svg_uri, icon_svg_uri),
                     digital         = excluded.digital",
            )?
            .execute(params![
                s.code,
                s.scryfall_id,
                s.name,
                s.set_type,
                s.released_at,
                s.card_count,
                s.parent_set_code,
                s.block,
                s.icon_svg_uri,
                s.digital,
            ])?;
        Ok(())
    }

    /// Inserts a set only if its code is not present yet.
    pub fn insert_set_if_missing(&self, s: &NewSet<'_>) -> Result<(), DbError> {
        self.conn()?
            .prepare_cached(
                "INSERT OR IGNORE INTO sets (code, scryfall_id, name, set_type, released_at, digital)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                s.code,
                s.scryfall_id,
                s.name,
                s.set_type,
                s.released_at,
                s.digital
            ])?;
        Ok(())
    }

    /// Inserts an Oracle card with its legalities and faces; returns its row id.
    pub fn insert_card(&self, c: &NewCard<'_>, faces: &[NewFace<'_>]) -> Result<i64, DbError> {
        let conn = self.conn()?;
        conn.prepare_cached(
            "INSERT INTO cards (oracle_id, name, layout, mana_cost, cmc, type_line, oracle_text,
                                colors, color_identity, color_indicator, keywords, produced_mana,
                                power, toughness, loyalty, defense, hand_modifier, life_modifier,
                                reserved, game_changer, edhrec_rank, power_num, toughness_num,
                                loyalty_num, is_commander, is_extra)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
        )?
        .execute(params![
            c.oracle_id,
            c.name,
            c.layout,
            c.mana_cost,
            c.cmc,
            c.type_line,
            c.oracle_text,
            c.colors.bits(),
            c.color_identity.bits(),
            c.color_indicator.map(ColorSet::bits),
            c.keywords,
            c.produced_mana,
            c.power,
            c.toughness,
            c.loyalty,
            c.defense,
            c.hand_modifier,
            c.life_modifier,
            c.reserved,
            c.game_changer,
            c.edhrec_rank,
            c.power.and_then(stat_value),
            c.toughness.and_then(stat_value),
            c.loyalty.and_then(stat_value),
            is_commander(c, faces),
            is_extra(c.layout, c.type_line),
        ])?;
        let card_id = conn.last_insert_rowid();

        let mut types = conn.prepare_cached(
            "INSERT OR IGNORE INTO card_types (card_id, kind, name) VALUES (?1, ?2, ?3)",
        )?;
        for (kind, name) in parse_type_line(c.type_line) {
            types.execute(params![card_id, kind.code(), name])?;
        }

        let mut legal = conn.prepare_cached(
            "INSERT OR REPLACE INTO card_legalities (card_id, format, status) VALUES (?1, ?2, ?3)",
        )?;
        // `not_legal` is implied by absence; it is most rows and never needed.
        for (format, status) in c.legalities.iter().filter(|(_, s)| *s != "not_legal") {
            legal.execute(params![card_id, format, status])?;
        }

        let mut face_stmt = conn.prepare_cached(
            "INSERT INTO faces (card_id, face_index, name, mana_cost, type_line, oracle_text,
                                colors, color_indicator, power, toughness, loyalty, defense)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        )?;
        for (index, f) in faces.iter().enumerate() {
            face_stmt.execute(params![
                card_id,
                i64::try_from(index).unwrap_or(i64::MAX),
                f.name,
                f.mana_cost,
                f.type_line,
                f.oracle_text,
                f.colors.map(ColorSet::bits),
                f.color_indicator.map(ColorSet::bits),
                f.power,
                f.toughness,
                f.loyalty,
                f.defense,
            ])?;
        }
        Ok(card_id)
    }

    /// Inserts a printing of `card_id` and its raw JSON (stored compressed); returns
    /// the printing's row id.
    pub fn insert_printing(
        &self,
        card_id: i64,
        p: &NewPrinting<'_>,
        raw: &[u8],
    ) -> Result<i64, DbError> {
        let conn = self.conn()?;
        conn.prepare_cached(
            "INSERT INTO printings (scryfall_id, card_id, set_code, collector_number, lang, rarity,
                                    artist, released_at, image_status, image_version,
                                    image_sides, image_uris, price_usd,
                                    price_usd_foil, price_usd_etched, finishes, frame,
                                    frame_effects, border_color, promo_types, security_stamp,
                                    watermark, full_art, textless, promo, reprint, digital,
                                    oversized, variation, booster, games, flavor_text,
                                    illustration_id, printed_name, arena_id, mtgo_id,
                                    tcgplayer_id, cardmarket_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32,
                     ?33, ?34, ?35, ?36, ?37, ?38)",
        )?
        .execute(params![
            p.scryfall_id,
            card_id,
            p.set_code,
            p.collector_number,
            p.lang,
            p.rarity,
            p.artist,
            p.released_at,
            p.image_status,
            p.image_version,
            p.image_sides,
            p.image_uris,
            p.price_usd,
            p.price_usd_foil,
            p.price_usd_etched,
            p.finishes,
            p.frame,
            p.frame_effects,
            p.border_color,
            p.promo_types,
            p.security_stamp,
            p.watermark,
            p.full_art,
            p.textless,
            p.promo,
            p.reprint,
            p.digital,
            p.oversized,
            p.variation,
            p.booster,
            p.games,
            p.flavor_text,
            p.illustration_id,
            p.printed_name,
            p.arena_id,
            p.mtgo_id,
            p.tcgplayer_id,
            p.cardmarket_id,
        ])?;
        let printing_id = conn.last_insert_rowid();
        let mut encoder = self.raw.borrow_mut();
        let packed = encoder.encode(raw)?;
        conn.prepare_cached("INSERT INTO printings_raw (printing_id, data) VALUES (?1, ?2)")?
            .execute(params![printing_id, packed])?;
        Ok(printing_id)
    }

    /// Inserts a ruling.
    pub fn insert_ruling(&self, r: &NewRuling<'_>) -> Result<(), DbError> {
        self.conn()?
            .prepare_cached(
                "INSERT INTO rulings (oracle_id, source, published_at, comment)
                 VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![r.oracle_id, r.source, r.published_at, r.comment])?;
        Ok(())
    }

    /// Inserts a symbol; a repeated symbol replaces the earlier row.
    pub fn insert_symbol(&self, s: &NewSymbol<'_>) -> Result<(), DbError> {
        self.conn()?
            .prepare_cached(
                "INSERT OR REPLACE INTO symbols (symbol, english, svg_uri, mana_value, colors)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?
            .execute(params![
                s.symbol,
                s.english,
                s.svg_uri,
                s.mana_value,
                s.colors.bits()
            ])?;
        Ok(())
    }

    /// Stores a free-form metadata value.
    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), DbError> {
        self.conn()?
            .prepare_cached("INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)")?
            .execute(params![key, value])?;
        Ok(())
    }

    /// Builds indexes and the FTS index, records provenance (with counts filled
    /// in from the data), commits and closes the file.
    pub fn finish(mut self, mut provenance: DataProvenance) -> Result<BuiltDb, DbError> {
        let conn = self
            .conn
            .take()
            .ok_or(DbError::Sqlite(rusqlite::Error::InvalidQuery))?;
        let indexed = self.indexed;
        let result = (|| {
            if !indexed {
                conn.execute_batch(CREATE_INDEXES)?;
            }
            let count = |table: &str| -> Result<u32, DbError> {
                let n: i64 =
                    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
                Ok(u32::try_from(n).unwrap_or(u32::MAX))
            };
            provenance.card_count = count("cards")?;
            provenance.printing_count = count("printings")?;
            provenance.set_count = count("sets")?;
            provenance.ruling_count = count("rulings")?;
            let json = serde_json::to_string(&provenance).map_err(|source| DbError::BadValue {
                key: "provenance".into(),
                source,
            })?;
            conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('provenance', ?1)",
                [json],
            )?;
            conn.pragma_update(None, "user_version", CARD_SCHEMA_VERSION)?;
            conn.execute_batch("COMMIT")?;
            // Readers open the file read-only; a normal rollback journal from here on.
            conn.execute_batch("PRAGMA journal_mode = DELETE; PRAGMA locking_mode = NORMAL;")?;
            Ok::<_, DbError>(())
        })();
        let closed = conn.close().map_err(|(_, e)| DbError::Sqlite(e));
        match result.and(closed) {
            Ok(()) => Ok(BuiltDb {
                path: std::mem::take(&mut self.path),
                provenance,
            }),
            Err(err) => {
                let _ = std::fs::remove_file(&self.path);
                Err(err)
            }
        }
    }
}

/// Commander eligibility looks at the front face's type and every face's text.
fn is_commander(c: &NewCard<'_>, faces: &[NewFace<'_>]) -> bool {
    let type_line = faces
        .first()
        .and_then(|f| f.type_line)
        .unwrap_or(c.type_line);
    let text_ok = c
        .oracle_text
        .into_iter()
        .chain(faces.iter().filter_map(|f| f.oracle_text))
        .any(|t| t.contains("can be your commander"));
    can_be_commander(type_line, "") || text_ok
}

impl Drop for CardDbBuilder {
    fn drop(&mut self) {
        // Unfinished build (error or cancel): close and discard the partial file.
        if let Some(conn) = self.conn.take() {
            drop(conn);
            if let Err(err) = std::fs::remove_file(&self.path) {
                tracing::warn!(path = %self.path.display(), %err, "could not remove partial card database");
            }
        }
    }
}
