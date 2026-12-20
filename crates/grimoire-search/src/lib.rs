//! Scryfall-style query parsing (SRCH-02, SRCH-03). The full parser arrives in M2.

/// Splits a plain-words query into lowercase terms. Placeholder for the M2 parser.
pub fn plain_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_plain_words() {
        assert_eq!(
            plain_terms("  Lightning   BOLT "),
            vec!["lightning", "bolt"]
        );
        assert!(plain_terms("").is_empty());
    }
}
