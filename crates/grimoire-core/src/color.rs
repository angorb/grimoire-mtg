//! Magic colors and color sets (colors, color identity).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// One of the five Magic colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Color {
    #[serde(rename = "W")]
    White,
    #[serde(rename = "U")]
    Blue,
    #[serde(rename = "B")]
    Black,
    #[serde(rename = "R")]
    Red,
    #[serde(rename = "G")]
    Green,
}

impl Color {
    /// All colors in WUBRG order.
    pub const ALL: [Color; 5] = [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ];

    /// The single-letter symbol Scryfall uses (`W`, `U`, `B`, `R`, `G`).
    pub fn letter(self) -> char {
        match self {
            Color::White => 'W',
            Color::Blue => 'U',
            Color::Black => 'B',
            Color::Red => 'R',
            Color::Green => 'G',
        }
    }

    /// Parses a color letter, case-insensitively.
    pub fn from_letter(c: char) -> Option<Self> {
        match c.to_ascii_uppercase() {
            'W' => Some(Color::White),
            'U' => Some(Color::Blue),
            'B' => Some(Color::Black),
            'R' => Some(Color::Red),
            'G' => Some(Color::Green),
            _ => None,
        }
    }

    fn bit(self) -> u8 {
        match self {
            Color::White => 1,
            Color::Blue => 1 << 1,
            Color::Black => 1 << 2,
            Color::Red => 1 << 3,
            Color::Green => 1 << 4,
        }
    }
}

/// A set of colors, stored as a 5-bit mask (W=1, U=2, B=4, R=8, G=16).
///
/// Serialized as a WUBRG-ordered string such as `"WU"`; the empty set is `""`
/// (colorless). The mask form is what the card database stores so that color
/// identity subset checks are a single bitwise operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ColorSet(u8);

/// Error returned when a color string contains something other than WUBRG letters.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("'{0}' is not a color letter (expected W, U, B, R or G)")]
pub struct InvalidColor(pub char);

impl ColorSet {
    /// The empty (colorless) set.
    pub const COLORLESS: ColorSet = ColorSet(0);

    /// Builds a set from a mask; bits above the five colors are ignored.
    pub fn from_bits(bits: u8) -> Self {
        ColorSet(bits & 0b1_1111)
    }

    /// The 5-bit mask.
    pub fn bits(self) -> u8 {
        self.0
    }

    /// Builds a set from an iterator of colors.
    pub fn from_colors(colors: impl IntoIterator<Item = Color>) -> Self {
        colors
            .into_iter()
            .fold(ColorSet(0), |acc, c| ColorSet(acc.0 | c.bit()))
    }

    /// Builds a set from Scryfall-style letters (`["W", "U"]`), ignoring
    /// anything that is not a color letter. Use [`FromStr`] for strict parsing.
    pub fn from_letters_lossy<'a>(letters: impl IntoIterator<Item = &'a str>) -> Self {
        ColorSet::from_colors(
            letters
                .into_iter()
                .flat_map(|s| s.chars())
                .filter_map(Color::from_letter),
        )
    }

    /// Whether the set contains `color`.
    pub fn contains(self, color: Color) -> bool {
        self.0 & color.bit() != 0
    }

    /// Whether every color in `self` is also in `other` (e.g. a card's color
    /// identity within a commander's).
    pub fn is_subset_of(self, other: ColorSet) -> bool {
        self.0 & !other.0 == 0
    }

    /// Number of colors in the set.
    pub fn len(self) -> u32 {
        self.0.count_ones()
    }

    /// Whether the set is colorless.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Colors in WUBRG order.
    pub fn iter(self) -> impl Iterator<Item = Color> {
        Color::ALL.into_iter().filter(move |c| self.contains(*c))
    }
}

impl fmt::Display for ColorSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.iter() {
            write!(f, "{}", c.letter())?;
        }
        Ok(())
    }
}

impl FromStr for ColorSet {
    type Err = InvalidColor;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != ',')
            .map(|c| Color::from_letter(c).ok_or(InvalidColor(c)))
            .collect::<Result<Vec<_>, _>>()
            .map(ColorSet::from_colors)
    }
}

impl Serialize for ColorSet {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for ColorSet {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_in_wubrg_order() {
        let set: ColorSet = "GwU".parse().unwrap();
        assert_eq!(set.to_string(), "WUG");
        assert_eq!(set.len(), 3);
    }

    #[test]
    fn rejects_non_color_letters() {
        assert_eq!("WX".parse::<ColorSet>(), Err(InvalidColor('X')));
    }

    #[test]
    fn empty_string_is_colorless() {
        let set: ColorSet = "".parse().unwrap();
        assert!(set.is_empty());
        assert_eq!(set, ColorSet::COLORLESS);
    }

    #[test]
    fn subset_checks_identity() {
        let commander: ColorSet = "BG".parse().unwrap();
        assert!("G".parse::<ColorSet>().unwrap().is_subset_of(commander));
        assert!(ColorSet::COLORLESS.is_subset_of(commander));
        assert!(!"WG".parse::<ColorSet>().unwrap().is_subset_of(commander));
    }

    #[test]
    fn lossy_letters_ignore_junk() {
        let set = ColorSet::from_letters_lossy(["W", "U", "C"]);
        assert_eq!(set.to_string(), "WU");
    }

    #[test]
    fn serde_round_trip() {
        let set: ColorSet = "UR".parse().unwrap();
        let json = serde_json::to_string(&set).unwrap();
        assert_eq!(json, "\"UR\"");
        assert_eq!(serde_json::from_str::<ColorSet>(&json).unwrap(), set);
    }
}
