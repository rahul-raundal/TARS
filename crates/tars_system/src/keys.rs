use std::str::FromStr;

/// Keys that are pressed together, such as `win-shift-n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys {
    pub(crate) alt: bool,
    pub(crate) control: bool,
    pub(crate) shift: bool,
    pub(crate) windows: bool,
    /// The number that Windows has for the last key.
    pub(crate) code: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownKeys;

impl std::fmt::Display for UnknownKeys {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("these keys can't be used everywhere")
    }
}

impl std::error::Error for UnknownKeys {}

impl FromStr for Keys {
    type Err = UnknownKeys;

    /// Reads the names that GPUI has for keys.
    fn from_str(text: &str) -> Result<Self, UnknownKeys> {
        let mut keys = Self {
            alt: false,
            control: false,
            shift: false,
            windows: false,
            code: 0,
        };
        let (before, last) = text.rsplit_once('-').ok_or(UnknownKeys)?;
        for part in before.split('-') {
            match part {
                "alt" => keys.alt = true,
                "ctrl" => keys.control = true,
                "shift" => keys.shift = true,
                "win" | "cmd" | "super" => keys.windows = true,
                _ => return Err(UnknownKeys),
            }
        }
        // Shift alone would take a letter away from every other app.
        if !(keys.alt || keys.control || keys.windows) {
            return Err(UnknownKeys);
        }
        keys.code = code(last).ok_or(UnknownKeys)?;
        Ok(keys)
    }
}

fn code(key: &str) -> Option<u16> {
    const FIRST_F_KEY: u16 = 0x70;
    if let [letter] = key.as_bytes()
        && letter.is_ascii_alphanumeric()
    {
        return Some(u16::from(letter.to_ascii_uppercase()));
    }
    if let Some(number) = key.strip_prefix('f') {
        let number: u16 = number.parse().ok()?;
        return (1..=24).contains(&number).then(|| FIRST_F_KEY + number - 1);
    }
    (key == "space").then_some(0x20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_from_their_names() {
        let keys: Keys = "win-shift-n".parse().unwrap();
        assert!(keys.windows && keys.shift && !keys.alt && !keys.control);
        assert_eq!(keys.code, u16::from(b'N'));
        assert_eq!("ctrl-alt-f12".parse::<Keys>().unwrap().code, 0x7B);
        for wrong in [
            "n",
            "shift-n",
            "ctrl-",
            "ctrl-enter",
            "hyper-n",
            "",
            "ctrl-f25",
        ] {
            assert_eq!(wrong.parse::<Keys>(), Err(UnknownKeys), "{wrong}");
        }
    }
}
