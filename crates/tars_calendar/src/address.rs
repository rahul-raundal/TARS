use std::fmt;

/// The text can't be the address of a calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("this is not the address of a calendar")]
pub struct NotAnAddress;

/// Where a calendar is downloaded from.
///
/// Whoever has it can read the calendar, so it is a secret. It has no `Display`,
/// and `Debug` leaves it out, to keep it out of logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Address(String);

impl Address {
    /// Reads what the user pasted. `webcal` is how some apps write `https`.
    pub fn read(text: &str) -> Result<Self, NotAnAddress> {
        let text = text.trim();
        let (scheme, rest) = text.split_once("://").ok_or(NotAnAddress)?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "https" | "webcal" | "webcals" => "https",
            "http" => "http",
            _ => return Err(NotAnAddress),
        };
        let has_host = !rest.starts_with(['/', '?', '#']) && !rest.is_empty();
        if !has_host || rest.contains(|char: char| char.is_whitespace() || char.is_control()) {
            return Err(NotAnAddress);
        }
        Ok(Self(format!("{scheme}://{rest}")))
    }

    /// Only for downloading and saving it.
    pub fn secret(&self) -> &str {
        &self.0
    }

    /// The website, such as `calendar.google.com`. This part is not secret.
    pub fn host(&self) -> &str {
        let rest = self.0.split_once("://").map_or("", |(_, rest)| rest);
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        host.rsplit_once('@').map_or(host, |(_, host)| host)
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Address(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_addresses_are_read() {
        let read = |text| Address::read(text).map(|address| address.secret().to_owned());
        assert_eq!(
            read(" webcal://p1.icloud.com/x \n").unwrap(),
            "https://p1.icloud.com/x"
        );
        assert_eq!(read("HTTPS://a.b/c.ics").unwrap(), "https://a.b/c.ics");
        assert_eq!(
            read("http://127.0.0.1:80/a").unwrap(),
            "http://127.0.0.1:80/a"
        );
        for bad in [
            "",
            "a.ics",
            "https://",
            "https:///x",
            "file:///C:/a.ics",
            "https://a b",
        ] {
            assert_eq!(read(bad), Err(NotAnAddress), "{bad}");
        }
    }

    #[test]
    fn the_secret_part_is_not_shown() {
        let address = Address::read("https://me:pass@calendar.google.com/private-123").unwrap();
        assert_eq!(address.host(), "calendar.google.com");
        assert_eq!(format!("{address:?}"), "Address(…)");
    }
}
