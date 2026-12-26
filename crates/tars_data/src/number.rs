//! How numbers are read and written.

use serde::{Deserialize, Serialize};
use tars_core::Color;

/// More digits than this only show rounding errors, such as 0.1 + 0.2.
const MOST_DECIMALS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberFormat {
    pub style: NumberStyle,
    /// `None` shows as many as the number has.
    pub decimals: Option<u8>,
    pub show: NumberShow,
    pub color: Color,
    /// The number that fills a bar or ring.
    pub full: f64,
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self {
            style: NumberStyle::Plain,
            decimals: None,
            show: NumberShow::Number,
            color: Color::Green,
            full: 100.,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberStyle {
    #[default]
    Plain,
    /// With commas between thousands.
    Commas,
    /// 0.5 is shown as 50%.
    Percent,
    Currency(Currency),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberShow {
    #[default]
    Number,
    Bar,
    Ring,
}

impl NumberShow {
    pub const ALL: [Self; 3] = [Self::Number, Self::Bar, Self::Ring];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Bar => "Bar",
            Self::Ring => "Ring",
        }
    }
}

macro_rules! currencies {
    ($($name:ident $label:literal $symbol:literal $decimals:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Currency { $($name,)* }

        impl Currency {
            pub const ALL: &[Self] = &[$(Self::$name,)*];

            pub const fn label(self) -> &'static str {
                match self { $(Self::$name => $label,)* }
            }

            pub const fn symbol(self) -> &'static str {
                match self { $(Self::$name => $symbol,)* }
            }

            /// The currency with a code such as "usd", or with a name.
            pub fn named(name: &str) -> Option<Self> {
                let name = name.trim().to_lowercase();
                let is_it = |one: &&Self| {
                    one.code() == name || one.label().to_lowercase().replace(' ', "_") == name
                };
                Self::ALL.iter().find(is_it).copied()
            }

            const fn decimals(self) -> u8 {
                match self { $(Self::$name => $decimals,)* }
            }
        }
    };
}

currencies! {
    Dollar "US dollar" "$" 2,
    Euro "Euro" "€" 2,
    Pound "Pound" "£" 2,
    Rupee "Rupee" "₹" 2,
    Yen "Yen" "¥" 0,
    Yuan "Yuan" "CN¥" 2,
    Won "Won" "₩" 0,
    AustralianDollar "Australian dollar" "A$" 2,
    CanadianDollar "Canadian dollar" "CA$" 2,
    SingaporeDollar "Singapore dollar" "SGD " 2,
    HongKongDollar "Hong Kong dollar" "HK$" 2,
    NewZealandDollar "New Zealand dollar" "NZ$" 2,
    NewTaiwanDollar "New Taiwan dollar" "NT$" 2,
    Franc "Swiss franc" "CHF " 2,
    Krona "Swedish krona" "SEK " 2,
    NorwegianKrone "Norwegian krone" "NOK " 2,
    DanishKrone "Danish krone" "DKK " 2,
    Zloty "Zloty" "PLN " 2,
    Koruna "Koruna" "CZK " 2,
    Forint "Forint" "HUF " 2,
    Leu "Leu" "RON " 2,
    Ruble "Ruble" "RUB " 2,
    Lira "Lira" "TRY " 2,
    Shekel "Shekel" "₪" 2,
    Dirham "Dirham" "AED " 2,
    Riyal "Riyal" "SAR " 2,
    PakistaniRupee "Pakistani rupee" "PKR " 2,
    Baht "Baht" "THB " 2,
    Rupiah "Rupiah" "IDR " 2,
    Ringgit "Ringgit" "MYR " 2,
    PhilippinePeso "Philippine peso" "₱" 2,
    VietnameseDong "Vietnamese dong" "₫" 0,
    Real "Real" "R$" 2,
    MexicanPeso "Mexican peso" "MX$" 2,
    ArgentinePeso "Argentine peso" "ARS " 2,
    ChileanPeso "Chilean peso" "CLP " 0,
    ColombianPeso "Colombian peso" "COP " 2,
    PeruvianSol "Peruvian sol" "PEN " 2,
    UruguayanPeso "Uruguayan peso" "UYU " 2,
    Rand "Rand" "ZAR " 2,
    NigerianNaira "Nigerian naira" "NGN " 2,
    Bitcoin "Bitcoin" "₿" 8,
}

impl Currency {
    /// The code of ISO 4217, in small letters.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Dollar => "usd",
            Self::Euro => "eur",
            Self::Pound => "gbp",
            Self::Rupee => "inr",
            Self::Yen => "jpy",
            Self::Yuan => "cny",
            Self::Won => "krw",
            Self::AustralianDollar => "aud",
            Self::CanadianDollar => "cad",
            Self::SingaporeDollar => "sgd",
            Self::HongKongDollar => "hkd",
            Self::NewZealandDollar => "nzd",
            Self::NewTaiwanDollar => "twd",
            Self::Franc => "chf",
            Self::Krona => "sek",
            Self::NorwegianKrone => "nok",
            Self::DanishKrone => "dkk",
            Self::Zloty => "pln",
            Self::Koruna => "czk",
            Self::Forint => "huf",
            Self::Leu => "ron",
            Self::Ruble => "rub",
            Self::Lira => "try",
            Self::Shekel => "ils",
            Self::Dirham => "aed",
            Self::Riyal => "sar",
            Self::PakistaniRupee => "pkr",
            Self::Baht => "thb",
            Self::Rupiah => "idr",
            Self::Ringgit => "myr",
            Self::PhilippinePeso => "php",
            Self::VietnameseDong => "vnd",
            Self::Real => "brl",
            Self::MexicanPeso => "mxn",
            Self::ArgentinePeso => "ars",
            Self::ChileanPeso => "clp",
            Self::ColombianPeso => "cop",
            Self::PeruvianSol => "pen",
            Self::UruguayanPeso => "uyu",
            Self::Rand => "zar",
            Self::NigerianNaira => "ngn",
            Self::Bitcoin => "btc",
        }
    }
}

impl NumberFormat {
    /// How a number is shown.
    pub fn text(&self, number: f64) -> String {
        if !number.is_finite() {
            return String::new();
        }
        match self.style {
            NumberStyle::Plain => digits(number, self.decimals, false),
            NumberStyle::Commas => digits(number, self.decimals, true),
            NumberStyle::Percent => format!("{}%", digits(number * 100., self.decimals, true)),
            NumberStyle::Currency(currency) => {
                let decimals = self.decimals.unwrap_or(currency.decimals());
                let sign = if number < 0. { "-" } else { "" };
                let amount = digits(number.abs(), Some(decimals), true);
                format!("{sign}{}{amount}", currency.symbol())
            }
        }
    }

    /// Reads what was typed into a cell. Without a sign, a number in a
    /// percent property is already a percent.
    pub fn parse(&self, text: &str) -> Option<f64> {
        let number = parse_number(text)?;
        if self.style == NumberStyle::Percent && !text.trim_end().ends_with('%') {
            return Some(number / 100.);
        }
        Some(number)
    }

    /// How much of the bar or ring is filled, from 0 to 1.
    pub fn filled(&self, number: f64) -> f32 {
        let full = match self.style {
            NumberStyle::Percent => 1.,
            NumberStyle::Plain | NumberStyle::Commas | NumberStyle::Currency(_) => self.full,
        };
        if full <= 0. || !number.is_finite() {
            return 0.;
        }
        (number / full).clamp(0., 1.) as f32
    }
}

fn digits(number: f64, decimals: Option<u8>, commas: bool) -> String {
    let mut text = match decimals {
        Some(decimals) => {
            // Rust rounds 0.5 to the nearest even number, people don't.
            let scale = 10_f64.powi(decimals.into());
            let scaled = number * scale;
            let number = if scaled.abs() < 1e15 {
                scaled.round() / scale
            } else {
                number
            };
            format!("{number:.*}", usize::from(decimals))
        }
        None => {
            let text = format!("{number:.MOST_DECIMALS$}");
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
    };
    if text.trim_start_matches(['-', '0', '.']).is_empty() {
        text = text.trim_start_matches('-').to_owned();
    }
    if !commas {
        return text;
    }
    let (sign, rest) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let (whole, part) = match rest.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (rest, None),
    };
    let mut grouped = String::with_capacity(text.len() + whole.len() / 3);
    grouped.push_str(sign);
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if let Some(part) = part {
        grouped.push('.');
        grouped.push_str(part);
    }
    grouped
}

/// Reads a number that may have commas, a currency or a percent sign. `None` if
/// there is anything else around it.
pub fn parse_number(text: &str) -> Option<f64> {
    let text = text.trim();
    let (text, is_negative) = match text.strip_prefix(['-', '−']) {
        Some(rest) => (rest.trim_start(), true),
        None => (text, false),
    };
    let currency = Currency::ALL
        .iter()
        .map(|currency| currency.symbol().trim())
        .filter(|symbol| text.starts_with(symbol))
        .max_by_key(|symbol| symbol.len());
    let text = currency.map_or(text, |symbol| text[symbol.len()..].trim_start());
    let (text, scale) = match text.strip_suffix('%') {
        Some(rest) => (rest.trim_end(), 100.),
        None => (text, 1.),
    };
    let plain: String = text
        .chars()
        .filter(|char| !matches!(char, ',' | '_' | ' ' | '\u{a0}'))
        .collect();
    // Words such as "inf" and "nan" are numbers for Rust, but not for people.
    let is_number =
        plain.starts_with(|char: char| char.is_ascii_digit() || matches!(char, '.' | '-'));
    let number: f64 = plain.parse().ok().filter(|_| is_number)?;
    let number = number / scale;
    number
        .is_finite()
        .then_some(if is_negative { -number } else { number })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(style: NumberStyle) -> NumberFormat {
        NumberFormat {
            style,
            ..NumberFormat::default()
        }
    }

    #[test]
    fn numbers_are_written_as_people_expect() {
        let plain = NumberFormat::default();
        assert_eq!(plain.text(0.1 + 0.2), "0.3");
        assert_eq!(plain.text(1_234_567.), "1234567");
        assert_eq!(plain.text(-0.), "0");
        assert_eq!(
            style(NumberStyle::Commas).text(-1_234_567.5),
            "-1,234,567.5"
        );
        assert_eq!(style(NumberStyle::Commas).text(999.), "999");
        assert_eq!(style(NumberStyle::Percent).text(0.5), "50%");
        assert_eq!(style(NumberStyle::Percent).text(0.07), "7%");
        let rupees = style(NumberStyle::Currency(Currency::Rupee));
        assert_eq!(rupees.text(-1500.), "-₹1,500.00");
        assert_eq!(
            style(NumberStyle::Currency(Currency::Yen)).text(1500.4),
            "¥1,500"
        );
        let two = NumberFormat {
            decimals: Some(2),
            ..plain
        };
        assert_eq!(two.text(3.), "3.00");
    }

    #[test]
    fn what_is_shown_can_be_read_back() {
        let styles = [
            NumberStyle::Plain,
            NumberStyle::Commas,
            NumberStyle::Percent,
        ];
        let currencies = Currency::ALL.iter().copied().map(NumberStyle::Currency);
        for format in styles.into_iter().chain(currencies).map(style) {
            for number in [0., 12., -1500., 2500.] {
                assert_eq!(
                    format.parse(&format.text(number)),
                    Some(number),
                    "{format:?}"
                );
            }
        }
        assert_eq!(style(NumberStyle::Percent).parse("50"), Some(0.5));
        for text in ["", "abc", "5 apples", "inf", "nan", "1e999", "-", "$"] {
            assert_eq!(parse_number(text), None, "{text}");
        }
    }

    #[test]
    fn bars_never_leave_their_box() {
        let mut format = NumberFormat::default();
        assert!((format.filled(50.) - 0.5).abs() < 0.001);
        assert!((format.filled(500.) - 1.).abs() < 0.001);
        assert!(format.filled(-5.).abs() < 0.001);
        format.full = 0.;
        assert!(format.filled(5.).abs() < 0.001);
    }
}
