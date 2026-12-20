//! Synergy, hints and glossary commands (SYN-03, SYN-04, HELP-01..04,
//! HELP-07): glue between the UI, the card DB and `grimoire-synergy`.

use std::collections::{BTreeSet, HashMap};
use std::sync::LazyLock;

use grimoire_core::deck::{Deck, DeckStats, Zone};
use grimoire_core::{ColorSet, GuidanceLevel};
use grimoire_db::CardDb;
use grimoire_db::card::TaggedCard;
use grimoire_search::quote_value as quote;
use grimoire_synergy::glossary::{self, GlossaryEntry};
use grimoire_synergy::hints::{DeckFacts, HintRules};
use grimoire_synergy::themes::{self, Candidate, DeckCard, Group, Side};
use grimoire_synergy::{RuleSet, describe};
use serde::Serialize;
use tauri::State;

use crate::decks::{OpenDecks, deck_snapshot, with_deck};
use crate::error::{AppError, CmdResult};
use crate::state::AppState;

/// `kind` of dismissed hints in the user DB.
pub const HINT: &str = "hint";

static RULES: LazyLock<Option<RuleSet>> = LazyLock::new(|| {
    RuleSet::bundled()
        .inspect_err(|err| tracing::error!(%err, "the bundled tag rules are broken"))
        .ok()
});
static HINTS: LazyLock<Option<HintRules>> = LazyLock::new(|| {
    HintRules::bundled()
        .inspect_err(|err| tracing::error!(%err, "the bundled hint rules are broken"))
        .ok()
});
static GLOSSARY: LazyLock<Vec<GlossaryEntry>> = LazyLock::new(|| {
    glossary::bundled()
        .inspect_err(|err| tracing::error!(%err, "the bundled glossary is broken"))
        .unwrap_or_default()
});

fn rules() -> CmdResult<&'static RuleSet> {
    RULES
        .as_ref()
        .ok_or_else(|| AppError::message("Synergy rules could not be loaded."))
}

// ---------- IPC types ----------

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct HintView {
    pub id: String,
    pub text: String,
    /// The explanation, at guidance level Detailed.
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct TagView {
    pub tag: String,
    pub label: String,
    /// `staple`, `mechanic` or `tribal`.
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct GlossaryEntryView {
    pub term: String,
    pub also: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum SideView {
    Enablers,
    Payoffs,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct SuggestionView {
    pub oracle_id: String,
    pub name: String,
    pub mana_cost: Option<String>,
    pub type_line: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct SynergyGroupView {
    pub theme: String,
    pub side: SideView,
    /// Labels of the side's tags: "Sacrifice outlet".
    pub labels: Vec<String>,
    pub cards: Vec<SuggestionView>,
    pub total: u32,
    /// A search for every card in the group ("Show all").
    pub query: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct ThemeView {
    pub theme: String,
    pub cards: u32,
    pub enablers: u32,
    pub payoffs: u32,
    pub enabler_labels: Vec<String>,
    pub payoff_labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DeckSynergyView {
    pub themes: Vec<ThemeView>,
    pub suggestions: Vec<SynergyGroupView>,
}

// ---------- deck view helpers ----------

/// The zones whose cards make up the deck's tag profile.
fn counted(zone: Zone) -> bool {
    matches!(zone, Zone::Commander | Zone::Companion | Zone::Main)
}

/// Tags per card for every card in the deck.
pub fn deck_tags(deck: &Deck, db: Option<&CardDb>) -> HashMap<String, Vec<String>> {
    let Some(db) = db else {
        return HashMap::new();
    };
    db.tags_for(deck.entries.iter().map(|e| e.oracle_id.as_str()))
        .inspect_err(|err| tracing::warn!(%err, "could not read card tags"))
        .unwrap_or_default()
}

/// Labels of a card's staple tags (Ramp, Removal…), offered as entry
/// categories (DECK-05). Never applied on their own.
pub fn staple_labels(tags: &[String]) -> Vec<String> {
    let Some(rules) = RULES.as_ref() else {
        return Vec::new();
    };
    tags.iter()
        .filter_map(|t| describe(rules, t))
        .filter(|i| i.kind == "staple")
        .map(|i| i.label)
        .collect()
}

/// Hints for a deck (HELP-02), minus dismissed ones.
pub fn deck_hints(
    deck: &Deck,
    stats: &DeckStats,
    tags: &HashMap<String, Vec<String>>,
    level: GuidanceLevel,
    dismissed: &[String],
) -> Vec<HintView> {
    let Some(rules) = HINTS.as_ref() else {
        return Vec::new();
    };
    let copies = themes::tag_copies(
        deck.entries
            .iter()
            .filter(|e| {
                e.zone == Zone::Main || (deck.format.has_commander() && e.zone == Zone::Commander)
            })
            .filter_map(|e| tags.get(&e.oracle_id).map(|t| (t.as_slice(), e.quantity))),
    );
    let facts = DeckFacts {
        format: deck.format,
        stats,
        tag_copies: &copies,
    };
    rules
        .check(&facts, level, dismissed)
        .into_iter()
        .map(|h| HintView {
            id: h.id,
            text: h.text,
            detail: h.detail,
        })
        .collect()
}

// ---------- synergy ----------

/// What filters suggestions for an open deck.
struct DeckContext {
    cards: Vec<DeckCard>,
    /// Every card in any zone, never suggested again.
    in_deck: BTreeSet<String>,
    identity: Option<ColorSet>,
    format: Option<grimoire_core::Format>,
}

fn context(deck: &Deck, db: &CardDb) -> CmdResult<DeckContext> {
    let tags = deck_tags(deck, Some(db));
    let mut seen = BTreeSet::new();
    let cards = deck
        .entries
        .iter()
        .filter(|e| counted(e.zone) && seen.insert(e.oracle_id.clone()))
        .map(|e| DeckCard {
            oracle_id: e.oracle_id.clone(),
            tags: tags.get(&e.oracle_id).cloned().unwrap_or_default(),
        })
        .collect();
    let identity = if deck.format.has_commander() {
        let commanders: Vec<&str> = deck
            .zone(Zone::Commander)
            .map(|e| e.oracle_id.as_str())
            .collect();
        if commanders.is_empty() {
            None
        } else {
            let facts = db
                .card_facts(commanders)
                .map_err(|e| AppError::new("The commander could not be read.", e))?;
            Some(ColorSet::from_bits(
                facts.values().fold(0, |acc, c| acc | c.identity.bits()),
            ))
        }
    } else {
        None
    };
    Ok(DeckContext {
        cards,
        in_deck: deck.entries.iter().map(|e| e.oracle_id.clone()).collect(),
        identity,
        format: deck.format.legality_format(),
    })
}

/// "(tag:a or tag:b) id<=ub f:commander".
fn group_query(tags: &[String], ctx: Option<&DeckContext>) -> String {
    let terms: Vec<String> = tags.iter().map(|t| format!("tag:{}", quote(t))).collect();
    let mut q = if terms.len() > 1 {
        format!("({})", terms.join(" or "))
    } else {
        terms.join("")
    };
    if let Some(ctx) = ctx {
        if let Some(identity) = ctx.identity {
            let letters: String = grimoire_core::Color::ALL
                .iter()
                .filter(|c| identity.contains(**c))
                .map(|c| c.letter().to_ascii_lowercase())
                .collect();
            let letters = if letters.is_empty() {
                "c".to_owned()
            } else {
                letters
            };
            q.push_str(&format!(" id<={letters}"));
        }
        if let Some(format) = ctx.format {
            q.push_str(&format!(" f:{}", format.scryfall_key()));
        }
    }
    q
}

fn group_view(g: Group, ctx: Option<&DeckContext>, db: &CardDb) -> SynergyGroupView {
    let cards = g
        .cards
        .into_iter()
        .map(|s| {
            let display = db.card_display(&s.oracle_id).ok().flatten();
            SuggestionView {
                mana_cost: display.as_ref().and_then(|d| d.mana_cost.clone()),
                type_line: display.map(|d| d.type_line).unwrap_or_default(),
                oracle_id: s.oracle_id,
                name: s.name,
                reason: s.reason,
            }
        })
        .collect();
    SynergyGroupView {
        theme: g.theme,
        side: match g.side {
            Side::Enablers => SideView::Enablers,
            Side::Payoffs => SideView::Payoffs,
        },
        labels: g.labels,
        cards,
        total: u32::try_from(g.total).unwrap_or(u32::MAX),
        query: group_query(&g.tags, ctx),
    }
}

/// Candidate lookup for the synergy logic: tagged cards that fit the open
/// deck and aren't in it.
fn source<'a>(
    db: &'a CardDb,
    ctx: Option<&'a DeckContext>,
) -> impl Fn(&[String]) -> Result<Vec<Candidate>, grimoire_db::DbError> + 'a {
    move |tags: &[String]| {
        let found = db.tagged_cards(
            tags,
            ctx.and_then(|c| c.identity),
            ctx.and_then(|c| c.format),
        )?;
        Ok(found
            .into_iter()
            .filter(|c| ctx.is_none_or(|ctx| !ctx.in_deck.contains(&c.oracle_id)))
            .map(
                |TaggedCard {
                     oracle_id,
                     name,
                     edhrec_rank,
                     tags,
                 }| Candidate {
                    oracle_id,
                    name,
                    tags,
                    edhrec_rank,
                },
            )
            .collect())
    }
}

fn deck_for(state: &AppState, open: &OpenDecks, deck_id: u32) -> CmdResult<Deck> {
    deck_snapshot(state, open, i64::from(deck_id))
}

// ---------- commands ----------

/// Cards that pair with a card, grouped by relationship (SYN-03). With a
/// deck, filtered to its format and color identity, without its cards.
#[tauri::command]
pub fn card_synergy(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    oracle_id: String,
    deck_id: Option<u32>,
) -> CmdResult<Vec<SynergyGroupView>> {
    let rules = rules()?;
    let deck = deck_id.map(|id| deck_for(&state, &open, id)).transpose()?;
    let card_db = state
        .card_db
        .lock()
        .map_err(|_| AppError::message("The card data is busy."))?;
    let Some(db) = card_db.as_ref() else {
        return Ok(Vec::new());
    };
    let ctx = deck.as_ref().map(|d| context(d, db)).transpose()?;
    let tags = db
        .card_tags(&oracle_id)
        .map_err(|e| AppError::new("The card's tags could not be read.", e))?;
    let deck_cards = ctx.as_ref().map(|c| c.cards.as_slice()).unwrap_or_default();
    let groups = themes::card_synergy(
        rules,
        &oracle_id,
        &tags,
        deck_cards,
        &source(db, ctx.as_ref()),
    )
    .map_err(|e| AppError::new("Synergy could not be computed.", e))?;
    Ok(groups
        .into_iter()
        .map(|g| group_view(g, ctx.as_ref(), db))
        .collect())
}

/// A deck's themes and suggestions for the strongest (SYN-04).
#[tauri::command]
pub fn deck_synergy(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    deck_id: u32,
) -> CmdResult<DeckSynergyView> {
    let rules = rules()?;
    let deck = deck_for(&state, &open, deck_id)?;
    let card_db = state
        .card_db
        .lock()
        .map_err(|_| AppError::message("The card data is busy."))?;
    let Some(db) = card_db.as_ref() else {
        return Ok(DeckSynergyView {
            themes: Vec::new(),
            suggestions: Vec::new(),
        });
    };
    let ctx = context(&deck, db)?;
    let out = themes::deck_synergy(rules, &ctx.cards, &source(db, Some(&ctx)))
        .map_err(|e| AppError::new("Synergy could not be computed.", e))?;
    let labels = |tags: &[String]| -> Vec<String> {
        tags.iter()
            .map(|t| describe(rules, t).map_or_else(|| t.clone(), |i| i.label))
            .collect()
    };
    Ok(DeckSynergyView {
        themes: out
            .themes
            .iter()
            .map(|t| ThemeView {
                theme: t.pair.theme.clone(),
                cards: u32::try_from(t.cards).unwrap_or(u32::MAX),
                enablers: u32::try_from(t.enablers).unwrap_or(u32::MAX),
                payoffs: u32::try_from(t.payoffs).unwrap_or(u32::MAX),
                enabler_labels: labels(&t.pair.enablers),
                payoff_labels: labels(&t.pair.payoffs),
            })
            .collect(),
        suggestions: out
            .suggestions
            .into_iter()
            .map(|g| group_view(g, Some(&ctx), db))
            .collect(),
    })
}

/// A card's shown tags: staples, mechanics and tribal payoffs.
#[tauri::command]
pub fn card_tags(state: State<'_, AppState>, oracle_id: String) -> CmdResult<Vec<TagView>> {
    let rules = rules()?;
    let card_db = state
        .card_db
        .lock()
        .map_err(|_| AppError::message("The card data is busy."))?;
    let Some(db) = card_db.as_ref() else {
        return Ok(Vec::new());
    };
    let tags = db
        .card_tags(&oracle_id)
        .map_err(|e| AppError::new("The card's tags could not be read.", e))?;
    Ok(tags
        .iter()
        .filter_map(|t| describe(rules, t))
        .filter(|i| matches!(i.kind, "staple" | "mechanic" | "tribal"))
        .map(|i| TagView {
            tag: i.tag,
            label: i.label,
            kind: i.kind.to_owned(),
        })
        .collect())
}

/// The keyword glossary (HELP-04), loaded once by the UI.
#[tauri::command]
pub fn glossary() -> Vec<GlossaryEntryView> {
    GLOSSARY
        .iter()
        .map(|g| GlossaryEntryView {
            term: g.term.clone(),
            also: g.also.clone(),
            text: g.text.clone(),
        })
        .collect()
}

/// Hides a hint for this deck for good (HELP-02, HELP-07).
#[tauri::command]
pub fn dismiss_hint(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    deck_id: u32,
    hint_id: String,
) -> CmdResult<crate::decks::DeckView> {
    {
        let db = state
            .user_db
            .lock()
            .map_err(|_| AppError::message("Your library is busy."))?;
        db.dismiss(i64::from(deck_id), HINT, &hint_id)
            .map_err(|e| AppError::new("The hint could not be dismissed.", e))?;
    }
    with_deck(&state, &open, deck_id, |_| Ok(()))
}

/// Brings back every dismissed hint, in every deck (HELP-07). Returns how
/// many came back.
#[tauri::command]
pub fn reset_hints(state: State<'_, AppState>) -> CmdResult<u32> {
    let db = state
        .user_db
        .lock()
        .map_err(|_| AppError::message("Your library is busy."))?;
    let n = db
        .reset_dismissed(HINT)
        .map_err(|e| AppError::new("Hints could not be reset.", e))?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_all_queries() {
        let ctx = DeckContext {
            cards: Vec::new(),
            in_deck: BTreeSet::new(),
            identity: Some(ColorSet::from_letters_lossy(["U", "B"])),
            format: Some(grimoire_core::Format::Commander),
        };
        assert_eq!(group_query(&["ramp".into()], None), "tag:ramp");
        assert_eq!(
            group_query(
                &["makes_tokens".into(), "sacrifice_outlet".into()],
                Some(&ctx)
            ),
            "(tag:makes_tokens or tag:sacrifice_outlet) id<=ub f:commander"
        );
        let colorless = DeckContext {
            identity: Some(ColorSet::COLORLESS),
            format: None,
            ..ctx
        };
        assert_eq!(
            group_query(&["ramp".into()], Some(&colorless)),
            "tag:ramp id<=c"
        );
        // Every bundled data file loads.
        assert!(RULES.is_some() && HINTS.is_some() && !GLOSSARY.is_empty());
    }
}
