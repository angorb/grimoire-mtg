//! Deck commands (DECK-01..10): glue between the UI, the user DB, the card DB
//! and the pure deck rules in `grimoire-core::deck`.
//!
//! Open decks are kept in memory with their undo history. Every edit is applied
//! there, saved to the user DB at once (autosave), and answered with a fresh
//! [`DeckView`] so the UI never patches deck state itself.

use std::collections::hash_map::Entry as MapEntry;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use grimoire_core::deck::{
    CardMap, Deck, DeckEdit, DeckFormat, DeckSize, DeckStats, Entry, History, PrimaryType, Problem,
    Zone, primary_type, validate,
};
use grimoire_core::{ColorSet, GuidanceLevel, markdown};
use grimoire_db::card::PrintingInfo;
use grimoire_db::{CardDb, DbError, UserDb};
use grimoire_images::{ImageKey, ImageSize};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::error::{AppError, CmdResult};
use crate::state::AppState;
use crate::synergy::{self, HintView};

/// Image cache pin owner for cards in decks (IMG-04).
const PIN_OWNER: &str = "decks";

/// A deck open in this session, with its undo history.
pub struct OpenDeck {
    pub deck: Deck,
    pub history: History,
}

/// Decks opened this session, by id.
#[derive(Default)]
pub struct OpenDecks(pub Mutex<HashMap<i64, OpenDeck>>);

// ---------- IPC types ----------

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct FormatInfo {
    pub format: DeckFormat,
    pub label: String,
    pub has_commander: bool,
    /// "100 cards", "60+ cards", "Any size".
    pub size: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct FolderInfo {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DeckInfo {
    pub id: u32,
    pub folder_id: Option<u32>,
    pub name: String,
    pub format: DeckFormat,
    pub cards: u32,
    pub commanders: Vec<String>,
    pub updated_at: String,
    pub trashed: bool,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct Library {
    pub folders: Vec<FolderInfo>,
    pub decks: Vec<DeckInfo>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct PrintingView {
    pub printing_id: String,
    pub set_code: String,
    pub set_name: String,
    pub collector_number: String,
    pub rarity: String,
    pub released_at: String,
    pub price_usd: Option<f64>,
    pub image_faces: u8,
}

impl From<PrintingInfo> for PrintingView {
    fn from(p: PrintingInfo) -> Self {
        PrintingView {
            printing_id: p.printing_id,
            set_code: p.set_code,
            set_name: p.set_name,
            collector_number: p.collector_number,
            rarity: p.rarity,
            released_at: p.released_at,
            price_usd: p.price_usd,
            image_faces: p.image_faces,
        }
    }
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct EntryView {
    pub zone: Zone,
    pub oracle_id: String,
    pub name: String,
    pub quantity: u32,
    pub note: String,
    pub note_html: String,
    pub tags: Vec<String>,
    /// The printing chosen by the user, if any.
    pub chosen_printing: Option<String>,
    /// False when the card is missing from the current card data.
    pub known: bool,
    pub mana_cost: Option<String>,
    pub cmc: f64,
    pub type_line: String,
    pub oracle_text: String,
    pub primary_type: PrimaryType,
    /// Color letters, e.g. "UG"; empty for colorless.
    pub colors: String,
    pub identity: String,
    pub power: Option<String>,
    pub toughness: Option<String>,
    pub loyalty: Option<String>,
    pub layout: String,
    /// The printing shown (chosen, else the default one).
    pub printing: Option<PrintingView>,
    /// Some problem names this card.
    pub flagged: bool,
    /// Category ideas from the card's staple tags: "Ramp", "Removal"
    /// (DECK-05). Offered in the entry editor, never applied by themselves.
    pub suggested_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
pub struct DeckView {
    pub id: u32,
    pub name: String,
    pub format: DeckFormat,
    pub description: String,
    pub description_html: String,
    pub entries: Vec<EntryView>,
    pub problems: Vec<Problem>,
    pub stats: DeckStats,
    /// Combined color identity of the commanders (letters), when there are any.
    pub identity: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Grouping/sorting/layout preferences (JSON owned by the UI).
    pub view: String,
    /// Date of the card data the prices come from (DECK-08, Q7).
    pub prices_as_of: Option<String>,
    /// Tags used in any deck, most used first (DECK-05 suggestions).
    pub tag_suggestions: Vec<String>,
    /// Deck hints for the Stats tab (HELP-02); empty at guidance level Off.
    pub hints: Vec<HintView>,
}

/// What hints depend on besides the deck.
#[derive(Debug, Clone, Default)]
pub struct Guidance {
    pub level: GuidanceLevel,
    /// Hint ids dismissed for this deck.
    pub dismissed: Vec<String>,
}

/// Where quick-add puts a card when the line doesn't say.
#[derive(Debug, Clone, Copy, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum TargetZone {
    Commander,
    Companion,
    Main,
    #[serde(rename = "side")]
    Sideboard,
    #[serde(rename = "maybe")]
    Maybeboard,
}

impl From<TargetZone> for Zone {
    fn from(z: TargetZone) -> Self {
        match z {
            TargetZone::Commander => Zone::Commander,
            TargetZone::Companion => Zone::Companion,
            TargetZone::Main => Zone::Main,
            TargetZone::Sideboard => Zone::Sideboard,
            TargetZone::Maybeboard => Zone::Maybeboard,
        }
    }
}

// ---------- helpers ----------

pub(crate) fn id_out(id: i64) -> u32 {
    u32::try_from(id).unwrap_or(u32::MAX)
}

pub(crate) fn db_error(message: &str, err: DbError) -> AppError {
    match err {
        DbError::Invalid(text) => AppError::new(text.clone(), anyhow::anyhow!(text)),
        DbError::NotFound(what) => AppError::new(
            format!("That {what} no longer exists."),
            anyhow::anyhow!("{what} not found"),
        ),
        other => AppError::new(message, other),
    }
}

pub(crate) fn lock_err() -> AppError {
    AppError::new("Decks are unavailable.", anyhow::anyhow!("lock poisoned"))
}

pub(crate) fn with_user_db<T>(
    state: &AppState,
    message: &str,
    f: impl FnOnce(&UserDb) -> Result<T, DbError>,
) -> CmdResult<T> {
    let db = state.user_db.lock().map_err(|_| lock_err())?;
    f(&db).map_err(|e| db_error(message, e))
}

fn letters(c: ColorSet) -> String {
    c.to_string()
}

fn size_label(format: DeckFormat) -> String {
    match format.rules().size {
        DeckSize::Exactly(n) => format!("{n} cards"),
        DeckSize::AtLeast(n) => format!("{n}+ cards"),
        DeckSize::Any => "Any size".to_owned(),
    }
}

/// Builds the full view of a deck. Works without card data (every card is then
/// unknown).
fn build_view(
    id: i64,
    deck: &Deck,
    history: &History,
    view: String,
    card_db: Option<&CardDb>,
    tag_suggestions: Vec<String>,
    guidance: &Guidance,
) -> Result<DeckView, DbError> {
    let cards: CardMap = match card_db {
        Some(db) => db.card_facts(deck.oracle_ids())?,
        None => CardMap::new(),
    };
    let card_tags = synergy::deck_tags(deck, card_db);
    let problems = validate(deck, &cards);
    let flagged: HashSet<&str> = problems
        .iter()
        .flat_map(|p| p.cards.iter().map(String::as_str))
        .collect();

    let mut printings: HashMap<(String, Option<String>), Option<PrintingInfo>> = HashMap::new();
    let mut entries = Vec::with_capacity(deck.entries.len());
    for e in &deck.entries {
        let display = match card_db {
            Some(db) => db.card_display(&e.oracle_id)?,
            None => None,
        };
        let printing = match card_db {
            Some(db) => {
                let key = (e.oracle_id.clone(), e.printing_id.clone());
                if let Some(p) = printings.get(&key) {
                    p.clone()
                } else {
                    let p = db.entry_printing(&e.oracle_id, e.printing_id.as_deref())?;
                    printings.insert(key, p.clone());
                    p
                }
            }
            None => None,
        };
        let mut view = entry_view(e, display, printing, flagged.contains(e.oracle_id.as_str()));
        if let Some(tags) = card_tags.get(&e.oracle_id) {
            view.suggested_tags = synergy::staple_labels(tags);
        }
        entries.push(view);
    }

    let price_of = |e: &Entry| {
        printings
            .get(&(e.oracle_id.clone(), e.printing_id.clone()))
            .and_then(|p| p.as_ref())
            .and_then(|p| p.price_usd)
    };
    let stats = DeckStats::compute(deck, &cards, price_of);
    let hints = synergy::deck_hints(
        deck,
        &stats,
        &card_tags,
        guidance.level,
        &guidance.dismissed,
    );

    let commanders: Vec<_> = deck
        .zone(Zone::Commander)
        .filter_map(|e| cards.get(&e.oracle_id))
        .collect();
    let identity = (deck.format.has_commander() && !commanders.is_empty()).then(|| {
        let bits = commanders
            .iter()
            .fold(0u8, |acc, c| acc | c.identity.bits());
        letters(ColorSet::from_bits(bits))
    });

    let prices_as_of = card_db
        .and_then(|db| db.provenance().ok().flatten())
        .map(|p| p.updated_at.date().to_string());

    Ok(DeckView {
        id: id_out(id),
        name: deck.name.clone(),
        format: deck.format,
        description: deck.description.clone(),
        description_html: markdown::render(&deck.description),
        entries,
        problems,
        stats,
        identity,
        can_undo: history.can_undo(),
        can_redo: history.can_redo(),
        view,
        prices_as_of,
        tag_suggestions,
        hints,
    })
}

fn entry_view(
    e: &Entry,
    display: Option<grimoire_db::card::CardDisplay>,
    printing: Option<PrintingInfo>,
    flagged: bool,
) -> EntryView {
    let known = display.is_some();
    let d = display.unwrap_or_else(|| grimoire_db::card::CardDisplay {
        name: e.name.clone(),
        mana_cost: None,
        cmc: 0.0,
        type_line: String::new(),
        oracle_text: String::new(),
        power: None,
        toughness: None,
        loyalty: None,
        layout: String::new(),
        colors: ColorSet::COLORLESS,
        identity: ColorSet::COLORLESS,
    });
    EntryView {
        zone: e.zone,
        oracle_id: e.oracle_id.clone(),
        name: if known { d.name } else { e.name.clone() },
        quantity: e.quantity,
        note: e.note.clone(),
        note_html: markdown::render(&e.note),
        tags: e.tags.clone(),
        chosen_printing: e.printing_id.clone(),
        known,
        mana_cost: d.mana_cost,
        cmc: d.cmc,
        primary_type: if known {
            primary_type(&d.type_line)
        } else {
            PrimaryType::Other
        },
        type_line: d.type_line,
        oracle_text: d.oracle_text,
        colors: letters(d.colors),
        identity: letters(d.identity),
        power: d.power,
        toughness: d.toughness,
        loyalty: d.loyalty,
        layout: d.layout,
        printing: printing.map(PrintingView::from),
        flagged,
        suggested_tags: Vec::new(),
    }
}

/// The deck as it is now: the open copy if there is one, else the stored one.
pub(crate) fn deck_snapshot(state: &AppState, open: &OpenDecks, id: i64) -> CmdResult<Deck> {
    if let Some(d) = open.0.lock().map_err(|_| lock_err())?.get(&id) {
        return Ok(d.deck.clone());
    }
    with_user_db(state, "The deck could not be loaded.", |db| {
        db.load_deck(id)
    })
    .map(|s| s.deck)
}

/// Runs `f` on the open deck (loading it first), then saves and returns the view.
pub(crate) fn with_deck(
    state: &AppState,
    open: &OpenDecks,
    id: u32,
    f: impl FnOnce(&mut OpenDeck) -> CmdResult<()>,
) -> CmdResult<DeckView> {
    let id = i64::from(id);
    let mut decks = open.0.lock().map_err(|_| lock_err())?;
    let open_deck = match decks.entry(id) {
        MapEntry::Occupied(o) => o.into_mut(),
        MapEntry::Vacant(v) => {
            let stored = with_user_db(state, "The deck could not be loaded.", |db| {
                db.load_deck(id)
            })?;
            v.insert(OpenDeck {
                deck: stored.deck,
                history: History::default(),
            })
        }
    };
    let before = open_deck.deck.clone();
    f(open_deck)?;
    let (view_prefs, tags, guidance) = {
        let user = state.user_db.lock().map_err(|_| lock_err())?;
        if open_deck.deck != before
            && let Err(err) = user.save_deck(id, &open_deck.deck)
        {
            // Forget the in-memory copy so the next open shows what was saved.
            decks.remove(&id);
            return Err(db_error("The deck could not be saved.", err));
        }
        let stored = user
            .load_deck(id)
            .map_err(|e| db_error("The deck could not be loaded.", e))?;
        let tags = user.used_tags().unwrap_or_default();
        let guidance = Guidance {
            level: user.settings().guidance_level,
            dismissed: user.dismissed(id, synergy::HINT).unwrap_or_default(),
        };
        (stored.view, tags, guidance)
    };
    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    build_view(
        id,
        &open_deck.deck,
        &open_deck.history,
        view_prefs,
        card_db.as_ref(),
        tags,
        &guidance,
    )
    .map_err(|e| AppError::new("The deck could not be shown.", e))
}

pub(crate) fn edit_error(err: grimoire_core::deck::EditError) -> AppError {
    AppError::new(err.to_string(), err)
}

/// Pins the images of every card in a deck outside the trash so the cache
/// never evicts them (IMG-04). Runs in the background.
pub fn refresh_pins(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let cards = match state.user_db.lock() {
            Ok(db) => db.deck_cards().unwrap_or_default(),
            Err(_) => return,
        };
        let mut keys = Vec::new();
        if let Ok(card_db) = state.card_db.lock()
            && let Some(db) = card_db.as_ref()
        {
            for (oracle_id, chosen) in &cards {
                if let Ok(Some(p)) = db.entry_printing(oracle_id, chosen.as_deref()) {
                    for face in 0..p.image_faces.max(1) {
                        keys.push(ImageKey::Card {
                            printing_id: p.printing_id.clone(),
                            size: ImageSize::Normal,
                            face,
                        });
                    }
                }
            }
        }
        if let Err(err) = state.images.set_pins(PIN_OWNER, &keys) {
            tracing::warn!(%err, "could not pin deck images");
        }
    });
}

// ---------- commands: library ----------

/// The deck formats, in display order (DECK-02).
#[tauri::command]
pub fn deck_formats() -> Vec<FormatInfo> {
    DeckFormat::ALL
        .into_iter()
        .map(|f| FormatInfo {
            format: f,
            label: f.label().to_owned(),
            has_commander: f.has_commander(),
            size: size_label(f),
        })
        .collect()
}

/// Folders and decks, trashed decks included (DECK-01).
#[tauri::command]
pub fn list_library(state: State<'_, AppState>) -> CmdResult<Library> {
    with_user_db(&state, "The deck library could not be loaded.", |db| {
        let folders = db
            .folders()?
            .into_iter()
            .map(|f| FolderInfo {
                id: id_out(f.id),
                parent_id: f.parent_id.map(id_out),
                name: f.name,
            })
            .collect();
        let decks = db
            .deck_summaries()?
            .into_iter()
            .map(|d| DeckInfo {
                id: id_out(d.id),
                folder_id: d.folder_id.map(id_out),
                name: d.name,
                format: d.format,
                cards: d.cards,
                commanders: d.commanders,
                updated_at: d.updated_at,
                trashed: d.deleted_at.is_some(),
            })
            .collect();
        Ok(Library { folders, decks })
    })
}

#[tauri::command]
pub fn create_deck(
    state: State<'_, AppState>,
    name: String,
    format: DeckFormat,
    folder_id: Option<u32>,
) -> CmdResult<u32> {
    with_user_db(&state, "The deck could not be created.", |db| {
        db.create_deck(&name, format, folder_id.map(i64::from))
    })
    .map(id_out)
}

#[tauri::command]
pub fn duplicate_deck(app: AppHandle, state: State<'_, AppState>, id: u32) -> CmdResult<u32> {
    let new_id = with_user_db(&state, "The deck could not be copied.", |db| {
        db.duplicate_deck(i64::from(id))
    })?;
    refresh_pins(&app);
    Ok(id_out(new_id))
}

#[tauri::command]
pub fn move_deck(state: State<'_, AppState>, id: u32, folder_id: Option<u32>) -> CmdResult<()> {
    with_user_db(&state, "The deck could not be moved.", |db| {
        db.move_deck(i64::from(id), folder_id.map(i64::from))
    })
}

#[tauri::command]
pub fn trash_deck(app: AppHandle, state: State<'_, AppState>, id: u32) -> CmdResult<()> {
    with_user_db(&state, "The deck could not be moved to the trash.", |db| {
        db.trash_deck(i64::from(id))
    })?;
    refresh_pins(&app);
    Ok(())
}

#[tauri::command]
pub fn restore_deck(app: AppHandle, state: State<'_, AppState>, id: u32) -> CmdResult<()> {
    with_user_db(&state, "The deck could not be restored.", |db| {
        db.restore_deck(i64::from(id))
    })?;
    refresh_pins(&app);
    Ok(())
}

#[tauri::command]
pub fn purge_deck(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
) -> CmdResult<()> {
    with_user_db(&state, "The deck could not be deleted.", |db| {
        db.purge_deck(i64::from(id))
    })?;
    if let Ok(mut decks) = open.0.lock() {
        decks.remove(&i64::from(id));
    }
    Ok(())
}

/// Deletes every deck in the trash for good; returns how many.
#[tauri::command]
pub fn empty_trash(state: State<'_, AppState>, open: State<'_, OpenDecks>) -> CmdResult<u32> {
    let n = with_user_db(
        &state,
        "The trash could not be emptied.",
        UserDb::empty_trash,
    )?;
    let ids: Vec<i64> = with_user_db(&state, "The deck library could not be loaded.", |db| {
        Ok(db.deck_summaries()?.into_iter().map(|d| d.id).collect())
    })?;
    if let Ok(mut decks) = open.0.lock() {
        decks.retain(|id, _| ids.contains(id));
    }
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

#[tauri::command]
pub fn create_folder(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<u32>,
) -> CmdResult<u32> {
    with_user_db(&state, "The folder could not be created.", |db| {
        db.create_folder(&name, parent_id.map(i64::from))
    })
    .map(id_out)
}

#[tauri::command]
pub fn rename_folder(state: State<'_, AppState>, id: u32, name: String) -> CmdResult<()> {
    with_user_db(&state, "The folder could not be renamed.", |db| {
        db.rename_folder(i64::from(id), &name)
    })
}

#[tauri::command]
pub fn move_folder(state: State<'_, AppState>, id: u32, parent_id: Option<u32>) -> CmdResult<()> {
    with_user_db(&state, "The folder could not be moved.", |db| {
        db.move_folder(i64::from(id), parent_id.map(i64::from))
    })
}

/// Deletes a folder; its decks and subfolders move up a level.
#[tauri::command]
pub fn delete_folder(state: State<'_, AppState>, id: u32) -> CmdResult<()> {
    with_user_db(&state, "The folder could not be deleted.", |db| {
        db.delete_folder(i64::from(id))
    })
}

// ---------- commands: editor ----------

#[tauri::command]
pub fn open_deck(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
) -> CmdResult<DeckView> {
    with_deck(&state, &open, id, |_| Ok(()))
}

/// Applies one edit (undoable) and saves the deck (DECK-10).
#[tauri::command]
pub fn edit_deck(
    app: AppHandle,
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
    edit: DeckEdit,
) -> CmdResult<DeckView> {
    let pins = matches!(
        edit,
        DeckEdit::Add { .. } | DeckEdit::SetPrinting { .. } | DeckEdit::Batch { .. }
    );
    let view = with_deck(&state, &open, id, |d| {
        d.history.apply(&mut d.deck, &edit).map_err(edit_error)
    })?;
    if pins {
        refresh_pins(&app);
    }
    Ok(view)
}

#[tauri::command]
pub fn undo_deck(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
) -> CmdResult<DeckView> {
    with_deck(&state, &open, id, |d| {
        d.history.undo(&mut d.deck).map_err(edit_error)
    })
}

#[tauri::command]
pub fn redo_deck(
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
) -> CmdResult<DeckView> {
    with_deck(&state, &open, id, |d| {
        d.history.redo(&mut d.deck).map_err(edit_error)
    })
}

/// Adds the card a typed line names, like "3 Lightning Bolt" (DECK-04). A zone
/// in the line itself (`SB:`, `*CMDR*`) wins over `zone`.
#[tauri::command]
pub fn quick_add(
    app: AppHandle,
    state: State<'_, AppState>,
    open: State<'_, OpenDecks>,
    id: u32,
    line: String,
    zone: TargetZone,
) -> CmdResult<DeckView> {
    let parsed =
        grimoire_formats::parse_line(&line).map_err(|e| AppError::new(e.to_string(), e))?;
    let resolved = {
        let card_db = state.card_db.lock().map_err(|_| lock_err())?;
        let db = card_db.as_ref().ok_or_else(|| {
            AppError::new(
                "Card data is not installed yet.",
                anyhow::anyhow!("no card database"),
            )
        })?;
        grimoire_formats::resolve_line(db, &parsed).map_err(|e| match e {
            grimoire_formats::ResolveError::NotFound { .. } => AppError::new(e.to_string(), e),
            other => AppError::new("The card could not be looked up.", other),
        })?
    };
    let edit = DeckEdit::Add {
        zone: resolved.zone.unwrap_or_else(|| zone.into()),
        oracle_id: resolved.oracle_id,
        name: resolved.name,
        count: resolved.count,
        printing_id: resolved.printing_id,
    };
    let view = with_deck(&state, &open, id, |d| {
        d.history.apply(&mut d.deck, &edit).map_err(edit_error)
    })?;
    refresh_pins(&app);
    Ok(view)
}

/// Saves the deck view preferences (grouping, sorting, layout).
#[tauri::command]
pub fn set_deck_view(state: State<'_, AppState>, id: u32, view: String) -> CmdResult<()> {
    with_user_db(&state, "The deck view could not be saved.", |db| {
        db.set_deck_view(i64::from(id), &view)
    })
}

/// Every English printing of a card, newest first (printing picker, DECK-05).
#[tauri::command]
pub fn card_printings(
    state: State<'_, AppState>,
    oracle_id: String,
) -> CmdResult<Vec<PrintingView>> {
    let card_db = state.card_db.lock().map_err(|_| lock_err())?;
    let Some(db) = card_db.as_ref() else {
        return Ok(Vec::new());
    };
    db.printings_of(&oracle_id)
        .map(|v| v.into_iter().map(PrintingView::from).collect())
        .map_err(|e| AppError::new("The printings could not be loaded.", e))
}

/// Renders Markdown for a live preview (DECK-06).
#[tauri::command]
pub fn render_markdown(text: String) -> String {
    markdown::render(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_without_card_data_marks_cards_unknown() {
        let mut deck = Deck::new("Elves", DeckFormat::Commander);
        let mut e = Entry::new(Zone::Main, "o-1", "Llanowar Elves", 2);
        e.note = "**best**".into();
        deck.entries.push(e);
        let view = build_view(
            7,
            &deck,
            &History::default(),
            "{}".into(),
            None,
            vec![],
            &Guidance::default(),
        )
        .unwrap();
        assert_eq!(view.id, 7);
        assert_eq!(view.entries.len(), 1);
        let entry = &view.entries[0];
        assert!(!entry.known);
        assert!(entry.flagged);
        assert_eq!(entry.name, "Llanowar Elves");
        assert_eq!(entry.note_html, "<p><strong>best</strong></p>\n");
        assert!(
            view.problems
                .iter()
                .any(|p| p.message.contains("Llanowar Elves"))
        );
        assert_eq!(view.identity, None);
    }

    #[test]
    fn format_list_covers_every_format() {
        let list = deck_formats();
        assert_eq!(list.len(), DeckFormat::ALL.len());
        assert_eq!(list[0].size, "100 cards");
        assert!(list.iter().any(|f| f.size == "60+ cards"));
    }
}
