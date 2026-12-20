//! Matching lines to cards (DECK-04, IO-08) and turning a reviewed import
//! into deck entries.

use std::collections::{BTreeSet, HashMap};

use grimoire_core::deck::{CardMap, Deck, DeckEdit, DeckFormat, Entry, Zone, fits_command_zone};
use grimoire_core::{Format, Legality};
use grimoire_db::card::PrintingInfo;
use grimoire_db::{CardDb, DbError};

use crate::model::{LineIssue, ListFormat, ParsedLine, ParsedList};
use crate::names::{Candidate, NameIndex};
use crate::{CardLine, parse_line};

/// A fuzzy match at least this close (0–100) is used as a guess; anything
/// less is left for the user to pick.
pub const FUZZY_ACCEPT: u8 = 80;

/// How a line was matched to its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    /// The name, exactly (any case).
    Exact,
    /// The name once case, accents, punctuation, `A // B`, front faces and
    /// Alchemy `A-` prefixes are allowed for.
    Loose,
    /// An Oracle ID, Scryfall ID, MTGO ID or set and collector number.
    ById,
    /// The closest name: a guess the user should check.
    Fuzzy,
}

/// The card a line was matched to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub oracle_id: String,
    /// The card's full name in the card data.
    pub name: String,
    pub how: MatchKind,
    /// 100 except for fuzzy matches.
    pub score: u8,
}

/// One line of an import after matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportLine {
    pub line: ParsedLine,
    pub zone: Zone,
    pub found: Option<Match>,
    pub printing_id: Option<String>,
    /// The line named a printing that isn't one of the matched card's.
    pub printing_ignored: bool,
    /// Other cards the name might mean, for guesses and misses.
    pub candidates: Vec<Candidate>,
}

impl ImportLine {
    /// Whether the user should look at this line before saving.
    pub fn needs_review(&self) -> bool {
        self.found
            .as_ref()
            .is_none_or(|m| m.how == MatchKind::Fuzzy)
            || self.printing_ignored
    }
}

/// A list matched against the card data, ready for review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedList {
    pub format: ListFormat,
    pub name: Option<String>,
    pub description: Option<String>,
    pub deck_format: DeckFormat,
    /// The list didn't say its format; Grimoire picked it.
    pub deck_format_guessed: bool,
    /// Commanders were picked from a blank-line group.
    pub commanders_guessed: bool,
    /// The sideboard was taken from the last blank-line group.
    pub sideboard_guessed: bool,
    pub lines: Vec<ImportLine>,
    pub issues: Vec<LineIssue>,
}

/// Matches names and printings to cards. Loads the name index only when an
/// exact match fails, and keeps it for later lines.
pub struct Resolver<'a> {
    db: &'a CardDb,
    index: Option<NameIndex>,
    mtgo: HashMap<i64, PrintingInfo>,
}

impl<'a> Resolver<'a> {
    pub fn new(db: &'a CardDb) -> Self {
        Resolver {
            db,
            index: None,
            mtgo: HashMap::new(),
        }
    }

    /// A resolver that reuses a name index loaded earlier for the same card data.
    pub fn with_index(db: &'a CardDb, index: Option<NameIndex>) -> Self {
        Resolver {
            db,
            index,
            mtgo: HashMap::new(),
        }
    }

    /// The name index, if it was loaded, to keep for the next resolver.
    pub fn into_index(self) -> Option<NameIndex> {
        self.index
    }

    fn index(&mut self) -> Result<&NameIndex, DbError> {
        if self.index.is_none() {
            self.index = Some(NameIndex::new(self.db.card_names()?));
        }
        Ok(self.index.get_or_insert_with(NameIndex::default))
    }

    /// The card a name means, exactly or loosely.
    pub fn find_name(&mut self, name: &str) -> Result<Option<Match>, DbError> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(None);
        }
        if let Some((c, face)) = self.db.card_by_exact_name(name)? {
            let how = if face {
                MatchKind::Loose
            } else {
                MatchKind::Exact
            };
            return Ok(Some(Match {
                oracle_id: c.oracle_id,
                name: c.name,
                how,
                score: 100,
            }));
        }
        Ok(self.index()?.loose(name).map(|(oracle_id, name)| Match {
            oracle_id,
            name,
            how: MatchKind::Loose,
            score: 100,
        }))
    }

    /// Cards a typed name might mean: the closest names, then names that
    /// contain every word (the review screen's picker).
    pub fn candidates(&mut self, text: &str, limit: usize) -> Result<Vec<Candidate>, DbError> {
        let index = self.index()?;
        let mut out = index.fuzzy(text, limit);
        for c in index.containing(text, limit) {
            if out.len() >= limit {
                break;
            }
            if !out.iter().any(|o| o.oracle_id == c.oracle_id) {
                out.push(c);
            }
        }
        Ok(out)
    }

    fn by_oracle_id(&self, oracle_id: &str, how: MatchKind) -> Result<Option<Match>, DbError> {
        Ok(self.db.card_name(oracle_id)?.map(|name| Match {
            oracle_id: oracle_id.to_owned(),
            name,
            how,
            score: 100,
        }))
    }

    /// Matches one line.
    pub fn resolve(&mut self, line: &ParsedLine, zone: Zone) -> Result<ImportLine, DbError> {
        // A printing the line names: by Scryfall ID, else set and number.
        let mut stated = false;
        let mut printing = None;
        if let Some(id) = &line.scryfall_id {
            stated = true;
            printing = self.db.printing_by_id(id)?;
        }
        if printing.is_none()
            && let (Some(set), Some(number)) = (&line.set_code, &line.collector_number)
        {
            stated = true;
            printing = self.db.printing_by_number(set, number)?;
        }

        let mut found = None;
        if let Some(id) = &line.oracle_id {
            found = self.by_oracle_id(id, MatchKind::ById)?;
            if let Some(m) = found.as_mut()
                && m.name.eq_ignore_ascii_case(line.name.trim())
            {
                m.how = MatchKind::Exact;
            }
        }
        if found.is_none() {
            found = self.find_name(&line.name)?;
        }
        if found.is_none()
            && let Some(p) = &printing
        {
            found = self.by_oracle_id(&p.oracle_id.clone(), MatchKind::ById)?;
        }
        if found.is_none()
            && let Some(p) = line.mtgo_id.and_then(|id| self.mtgo.get(&id))
        {
            found = self.by_oracle_id(&p.oracle_id.clone(), MatchKind::ById)?;
        }
        let mut candidates = Vec::new();
        if found.is_none() && !line.name.trim().is_empty() {
            candidates = self.candidates(&line.name, 6)?;
            if let Some(best) = candidates.first()
                && best.score >= FUZZY_ACCEPT
            {
                found = Some(Match {
                    oracle_id: best.oracle_id.clone(),
                    name: best.name.clone(),
                    how: MatchKind::Fuzzy,
                    score: best.score,
                });
            }
        }

        let printing_id = match (&found, printing) {
            (Some(m), Some(p)) if p.oracle_id == m.oracle_id => Some(p.printing_id),
            _ => None,
        };
        let printing_ignored = stated && found.is_some() && printing_id.is_none();
        Ok(ImportLine {
            line: line.clone(),
            zone,
            found,
            printing_id,
            printing_ignored,
            candidates,
        })
    }
}

/// Why a quick-add line can't be matched.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("No card named \"{name}\".{hint}")]
    NotFound { name: String, hint: String },
    #[error(transparent)]
    Db(#[from] DbError),
}

/// A line matched to a card (quick-add, DECK-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLine {
    pub oracle_id: String,
    pub name: String,
    pub printing_id: Option<String>,
    pub count: u32,
    pub zone: Option<Zone>,
}

/// Matches one quick-add line. Only exact and loose names (and printings)
/// are accepted; a close name is offered as a hint instead of guessed.
pub fn resolve_line(db: &CardDb, line: &CardLine) -> Result<ResolvedLine, ResolveError> {
    let mut resolver = Resolver::new(db);
    let parsed = ParsedLine::from_card_line(0, &line.name, line.clone());
    let got = resolver.resolve(&parsed, line.zone.unwrap_or(Zone::Main))?;
    match got.found {
        Some(m) if m.how != MatchKind::Fuzzy => Ok(ResolvedLine {
            oracle_id: m.oracle_id,
            name: m.name,
            printing_id: got.printing_id,
            count: line.count,
            zone: line.zone,
        }),
        _ => {
            let hint = got
                .candidates
                .first()
                .map(|c| format!(" Did you mean \"{}\"?", c.name))
                .unwrap_or_default();
            Err(ResolveError::NotFound {
                name: line.name.clone(),
                hint,
            })
        }
    }
}

/// Parses and matches a text line in one step (quick-add).
pub fn quick_line(db: &CardDb, text: &str) -> Result<ResolvedLine, QuickAddError> {
    let line = parse_line(text)?;
    Ok(resolve_line(db, &line)?)
}

/// Why a quick-add line failed.
#[derive(Debug, thiserror::Error)]
pub enum QuickAddError {
    #[error(transparent)]
    Line(#[from] crate::LineError),
    #[error(transparent)]
    Resolve(#[from] ResolveError),
}

/// Matches every line of a parsed list, places commanders and the sideboard
/// for lists without headers, and picks a deck format if the list has none.
pub fn resolve_list(db: &CardDb, list: ParsedList) -> Result<ResolvedList, DbError> {
    resolve_list_with(&mut Resolver::new(db), list)
}

/// [`resolve_list`] with a resolver the caller keeps (and its name index).
pub fn resolve_list_with(
    resolver: &mut Resolver<'_>,
    list: ParsedList,
) -> Result<ResolvedList, DbError> {
    let db = resolver.db;
    let ids: Vec<i64> = list.lines.iter().filter_map(|l| l.mtgo_id).collect();
    resolver.mtgo = db.printings_by_mtgo_ids(&ids)?;

    let mut lines = Vec::with_capacity(list.lines.len());
    for l in &list.lines {
        lines.push(resolver.resolve(l, l.zone.unwrap_or(Zone::Main))?);
    }
    let facts = db.card_facts(
        lines
            .iter()
            .filter_map(|l| l.found.as_ref().map(|m| m.oracle_id.as_str())),
    )?;

    let wants_commander = list.deck_format.is_none_or(DeckFormat::has_commander)
        && !lines.iter().any(|l| l.zone == Zone::Commander);
    let (commanders_guessed, sideboard_guessed) = place_blocks(
        &mut lines,
        &facts,
        wants_commander,
        list.grouped_by_blank_lines,
    );
    let (deck_format, deck_format_guessed) = match list.deck_format {
        Some(f) => (f, false),
        None => (guess_format(&lines, &facts), true),
    };
    Ok(ResolvedList {
        format: list.format,
        name: list.name,
        description: list.description,
        deck_format,
        deck_format_guessed,
        commanders_guessed,
        sideboard_guessed,
        lines,
        issues: list.issues,
    })
}

/// Uses blank-line groups among lines no header placed: a first or last
/// group of one or two commander-capable cards in a 100-card list is the
/// command zone. Otherwise, in a list with no headers at all, the last group
/// is the sideboard (MTGO and most sites).
fn place_blocks(
    lines: &mut [ImportLine],
    facts: &CardMap,
    wants_commander: bool,
    sideboard_fallback: bool,
) -> (bool, bool) {
    let open = |l: &ImportLine| l.line.zone.is_none();
    let blocks: BTreeSet<usize> = lines
        .iter()
        .filter(|l| open(l))
        .map(|l| l.line.block)
        .collect();
    let (Some(&first), Some(&last)) = (blocks.first(), blocks.last()) else {
        return (false, false);
    };
    if first == last {
        return (false, false);
    }
    let total: u32 = lines
        .iter()
        .filter(|l| open(l) || l.zone == Zone::Commander)
        .map(|l| l.line.count)
        .sum();
    let commander_block = |b: usize| {
        let members: Vec<&ImportLine> = lines
            .iter()
            .filter(|l| open(l) && l.line.block == b)
            .collect();
        (1..=2).contains(&members.len())
            && members.iter().all(|l| {
                l.line.count == 1
                    && l.found
                        .as_ref()
                        .and_then(|m| facts.get(&m.oracle_id))
                        .is_some_and(|f| fits_command_zone(f, true))
            })
    };
    let commander = (wants_commander && total == 100)
        .then(|| [first, last].into_iter().find(|&b| commander_block(b)))
        .flatten();
    let (block, zone) = match commander {
        Some(b) => (b, Zone::Commander),
        None if sideboard_fallback => (last, Zone::Sideboard),
        None => return (false, false),
    };
    for l in lines
        .iter_mut()
        .filter(|l| open(l) && l.line.block == block)
    {
        l.zone = zone;
    }
    (commander.is_some(), commander.is_none())
}

/// A format for a list that doesn't name one: Commander (or Standard Brawl
/// at 60 cards) with commanders; Limited around 40 cards; otherwise the
/// newest constructed format every card is legal in; else Casual.
fn guess_format(lines: &[ImportLine], facts: &CardMap) -> DeckFormat {
    let count = |zone: Zone| -> u32 {
        lines
            .iter()
            .filter(|l| l.zone == zone)
            .map(|l| l.line.count)
            .sum()
    };
    let commanders = count(Zone::Commander);
    let main = count(Zone::Main);
    if commanders > 0 {
        return if commanders + main == 60 {
            DeckFormat::StandardBrawl
        } else {
            DeckFormat::Commander
        };
    }
    if (40..=45).contains(&main) {
        return DeckFormat::Limited;
    }
    if main < 60 {
        return DeckFormat::Casual;
    }
    let legal_in = |format: Format| {
        lines
            .iter()
            .filter(|l| matches!(l.zone, Zone::Main | Zone::Sideboard))
            .filter_map(|l| l.found.as_ref())
            .all(|m| {
                facts.get(&m.oracle_id).is_some_and(|f| {
                    matches!(f.legality(format), Legality::Legal | Legality::Restricted)
                })
            })
    };
    [
        DeckFormat::Standard,
        DeckFormat::Pioneer,
        DeckFormat::Modern,
        DeckFormat::Legacy,
        DeckFormat::Vintage,
    ]
    .into_iter()
    .find(|f| f.legality_format().is_some_and(legal_in))
    .unwrap_or(DeckFormat::Casual)
}

/// What the user decided for a line on the review screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineChoice {
    /// Use the match (the default for matched lines).
    Keep,
    /// Leave the line out (the default for unmatched lines).
    Skip,
    /// Use this card instead.
    Card { oracle_id: String, name: String },
}

/// The entries an import makes: matched lines (or the user's picks), with
/// copies of one card in one zone added together and their tags and notes
/// combined. `choices` is keyed by line position in `list.lines`.
pub fn build_entries(list: &ResolvedList, choices: &HashMap<usize, LineChoice>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for (i, l) in list.lines.iter().enumerate() {
        let (oracle_id, name, printing_id) = match (choices.get(&i), &l.found) {
            (Some(LineChoice::Skip), _) | (None | Some(LineChoice::Keep), None) => continue,
            (Some(LineChoice::Card { oracle_id, name }), _) => {
                (oracle_id.clone(), name.clone(), None)
            }
            (None | Some(LineChoice::Keep), Some(m)) => {
                (m.oracle_id.clone(), m.name.clone(), l.printing_id.clone())
            }
        };
        if let Some(e) = entries
            .iter_mut()
            .find(|e| e.zone == l.zone && e.oracle_id == oracle_id)
        {
            e.quantity = e.quantity.saturating_add(l.line.count);
            for t in &l.line.tags {
                if !e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    e.tags.push(t.clone());
                }
            }
            let note = l.line.note.trim();
            if !note.is_empty() && !e.note.contains(note) {
                if !e.note.is_empty() {
                    e.note.push_str("\n\n");
                }
                e.note.push_str(note);
            }
            if e.printing_id.is_none() {
                e.printing_id = printing_id;
            }
            continue;
        }
        let mut e = Entry::new(l.zone, &oracle_id, &name, l.line.count);
        e.printing_id = printing_id;
        e.note = l.line.note.trim().to_owned();
        for t in &l.line.tags {
            let t = t.trim();
            if !t.is_empty() && !e.tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                e.tags.push(t.to_owned());
            }
        }
        entries.push(e);
    }
    entries
}

/// A new deck from reviewed entries.
pub fn build_deck(name: &str, format: DeckFormat, description: &str, entries: Vec<Entry>) -> Deck {
    let mut deck = Deck::new(name, format);
    deck.description = description.to_owned();
    deck.entries = entries;
    deck
}

/// The edit that adds imported entries to an existing deck as one undo step:
/// copies are added, new tags join existing ones, and a note is set only
/// where the entry has none.
pub fn add_to_deck(current: &Deck, entries: &[Entry]) -> DeckEdit {
    let mut edits = Vec::new();
    for e in entries {
        edits.push(DeckEdit::Add {
            zone: e.zone,
            oracle_id: e.oracle_id.clone(),
            name: e.name.clone(),
            count: e.quantity,
            printing_id: e.printing_id.clone(),
        });
        let existing = current.entry(e.zone, &e.oracle_id);
        if !e.tags.is_empty() {
            let mut tags: Vec<String> = existing.map(|x| x.tags.clone()).unwrap_or_default();
            for t in &e.tags {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.clone());
                }
            }
            edits.push(DeckEdit::SetTags {
                zone: e.zone,
                oracle_id: e.oracle_id.clone(),
                tags,
            });
        }
        if !e.note.is_empty() && existing.is_none_or(|x| x.note.trim().is_empty()) {
            edits.push(DeckEdit::SetNote {
                zone: e.zone,
                oracle_id: e.oracle_id.clone(),
                note: e.note.clone(),
            });
        }
    }
    DeckEdit::Batch { edits }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(i: usize, zone: Zone, id: &str, count: u32) -> ImportLine {
        ImportLine {
            line: ParsedLine {
                line_no: i,
                count,
                name: id.into(),
                ..ParsedLine::default()
            },
            zone,
            found: Some(Match {
                oracle_id: id.into(),
                name: id.into(),
                how: MatchKind::Exact,
                score: 100,
            }),
            printing_id: None,
            printing_ignored: false,
            candidates: Vec::new(),
        }
    }

    fn list(lines: Vec<ImportLine>) -> ResolvedList {
        ResolvedList {
            format: ListFormat::PlainText,
            name: None,
            description: None,
            deck_format: DeckFormat::Casual,
            deck_format_guessed: true,
            commanders_guessed: false,
            sideboard_guessed: false,
            lines,
            issues: Vec::new(),
        }
    }

    #[test]
    fn entries_merge_and_skip() {
        let mut a = line(1, Zone::Main, "bolt", 2);
        a.line.tags = vec!["Removal".into()];
        let mut b = line(2, Zone::Main, "bolt", 2);
        b.line.tags = vec!["removal".into(), "Burn".into()];
        b.line.note = "Face!".into();
        let mut missing = line(3, Zone::Main, "x", 1);
        missing.found = None;
        let side = line(4, Zone::Sideboard, "bolt", 1);
        let skipped = line(5, Zone::Main, "ring", 1);
        let l = list(vec![a, b, missing, side, skipped]);

        let choices = HashMap::from([(4, LineChoice::Skip)]);
        let got = build_entries(&l, &choices);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].zone, got[0].quantity), (Zone::Main, 4));
        assert_eq!(got[0].tags, ["Removal", "Burn"]);
        assert_eq!(got[0].note, "Face!");
        assert_eq!((got[1].zone, got[1].quantity), (Zone::Sideboard, 1));

        // An unmatched line can be given a card by hand.
        let choices = HashMap::from([(
            2,
            LineChoice::Card {
                oracle_id: "picked".into(),
                name: "Picked".into(),
            },
        )]);
        let got = build_entries(&l, &choices);
        assert!(got.iter().any(|e| e.oracle_id == "picked"));
    }

    #[test]
    fn adding_keeps_existing_notes_and_tags() {
        let mut current = Deck::new("D", DeckFormat::Casual);
        let mut have = Entry::new(Zone::Main, "bolt", "Lightning Bolt", 1);
        have.tags = vec!["Burn".into()];
        have.note = "Mine".into();
        current.entries.push(have);
        let mut incoming = Entry::new(Zone::Main, "bolt", "Lightning Bolt", 3);
        incoming.tags = vec!["Removal".into()];
        incoming.note = "Theirs".into();
        let DeckEdit::Batch { edits } = add_to_deck(&current, &[incoming]) else {
            panic!("not a batch");
        };
        assert!(matches!(edits[0], DeckEdit::Add { count: 3, .. }));
        assert!(
            matches!(&edits[1], DeckEdit::SetTags { tags, .. } if tags == &["Burn", "Removal"])
        );
        assert_eq!(edits.len(), 2, "the existing note is kept");
    }
}
