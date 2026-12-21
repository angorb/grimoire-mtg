//! Typed filter → parameterized SQL over `printings p JOIN cards c` (SRCH-02).
//!
//! The query is evaluated per printing; card-level fields come from the join.
//! Nothing from the user is ever spliced into the SQL text: values are bound
//! parameters, and only fixed fragments are formatted in.

use rusqlite::functions::FunctionFlags;
use rusqlite::types::Value;
use rusqlite::{Connection, Error};

use crate::filter::{Cmp, ColorField, ColorQuery, Filter, IsKind, LegalStatus, NumField, NumValue};
use crate::mana::ManaCost;

/// The price a printing is compared and sorted by: nonfoil, else foil, else etched.
pub const PRICE_SQL: &str = "COALESCE(p.price_usd, p.price_usd_foil, p.price_usd_etched)";

const RARITY_RANK_SQL: &str = "(CASE p.rarity WHEN 'common' THEN 0 WHEN 'uncommon' THEN 1 \
     WHEN 'rare' THEN 2 WHEN 'mythic' THEN 3 WHEN 'special' THEN 4 WHEN 'bonus' THEN 5 END)";

/// A WHERE clause and its parameters.
#[derive(Debug, Default)]
pub struct Sql {
    pub text: String,
    pub params: Vec<Value>,
}

impl Sql {
    fn bind(&mut self, v: impl Into<Value>) -> String {
        self.params.push(v.into());
        format!("?{}", self.params.len())
    }
}

/// Registers the SQL functions the generated SQL uses. Call once per connection.
pub fn register_functions(conn: &Connection) -> rusqlite::Result<()> {
    // mana_cmp(card_cost, query_cost, cmp_code) -> 0/1
    conn.create_scalar_function(
        "mana_cmp",
        3,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let card: Option<String> = ctx.get(0)?;
            let query = ctx.get_or_create_aux(1, |v| {
                let text = v
                    .as_str()
                    .map_err(|e| Error::UserFunctionError(Box::new(e)))?;
                ManaCost::parse_query(text).map_err(|e| Error::UserFunctionError(e.into()))
            })?;
            let cmp = Cmp::from_code(ctx.get(2)?).unwrap_or(Cmp::Ge);
            let card = ManaCost::parse_card(card.as_deref().unwrap_or(""));
            Ok(card.compare(cmp, &query))
        },
    )
}

/// Escapes `%`, `_` and `\` for a `LIKE … ESCAPE '\'` pattern.
fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn contains_pattern(s: &str) -> String {
    format!("%{}%", like_escape(s))
}

/// FTS5 query for a plain word (every token, the last as a prefix) or a phrase.
/// `None` when the text has no indexable characters.
fn fts_query(text: &str, phrase: bool) -> Option<String> {
    let tokens: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_lowercase())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    if phrase {
        return Some(format!("\"{}\"", tokens.join(" ")));
    }
    let last = tokens.len() - 1;
    Some(
        tokens
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if i == last {
                    format!("\"{t}\"*")
                } else {
                    format!("\"{t}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn color_column(field: ColorField) -> &'static str {
    match field {
        ColorField::Colors => "c.colors",
        ColorField::Identity => "c.color_identity",
    }
}

fn num_column(field: NumField) -> &'static str {
    match field {
        NumField::ManaValue => "c.cmc",
        NumField::Power => "c.power_num",
        NumField::Toughness => "c.toughness_num",
        NumField::Loyalty => "c.loyalty_num",
    }
}

fn popcount(col: &str) -> String {
    format!(
        "(({col} & 1) + (({col} >> 1) & 1) + (({col} >> 2) & 1) + (({col} >> 3) & 1) + (({col} >> 4) & 1))"
    )
}

fn is_sql(kind: IsKind) -> &'static str {
    match kind {
        IsKind::Commander => "c.is_commander = 1",
        IsKind::Partner => {
            "EXISTS (SELECT 1 FROM card_keywords k WHERE k.card_id = c.id AND \
             (k.keyword LIKE 'Partner%' OR k.keyword IN ('Friends forever', 'Doctor''s companion')))"
        }
        IsKind::Background => "c.type_line LIKE '%Background%'",
        IsKind::Companion => {
            "EXISTS (SELECT 1 FROM card_keywords k WHERE k.card_id = c.id AND k.keyword = 'Companion')"
        }
        IsKind::GameChanger => "c.game_changer = 1",
        IsKind::Reserved => "c.reserved = 1",
        IsKind::DoubleFaced => {
            "c.layout IN ('transform', 'modal_dfc', 'meld', 'reversible_card', 'double_faced_token')"
        }
        IsKind::Mdfc => "c.layout = 'modal_dfc'",
        IsKind::Transform => "c.layout = 'transform'",
        IsKind::Split => "c.layout = 'split'",
        IsKind::Flip => "c.layout = 'flip'",
        IsKind::Meld => "c.layout = 'meld'",
        IsKind::Adventure => "c.layout = 'adventure'",
        IsKind::Leveler => "c.layout = 'leveler'",
        IsKind::Token => "c.layout IN ('token', 'double_faced_token')",
        IsKind::Permanent => {
            "EXISTS (SELECT 1 FROM card_types t WHERE t.card_id = c.id AND t.kind = 1 AND \
             t.name IN ('Artifact', 'Creature', 'Enchantment', 'Land', 'Planeswalker', 'Battle'))"
        }
        IsKind::Spell => {
            "EXISTS (SELECT 1 FROM card_types t WHERE t.card_id = c.id AND t.kind = 1 AND \
             t.name IN ('Artifact', 'Creature', 'Enchantment', 'Planeswalker', 'Battle', \
                        'Instant', 'Sorcery', 'Kindred', 'Tribal'))"
        }
        IsKind::Promo => "p.promo = 1",
        IsKind::Digital => "p.digital = 1",
        IsKind::Reprint => "p.reprint = 1",
        IsKind::FullArt => "p.full_art = 1",
        IsKind::Foil => "p.finishes LIKE '%\"foil\"%'",
        IsKind::NonFoil => "p.finishes LIKE '%\"nonfoil\"%'",
        IsKind::Owned => "owned_count(c.oracle_id, 0) > 0",
        IsKind::Proxy => "owned_count(c.oracle_id, 2) > 0",
        IsKind::Missing => "deck_missing(c.oracle_id)",
    }
}

fn write(f: &Filter, sql: &mut Sql) -> String {
    match f {
        Filter::And(children) | Filter::Or(children) => {
            let joiner = if matches!(f, Filter::And(_)) {
                " AND "
            } else {
                " OR "
            };
            let parts: Vec<String> = children.iter().map(|c| write(c, sql)).collect();
            format!("({})", parts.join(joiner))
        }
        // NULL (unknown power, no price…) counts as "does not match", so the
        // negation of a NULL comparison matches.
        Filter::Not(inner) => format!("(NOT IFNULL({}, 0))", write(inner, sql)),
        Filter::Text { text, phrase } => match fts_query(text, *phrase) {
            Some(q) => {
                let p = sql.bind(q);
                format!("c.id IN (SELECT rowid FROM card_search WHERE card_search MATCH {p})")
            }
            None => {
                let p = sql.bind(contains_pattern(text));
                format!(
                    "(c.name LIKE {p} ESCAPE '\\' OR c.type_line LIKE {p} ESCAPE '\\' \
                     OR c.all_text LIKE {p} ESCAPE '\\')"
                )
            }
        },
        Filter::Type(t) => {
            let p = sql.bind(contains_pattern(t));
            format!("c.type_line LIKE {p} ESCAPE '\\'")
        }
        Filter::Oracle(text) => {
            if text.contains('~') {
                // `~` stands for the card's own name.
                let parts: Vec<String> = text.split('~').map(like_escape).collect();
                let mut pieces = Vec::new();
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        pieces.push(
                            "replace(replace(replace(c.name, '\\', '\\\\'), '%', '\\%'), '_', '\\_')"
                                .to_owned(),
                        );
                    }
                    pieces.push(sql.bind(part.clone()));
                }
                format!(
                    "c.all_text LIKE ('%' || {} || '%') ESCAPE '\\'",
                    pieces.join(" || ")
                )
            } else {
                let p = sql.bind(contains_pattern(text));
                format!("c.all_text LIKE {p} ESCAPE '\\'")
            }
        }
        Filter::Color(field, query) => {
            let col = color_column(*field);
            match query {
                ColorQuery::Multicolor => format!("{} >= 2", popcount(col)),
                ColorQuery::Set(cmp, set) => {
                    let q = i64::from(set.bits());
                    let ge = format!("(({col} & {q}) = {q})");
                    let le = format!("(({col} | {q}) = {q})");
                    match cmp {
                        Cmp::Eq => format!("{col} = {q}"),
                        Cmp::Ne => format!("{col} <> {q}"),
                        Cmp::Ge => ge,
                        Cmp::Le => le,
                        Cmp::Gt => format!("({ge} AND {col} <> {q})"),
                        Cmp::Lt => format!("({le} AND {col} <> {q})"),
                    }
                }
            }
        }
        Filter::Mana(cmp, cost) => {
            let text = mana_text(cost);
            let p = sql.bind(text);
            format!("mana_cmp(c.mana_cost, {p}, {})", cmp.code())
        }
        Filter::Number(field, cmp, value) => {
            let col = num_column(*field);
            let rhs = match value {
                NumValue::Number(n) => sql.bind(*n),
                NumValue::Field(other) => num_column(*other).to_owned(),
            };
            format!("{col} {} {rhs}", cmp.sql())
        }
        Filter::Rarity(cmp, rarity) => {
            let p = sql.bind(rarity.rank());
            format!("{RARITY_RANK_SQL} {} {p}", cmp.sql())
        }
        Filter::Set(code) => {
            let p = sql.bind(code.clone());
            format!("p.set_code = {p}")
        }
        Filter::Legal(format, status) => {
            let p = sql.bind(format.scryfall_key().to_owned());
            let statuses = match status {
                LegalStatus::Playable => "('legal', 'restricted')",
                LegalStatus::Banned => "('banned')",
            };
            format!(
                "EXISTS (SELECT 1 FROM card_legalities l WHERE l.card_id = c.id \
                 AND l.format = {p} AND l.status IN {statuses})"
            )
        }
        Filter::Keyword(k) => {
            let p = sql.bind(k.clone());
            format!(
                "EXISTS (SELECT 1 FROM card_keywords k WHERE k.card_id = c.id \
                 AND k.keyword = {p} COLLATE NOCASE)"
            )
        }
        Filter::Tag(t) => {
            let p = sql.bind(t.clone());
            format!("EXISTS (SELECT 1 FROM card_tags g WHERE g.card_id = c.id AND g.tag = {p})")
        }
        Filter::Artist(a) => {
            let p = sql.bind(contains_pattern(a));
            format!("p.artist LIKE {p} ESCAPE '\\'")
        }
        Filter::Is(kind) => is_sql(*kind).to_owned(),
        Filter::Usd(cmp, price) => {
            let p = sql.bind(*price);
            format!("{PRICE_SQL} {} {p}", cmp.sql())
        }
        Filter::Own(cmp, n) => {
            let p = sql.bind(i64::from(*n));
            format!("owned_count(c.oracle_id, 0) {} {p}", cmp.sql())
        }
    }
}

/// Re-serializes a parsed cost in braced form for the `mana_cmp` function.
fn mana_text(cost: &ManaCost) -> String {
    let mut out = String::new();
    if cost.generic > 0 {
        out.push_str(&format!("{{{}}}", cost.generic));
    }
    for (symbol, n) in &cost.symbols {
        for _ in 0..*n {
            out.push_str(&format!("{{{symbol}}}"));
        }
    }
    if out.is_empty() {
        out.push_str("{0}");
    }
    out
}

/// Builds the WHERE clause for a filter (or none), hiding non-game objects
/// unless the filter asks for them.
pub fn where_clause(filter: Option<&Filter>) -> Sql {
    let mut sql = Sql::default();
    let mut parts = Vec::new();
    if let Some(f) = filter {
        parts.push(write(f, &mut sql));
    }
    if !filter.is_some_and(Filter::mentions_extras) {
        parts.push("c.is_extra = 0".to_owned());
    }
    sql.text = parts.join(" AND ");
    sql
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_queries() {
        assert_eq!(fts_query("bolt", false).as_deref(), Some("\"bolt\"*"));
        assert_eq!(
            fts_query("urza's", false).as_deref(),
            Some("\"urza\" \"s\"*")
        );
        assert_eq!(
            fts_query("Lightning Bolt", true).as_deref(),
            Some("\"lightning bolt\"")
        );
        assert_eq!(fts_query("+1/+1", false).as_deref(), Some("\"1\" \"1\"*"));
        assert_eq!(fts_query("-", false), None);
        // FTS syntax characters never reach the query unquoted.
        assert_eq!(
            fts_query("a\"b OR c", false).as_deref(),
            Some("\"a\" \"b\" \"or\" \"c\"*")
        );
    }

    #[test]
    fn like_patterns_are_escaped() {
        assert_eq!(contains_pattern("50%_off\\"), "%50\\%\\_off\\\\%");
    }

    #[test]
    fn mana_text_round_trips() {
        let cost = ManaCost::parse_query("2WW{U/W}").unwrap();
        assert_eq!(ManaCost::parse_query(&mana_text(&cost)).unwrap(), cost);
    }

    #[test]
    fn extras_hidden_by_default() {
        assert_eq!(where_clause(None).text, "c.is_extra = 0");
        let f = Filter::Is(IsKind::Token);
        assert!(!where_clause(Some(&f)).text.contains("is_extra"));
    }
}
