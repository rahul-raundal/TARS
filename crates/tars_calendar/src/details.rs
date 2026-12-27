use std::{collections::BTreeSet, sync::Arc};

use calcard::{
    common::IanaString as _,
    icalendar::{
        ICalendarComponent, ICalendarEntry, ICalendarParameterName, ICalendarProperty,
        ICalendarStatus, ICalendarValue,
    },
};

/// More people than this are a mailing list, not a meeting.
const MOST_PEOPLE: usize = 50;

/// Websites that hold meetings.
const MEETING_SITES: [&str; 8] = [
    "meet.google.com",
    "teams.microsoft.com",
    "teams.live.com",
    "zoom.us",
    "zoomgov.com",
    "webex.com",
    "whereby.com",
    "meet.jit.si",
];

/// What an event says, apart from its time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Details {
    /// Empty if the calendar only shares when the user is busy.
    pub title: Arc<str>,
    pub place: Option<Arc<str>>,
    /// Plain text, with line breaks.
    pub about: Option<Arc<str>>,
    /// Where to join it online. Always `https`.
    pub meeting: Option<Arc<str>>,
    /// Names, or addresses of people without one.
    pub people: Vec<Arc<str>>,
    /// Not confirmed yet.
    pub is_tentative: bool,
}

impl Details {
    pub(crate) fn read(component: &ICalendarComponent) -> Self {
        let place = text_of(component, &ICalendarProperty::Location);
        let about = text_of(component, &ICalendarProperty::Description).map(|text| plain(&text));
        let named = component.entries.iter().find_map(|entry| {
            let is_meeting = match &entry.name {
                ICalendarProperty::Conference => true,
                ICalendarProperty::Other(name) => {
                    name.eq_ignore_ascii_case("X-GOOGLE-CONFERENCE")
                        || name.eq_ignore_ascii_case("X-MICROSOFT-SKYPETEAMSMEETINGURL")
                }
                _ => false,
            };
            let link = is_meeting.then(|| first_text(entry)).flatten()?;
            link.starts_with("https://").then(|| link.to_owned())
        });
        let url = text_of(component, &ICalendarProperty::Url);
        let meeting = named.or_else(|| {
            [&place, &url, &about]
                .into_iter()
                .flatten()
                .find_map(|text| meeting_link(text))
                .map(ToOwned::to_owned)
        });
        let arc = |text: String| -> Option<Arc<str>> { (!text.is_empty()).then(|| text.into()) };
        Self {
            title: text_of(component, &ICalendarProperty::Summary)
                .unwrap_or_default()
                .into(),
            place: place.and_then(arc),
            about: about.and_then(arc),
            meeting: meeting.and_then(arc),
            people: people(component),
            is_tentative: component.status() == Some(&ICalendarStatus::Tentative),
        }
    }
}

fn first_text(entry: &ICalendarEntry) -> Option<&str> {
    entry.values.first().and_then(ICalendarValue::as_text)
}

/// The text of a property, tidied. `None` if there is none.
fn text_of(component: &ICalendarComponent, property: &ICalendarProperty) -> Option<String> {
    let text = first_text(component.property(property)?)?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Google and Outlook put HTML into the description of an event.
fn plain(text: &str) -> String {
    let is_html = text.contains("</") || text.contains("<br");
    let blocks = is_html.then(|| tars_core::from_html(text)).flatten();
    let text = match blocks {
        Some(blocks) => tars_core::plain_text(&blocks),
        None => text.replace("\r\n", "\n"),
    };
    // One empty line is enough between paragraphs.
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim) {
        if !line.is_empty() || lines.last().is_some_and(|last| !last.is_empty()) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

/// The first address in `text` of a website that holds meetings.
fn meeting_link(text: &str) -> Option<&str> {
    text.match_indices("https://").find_map(|(start, scheme)| {
        let rest = &text[start..];
        let ends = |char: char| char.is_whitespace() || "<>\"'()[]{}|".contains(char);
        let link = &rest[..rest.find(ends).unwrap_or(rest.len())];
        let link = link.trim_end_matches(['.', ',', ';', ':', '!']);
        let host = link[scheme.len()..].split(['/', '?', '#', ':']).next()?;
        let is_meeting = MEETING_SITES.iter().any(|site| {
            host.strip_suffix(site)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        });
        is_meeting.then_some(link)
    })
}

/// Who was invited, each once. Rooms are left out.
fn people(component: &ICalendarComponent) -> Vec<Arc<str>> {
    let mut seen = BTreeSet::new();
    component
        .properties(&ICalendarProperty::Attendee)
        .filter(|entry| {
            let kind = entry
                .parameters(&ICalendarParameterName::Cutype)
                .find_map(|value| match value {
                    calcard::icalendar::ICalendarParameterValue::Cutype(kind) => {
                        Some(kind.as_str().to_ascii_uppercase())
                    }
                    other => other.as_text().map(str::to_ascii_uppercase),
                });
            !matches!(kind.as_deref(), Some("ROOM" | "RESOURCE"))
        })
        .filter_map(|entry| {
            let name = entry
                .parameters(&ICalendarParameterName::Cn)
                .find_map(|value| value.as_text())
                .map(|name| name.trim().trim_matches('"'))
                .filter(|name| !name.is_empty());
            name.or_else(|| entry.calendar_address())
        })
        .filter(|name| seen.insert(name.to_lowercase()))
        .take(MOST_PEOPLE)
        .map(Arc::from)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_meetings_are_found_in_text() {
        let text = "Join <https://example.com/a>, or https://us02web.zoom.us/j/1?pwd=x.";
        assert_eq!(
            meeting_link(text),
            Some("https://us02web.zoom.us/j/1?pwd=x")
        );
        assert_eq!(meeting_link("https://notzoom.us/a"), None);
        assert_eq!(meeting_link("http://zoom.us/a नमस्ते https://"), None);
    }

    #[test]
    fn descriptions_become_plain_text() {
        assert_eq!(
            plain("<b>Plan</b><br>Bring notes &amp; tea<br><br><br>Bye"),
            "Plan\nBring notes & tea\n\nBye"
        );
        assert_eq!(plain("a\r\n\r\n\r\nb < c\n"), "a\n\nb < c");
    }
}
