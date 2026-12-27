//! Calendars of other apps: downloading them again and again, and the notes
//! about their events.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{AppContext as _, Context, SharedString, Task};
use jiff::{Timestamp, civil::Date};
use tars_calendar::{Address, Calendar, Event, EventKey, Span};
use tars_core::{
    Block, CalendarId, Color, Mention, NoteSummary, PageId, RichText, Style, moment_label,
};
use tars_store::{EventNote, StoredCalendar};

use super::{Library, files::web_failure, now};
use crate::dates;

/// How often calendars are downloaded. The websites themselves only make a new
/// file every few hours.
const EVERY: Duration = Duration::from_secs(30 * 60);
/// When to try again after it failed, such as without internet.
const AFTER_FAILURE: Duration = Duration::from_secs(5 * 60);
const MOST_BYTES: u64 = 20 * 1024 * 1024;
/// More names than this make the note hard to read.
const MOST_NAMES: usize = 20;
/// The order in which new calendars get their colours.
const COLORS: [Color; 9] = [
    Color::Blue,
    Color::Green,
    Color::Orange,
    Color::Purple,
    Color::Red,
    Color::Pink,
    Color::Yellow,
    Color::Brown,
    Color::Grey,
];

/// Downloads a calendar file. Slow.
type Fetch = fn(&Address) -> Result<String, SharedString>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refresh {
    /// Only those that were not downloaded for a while.
    WhenDue,
    Now,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Download {
    Waiting,
    Running,
    Done,
    /// The events from before are still there.
    Failed(SharedString),
}

pub(crate) struct CalendarState {
    pub info: StoredCalendar,
    pub download: Download,
    /// `None` until it was read once.
    file: Option<Arc<Calendar>>,
    tried_at: Option<Instant>,
}

impl CalendarState {
    fn new(info: StoredCalendar) -> Self {
        Self {
            info,
            download: Download::Waiting,
            file: None,
            tried_at: None,
        }
    }

    /// How many events could not be read.
    pub(crate) fn unreadable(&self) -> usize {
        self.file.as_ref().map_or(0, |file| file.unreadable())
    }

    fn is_due(&self) -> bool {
        let wait = match self.download {
            Download::Running => return false,
            Download::Waiting | Download::Done => EVERY,
            Download::Failed(_) => AFTER_FAILURE,
        };
        match (self.tried_at, self.info.fetched_at) {
            (Some(tried), _) => tried.elapsed() >= wait,
            // From the last time that Tars was open.
            (None, Some(fetched)) => {
                let age = now().duration_since(fetched);
                age.is_negative() || age.unsigned_abs() >= wait
            }
            (None, None) => true,
        }
    }
}

/// What the calendar needs to find the events of a calendar.
#[derive(Clone)]
pub(crate) struct ShownCalendar {
    pub id: CalendarId,
    pub color: Color,
    pub name: SharedString,
    pub file: Arc<Calendar>,
}

/// The calendars in a [`Library`].
pub(super) struct Calendars {
    list: Vec<CalendarState>,
    notes: HashMap<EventKey, PageId>,
    /// Goes up when other events should be shown.
    version: u64,
    fetch: Fetch,
}

impl Calendars {
    pub(super) fn new(list: Vec<StoredCalendar>, notes: Vec<EventNote>) -> Self {
        let notes = notes.into_iter().map(|note| {
            let key = EventKey {
                uid: note.uid.into(),
                occurrence: note.occurrence.into(),
            };
            (key, note.page)
        });
        Self {
            list: list.into_iter().map(CalendarState::new).collect(),
            notes: notes.collect(),
            version: 0,
            fetch: download,
        }
    }

    fn get_mut(&mut self, id: CalendarId) -> Option<&mut CalendarState> {
        self.list.iter_mut().find(|calendar| calendar.info.id == id)
    }
}

fn download(address: &Address) -> Result<String, SharedString> {
    let fetched = tars_media::fetch_private(address.secret(), MOST_BYTES)
        .map_err(|error| web_failure(&error).to_string())?;
    Ok(String::from_utf8_lossy(&fetched.bytes).into_owned())
}

/// Downloads and reads a calendar. Slow.
fn get(fetch: Fetch, address: &Address) -> Result<(String, Arc<Calendar>), SharedString> {
    let text = fetch(address)?;
    let calendar = Calendar::read(&text).map_err(|_| {
        SharedString::from("This link leads to a web page, not to a calendar. Copy the ICS link.")
    })?;
    if calendar.unreadable() > 0 {
        tracing::warn!(events = calendar.unreadable(), "could not read some events");
    }
    Ok((text, Arc::new(calendar)))
}

impl Library {
    pub(crate) fn calendars(&self) -> &[CalendarState] {
        &self.calendars.list
    }

    /// Goes up when other events should be shown.
    pub(crate) const fn calendars_version(&self) -> u64 {
        self.calendars.version
    }

    /// The calendars whose events are shown.
    pub(crate) fn shown_calendars(&self) -> Vec<ShownCalendar> {
        let list = self.calendars.list.iter();
        list.filter(|calendar| calendar.info.is_shown)
            .filter_map(|calendar| {
                Some(ShownCalendar {
                    id: calendar.info.id,
                    color: calendar.info.color,
                    name: calendar.info.name.clone().into(),
                    file: calendar.file.clone()?,
                })
            })
            .collect()
    }

    /// Adds the calendar at an address that the user pasted, after downloading
    /// it. What went wrong is for the user.
    pub(crate) fn add_calendar(
        &self,
        address: &str,
        cx: &mut Context<Self>,
    ) -> Task<Result<CalendarId, SharedString>> {
        let Ok(address) = Address::read(address) else {
            return Task::ready(Err(
                "This is not a link. It starts with https:// or webcal://".into(),
            ));
        };
        let is_known = |this: &Self, address: &Address| {
            let mut list = this.calendars.list.iter();
            list.any(|calendar| calendar.info.address == address.secret())
        };
        const KNOWN: SharedString = SharedString::new_static("This calendar is already here.");
        if is_known(self, &address) {
            return Task::ready(Err(KNOWN));
        }
        let fetch = self.calendars.fetch;
        cx.spawn(async move |this, cx| {
            let (address, got) = cx
                .background_spawn(async move {
                    let got = get(fetch, &address);
                    (address, got)
                })
                .await;
            let (text, file) = got?;
            let added = this.update(cx, |this, cx| {
                // The button may have been pressed twice.
                if is_known(this, &address) {
                    return Err(KNOWN);
                }
                Ok(this.insert_calendar(&address, text, file, cx))
            });
            added.unwrap_or_else(|_| Err("Tars is closing.".into()))
        })
    }

    fn insert_calendar(
        &mut self,
        address: &Address,
        text: String,
        file: Arc<Calendar>,
        cx: &mut Context<Self>,
    ) -> CalendarId {
        let is_used = |color: &Color| {
            let mut list = self.calendars.list.iter();
            list.any(|calendar| calendar.info.color == *color)
        };
        let free = COLORS.into_iter().find(|color| !is_used(color));
        let next = COLORS[self.calendars.list.len() % COLORS.len()];
        let info = StoredCalendar {
            id: CalendarId::new(),
            name: file.name().unwrap_or(address.host()).to_owned(),
            color: free.unwrap_or(next),
            address: address.secret().to_owned(),
            is_shown: true,
            fetched_at: None,
        };
        let id = info.id;
        let stored = info.clone();
        self.write(cx, move |database| database.save_calendar(&stored));
        self.calendars.list.push(CalendarState::new(info));
        self.calendar_arrived(id, Ok((text, file)), cx);
        id
    }

    pub(crate) fn change_calendar(
        &mut self,
        id: CalendarId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut StoredCalendar),
    ) {
        let Some(calendar) = self.calendars.get_mut(id) else {
            return;
        };
        let before = calendar.info.clone();
        change(&mut calendar.info);
        if calendar.info == before {
            return;
        }
        let info = calendar.info.clone();
        self.calendars.version += 1;
        self.write(cx, move |database| database.save_calendar(&info));
        cx.notify();
    }

    pub(crate) fn remove_calendar(&mut self, id: CalendarId, cx: &mut Context<Self>) {
        self.calendars
            .list
            .retain(|calendar| calendar.info.id != id);
        self.calendars.version += 1;
        self.write(cx, move |database| database.delete_calendar(id));
        cx.notify();
    }

    /// Reads the saved calendars the first time, and downloads them again.
    pub(crate) fn refresh_calendars(&mut self, when: Refresh, cx: &mut Context<Self>) {
        let list = self.calendars.list.iter();
        let ids: Vec<_> = list
            .filter(|calendar| calendar.download != Download::Running)
            .map(|calendar| (calendar.info.id, calendar.is_due() || when == Refresh::Now))
            .filter(|(id, is_due)| *is_due || !self.was_read(*id))
            .collect();
        for (id, is_due) in ids {
            self.refresh_calendar(id, is_due, cx);
        }
    }

    fn was_read(&self, id: CalendarId) -> bool {
        let mut list = self.calendars.list.iter();
        list.any(|calendar| calendar.info.id == id && calendar.file.is_some())
    }

    fn refresh_calendar(&mut self, id: CalendarId, downloads: bool, cx: &mut Context<Self>) {
        let fetch = self.calendars.fetch;
        let saved = (!self.was_read(id))
            .then(|| self.store.run(move |database| database.calendar_file(id)));
        let Some(calendar) = self.calendars.get_mut(id) else {
            return;
        };
        let address = Address::read(&calendar.info.address);
        calendar.download = Download::Running;
        if downloads {
            calendar.tried_at = Some(Instant::now());
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            if let Some(saved) = saved {
                let saved = match saved.await {
                    Ok(saved) => saved,
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not read a saved calendar"
                        );
                        None
                    }
                };
                let file = cx
                    .background_spawn(async move { Calendar::read(&saved?).ok().map(Arc::new) })
                    .await;
                let shown = this.update(cx, |this, cx| {
                    this.calendars.version += 1;
                    if let Some(calendar) = this.calendars.get_mut(id) {
                        // An empty one, so that it is not looked for again.
                        calendar.file = Some(file.unwrap_or_default());
                        if !downloads {
                            calendar.download = Download::Done;
                        }
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
            if !downloads {
                return;
            }
            let got = cx
                .background_spawn(async move {
                    let address = address.map_err(|_| SharedString::from("This is not a link."))?;
                    get(fetch, &address)
                })
                .await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| this.calendar_arrived(id, got, cx))
                .ok();
        })
        .detach();
    }

    fn calendar_arrived(
        &mut self,
        id: CalendarId,
        got: Result<(String, Arc<Calendar>), SharedString>,
        cx: &mut Context<Self>,
    ) {
        // It may have been removed meanwhile.
        let Some(calendar) = self.calendars.get_mut(id) else {
            return;
        };
        calendar.tried_at = Some(Instant::now());
        match got {
            Ok((text, file)) => {
                let time = now();
                calendar.download = Download::Done;
                calendar.file = Some(file);
                calendar.info.fetched_at = Some(time);
                self.calendars.version += 1;
                self.write(cx, move |database| {
                    database.save_calendar_file(id, &text, time)
                });
            }
            Err(problem) => calendar.download = Download::Failed(problem),
        }
        cx.notify();
    }

    // Notes

    /// The note about an event, unless it was deleted.
    pub(crate) fn event_note(&self, event: &EventKey) -> Option<PageId> {
        let page = *self.calendars.notes.get(event)?;
        self.note(page)?.deleted_at.is_none().then_some(page)
    }

    /// The note about an event. Makes one if there is none, with what the
    /// calendar says at the top.
    pub(crate) fn note_about(&mut self, event: &Event, cx: &mut Context<Self>) -> PageId {
        if let Some(page) = self.event_note(&event.key) {
            return page;
        }
        let mut note = NoteSummary::new(None);
        let page = note.id;
        note.title = title_of(event).to_string();
        self.create_page(note, about_event(event, dates::today()), cx);
        let link = EventNote {
            uid: event.key.uid.to_string(),
            occurrence: event.key.occurrence.to_string(),
            page,
        };
        self.calendars.notes.insert(event.key.clone(), page);
        self.write(cx, move |database| database.save_event_note(&link));
        page
    }

    #[cfg(test)]
    pub(crate) fn fetch_calendars_with(&mut self, fetch: Fetch) {
        self.calendars.fetch = fetch;
    }
}

pub(crate) fn title_of(event: &Event) -> SharedString {
    if event.details.title.is_empty() {
        "No title".into()
    } else {
        event.details.title.clone().into()
    }
}

/// Such as `Monday, 5 January 2026, 10:00 – 10:30`.
pub(crate) fn when(span: &Span) -> SharedString {
    let long = |day: Date| day.strftime("%A, %-d %B %Y").to_string();
    let short = |day: Date| day.strftime("%a, %-d %b %Y").to_string();
    let text = match span {
        Span::Days { first, last } if first == last => long(*first),
        Span::Days { first, last } => format!("{} – {}", short(*first), short(*last)),
        Span::Times { start, end } => {
            let clock = |time: &jiff::civil::DateTime| time.strftime("%H:%M").to_string();
            if start == end {
                format!("{}, {}", long(start.date()), clock(start))
            } else if span.first_day() == span.last_day() {
                let day = long(start.date());
                format!("{day}, {} – {}", clock(start), clock(end))
            } else {
                format!(
                    "{}, {} – {}, {}",
                    short(start.date()),
                    clock(start),
                    short(end.date()),
                    clock(end)
                )
            }
        }
    };
    text.into()
}

/// The first blocks of a note about an event.
fn about_event(event: &Event, today: Date) -> Vec<Block> {
    let plain = Style::default();
    let date = |date: Date, time| {
        let mention = Mention::Date {
            date,
            label: moment_label(date, time, today).into(),
            time,
            remind: None,
        };
        RichText::mention(mention, &Style::default())
    };
    let (mut line, end) = match event.span {
        Span::Days { first, last } => {
            (date(first, None), (first != last).then(|| date(last, None)))
        }
        Span::Times { start, end } => {
            let text = if start == end {
                None
            } else if event.span.first_day() == event.span.last_day() {
                let end = end.strftime("%H:%M").to_string();
                Some(RichText::styled(&end, &plain))
            } else {
                Some(date(end.date(), Some(end.time())))
            };
            (date(start.date(), Some(start.time())), text)
        }
    };
    if let Some(end) = end {
        line.push(" – ", &plain);
        line.append(&end);
    }
    let details = &event.details;
    if let Some(place) = &details.place {
        let place = place.lines().next().unwrap_or_default();
        line.push(&format!(" · {place}"), &plain);
    }
    let mut blocks = vec![Block::paragraph(line)];
    if !details.people.is_empty() {
        let names: Vec<_> = details.people.iter().take(MOST_NAMES).cloned().collect();
        let more = details.people.len() - names.len();
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        blocks.push(Block::paragraph(
            format!("With {}{more}", names.join(", ")).as_str(),
        ));
    }
    if let Some(meeting) = &details.meeting {
        let link = Style {
            link: Some(meeting.clone()),
            ..Style::default()
        };
        blocks.push(Block::paragraph(RichText::styled(
            "Join the meeting",
            &link,
        )));
    }
    blocks.push(Block::paragraph(""));
    blocks
}

/// Such as `5 minutes ago`, for when a calendar was downloaded.
pub(crate) fn ago(time: Timestamp) -> SharedString {
    let minutes = now().duration_since(time).as_mins();
    match minutes {
        ..=0 => "just now".into(),
        1 => "a minute ago".into(),
        2..60 => format!("{minutes} minutes ago").into(),
        60..120 => "an hour ago".into(),
        120..1440 => format!("{} hours ago", minutes / 60).into(),
        _ => format!("on {}", dates::day(time)).into(),
    }
}
