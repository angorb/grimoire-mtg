//! The subset of Scryfall's card, ruling and set objects that Grimoire models.
//!
//! Strings are `Cow` so unescaped values borrow straight from the input line.
//! Everything except identity fields is optional or defaulted: new or missing
//! fields in future bulk files must not break ingest.

use std::borrow::Cow;
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;

type Str<'a> = Cow<'a, str>;

#[derive(Debug, Deserialize)]
pub struct Card<'a> {
    #[serde(borrow)]
    pub id: Str<'a>,
    #[serde(borrow, default)]
    pub oracle_id: Option<Str<'a>>,
    #[serde(borrow)]
    pub name: Str<'a>,
    #[serde(borrow)]
    pub lang: Str<'a>,
    #[serde(borrow)]
    pub released_at: Str<'a>,
    #[serde(borrow)]
    pub layout: Str<'a>,
    #[serde(borrow, default)]
    pub mana_cost: Option<Str<'a>>,
    #[serde(default)]
    pub cmc: Option<f64>,
    #[serde(borrow, default)]
    pub type_line: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub oracle_text: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub colors: Option<Vec<Str<'a>>>,
    #[serde(borrow, default)]
    pub color_identity: Vec<Str<'a>>,
    #[serde(borrow, default)]
    pub color_indicator: Option<Vec<Str<'a>>>,
    #[serde(borrow, default)]
    pub keywords: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub produced_mana: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub power: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub toughness: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub loyalty: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub defense: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub hand_modifier: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub life_modifier: Option<Str<'a>>,
    #[serde(default)]
    pub reserved: bool,
    #[serde(default)]
    pub game_changer: bool,
    #[serde(default)]
    pub edhrec_rank: Option<i64>,
    #[serde(borrow, default)]
    pub legalities: BTreeMap<Str<'a>, Str<'a>>,
    #[serde(borrow, default)]
    pub card_faces: Option<Vec<Face<'a>>>,

    // Printing-level fields.
    #[serde(borrow)]
    pub set: Str<'a>,
    #[serde(borrow, default)]
    pub set_id: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub set_name: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub set_type: Option<Str<'a>>,
    #[serde(borrow)]
    pub collector_number: Str<'a>,
    #[serde(borrow, default)]
    pub rarity: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub artist: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub image_status: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub image_uris: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub prices: Prices<'a>,
    #[serde(borrow, default)]
    pub finishes: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub frame: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub frame_effects: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub border_color: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub promo_types: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub security_stamp: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub watermark: Option<Str<'a>>,
    #[serde(default)]
    pub full_art: bool,
    #[serde(default)]
    pub textless: bool,
    #[serde(default)]
    pub promo: bool,
    #[serde(default)]
    pub reprint: bool,
    #[serde(default)]
    pub digital: bool,
    #[serde(default)]
    pub oversized: bool,
    #[serde(default)]
    pub variation: bool,
    #[serde(default)]
    pub booster: bool,
    #[serde(borrow, default)]
    pub games: Option<&'a RawValue>,
    #[serde(borrow, default)]
    pub flavor_text: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub illustration_id: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub printed_name: Option<Str<'a>>,
    #[serde(default)]
    pub arena_id: Option<i64>,
    #[serde(default)]
    pub mtgo_id: Option<i64>,
    #[serde(default)]
    pub tcgplayer_id: Option<i64>,
    #[serde(default)]
    pub cardmarket_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct Face<'a> {
    #[serde(borrow, default)]
    pub oracle_id: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub layout: Option<Str<'a>>,
    #[serde(borrow)]
    pub name: Str<'a>,
    #[serde(borrow, default)]
    pub mana_cost: Option<Str<'a>>,
    #[serde(default)]
    pub cmc: Option<f64>,
    #[serde(borrow, default)]
    pub type_line: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub oracle_text: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub colors: Option<Vec<Str<'a>>>,
    #[serde(borrow, default)]
    pub color_indicator: Option<Vec<Str<'a>>>,
    #[serde(borrow, default)]
    pub power: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub toughness: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub loyalty: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub defense: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub image_uris: Option<&'a RawValue>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Prices<'a> {
    #[serde(borrow, default)]
    pub usd: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub usd_foil: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub usd_etched: Option<Str<'a>>,
}

#[derive(Debug, Deserialize)]
pub struct Ruling<'a> {
    #[serde(borrow)]
    pub oracle_id: Str<'a>,
    #[serde(borrow, default)]
    pub source: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub published_at: Option<Str<'a>>,
    #[serde(borrow)]
    pub comment: Str<'a>,
}

/// `GET /sets` response.
#[derive(Debug, Deserialize)]
pub struct SetList<'a> {
    #[serde(borrow)]
    pub data: Vec<Set<'a>>,
}

#[derive(Debug, Deserialize)]
pub struct Set<'a> {
    #[serde(borrow, default)]
    pub id: Option<Str<'a>>,
    #[serde(borrow)]
    pub code: Str<'a>,
    #[serde(borrow)]
    pub name: Str<'a>,
    #[serde(borrow, default)]
    pub set_type: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub released_at: Option<Str<'a>>,
    #[serde(default)]
    pub card_count: Option<i64>,
    #[serde(borrow, default)]
    pub parent_set_code: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub block: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub icon_svg_uri: Option<Str<'a>>,
    #[serde(default)]
    pub digital: bool,
}

/// `GET /symbology` response.
#[derive(Debug, Deserialize)]
pub struct SymbolList<'a> {
    #[serde(borrow)]
    pub data: Vec<Symbol<'a>>,
}

#[derive(Debug, Deserialize)]
pub struct Symbol<'a> {
    #[serde(borrow)]
    pub symbol: Str<'a>,
    #[serde(borrow, default)]
    pub english: Option<Str<'a>>,
    #[serde(borrow, default)]
    pub svg_uri: Option<Str<'a>>,
    #[serde(default)]
    pub mana_value: Option<f64>,
    #[serde(borrow, default)]
    pub colors: Vec<Str<'a>>,
}
