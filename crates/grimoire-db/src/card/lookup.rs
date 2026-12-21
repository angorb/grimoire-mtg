//! Card lookups for decks: the facts deck rules need, printings, and finding a
//! card by the name someone typed (DECK-04, DECK-07, DECK-08).

use grimoire_core::deck::{CardFacts, CardMap};
use grimoire_core::types::normalize_name;
use grimoire_core::{ColorSet, Format, Legality};
use rusqlite::{OptionalExtension, Row, params};

use std::collections::HashMap;

use super::CardDb;
use crate::DbError;

/// Number of image faces from a printing's stored image columns.
pub fn image_face_count(version: Option<&str>, sides: Option<&str>, uris_json: Option<&str>) -> u8 {
    let n = match (version, sides, uris_json) {
        (Some(_), Some(sides), _) => sides.split(',').count(),
        (_, _, Some(json)) => json.matches("\"normal\"").count().max(1),
        _ => 0,
    };
    u8::try_from(n).unwrap_or(u8::MAX)
}

/// One printing of a card, for display and the printing picker.
#[derive(Debug, Clone, PartialEq)]
pub struct PrintingInfo {
    pub printing_id: String,
    pub oracle_id: String,
    pub set_code: String,
    pub set_name: String,
    pub collector_number: String,
    pub rarity: String,
    pub released_at: String,
    /// Nonfoil, else foil, else etched.
    pub price_usd: Option<f64>,
    pub image_faces: u8,
    /// The card's ID on Magic: The Gathering Online, when it has one.
    pub mtgo_id: Option<i64>,
}

/// The card-level fields the deck view shows.
#[derive(Debug, Clone, PartialEq)]
pub struct CardDisplay {
    pub name: String,
    pub mana_cost: Option<String>,
    pub cmc: f64,
    pub type_line: String,
    pub oracle_text: String,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub layout: String,
    pub colors: ColorSet,
    pub identity: ColorSet,
}

/// A card found by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCard {
    pub oracle_id: String,
    pub name: String,
}

/// A name a card can be found by: its own name or one of its face names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardName {
    pub oracle_id: String,
    /// The card's full name.
    pub card_name: String,
    /// The name to match: the card's name or a face name.
    pub name: String,
    pub is_face: bool,
    /// Tokens, emblems and other cards that aren't played in decks.
    pub is_extra: bool,
}

const PRINTING_COLUMNS: &str = "p.scryfall_id, c.oracle_id, p.set_code, IFNULL(s.name, ''),
    p.collector_number, p.rarity, p.released_at,
    COALESCE(p.price_usd, p.price_usd_foil, p.price_usd_etched),
    p.image_version, p.image_sides, p.image_uris, p.mtgo_id";

const PRINTING_FROM: &str = "printings p JOIN cards c ON c.id = p.card_id
    LEFT JOIN sets s ON s.code = p.set_code";

fn printing_row(r: &Row<'_>) -> rusqlite::Result<PrintingInfo> {
    let version: Option<String> = r.get(8)?;
    let sides: Option<String> = r.get(9)?;
    let uris: Option<String> = r.get(10)?;
    Ok(PrintingInfo {
        printing_id: r.get(0)?,
        oracle_id: r.get(1)?,
        set_code: r.get(2)?,
        set_name: r.get(3)?,
        collector_number: r.get(4)?,
        rarity: r.get(5)?,
        released_at: r.get(6)?,
        price_usd: r.get(7)?,
        image_faces: image_face_count(version.as_deref(), sides.as_deref(), uris.as_deref()),
        mtgo_id: r.get(11)?,
    })
}

fn json_list(s: Option<String>) -> Vec<String> {
    s.and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn color_bits(bits: i64) -> ColorSet {
    ColorSet::from_bits(u8::try_from(bits).unwrap_or(0))
}

/// A card found by tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaggedCard {
    pub oracle_id: String,
    pub name: String,
    pub edhrec_rank: Option<u32>,
    pub tags: Vec<String>,
}

impl CardDb {
    /// Facts for each Oracle id found; missing ids are left out.
    pub fn card_facts<'a>(
        &self,
        oracle_ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<CardMap, DbError> {
        let mut card_stmt = self.conn().prepare_cached(
            "SELECT id, oracle_id, name, type_line, COALESCE(all_text, oracle_text, ''),
                    IFNULL(mana_cost, ''), cmc, color_identity, keywords, produced_mana
             FROM cards WHERE oracle_id = ?1",
        )?;
        let mut legal_stmt = self
            .conn()
            .prepare_cached("SELECT format, status FROM card_legalities WHERE card_id = ?1")?;
        let mut out = CardMap::new();
        for oracle_id in oracle_ids {
            let row = card_stmt
                .query_row([oracle_id], |r| {
                    let produced = json_list(r.get(9)?);
                    let facts = CardFacts {
                        oracle_id: r.get(1)?,
                        name: r.get(2)?,
                        type_line: r.get(3)?,
                        oracle_text: r.get(4)?,
                        mana_cost: r.get(5)?,
                        cmc: r.get(6)?,
                        identity: color_bits(r.get(7)?),
                        keywords: json_list(r.get(8)?),
                        produces: ColorSet::from_letters_lossy(produced.iter().map(String::as_str)),
                        produces_colorless: produced.iter().any(|m| m == "C"),
                        legalities: Default::default(),
                    };
                    Ok((r.get::<_, i64>(0)?, facts))
                })
                .optional()?;
            let Some((card_id, mut facts)) = row else {
                continue;
            };
            let rows = legal_stmt.query_map([card_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (format, status) = row?;
                if let (Some(f), Some(l)) = (
                    Format::from_scryfall_key(&format),
                    Legality::from_scryfall(&status),
                ) {
                    facts.legalities.insert(f, l);
                }
            }
            out.insert(facts.oracle_id.clone(), facts);
        }
        Ok(out)
    }

    /// Display fields of a card.
    pub fn card_display(&self, oracle_id: &str) -> Result<Option<CardDisplay>, DbError> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT name, mana_cost, cmc, type_line, COALESCE(all_text, oracle_text, ''),
                    power, toughness, loyalty, layout, colors, color_identity
             FROM cards WHERE oracle_id = ?1",
        )?;
        Ok(stmt
            .query_row([oracle_id], |r| {
                Ok(CardDisplay {
                    name: r.get(0)?,
                    mana_cost: r.get(1)?,
                    cmc: r.get(2)?,
                    type_line: r.get(3)?,
                    oracle_text: r.get(4)?,
                    power: r.get(5)?,
                    toughness: r.get(6)?,
                    loyalty: r.get(7)?,
                    layout: r.get(8)?,
                    colors: color_bits(r.get(9)?),
                    identity: color_bits(r.get(10)?),
                })
            })
            .optional()?)
    }

    /// The printing to show for a deck entry: the chosen one if it is a
    /// printing of this card, otherwise the card's default printing.
    pub fn entry_printing(
        &self,
        oracle_id: &str,
        chosen: Option<&str>,
    ) -> Result<Option<PrintingInfo>, DbError> {
        if let Some(id) = chosen {
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM}
                 WHERE p.scryfall_id = ?1 AND c.oracle_id = ?2"
            ))?;
            if let Some(p) = stmt
                .query_row(params![id, oracle_id], printing_row)
                .optional()?
            {
                return Ok(Some(p));
            }
        }
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM}
             WHERE c.oracle_id = ?1 ORDER BY p.pref LIMIT 1"
        ))?;
        Ok(stmt.query_row([oracle_id], printing_row).optional()?)
    }

    /// The USD price of one copy in a finish (LIB-02, LIB-08): the given
    /// printing, or the card's default printing when there is none. Falls back
    /// to whichever price the printing has when there is none for the finish.
    pub fn finish_price(
        &self,
        oracle_id: &str,
        printing_id: Option<&str>,
        finish: grimoire_core::library::Finish,
    ) -> Result<Option<f64>, DbError> {
        use grimoire_core::library::Finish;
        let column = match finish {
            Finish::Nonfoil => "p.price_usd",
            Finish::Foil => "p.price_usd_foil",
            Finish::Etched => "p.price_usd_etched",
        };
        let price =
            format!("COALESCE({column}, p.price_usd, p.price_usd_foil, p.price_usd_etched)");
        if let Some(id) = printing_id {
            let mut stmt = self.conn().prepare_cached(&format!(
                "SELECT {price} FROM printings p JOIN cards c ON c.id = p.card_id
                 WHERE p.scryfall_id = ?1 AND c.oracle_id = ?2"
            ))?;
            if let Some(found) = stmt
                .query_row(params![id, oracle_id], |r| r.get::<_, Option<f64>>(0))
                .optional()?
            {
                return Ok(found);
            }
        }
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {price} FROM printings p JOIN cards c ON c.id = p.card_id
             WHERE c.oracle_id = ?1 ORDER BY p.pref LIMIT 1"
        ))?;
        Ok(stmt
            .query_row([oracle_id], |r| r.get::<_, Option<f64>>(0))
            .optional()?
            .flatten())
    }

    /// Every English printing of a card, newest first (printing picker).
    pub fn printings_of(&self, oracle_id: &str) -> Result<Vec<PrintingInfo>, DbError> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM}
             WHERE c.oracle_id = ?1 AND p.lang = 'en'
             ORDER BY p.released_at DESC, p.set_code, length(p.collector_number), p.collector_number"
        ))?;
        let rows = stmt.query_map([oracle_id], printing_row)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The printing with this Scryfall ID.
    pub fn printing_by_id(&self, scryfall_id: &str) -> Result<Option<PrintingInfo>, DbError> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM} WHERE p.scryfall_id = lower(?1)"
        ))?;
        Ok(stmt.query_row([scryfall_id], printing_row).optional()?)
    }

    /// The printings with these MTGO IDs, in one pass over the printings
    /// (there is no index on MTGO IDs).
    pub fn printings_by_mtgo_ids(
        &self,
        ids: &[i64],
    ) -> Result<std::collections::HashMap<i64, PrintingInfo>, DbError> {
        let mut found = std::collections::HashMap::new();
        if ids.is_empty() {
            return Ok(found);
        }
        let list = ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
        let mut stmt = self.conn().prepare(&format!(
            "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM} WHERE p.mtgo_id IN ({list})"
        ))?;
        let rows = stmt.query_map([], printing_row)?;
        for p in rows {
            let p = p?;
            if let Some(id) = p.mtgo_id {
                found.entry(id).or_insert(p);
            }
        }
        Ok(found)
    }

    /// The name of the card with this Oracle ID.
    pub fn card_name(&self, oracle_id: &str) -> Result<Option<String>, DbError> {
        let mut stmt = self
            .conn()
            .prepare_cached("SELECT name FROM cards WHERE oracle_id = ?1")?;
        Ok(stmt.query_row([oracle_id], |r| r.get(0)).optional()?)
    }

    /// Tags of each of these cards that has any (SYN-01).
    pub fn tags_for<'a>(
        &self,
        oracle_ids: impl IntoIterator<Item = &'a str>,
    ) -> Result<HashMap<String, Vec<String>>, DbError> {
        let mut out = HashMap::new();
        for id in oracle_ids {
            if out.contains_key(id) {
                continue;
            }
            let tags = self.card_tags(id)?;
            if !tags.is_empty() {
                out.insert(id.to_owned(), tags);
            }
        }
        Ok(out)
    }

    /// Cards with any of `tags`, for synergy suggestions (SYN-03): never
    /// tokens or art cards; within `identity` and legal in `format` when given.
    pub fn tagged_cards(
        &self,
        tags: &[String],
        identity: Option<ColorSet>,
        format: Option<Format>,
    ) -> Result<Vec<TaggedCard>, DbError> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; tags.len()].join(", ");
        let mut sql = format!(
            "SELECT c.oracle_id, c.name, c.edhrec_rank,
                    (SELECT group_concat(t.tag, char(31)) FROM card_tags t WHERE t.card_id = c.id)
             FROM cards c
             WHERE c.is_extra = 0
               AND EXISTS (SELECT 1 FROM card_tags g WHERE g.card_id = c.id AND g.tag IN ({marks}))"
        );
        let mut args: Vec<rusqlite::types::Value> = tags.iter().map(|t| t.clone().into()).collect();
        if let Some(identity) = identity {
            sql.push_str(" AND (c.color_identity & ?) = 0");
            args.push(i64::from(!identity.bits() & 0x1f).into());
        }
        if let Some(format) = format {
            sql.push_str(
                " AND EXISTS (SELECT 1 FROM card_legalities l WHERE l.card_id = c.id
                   AND l.format = ? AND l.status IN ('legal', 'restricted'))",
            );
            args.push(format.scryfall_key().to_owned().into());
        }
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            let tags: Option<String> = r.get(3)?;
            Ok(TaggedCard {
                oracle_id: r.get(0)?,
                name: r.get(1)?,
                edhrec_rank: r
                    .get::<_, Option<i64>>(2)?
                    .and_then(|n| u32::try_from(n).ok()),
                tags: tags
                    .map(|t| t.split('\u{1f}').map(str::to_owned).collect())
                    .unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// A card's mechanic tags (SYN-01), sorted.
    pub fn card_tags(&self, oracle_id: &str) -> Result<Vec<String>, DbError> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT t.tag FROM card_tags t JOIN cards c ON c.id = t.card_id
             WHERE c.oracle_id = ?1 ORDER BY t.tag",
        )?;
        let rows = stmt.query_map([oracle_id], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every card name and face name, for loose and fuzzy name matching
    /// during import (IO-08).
    pub fn card_names(&self) -> Result<Vec<CardName>, DbError> {
        let mut stmt = self.conn().prepare(
            "SELECT c.oracle_id, c.name, c.name, 0, c.is_extra FROM cards c
             UNION ALL
             SELECT c.oracle_id, c.name, f.name, 1, c.is_extra
               FROM faces f JOIN cards c ON c.id = f.card_id
              WHERE f.name <> c.name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(CardName {
                oracle_id: r.get(0)?,
                card_name: r.get(1)?,
                name: r.get(2)?,
                is_face: r.get(3)?,
                is_extra: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The printing with this set code and collector number.
    pub fn printing_by_number(
        &self,
        set_code: &str,
        collector_number: &str,
    ) -> Result<Option<PrintingInfo>, DbError> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {PRINTING_COLUMNS} FROM {PRINTING_FROM}
             WHERE p.set_code = lower(?1) AND p.collector_number = ?2
             ORDER BY p.lang <> 'en' LIMIT 1"
        ))?;
        Ok(stmt
            .query_row(params![set_code, collector_number], printing_row)
            .optional()?)
    }

    /// The card with exactly this name (any case), else the card with a face
    /// of that name; `true` with a face match. Game cards win over tokens and
    /// other extras with the same name.
    pub fn card_by_exact_name(&self, name: &str) -> Result<Option<(NamedCard, bool)>, DbError> {
        let row = |r: &Row<'_>| {
            Ok(NamedCard {
                oracle_id: r.get(0)?,
                name: r.get(1)?,
            })
        };
        let mut exact = self.conn().prepare_cached(
            "SELECT oracle_id, name FROM cards WHERE name = ?1 COLLATE NOCASE
             ORDER BY is_extra LIMIT 1",
        )?;
        if let Some(c) = exact.query_row([name], row).optional()? {
            return Ok(Some((c, false)));
        }
        let mut face = self.conn().prepare_cached(
            "SELECT c.oracle_id, c.name FROM faces f JOIN cards c ON c.id = f.card_id
             WHERE f.name = ?1 COLLATE NOCASE ORDER BY c.is_extra, f.face_index LIMIT 1",
        )?;
        Ok(face.query_row([name], row).optional()?.map(|c| (c, true)))
    }

    /// A printing of this card that exists on MTGO, preferring the default
    /// printing order (for `.dek` export).
    pub fn mtgo_id_of(&self, oracle_id: &str) -> Result<Option<i64>, DbError> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT p.mtgo_id FROM printings p JOIN cards c ON c.id = p.card_id
             WHERE c.oracle_id = ?1 AND p.mtgo_id IS NOT NULL ORDER BY p.pref LIMIT 1",
        )?;
        Ok(stmt.query_row([oracle_id], |r| r.get(0)).optional()?)
    }

    /// Finds the card someone means by a typed name: an exact name (any case),
    /// then a face name ("Fire" for "Fire // Ice"), then a loose match that
    /// ignores accents and punctuation. Game cards win over tokens and other
    /// extras with the same name.
    pub fn find_card_by_name(&self, name: &str) -> Result<Option<NamedCard>, DbError> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(None);
        }
        if let Some((c, _)) = self.card_by_exact_name(name)? {
            return Ok(Some(c));
        }
        let wanted = normalize_name(name);
        if wanted.is_empty() {
            return Ok(None);
        }
        let mut all = self.conn().prepare_cached(
            "SELECT c.oracle_id, c.name, c.is_extra FROM cards c
             UNION ALL
             SELECT c.oracle_id, f.name, c.is_extra FROM faces f JOIN cards c ON c.id = f.card_id",
        )?;
        let mut best: Option<(bool, NamedCard)> = None;
        let mut rows = all.query([])?;
        while let Some(r) = rows.next()? {
            let candidate: String = r.get(1)?;
            if normalize_name(&candidate) != wanted {
                continue;
            }
            let extra: bool = r.get(2)?;
            if best.as_ref().is_none_or(|(e, _)| *e && !extra) {
                let oracle_id: String = r.get(0)?;
                let full: String = self.conn().query_row(
                    "SELECT name FROM cards WHERE oracle_id = ?1",
                    [&oracle_id],
                    |r| r.get(0),
                )?;
                best = Some((
                    extra,
                    NamedCard {
                        oracle_id,
                        name: full,
                    },
                ));
                if !extra {
                    break;
                }
            }
        }
        Ok(best.map(|(_, c)| c))
    }
}
