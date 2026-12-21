//! Syntax tree → typed filter: key aliases, value parsing and friendly errors
//! (SRCH-02, SRCH-03). Unknown keys and bad values are errors with spans, never
//! silently empty results.

use std::str::FromStr;

use grimoire_core::{ColorSet, Format};

use crate::mana::ManaCost;
use crate::syntax::{Node, Op, QueryError, Span, Term};

/// A comparison with `:` already resolved for the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    pub fn sql(self) -> &'static str {
        match self {
            Cmp::Eq => "=",
            Cmp::Ne => "<>",
            Cmp::Lt => "<",
            Cmp::Le => "<=",
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
        }
    }

    pub fn code(self) -> i64 {
        match self {
            Cmp::Eq => 0,
            Cmp::Ne => 1,
            Cmp::Lt => 2,
            Cmp::Le => 3,
            Cmp::Gt => 4,
            Cmp::Ge => 5,
        }
    }

    pub fn from_code(code: i64) -> Option<Cmp> {
        [Cmp::Eq, Cmp::Ne, Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge]
            .into_iter()
            .find(|c| c.code() == code)
    }

    fn from_op(op: Op, colon: Cmp) -> Cmp {
        match op {
            Op::Colon => colon,
            Op::Eq => Cmp::Eq,
            Op::Ne => Cmp::Ne,
            Op::Lt => Cmp::Lt,
            Op::Le => Cmp::Le,
            Op::Gt => Cmp::Gt,
            Op::Ge => Cmp::Ge,
        }
    }
}

/// Which color field a color term looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorField {
    Colors,
    Identity,
}

/// What a color term asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorQuery {
    Set(Cmp, ColorSet),
    /// Two or more colors (`c:m`).
    Multicolor,
}

/// Numeric card fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumField {
    ManaValue,
    Power,
    Toughness,
    Loyalty,
}

/// Right-hand side of a numeric comparison: a number or another field
/// (`pow>tou`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NumValue {
    Number(f64),
    Field(NumField),
}

/// Legality checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegalStatus {
    /// Legal or restricted (`f:`, `legal:`).
    Playable,
    Banned,
}

/// `is:` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IsKind {
    Commander,
    Partner,
    Background,
    Companion,
    GameChanger,
    Reserved,
    DoubleFaced,
    Mdfc,
    Transform,
    Split,
    Flip,
    Meld,
    Adventure,
    Leveler,
    Token,
    Permanent,
    Spell,
    Promo,
    Digital,
    Reprint,
    FullArt,
    Foil,
    NonFoil,
    /// In the library, real or proxy (LIB-06).
    Owned,
    /// At least one proxy in the library.
    Proxy,
    /// Missing from the library for the open deck.
    Missing,
}

const IS_VALUES: &[(&str, IsKind)] = &[
    ("commander", IsKind::Commander),
    ("partner", IsKind::Partner),
    ("background", IsKind::Background),
    ("companion", IsKind::Companion),
    ("gamechanger", IsKind::GameChanger),
    ("gc", IsKind::GameChanger),
    ("reserved", IsKind::Reserved),
    ("dfc", IsKind::DoubleFaced),
    ("doublefaced", IsKind::DoubleFaced),
    ("mdfc", IsKind::Mdfc),
    ("transform", IsKind::Transform),
    ("tdfc", IsKind::Transform),
    ("split", IsKind::Split),
    ("flip", IsKind::Flip),
    ("meld", IsKind::Meld),
    ("adventure", IsKind::Adventure),
    ("leveler", IsKind::Leveler),
    ("token", IsKind::Token),
    ("permanent", IsKind::Permanent),
    ("spell", IsKind::Spell),
    ("promo", IsKind::Promo),
    ("digital", IsKind::Digital),
    ("reprint", IsKind::Reprint),
    ("fullart", IsKind::FullArt),
    ("foil", IsKind::Foil),
    ("nonfoil", IsKind::NonFoil),
    ("owned", IsKind::Owned),
    ("proxy", IsKind::Proxy),
    ("missing", IsKind::Missing),
];

/// Printing rarity, ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RarityValue {
    Common = 0,
    Uncommon = 1,
    Rare = 2,
    Mythic = 3,
    Special = 4,
    Bonus = 5,
}

impl RarityValue {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "c" | "common" => RarityValue::Common,
            "u" | "uncommon" => RarityValue::Uncommon,
            "r" | "rare" => RarityValue::Rare,
            "m" | "mythic" => RarityValue::Mythic,
            "s" | "special" => RarityValue::Special,
            "b" | "bonus" => RarityValue::Bonus,
            _ => return None,
        })
    }

    pub fn rank(self) -> i64 {
        self as i64
    }
}

/// A typed filter, ready for SQL generation.
#[derive(Debug, Clone, PartialEq)]
pub enum Filter {
    And(Vec<Filter>),
    Or(Vec<Filter>),
    Not(Box<Filter>),
    /// Plain word or phrase: name, type line or Oracle text (SRCH-01).
    Text {
        text: String,
        phrase: bool,
    },
    Type(String),
    Oracle(String),
    Color(ColorField, ColorQuery),
    Mana(Cmp, ManaCost),
    Number(NumField, Cmp, NumValue),
    Rarity(Cmp, RarityValue),
    Set(String),
    Legal(Format, LegalStatus),
    Keyword(String),
    /// A Grimoire mechanic tag (SYN-01), normalized to its id.
    Tag(String),
    Artist(String),
    Is(IsKind),
    Usd(Cmp, f64),
    /// Copies in the library, real and proxy (`own>=2`, LIB-06).
    Own(Cmp, u32),
}

impl Filter {
    /// Plain words that are not negated, for relevance ranking.
    pub fn positive_words(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.collect_words(&mut out);
        out
    }

    fn collect_words(&self, out: &mut Vec<String>) {
        match self {
            Filter::Text { text, .. } => out.push(text.to_lowercase()),
            Filter::And(c) | Filter::Or(c) => c.iter().for_each(|f| f.collect_words(out)),
            _ => {}
        }
    }

    /// Whether the query names non-game objects (tokens, emblems…), which are
    /// otherwise hidden.
    pub fn mentions_extras(&self) -> bool {
        match self {
            Filter::Is(IsKind::Token) => true,
            Filter::Type(t) => {
                let t = t.to_lowercase();
                [
                    "token",
                    "emblem",
                    "scheme",
                    "plane",
                    "vanguard",
                    "phenomenon",
                    "card",
                ]
                .iter()
                .any(|x| t.contains(x))
            }
            Filter::And(c) | Filter::Or(c) => c.iter().any(Filter::mentions_extras),
            Filter::Not(inner) => inner.mentions_extras(),
            _ => false,
        }
    }

    /// Whether the filter uses `is:missing`, which needs an open deck.
    pub fn uses_missing(&self) -> bool {
        match self {
            Filter::Is(IsKind::Missing) => true,
            Filter::And(c) | Filter::Or(c) => c.iter().any(Filter::uses_missing),
            Filter::Not(inner) => inner.uses_missing(),
            _ => false,
        }
    }

    /// Set codes used anywhere in the filter, with nothing to point at; callers
    /// match these back to spans with [`set_terms`].
    pub fn set_codes(&self) -> Vec<&str> {
        let mut out = Vec::new();
        fn walk<'a>(f: &'a Filter, out: &mut Vec<&'a str>) {
            match f {
                Filter::Set(code) => out.push(code),
                Filter::And(c) | Filter::Or(c) => c.iter().for_each(|x| walk(x, out)),
                Filter::Not(inner) => walk(inner, out),
                _ => {}
            }
        }
        walk(self, &mut out);
        out
    }
}

/// The keys the parser accepts, by canonical name, with aliases.
pub const KEYS: &[(&str, &[&str])] = &[
    ("t", &["type"]),
    ("o", &["oracle", "text"]),
    ("c", &["color", "colors"]),
    ("id", &["identity", "ci"]),
    ("m", &["mana"]),
    ("mv", &["cmc", "manavalue"]),
    ("pow", &["power"]),
    ("tou", &["toughness"]),
    ("loy", &["loyalty"]),
    ("r", &["rarity"]),
    ("s", &["e", "set", "edition"]),
    ("f", &["format", "legal"]),
    ("banned", &[]),
    ("kw", &["keyword"]),
    ("tag", &[]),
    ("a", &["artist"]),
    ("is", &[]),
    ("usd", &[]),
    ("own", &["owned"]),
];

/// A tag id from what was typed: `Card draw` and `card-draw` are `card_draw`.
fn tag_id(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' || c == '-' { '_' } else { c })
        .collect()
}

/// Canonical name of a key (case-insensitive), or `None` if unknown.
pub fn canonical_key(key: &str) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    KEYS.iter()
        .find(|(name, aliases)| *name == key || aliases.contains(&key.as_str()))
        .map(|(name, _)| *name)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let sub = prev[j] + usize::from(ca != *cb);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

fn suggest_key(key: &str) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    KEYS.iter()
        .flat_map(|(name, aliases)| {
            std::iter::once(*name)
                .chain(aliases.iter().copied())
                .map(move |alias| (*name, alias))
        })
        .filter(|(_, alias)| alias.len() > 1)
        .map(|(name, alias)| (edit_distance(&key, alias), name))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, name)| name)
}

const COLOR_NAMES: &[(&str, &str)] = &[
    ("white", "w"),
    ("blue", "u"),
    ("black", "b"),
    ("red", "r"),
    ("green", "g"),
    ("azorius", "wu"),
    ("dimir", "ub"),
    ("rakdos", "br"),
    ("gruul", "rg"),
    ("selesnya", "gw"),
    ("orzhov", "wb"),
    ("izzet", "ur"),
    ("golgari", "bg"),
    ("boros", "rw"),
    ("simic", "gu"),
    ("bant", "gwu"),
    ("esper", "wub"),
    ("grixis", "ubr"),
    ("jund", "brg"),
    ("naya", "rgw"),
    ("abzan", "wbg"),
    ("jeskai", "urw"),
    ("sultai", "bgu"),
    ("mardu", "rwb"),
    ("temur", "gur"),
];

enum ParsedColors {
    Set(ColorSet),
    Colorless,
    Multicolor,
}

fn parse_colors(value: &str) -> Option<ParsedColors> {
    let v = value.to_ascii_lowercase();
    match v.as_str() {
        "c" | "colorless" => return Some(ParsedColors::Colorless),
        "m" | "multicolor" | "multicolored" => return Some(ParsedColors::Multicolor),
        _ => {}
    }
    let letters = COLOR_NAMES
        .iter()
        .find(|(name, _)| *name == v)
        .map_or(v.as_str(), |(_, letters)| letters);
    if letters.is_empty() || !letters.chars().all(|c| "wubrg".contains(c)) {
        return None;
    }
    ColorSet::from_str(letters).ok().map(ParsedColors::Set)
}

fn parse_format(value: &str) -> Option<Format> {
    let v = value.to_ascii_lowercase();
    let key = match v.as_str() {
        "edh" => "commander",
        "pdh" => "paupercommander",
        other => other,
    };
    Format::from_scryfall_key(key)
}

fn num_field(value: &str) -> Option<NumField> {
    match value.to_ascii_lowercase().as_str() {
        "pow" | "power" => Some(NumField::Power),
        "tou" | "toughness" => Some(NumField::Toughness),
        "loy" | "loyalty" => Some(NumField::Loyalty),
        "mv" | "cmc" => Some(NumField::ManaValue),
        _ => None,
    }
}

struct Compiler {
    errors: Vec<QueryError>,
}

impl Compiler {
    fn fail(&mut self, message: impl Into<String>, span: Span) -> Option<Filter> {
        self.errors.push(QueryError::new(message, span));
        None
    }

    fn node(&mut self, node: &Node) -> Option<Filter> {
        match node {
            Node::And(children, _) => self.group(children).map(Filter::And),
            Node::Or(children, _) => self.group(children).map(Filter::Or),
            Node::Not(inner, _) => self.node(inner).map(|f| Filter::Not(Box::new(f))),
            Node::Term(term) => self.term(term),
        }
    }

    fn group(&mut self, children: &[Node]) -> Option<Vec<Filter>> {
        // Compile every child so all errors are reported at once.
        let compiled: Vec<Option<Filter>> = children.iter().map(|c| self.node(c)).collect();
        compiled.into_iter().collect()
    }

    fn term(&mut self, t: &Term) -> Option<Filter> {
        let Some(key) = &t.key else {
            return Some(Filter::Text {
                text: t.value.clone(),
                phrase: t.quoted,
            });
        };
        let Some(canonical) = canonical_key(key) else {
            let hint = suggest_key(key)
                .map(|k| format!(" Did you mean {k}:?"))
                .unwrap_or_else(|| " Try t:, o:, c:, id:, mv:, f: or is:.".to_owned());
            return self.fail(format!("Unknown search key “{key}”.{hint}"), t.key_span);
        };
        let value = t.value.trim();
        if value.is_empty() {
            return self.fail(format!("{key}{} needs a value.", t.op), t.span);
        }
        // `!=` on a key with no ordering means "not".
        let negate = t.op == Op::Ne;
        let text_op = |c: &mut Compiler| -> bool {
            if matches!(t.op, Op::Colon | Op::Eq | Op::Ne) {
                true
            } else {
                c.errors.push(QueryError::new(
                    format!("{key} only works with : (or = and !=)."),
                    t.span,
                ));
                false
            }
        };
        let wrap = |f: Filter| {
            if negate { Filter::Not(Box::new(f)) } else { f }
        };

        match canonical {
            "t" => text_op(self).then(|| wrap(Filter::Type(value.to_owned()))),
            "o" => text_op(self).then(|| wrap(Filter::Oracle(value.to_owned()))),
            "a" => text_op(self).then(|| wrap(Filter::Artist(value.to_owned()))),
            "kw" => text_op(self).then(|| wrap(Filter::Keyword(value.to_owned()))),
            "tag" => text_op(self).then(|| wrap(Filter::Tag(tag_id(value)))),
            "s" => text_op(self).then(|| wrap(Filter::Set(value.to_ascii_lowercase()))),
            "c" | "id" => {
                let field = if canonical == "c" {
                    ColorField::Colors
                } else {
                    ColorField::Identity
                };
                // c: means "includes"; id: means "fits in" (Scryfall).
                let colon = if canonical == "c" { Cmp::Ge } else { Cmp::Le };
                let cmp = Cmp::from_op(t.op, colon);
                match parse_colors(value) {
                    Some(ParsedColors::Set(set)) => {
                        Some(Filter::Color(field, ColorQuery::Set(cmp, set)))
                    }
                    Some(ParsedColors::Colorless) => {
                        // Only = / : / != make sense for colorless.
                        let cmp = match cmp {
                            Cmp::Ne => Cmp::Ne,
                            Cmp::Gt => Cmp::Gt,
                            _ => Cmp::Eq,
                        };
                        Some(Filter::Color(field, ColorQuery::Set(cmp, ColorSet::COLORLESS)))
                    }
                    Some(ParsedColors::Multicolor) => {
                        Some(wrap(Filter::Color(field, ColorQuery::Multicolor)))
                    }
                    None => self.fail(
                        format!(
                            "“{value}” is not a color. Use letters (w u b r g, c for colorless, m for multicolor) or names like azorius or esper."
                        ),
                        t.value_span,
                    ),
                }
            }
            "m" => match ManaCost::parse_query(value) {
                Ok(cost) => Some(Filter::Mana(Cmp::from_op(t.op, Cmp::Ge), cost)),
                Err(message) => self.fail(message, t.value_span),
            },
            "mv" | "pow" | "tou" | "loy" => {
                let field = match canonical {
                    "mv" => NumField::ManaValue,
                    "pow" => NumField::Power,
                    "tou" => NumField::Toughness,
                    _ => NumField::Loyalty,
                };
                let cmp = Cmp::from_op(t.op, Cmp::Eq);
                if let Some(other) = num_field(value) {
                    return Some(Filter::Number(field, cmp, NumValue::Field(other)));
                }
                match value.parse::<f64>() {
                    Ok(n) if n.is_finite() => Some(Filter::Number(field, cmp, NumValue::Number(n))),
                    _ => self.fail(
                        format!("{key} needs a number (or pow, tou, loy, mv)."),
                        t.value_span,
                    ),
                }
            }
            "r" => match RarityValue::parse(&value.to_ascii_lowercase()) {
                Some(r) => Some(Filter::Rarity(Cmp::from_op(t.op, Cmp::Eq), r)),
                None => self.fail(
                    "Rarity must be common, uncommon, rare, mythic, special or bonus.",
                    t.value_span,
                ),
            },
            "f" | "banned" => {
                if !text_op(self) {
                    return None;
                }
                let status = if canonical == "f" {
                    LegalStatus::Playable
                } else {
                    LegalStatus::Banned
                };
                match parse_format(value) {
                    Some(format) => Some(wrap(Filter::Legal(format, status))),
                    None => self.fail(
                        format!(
                            "Unknown format “{value}”. Try commander, brawl, modern or standard."
                        ),
                        t.value_span,
                    ),
                }
            }
            "is" => {
                if !text_op(self) {
                    return None;
                }
                let v = value.to_ascii_lowercase();
                match IS_VALUES.iter().find(|(name, _)| *name == v) {
                    Some((_, kind)) => Some(wrap(Filter::Is(*kind))),
                    None => self.fail(
                        format!("Unknown is: value “{value}”. Try commander, partner, dfc, split or gamechanger."),
                        t.value_span,
                    ),
                }
            }
            "usd" => match value.trim_start_matches('$').parse::<f64>() {
                Ok(n) if n.is_finite() && n >= 0.0 => {
                    Some(Filter::Usd(Cmp::from_op(t.op, Cmp::Eq), n))
                }
                _ => self.fail("usd needs a price, like usd<2 or usd>=0.5.", t.value_span),
            },
            "own" => match value.parse::<u32>() {
                Ok(n) => Some(Filter::Own(Cmp::from_op(t.op, Cmp::Ge), n)),
                _ => self.fail(
                    "own needs a number of copies, like own>=1 or own=0.",
                    t.value_span,
                ),
            },
            _ => self.fail(format!("Unknown search key “{key}”."), t.key_span),
        }
    }
}

/// Compiles a syntax tree. All errors are returned together.
pub fn compile(node: &Node) -> Result<Filter, Vec<QueryError>> {
    let mut compiler = Compiler { errors: Vec::new() };
    let filter = compiler.node(node);
    match filter {
        Some(f) if compiler.errors.is_empty() => Ok(f),
        _ => Err(compiler.errors),
    }
}

/// Spans of `is:missing` terms (for "needs an open deck" errors).
pub fn missing_terms(node: &Node) -> Vec<Span> {
    let mut out = Vec::new();
    fn walk(n: &Node, out: &mut Vec<Span>) {
        match n {
            Node::And(c, _) | Node::Or(c, _) => c.iter().for_each(|x| walk(x, out)),
            Node::Not(inner, _) => walk(inner, out),
            Node::Term(t) => {
                if t.key.as_deref().and_then(canonical_key) == Some("is")
                    && t.value.trim().eq_ignore_ascii_case("missing")
                {
                    out.push(t.span);
                }
            }
        }
    }
    walk(node, &mut out);
    out
}

/// Spans of `s:` terms with the given code (for "unknown set" errors).
pub fn set_terms(node: &Node, code: &str) -> Vec<Span> {
    let mut out = Vec::new();
    fn walk(n: &Node, code: &str, out: &mut Vec<Span>) {
        match n {
            Node::And(c, _) | Node::Or(c, _) => c.iter().for_each(|x| walk(x, code, out)),
            Node::Not(inner, _) => walk(inner, code, out),
            Node::Term(t) => {
                if t.key.as_deref().and_then(canonical_key) == Some("s")
                    && t.value.trim().eq_ignore_ascii_case(code)
                {
                    out.push(t.value_span);
                }
            }
        }
    }
    walk(node, code, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    fn f(q: &str) -> Filter {
        let node = parse(q).unwrap().unwrap();
        compile(&node).unwrap_or_else(|e| panic!("{q}: {e:?}"))
    }

    fn errs(q: &str) -> Vec<QueryError> {
        let node = parse(q).unwrap().unwrap();
        compile(&node).expect_err(q)
    }

    fn colors(s: &str) -> ColorSet {
        ColorSet::from_str(s).unwrap()
    }

    /// The syntax help in the app (HELP-09) only shows searches that work, and
    /// leaves out no key and no kind of `is:`.
    #[test]
    fn syntax_help_matches_the_parser() {
        let help: serde_json::Value =
            serde_json::from_str(include_str!("../../../ui/src/lib/searchHelp.json")).unwrap();
        let examples: Vec<&str> = help
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["rows"].as_array().unwrap())
            .flat_map(|r| r["examples"].as_array().unwrap())
            .map(|e| e.as_str().unwrap())
            .collect();
        for q in &examples {
            f(q);
        }
        let all = examples.join(" ");
        for (key, _) in KEYS {
            let used = all.split([' ', '(', '-']).any(|w| {
                w.strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with([':', '=', '<', '>', '!']))
            });
            assert!(used, "{key} is not in the syntax help");
        }
        for (_, kind) in IS_VALUES {
            let shown = IS_VALUES
                .iter()
                .any(|(name, k)| k == kind && examples.contains(&format!("is:{name}").as_str()));
            assert!(shown, "is: {kind:?} is not in the syntax help");
        }
    }

    #[test]
    fn aliases_resolve() {
        for (q, expected) in [
            ("t:elf", Filter::Type("elf".into())),
            ("type:elf", Filter::Type("elf".into())),
            ("TYPE:elf", Filter::Type("elf".into())),
            ("o:draw", Filter::Oracle("draw".into())),
            ("oracle:draw", Filter::Oracle("draw".into())),
            ("kw:flying", Filter::Keyword("flying".into())),
            ("keyword:flying", Filter::Keyword("flying".into())),
            ("tag:ramp", Filter::Tag("ramp".into())),
            ("tag:\"Card draw\"", Filter::Tag("card_draw".into())),
            (
                "tag:plus-one-counters",
                Filter::Tag("plus_one_counters".into()),
            ),
            ("tag:tribal:Elf", Filter::Tag("tribal:elf".into())),
            ("a:\"rebecca guay\"", Filter::Artist("rebecca guay".into())),
            ("artist:guay", Filter::Artist("guay".into())),
            ("s:MH3", Filter::Set("mh3".into())),
            ("e:mh3", Filter::Set("mh3".into())),
            ("set:mh3", Filter::Set("mh3".into())),
        ] {
            assert_eq!(f(q), expected, "{q}");
        }
    }

    #[test]
    fn plain_words() {
        assert_eq!(
            f("bolt"),
            Filter::Text {
                text: "bolt".into(),
                phrase: false
            }
        );
        assert_eq!(
            f("\"lightning bolt\""),
            Filter::Text {
                text: "lightning bolt".into(),
                phrase: true
            }
        );
    }

    #[test]
    fn color_semantics() {
        use ColorField::*;
        assert_eq!(
            f("c:ug"),
            Filter::Color(Colors, ColorQuery::Set(Cmp::Ge, colors("UG")))
        );
        assert_eq!(
            f("c=ug"),
            Filter::Color(Colors, ColorQuery::Set(Cmp::Eq, colors("UG")))
        );
        assert_eq!(
            f("id:esper"),
            Filter::Color(Identity, ColorQuery::Set(Cmp::Le, colors("WUB")))
        );
        assert_eq!(
            f("ci>=g"),
            Filter::Color(Identity, ColorQuery::Set(Cmp::Ge, colors("G")))
        );
        assert_eq!(
            f("identity<golgari"),
            Filter::Color(Identity, ColorQuery::Set(Cmp::Lt, colors("BG")))
        );
        assert_eq!(
            f("c:c"),
            Filter::Color(Colors, ColorQuery::Set(Cmp::Eq, ColorSet::COLORLESS))
        );
        assert_eq!(
            f("id:colorless"),
            Filter::Color(Identity, ColorQuery::Set(Cmp::Eq, ColorSet::COLORLESS))
        );
        assert_eq!(f("c:m"), Filter::Color(Colors, ColorQuery::Multicolor));
        assert_eq!(
            f("color:Red"),
            Filter::Color(Colors, ColorQuery::Set(Cmp::Ge, colors("R")))
        );
        assert_eq!(
            f("c!=w"),
            Filter::Color(Colors, ColorQuery::Set(Cmp::Ne, colors("W")))
        );
    }

    #[test]
    fn numbers_and_fields() {
        assert_eq!(
            f("mv:3"),
            Filter::Number(NumField::ManaValue, Cmp::Eq, NumValue::Number(3.0))
        );
        assert_eq!(
            f("cmc>=2.5"),
            Filter::Number(NumField::ManaValue, Cmp::Ge, NumValue::Number(2.5))
        );
        assert_eq!(
            f("pow>tou"),
            Filter::Number(
                NumField::Power,
                Cmp::Gt,
                NumValue::Field(NumField::Toughness)
            )
        );
        assert_eq!(
            f("loy<=-1"),
            Filter::Number(NumField::Loyalty, Cmp::Le, NumValue::Number(-1.0))
        );
        assert_eq!(
            f("toughness!=0"),
            Filter::Number(NumField::Toughness, Cmp::Ne, NumValue::Number(0.0))
        );
    }

    #[test]
    fn mana_rarity_price_format_is() {
        assert_eq!(
            f("m:2WW"),
            Filter::Mana(Cmp::Ge, ManaCost::parse_query("{2}{W}{W}").unwrap())
        );
        assert_eq!(
            f("m={G}"),
            Filter::Mana(Cmp::Eq, ManaCost::parse_query("G").unwrap())
        );
        assert_eq!(f("r:m"), Filter::Rarity(Cmp::Eq, RarityValue::Mythic));
        assert_eq!(f("r>=rare"), Filter::Rarity(Cmp::Ge, RarityValue::Rare));
        assert_eq!(f("usd<2"), Filter::Usd(Cmp::Lt, 2.0));
        assert_eq!(f("usd>=$0.5"), Filter::Usd(Cmp::Ge, 0.5));
        assert_eq!(
            f("f:edh"),
            Filter::Legal(Format::Commander, LegalStatus::Playable)
        );
        assert_eq!(
            f("legal:brawl"),
            Filter::Legal(Format::Brawl, LegalStatus::Playable)
        );
        assert_eq!(
            f("banned:commander"),
            Filter::Legal(Format::Commander, LegalStatus::Banned)
        );
        assert_eq!(f("is:commander"), Filter::Is(IsKind::Commander));
        assert_eq!(f("is:GC"), Filter::Is(IsKind::GameChanger));
        assert_eq!(f("is:mdfc"), Filter::Is(IsKind::Mdfc));
    }

    #[test]
    fn not_equal_on_text_keys_negates() {
        assert_eq!(
            f("t!=elf"),
            Filter::Not(Box::new(Filter::Type("elf".into())))
        );
        assert_eq!(
            f("is!=dfc"),
            Filter::Not(Box::new(Filter::Is(IsKind::DoubleFaced)))
        );
    }

    #[test]
    fn structure_is_kept() {
        assert_eq!(
            f("t:elf (c:g or -c:w)"),
            Filter::And(vec![
                Filter::Type("elf".into()),
                Filter::Or(vec![
                    Filter::Color(ColorField::Colors, ColorQuery::Set(Cmp::Ge, colors("G"))),
                    Filter::Not(Box::new(Filter::Color(
                        ColorField::Colors,
                        ColorQuery::Set(Cmp::Ge, colors("W"))
                    ))),
                ]),
            ])
        );
    }

    #[test]
    fn unknown_key_suggests_a_fix() {
        let e = errs("tpye:elf");
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].span, Span::new(0, 4));
        assert!(e[0].message.contains("tpye"), "{}", e[0].message);
        assert!(e[0].message.contains("type") || e[0].message.contains("t:"));
        let e = errs("powr>3");
        assert!(e[0].message.contains("pow:"), "{}", e[0].message);
        let e = errs("zzzz:1");
        assert!(e[0].message.contains("Try"), "{}", e[0].message);
    }

    #[test]
    fn bad_values_point_at_the_value() {
        let cases = [
            ("c:purple", Span::new(2, 8)),
            ("mv:abc", Span::new(3, 6)),
            ("r:legendary", Span::new(2, 11)),
            ("f:notaformat", Span::new(2, 12)),
            ("is:blue", Span::new(3, 7)),
            ("usd<cheap", Span::new(4, 9)),
            ("m:2Q", Span::new(2, 4)),
        ];
        for (q, span) in cases {
            let e = errs(q);
            assert_eq!(e.len(), 1, "{q}");
            assert_eq!(e[0].span, span, "{q}: {}", e[0].message);
        }
    }

    #[test]
    fn empty_values_and_bad_operators() {
        assert!(errs("t:")[0].message.contains("needs a value"));
        assert!(errs("t>elf")[0].message.contains("only works with"));
        assert!(errs("is<dfc")[0].message.contains("only works with"));
    }

    #[test]
    fn every_error_is_reported() {
        let e = errs("foo:1 t:elf c:purple (bar:2 or mv:x)");
        assert_eq!(e.len(), 4, "{e:?}");
    }

    #[test]
    fn helpers() {
        assert_eq!(
            f("bolt -shock t:instant or \"fire\"").positive_words(),
            vec!["bolt".to_owned(), "fire".to_owned()]
        );
        assert!(!f("t:elf").mentions_extras());
        assert!(f("t:token").mentions_extras());
        assert!(f("is:token c:g").mentions_extras());
        assert!(f("t:emblem").mentions_extras());
        let node = parse("s:mh3 or -s:MH3 s:neo").unwrap().unwrap();
        assert_eq!(set_terms(&node, "mh3").len(), 2);
        assert_eq!(f("s:mh3 or s:neo").set_codes(), vec!["mh3", "neo"]);
    }
}
