//! Streaming ingest of bulk files into a new card database (DATA-03, DATA-04).

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use grimoire_core::{CancelFlag, ColorSet, DataProvenance};
use grimoire_db::card::{
    CardDbBuilder, NewCard, NewFace, NewPrinting, NewRuling, NewSet, NewSymbol,
};
use grimoire_db::{CardStore, DbError};
use serde_json::value::RawValue;
use time::OffsetDateTime;

use crate::images;
use crate::model::{Card, Face, Ruling, SetList, SymbolList};
use crate::records::{RecordError, for_each_record};

/// How often (in records) progress is reported.
const PROGRESS_EVERY: u64 = 2_000;
/// How many skipped records are logged individually.
const LOG_SKIPS: u64 = 10;

/// Errors that abort an ingest. The live database is never touched.
#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("could not open {path}: {source}")]
    Open {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("reading {what}: {source}")]
    Read {
        what: &'static str,
        #[source]
        source: RecordError<StepError>,
    },
    #[error("the sets list is not valid JSON: {0}")]
    Sets(#[source] serde_json::Error),
    #[error("the symbol list is not valid JSON: {0}")]
    Symbols(#[source] serde_json::Error),
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("the card data update was cancelled")]
    Cancelled,
    #[error("the bulk file contained no cards")]
    Empty,
    #[error("the tagging rules are broken: {0}")]
    Rules(#[from] grimoire_synergy::RuleError),
}

/// Failure inside the per-record callback.
#[derive(Debug, thiserror::Error)]
pub enum StepError {
    #[error(transparent)]
    Db(#[from] DbError),
    #[error("cancelled")]
    Cancelled,
}

impl IngestError {
    fn from_read(what: &'static str, e: RecordError<StepError>) -> Self {
        match e {
            RecordError::Callback(StepError::Cancelled) => IngestError::Cancelled,
            RecordError::Callback(StepError::Db(db)) => IngestError::Db(db),
            other => IngestError::Read {
                what,
                source: other,
            },
        }
    }
}

/// Which part of the ingest is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IngestStage {
    Sets,
    Cards,
    Rulings,
    /// Building indexes and the full-text index; no finer progress available.
    Indexing,
}

/// Progress report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IngestProgress {
    pub stage: IngestStage,
    pub records: u64,
    /// Bytes of the (possibly compressed) input consumed so far.
    pub bytes_read: u64,
    pub bytes_total: u64,
}

/// Inputs on disk.
#[derive(Debug, Clone, Copy)]
pub struct IngestFiles<'a> {
    pub cards: &'a Path,
    pub rulings: Option<&'a Path>,
    /// A saved `GET /sets` response.
    pub sets: Option<&'a Path>,
    /// A saved `GET /symbology` response.
    pub symbols: Option<&'a Path>,
}

/// Facts about the inputs, recorded as provenance (DATA-08).
#[derive(Debug, Clone)]
pub struct IngestMeta {
    pub bulk_type: String,
    pub updated_at: OffsetDateTime,
    pub rulings_updated_at: Option<OffsetDateTime>,
}

/// Counts from loading the cards file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardStats {
    pub records: u64,
    pub cards: u64,
    pub printings: u64,
    pub skipped: u64,
}

/// Builds a new card database from files and swaps it in (DATA-05). On any error
/// or cancel the partial build is discarded and the live database is untouched.
pub fn ingest_files(
    store: &CardStore,
    files: IngestFiles<'_>,
    meta: &IngestMeta,
    progress: &mut dyn FnMut(IngestProgress),
    cancel: &CancelFlag,
) -> Result<DataProvenance, IngestError> {
    let started = std::time::Instant::now();
    let mut builder = store.begin_build()?;

    if let Some(path) = files.sets {
        progress(IngestProgress {
            stage: IngestStage::Sets,
            records: 0,
            bytes_read: 0,
            bytes_total: 0,
        });
        let bytes = std::fs::read(path).map_err(|source| open_err(path, source))?;
        load_sets(&builder, &bytes)?;
    }
    if let Some(path) = files.symbols {
        let bytes = std::fs::read(path).map_err(|source| open_err(path, source))?;
        load_symbols(&builder, &bytes)?;
    }

    let (reader, total) = open_counted(files.cards)?;
    let stats = load_cards(
        &builder,
        reader.0,
        &mut |records| {
            progress(IngestProgress {
                stage: IngestStage::Cards,
                records,
                bytes_read: reader.1.load(Ordering::Relaxed),
                bytes_total: total,
            })
        },
        cancel,
    )?;
    if stats.cards == 0 {
        return Err(IngestError::Empty);
    }

    if let Some(path) = files.rulings {
        let (reader, total) = open_counted(path)?;
        load_rulings(
            &builder,
            reader.0,
            &mut |records| {
                progress(IngestProgress {
                    stage: IngestStage::Rulings,
                    records,
                    bytes_read: reader.1.load(Ordering::Relaxed),
                    bytes_total: total,
                })
            },
            cancel,
        )?;
    }

    if cancel.is_cancelled() {
        return Err(IngestError::Cancelled);
    }
    progress(IngestProgress {
        stage: IngestStage::Indexing,
        records: stats.records,
        bytes_read: total,
        bytes_total: total,
    });
    tag_build(&mut builder)?;
    let built = builder.finish(DataProvenance {
        bulk_type: meta.bulk_type.clone(),
        updated_at: meta.updated_at,
        downloaded_at: OffsetDateTime::now_utc(),
        rulings_updated_at: meta.rulings_updated_at,
        card_count: 0,
        printing_count: 0,
        set_count: 0,
        ruling_count: 0,
    })?;
    // Last chance to back out before the swap.
    if cancel.is_cancelled() {
        return Err(IngestError::Cancelled);
    }
    let provenance = built.provenance.clone();
    store.commit(built)?;
    tracing::info!(
        cards = provenance.card_count,
        printings = provenance.printing_count,
        rulings = provenance.ruling_count,
        skipped = stats.skipped,
        elapsed_ms = started.elapsed().as_millis(),
        "card data ingested"
    );
    Ok(provenance)
}

fn open_err(path: &Path, source: std::io::Error) -> IngestError {
    IngestError::Open {
        path: path.display().to_string(),
        source,
    }
}

/// A reader that counts bytes consumed, for progress.
pub struct Counted<R>(R, Arc<AtomicU64>);

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

type CountedFile = (Counted<File>, Arc<AtomicU64>);

fn open_counted(path: &Path) -> Result<(CountedFile, u64), IngestError> {
    let file = File::open(path).map_err(|source| open_err(path, source))?;
    let total = file.metadata().map(|m| m.len()).unwrap_or(0);
    let counter = Arc::new(AtomicU64::new(0));
    Ok(((Counted(file, counter.clone()), counter), total))
}

/// Loads a `/sets` response.
/// Derives mechanic tags for every card (SYN-01) before the build is
/// finished, so a new card file is never live without them.
fn tag_build(builder: &mut CardDbBuilder) -> Result<(), IngestError> {
    builder.build_indexes()?;
    let (cards, type_lines) = builder.tag_inputs()?;
    let started = std::time::Instant::now();
    let tagged = grimoire_synergy::tag_cards(
        cards.into_iter().map(|c| {
            (
                c.card_id,
                grimoire_synergy::CardText {
                    name: c.name,
                    layout: c.layout,
                    type_line: c.type_line,
                    oracle_text: c.text,
                    keywords: c.keywords,
                },
            )
        }),
        &type_lines,
    )?;
    let info: Vec<(&str, &str, &str)> = tagged
        .info
        .iter()
        .map(|i| (i.tag.as_str(), i.label.as_str(), i.kind))
        .collect();
    builder.store_tags(&tagged.cards, &info, &tagged.rules)?;
    tracing::info!(
        cards = tagged.cards.len(),
        ms = started.elapsed().as_millis() as u64,
        "cards tagged"
    );
    Ok(())
}

pub fn load_sets(builder: &CardDbBuilder, json: &[u8]) -> Result<usize, IngestError> {
    let list: SetList<'_> = serde_json::from_slice(json).map_err(IngestError::Sets)?;
    for s in &list.data {
        builder.upsert_set(&NewSet {
            code: &s.code,
            scryfall_id: s.id.as_deref(),
            name: &s.name,
            set_type: s.set_type.as_deref(),
            released_at: s.released_at.as_deref(),
            card_count: s.card_count,
            parent_set_code: s.parent_set_code.as_deref(),
            block: s.block.as_deref(),
            icon_svg_uri: s.icon_svg_uri.as_deref(),
            digital: s.digital,
        })?;
    }
    Ok(list.data.len())
}

/// Loads a `/symbology` response.
pub fn load_symbols(builder: &CardDbBuilder, json: &[u8]) -> Result<usize, IngestError> {
    let list: SymbolList<'_> = serde_json::from_slice(json).map_err(IngestError::Symbols)?;
    for s in &list.data {
        builder.insert_symbol(&NewSymbol {
            symbol: &s.symbol,
            english: s.english.as_deref(),
            svg_uri: s.svg_uri.as_deref(),
            mana_value: s.mana_value,
            colors: ColorSet::from_letters_lossy(s.colors.iter().map(|c| c.as_ref())),
        })?;
    }
    Ok(list.data.len())
}

/// Streams a Default Cards file into `builder`.
pub fn load_cards(
    builder: &CardDbBuilder,
    reader: impl Read,
    progress: &mut dyn FnMut(u64),
    cancel: &CancelFlag,
) -> Result<CardStats, IngestError> {
    let mut stats = CardStats::default();
    let mut card_ids: HashMap<String, i64> = HashMap::with_capacity(40_000);
    let mut sets_seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    for_each_record(reader, |raw| {
        if cancel.is_cancelled() {
            return Err(StepError::Cancelled);
        }
        stats.records += 1;
        if stats.records.is_multiple_of(PROGRESS_EVERY) {
            progress(stats.records);
        }
        let card: Card<'_> = match serde_json::from_str(raw) {
            Ok(c) => c,
            Err(err) => {
                skip(&mut stats, &format!("unreadable record: {err}"));
                return Ok(());
            }
        };
        let Some(norm) = normalize_card(&card) else {
            skip(
                &mut stats,
                &format!("{} ({}) has no Oracle ID", card.name, card.id),
            );
            return Ok(());
        };

        if !sets_seen.contains(card.set.as_ref()) {
            builder.insert_set_if_missing(&NewSet {
                code: &card.set,
                scryfall_id: card.set_id.as_deref(),
                name: card.set_name.as_deref().unwrap_or(&card.set),
                set_type: card.set_type.as_deref(),
                ..Default::default()
            })?;
            sets_seen.insert(card.set.to_string());
        }

        let card_id = match card_ids.get(norm.card.oracle_id) {
            Some(id) => *id,
            None => {
                let id = builder.insert_card(&norm.card, &norm.faces)?;
                card_ids.insert(norm.card.oracle_id.to_owned(), id);
                stats.cards += 1;
                id
            }
        };
        let printing = normalize_printing(&card);
        builder.insert_printing(card_id, &printing.row(&card), raw.as_bytes())?;
        stats.printings += 1;
        Ok(())
    })
    .map_err(|e| IngestError::from_read("cards", e))?;
    progress(stats.records);
    Ok(stats)
}

/// Streams a Rulings file into `builder`. Returns the number of rulings.
pub fn load_rulings(
    builder: &CardDbBuilder,
    reader: impl Read,
    progress: &mut dyn FnMut(u64),
    cancel: &CancelFlag,
) -> Result<u64, IngestError> {
    let mut count = 0u64;
    let mut skipped = 0u64;
    for_each_record(reader, |raw| {
        if cancel.is_cancelled() {
            return Err(StepError::Cancelled);
        }
        match serde_json::from_str::<Ruling<'_>>(raw) {
            Ok(r) => {
                builder.insert_ruling(&NewRuling {
                    oracle_id: &r.oracle_id,
                    source: r.source.as_deref().unwrap_or("scryfall"),
                    published_at: r.published_at.as_deref().unwrap_or(""),
                    comment: &r.comment,
                })?;
                count += 1;
                if count.is_multiple_of(PROGRESS_EVERY * 5) {
                    progress(count);
                }
            }
            Err(err) => {
                skipped += 1;
                if skipped <= LOG_SKIPS {
                    tracing::warn!(%err, "skipping unreadable ruling");
                }
            }
        }
        Ok(())
    })
    .map_err(|e| IngestError::from_read("rulings", e))?;
    progress(count);
    Ok(count)
}

fn skip(stats: &mut CardStats, why: &str) {
    stats.skipped += 1;
    if stats.skipped <= LOG_SKIPS {
        tracing::warn!(why, "skipping card record");
    }
}

/// A card's Oracle-level data, normalized.
#[derive(Debug)]
pub struct NormalizedCard<'c> {
    pub card: NewCard<'c>,
    pub faces: Vec<NewFace<'c>>,
}

fn colors(letters: Option<&Vec<std::borrow::Cow<'_, str>>>) -> Option<ColorSet> {
    letters.map(|v| ColorSet::from_letters_lossy(v.iter().map(|s| s.as_ref())))
}

const EMPTY_LIST: &str = "[]";

/// Maps a Scryfall card object to Oracle-level rows. Returns `None` when no
/// Oracle ID can be found.
///
/// - Reversible cards carry their Oracle data only on the faces; face 0 is used.
/// - Multi-face cards (transform, MDFC…) have no top-level mana cost or stats;
///   the front face supplies them, and every face gets a `faces` row.
pub fn normalize_card<'c>(c: &'c Card<'_>) -> Option<NormalizedCard<'c>> {
    let faces = c.card_faces.as_deref().unwrap_or(&[]);
    let front: Option<&Face<'_>> = faces.first();
    let legalities: Vec<(&str, &str)> = c
        .legalities
        .iter()
        .map(|(k, v)| (k.as_ref(), v.as_ref()))
        .collect();
    let keywords = c.keywords.map_or(EMPTY_LIST, |r| r.get());
    let produced_mana = c.produced_mana.map(|r| r.get());
    let color_identity = ColorSet::from_letters_lossy(c.color_identity.iter().map(|s| s.as_ref()));

    if c.layout == "reversible_card" {
        let face = front?;
        let oracle_id = c.oracle_id.as_deref().or(face.oracle_id.as_deref())?;
        return Some(NormalizedCard {
            card: NewCard {
                oracle_id,
                name: &face.name,
                layout: face.layout.as_deref().unwrap_or("normal"),
                mana_cost: face.mana_cost.as_deref(),
                cmc: face.cmc.or(c.cmc).unwrap_or(0.0),
                type_line: face.type_line.as_deref().unwrap_or(""),
                oracle_text: face.oracle_text.as_deref(),
                colors: colors(face.colors.as_ref()).unwrap_or_default(),
                color_identity,
                color_indicator: colors(face.color_indicator.as_ref()),
                keywords,
                produced_mana,
                power: face.power.as_deref(),
                toughness: face.toughness.as_deref(),
                loyalty: face.loyalty.as_deref(),
                defense: face.defense.as_deref(),
                hand_modifier: c.hand_modifier.as_deref(),
                life_modifier: c.life_modifier.as_deref(),
                reserved: c.reserved,
                game_changer: c.game_changer,
                edhrec_rank: c.edhrec_rank,
                legalities,
            },
            faces: Vec::new(),
        });
    }

    let oracle_id = c
        .oracle_id
        .as_deref()
        .or_else(|| front.and_then(|f| f.oracle_id.as_deref()))?;
    let from_front = |top: &'c Option<std::borrow::Cow<'_, str>>,
                      pick: fn(&'c Face<'_>) -> &'c Option<std::borrow::Cow<'c, str>>|
     -> Option<&'c str> {
        top.as_deref()
            .or_else(|| front.and_then(|f| pick(f).as_deref()))
    };

    Some(NormalizedCard {
        card: NewCard {
            oracle_id,
            name: &c.name,
            layout: &c.layout,
            mana_cost: from_front(&c.mana_cost, |f| &f.mana_cost),
            cmc: c.cmc.unwrap_or(0.0),
            type_line: c.type_line.as_deref().unwrap_or(""),
            oracle_text: c.oracle_text.as_deref(),
            colors: colors(c.colors.as_ref())
                .or_else(|| front.and_then(|f| colors(f.colors.as_ref())))
                .unwrap_or_default(),
            color_identity,
            color_indicator: colors(c.color_indicator.as_ref()),
            keywords,
            produced_mana,
            power: from_front(&c.power, |f| &f.power),
            toughness: from_front(&c.toughness, |f| &f.toughness),
            loyalty: from_front(&c.loyalty, |f| &f.loyalty),
            defense: from_front(&c.defense, |f| &f.defense),
            hand_modifier: c.hand_modifier.as_deref(),
            life_modifier: c.life_modifier.as_deref(),
            reserved: c.reserved,
            game_changer: c.game_changer,
            edhrec_rank: c.edhrec_rank,
            legalities,
        },
        faces: faces
            .iter()
            .map(|f| NewFace {
                name: &f.name,
                mana_cost: f.mana_cost.as_deref(),
                type_line: f.type_line.as_deref(),
                oracle_text: f.oracle_text.as_deref(),
                colors: colors(f.colors.as_ref()),
                color_indicator: colors(f.color_indicator.as_ref()),
                power: f.power.as_deref(),
                toughness: f.toughness.as_deref(),
                loyalty: f.loyalty.as_deref(),
                defense: f.defense.as_deref(),
            })
            .collect(),
    })
}

/// Printing fields that need owned values (assembled JSON, parsed prices).
pub struct NormalizedPrinting {
    image_version: Option<String>,
    image_sides: Option<String>,
    image_uris: Option<String>,
    price_usd: Option<f64>,
    price_usd_foil: Option<f64>,
    price_usd_etched: Option<f64>,
}

/// Builds printing-level values. Image URIs are stored compactly (version +
/// face sides) when they fit Scryfall's URL template, otherwise as a JSON array
/// of image URI objects indexed by face.
pub fn normalize_printing(c: &Card<'_>) -> NormalizedPrinting {
    let per_face: Vec<Option<&RawValue>> = match (c.image_uris, c.card_faces.as_deref()) {
        (Some(top), _) => vec![Some(top)],
        (None, Some(faces)) if faces.iter().any(|f| f.image_uris.is_some()) => {
            faces.iter().map(|f| f.image_uris).collect()
        }
        _ => Vec::new(),
    };
    let compact: Option<Vec<images::CompactFace>> = (!per_face.is_empty())
        .then(|| {
            per_face
                .iter()
                .map(|raw| {
                    let map: BTreeMap<String, String> =
                        serde_json::from_str(raw.as_ref()?.get()).ok()?;
                    images::compact_face(&c.id, &map)
                })
                .collect::<Option<Vec<_>>>()
        })
        .flatten()
        .filter(|faces| faces.iter().all(|f| f.version == faces[0].version));
    let (image_version, image_sides, image_uris) = match compact {
        Some(faces) => (
            faces.first().map(|f| f.version.clone()),
            Some(
                faces
                    .iter()
                    .map(|f| f.side.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            None,
        ),
        None if per_face.is_empty() => (None, None, None),
        None => {
            let parts: Vec<&str> = per_face
                .iter()
                .map(|r| r.map_or("null", RawValue::get))
                .collect();
            (None, None, Some(format!("[{}]", parts.join(","))))
        }
    };
    let price = |p: &Option<std::borrow::Cow<'_, str>>| p.as_deref().and_then(|s| s.parse().ok());
    NormalizedPrinting {
        image_version,
        image_sides,
        image_uris,
        price_usd: price(&c.prices.usd),
        price_usd_foil: price(&c.prices.usd_foil),
        price_usd_etched: price(&c.prices.usd_etched),
    }
}

impl NormalizedPrinting {
    /// The printing row, borrowing from `c` and `self`.
    pub fn row<'a>(&'a self, c: &'a Card<'_>) -> NewPrinting<'a> {
        NewPrinting {
            scryfall_id: &c.id,
            set_code: &c.set,
            collector_number: &c.collector_number,
            lang: &c.lang,
            rarity: c.rarity.as_deref().unwrap_or("common"),
            artist: c.artist.as_deref(),
            released_at: &c.released_at,
            image_status: c.image_status.as_deref(),
            image_version: self.image_version.as_deref(),
            image_sides: self.image_sides.as_deref(),
            image_uris: self.image_uris.as_deref(),
            price_usd: self.price_usd,
            price_usd_foil: self.price_usd_foil,
            price_usd_etched: self.price_usd_etched,
            finishes: c.finishes.map_or(EMPTY_LIST, |r| r.get()),
            frame: c.frame.as_deref(),
            frame_effects: c.frame_effects.map(|r| r.get()),
            border_color: c.border_color.as_deref(),
            promo_types: c.promo_types.map(|r| r.get()),
            security_stamp: c.security_stamp.as_deref(),
            watermark: c.watermark.as_deref(),
            full_art: c.full_art,
            textless: c.textless,
            promo: c.promo,
            reprint: c.reprint,
            digital: c.digital,
            oversized: c.oversized,
            variation: c.variation,
            booster: c.booster,
            games: c.games.map_or(EMPTY_LIST, |r| r.get()),
            flavor_text: c.flavor_text.as_deref(),
            illustration_id: c.illustration_id.as_deref(),
            printed_name: c.printed_name.as_deref(),
            arena_id: c.arena_id,
            mtgo_id: c.mtgo_id,
            tcgplayer_id: c.tcgplayer_id,
            cardmarket_id: c.cardmarket_id,
        }
    }
}
