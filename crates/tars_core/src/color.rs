use serde::{Deserialize, Serialize};

/// The colours that Notion offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    Grey,
    Brown,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
    Red,
}

impl Color {
    pub const ALL: [Self; 9] = [
        Self::Grey,
        Self::Brown,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Grey => "grey",
            Self::Brown => "brown",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|color| color.name() == name)
    }
}

/// A colour on text or on a whole block. It has one or the other, not both.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Tint {
    Text(Color),
    Background(Color),
}

/// A saved colour that this version of Tars doesn't have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("unknown colour")]
pub struct UnknownColor;

const BACKGROUND: &str = "_background";

impl From<Tint> for String {
    fn from(tint: Tint) -> Self {
        match tint {
            Tint::Text(color) => color.name().to_owned(),
            Tint::Background(color) => format!("{}{BACKGROUND}", color.name()),
        }
    }
}

impl TryFrom<String> for Tint {
    type Error = UnknownColor;

    fn try_from(name: String) -> Result<Self, UnknownColor> {
        let (name, tint): (&str, fn(Color) -> Self) = match name.strip_suffix(BACKGROUND) {
            Some(name) => (name, Self::Background),
            None => (&name, Self::Text),
        };
        Color::named(name).map(tint).ok_or(UnknownColor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_survives_saving() {
        for color in Color::ALL {
            for tint in [Tint::Text(color), Tint::Background(color)] {
                assert_eq!(Tint::try_from(String::from(tint)), Ok(tint));
            }
        }
        assert_eq!(Tint::try_from("mauve".to_owned()), Err(UnknownColor));
    }
}
