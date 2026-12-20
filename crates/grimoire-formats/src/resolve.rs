//! Turning a parsed line into a card in the card database (DECK-04, IO-*).

use grimoire_core::deck::Zone;
use grimoire_db::{CardDb, DbError};

use crate::CardLine;

/// A line matched to a card (and maybe a printing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedLine {
    pub oracle_id: String,
    /// The card's full name in the card data.
    pub name: String,
    pub printing_id: Option<String>,
    pub count: u32,
    pub zone: Option<Zone>,
}

/// Why a line can't be matched.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("No card named \"{0}\".")]
    NotFound(String),
    #[error(transparent)]
    Db(#[from] DbError),
}

/// Finds the card a line names. A `(SET) number` printing is used when it is a
/// printing of that card; when the name isn't found, the printing alone can
/// still identify the card.
pub fn resolve_line(db: &CardDb, line: &CardLine) -> Result<ResolvedLine, ResolveError> {
    let by_name = db.find_card_by_name(&line.name)?;
    let printing = match (&line.set_code, &line.collector_number) {
        (Some(set), Some(number)) => db.printing_by_number(set, number)?,
        _ => None,
    };
    let (oracle_id, name) = match (&by_name, &printing) {
        (Some(c), _) => (c.oracle_id.clone(), c.name.clone()),
        (None, Some(p)) => {
            let name = db
                .card_display(&p.oracle_id)?
                .map(|d| d.name)
                .ok_or_else(|| ResolveError::NotFound(line.name.clone()))?;
            (p.oracle_id.clone(), name)
        }
        (None, None) => return Err(ResolveError::NotFound(line.name.clone())),
    };
    let printing_id = printing
        .filter(|p| p.oracle_id == oracle_id)
        .map(|p| p.printing_id);
    Ok(ResolvedLine {
        oracle_id,
        name,
        printing_id,
        count: line.count,
        zone: line.zone,
    })
}
