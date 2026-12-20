//! Mechanic tags and enabler → payoff relationships (SYN-01, SYN-02). Rules arrive in M5.

/// A mechanic tag identifier such as `makes_tokens`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Tag(String);

impl Tag {
    /// Creates a tag, normalizing to lowercase snake case.
    pub fn new(name: &str) -> Self {
        Tag(name.trim().to_lowercase().replace([' ', '-'], "_"))
    }

    /// The tag identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_names() {
        assert_eq!(Tag::new(" Makes Tokens").as_str(), "makes_tokens");
        assert_eq!(Tag::new("self-mill").as_str(), "self_mill");
    }
}
