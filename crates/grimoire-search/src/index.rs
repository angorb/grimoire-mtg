//! Compact in-memory copy of the fields facets, grouping and sorting need
//! (SRCH-04..07). Built once per card database; a few MB for ~40k cards and
//! ~120k printings.

use std::collections::HashMap;

use grimoire_core::Format;
use grimoire_core::types::TypeKind;
use grimoire_db::CardDb;

use crate::SearchError;

/// Interned strings (type words, keywords) with stable ids.
#[derive(Debug, Default)]
pub struct Vocab {
    pub names: Vec<String>,
    ids: HashMap<String, u16>,
}

impl Vocab {
    fn intern(&mut self, name: &str) -> u16 {
        if let Some(id) = self.ids.get(name) {
            return *id;
        }
        let id = u16::try_from(self.names.len()).unwrap_or(u16::MAX);
        self.names.push(name.to_owned());
        self.ids.insert(name.to_owned(), id);
        id
    }

    pub fn name(&self, id: u16) -> &str {
        self.names.get(usize::from(id)).map_or("", String::as_str)
    }
}

#[derive(Debug)]
pub struct CardEntry {
    pub id: i64,
    pub name: String,
    pub name_lower: String,
    /// Position in name order.
    pub name_rank: u32,
    pub cmc: f32,
    pub colors: u8,
    pub identity: u8,
    /// Supertypes and card types (`types` vocab).
    pub types: Vec<u16>,
    pub subtypes: Vec<u16>,
    pub keywords: Vec<u16>,
    /// Shown mechanic tags (`tags` vocab).
    pub tags: Vec<u16>,
    /// Bit `i` set when legal or restricted in `Format::ALL[i]`.
    pub legal: u32,
    pub edhrec: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct SetEntry {
    pub code: String,
    pub name: String,
    pub released: String,
}

#[derive(Debug)]
pub struct PrintEntry {
    pub id: i64,
    /// Index into `cards`.
    pub card: u32,
    /// Index into `sets`.
    pub set: u16,
    /// 0 common … 5 bonus; 255 unknown.
    pub rarity: u8,
    pub price: Option<f32>,
    /// `YYYYMMDD`.
    pub released: u32,
    /// 1 = the card's default printing.
    pub pref: u32,
}

#[derive(Debug, Default)]
pub struct CardIndex {
    pub cards: Vec<CardEntry>,
    card_by_id: HashMap<i64, u32>,
    pub prints: Vec<PrintEntry>,
    print_by_id: HashMap<i64, u32>,
    pub sets: Vec<SetEntry>,
    set_by_code: HashMap<String, u16>,
    pub types: Vocab,
    pub subtypes: Vocab,
    pub keywords: Vocab,
    /// Tag ids; `tag_labels` holds their labels, by the same id.
    pub tags: Vocab,
    pub tag_labels: Vec<String>,
}

pub fn rarity_rank(r: &str) -> u8 {
    match r {
        "common" => 0,
        "uncommon" => 1,
        "rare" => 2,
        "mythic" => 3,
        "special" => 4,
        "bonus" => 5,
        _ => 255,
    }
}

pub const RARITY_NAMES: [&str; 6] = ["common", "uncommon", "rare", "mythic", "special", "bonus"];

fn date_number(s: &str) -> u32 {
    s.chars()
        .filter(char::is_ascii_digit)
        .take(8)
        .collect::<String>()
        .parse()
        .unwrap_or(0)
}

fn to_u32(v: i64) -> u32 {
    u32::try_from(v).unwrap_or(0)
}

impl CardIndex {
    pub fn load(db: &CardDb) -> Result<Self, SearchError> {
        let conn = db.conn();
        let mut index = CardIndex::default();

        let mut stmt =
            conn.prepare("SELECT id, name, cmc, colors, color_identity, edhrec_rank FROM cards")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let name: String = r.get(1)?;
            let cmc: f64 = r.get(2)?;
            let colors: i64 = r.get(3)?;
            let identity: i64 = r.get(4)?;
            let edhrec: Option<i64> = r.get(5)?;
            let pos = u32::try_from(index.cards.len()).unwrap_or(u32::MAX);
            index.card_by_id.insert(id, pos);
            index.cards.push(CardEntry {
                id,
                name_lower: name.to_lowercase(),
                name,
                name_rank: 0,
                cmc: cmc as f32,
                colors: u8::try_from(colors).unwrap_or(0),
                identity: u8::try_from(identity).unwrap_or(0),
                types: Vec::new(),
                subtypes: Vec::new(),
                keywords: Vec::new(),
                tags: Vec::new(),
                legal: 0,
                edhrec: edhrec.map(to_u32),
            });
        }
        drop(rows);

        let mut order: Vec<u32> = (0..u32::try_from(index.cards.len()).unwrap_or(0)).collect();
        order.sort_by(|a, b| {
            let (a, b) = (&index.cards[*a as usize], &index.cards[*b as usize]);
            a.name_lower.cmp(&b.name_lower).then(a.id.cmp(&b.id))
        });
        for (rank, pos) in order.into_iter().enumerate() {
            index.cards[pos as usize].name_rank = u32::try_from(rank).unwrap_or(u32::MAX);
        }

        let mut stmt = conn.prepare("SELECT card_id, kind, name FROM card_types")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let card_id: i64 = r.get(0)?;
            let kind: i64 = r.get(1)?;
            let name: String = r.get(2)?;
            let Some(&pos) = index.card_by_id.get(&card_id) else {
                continue;
            };
            let card = &mut index.cards[pos as usize];
            match TypeKind::from_code(kind) {
                Some(TypeKind::Subtype) => card.subtypes.push(index.subtypes.intern(&name)),
                Some(_) => card.types.push(index.types.intern(&name)),
                None => {}
            }
        }
        drop(rows);

        let mut stmt = conn.prepare("SELECT card_id, keyword FROM card_keywords")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let card_id: i64 = r.get(0)?;
            let keyword: String = r.get(1)?;
            if let Some(&pos) = index.card_by_id.get(&card_id) {
                let id = index.keywords.intern(&keyword);
                index.cards[pos as usize].keywords.push(id);
            }
        }
        drop(rows);

        // Staple, mechanic and tribal tags; roles and creature types are for
        // pairing cards and already have their own facets.
        let mut stmt = conn.prepare(
            "SELECT g.card_id, g.tag, i.label FROM card_tags g JOIN tag_info i ON i.tag = g.tag
             WHERE i.kind IN ('staple', 'mechanic', 'tribal')",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let card_id: i64 = r.get(0)?;
            let tag: String = r.get(1)?;
            if let Some(&pos) = index.card_by_id.get(&card_id) {
                let id = index.tags.intern(&tag);
                if usize::from(id) == index.tag_labels.len() {
                    index.tag_labels.push(r.get(2)?);
                }
                index.cards[pos as usize].tags.push(id);
            }
        }
        drop(rows);

        let mut stmt = conn.prepare(
            "SELECT card_id, format FROM card_legalities WHERE status IN ('legal', 'restricted')",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let card_id: i64 = r.get(0)?;
            let format: String = r.get(1)?;
            let bit = Format::ALL.iter().position(|f| f.scryfall_key() == format);
            if let (Some(&pos), Some(bit)) = (index.card_by_id.get(&card_id), bit) {
                index.cards[pos as usize].legal |= 1 << bit;
            }
        }
        drop(rows);

        let mut stmt = conn.prepare("SELECT code, name, released_at FROM sets")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let code: String = r.get(0)?;
            let name: String = r.get(1)?;
            let released: Option<String> = r.get(2)?;
            let pos = u16::try_from(index.sets.len()).unwrap_or(u16::MAX);
            index.set_by_code.insert(code.clone(), pos);
            index.sets.push(SetEntry {
                code,
                name,
                released: released.unwrap_or_default(),
            });
        }
        drop(rows);

        let mut stmt = conn.prepare(
            "SELECT id, card_id, set_code, rarity,
                    COALESCE(price_usd, price_usd_foil, price_usd_etched), released_at, pref
             FROM printings",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let card_id: i64 = r.get(1)?;
            let set_code: String = r.get(2)?;
            let rarity: String = r.get(3)?;
            let price: Option<f64> = r.get(4)?;
            let released: String = r.get(5)?;
            let pref: i64 = r.get(6)?;
            let Some(&card) = index.card_by_id.get(&card_id) else {
                continue;
            };
            let set = match index.set_by_code.get(&set_code) {
                Some(&s) => s,
                None => {
                    let pos = u16::try_from(index.sets.len()).unwrap_or(u16::MAX);
                    index.set_by_code.insert(set_code.clone(), pos);
                    index.sets.push(SetEntry {
                        name: set_code.to_uppercase(),
                        code: set_code,
                        released: String::new(),
                    });
                    pos
                }
            };
            let pos = u32::try_from(index.prints.len()).unwrap_or(u32::MAX);
            index.print_by_id.insert(id, pos);
            index.prints.push(PrintEntry {
                id,
                card,
                set,
                rarity: rarity_rank(&rarity),
                price: price.map(|p| p as f32),
                released: date_number(&released),
                pref: to_u32(pref),
            });
        }
        Ok(index)
    }

    pub fn print_pos(&self, printing_id: i64) -> Option<u32> {
        self.print_by_id.get(&printing_id).copied()
    }

    pub fn has_set(&self, code: &str) -> bool {
        self.set_by_code.contains_key(code)
    }

    pub fn card(&self, pos: u32) -> &CardEntry {
        &self.cards[pos as usize]
    }

    pub fn print(&self, pos: u32) -> &PrintEntry {
        &self.prints[pos as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_rarities() {
        assert_eq!(date_number("2024-06-14"), 20240614);
        assert_eq!(date_number(""), 0);
        assert_eq!(rarity_rank("mythic"), 3);
        assert_eq!(rarity_rank("weird"), 255);
        assert_eq!(RARITY_NAMES[usize::from(rarity_rank("bonus"))], "bonus");
    }

    #[test]
    fn vocab_interns_once() {
        let mut v = Vocab::default();
        let a = v.intern("Elf");
        let b = v.intern("Goblin");
        assert_eq!(v.intern("Elf"), a);
        assert_ne!(a, b);
        assert_eq!(v.name(b), "Goblin");
    }
}
