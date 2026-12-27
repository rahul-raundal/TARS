//! The calendars of other apps, by month or by week.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, Pixels, Point, ScrollHandle, SharedString, Size, Subscription, Task, Window,
    div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName;
use jiff::{
    ToSpan as _,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use tars_calendar::{Event, Span};
use tars_core::{CalendarId, Color, PageId};
use tars_data::{CalendarSpan, DateValue, Moment};

use crate::{
    actions::{self, CloseEvent, GoToToday, NextDates, PreviousDates, ShowMonth, ShowWeek},
    dates,
    library::{
        Library,
        calendars::{Download, Refresh, ShownCalendar},
    },
    settings_view, theme,
};

mod month;
mod popups;
mod week;

/// How often the line that shows the time moves.
const MINUTE: Duration = Duration::from_secs(60);
const DAY_HOURS: i64 = 24;

pub(crate) enum CalendarViewEvent {
    /// The note about an event.
    OpenNote(PageId),
}

/// An event with what its calendar gives it.
#[derive(Clone, PartialEq)]
struct ShownEvent {
    event: Event,
    calendar: CalendarId,
    calendar_name: SharedString,
    color: Color,
}

impl ShownEvent {
    /// Whether it is above the hours of a week, and a bar in a month.
    fn is_long(&self) -> bool {
        match self.event.span {
            Span::Days { .. } => true,
            Span::Times { start, end } => end.duration_since(start).as_hours() >= DAY_HOURS,
        }
    }

    /// Its days, for putting it into the lanes of a week.
    fn days(&self) -> DateValue {
        let time = match self.event.span {
            Span::Days { .. } => None,
            Span::Times { start, .. } => Some(start.time()),
        };
        // One that only goes past midnight belongs to the evening.
        let last = if self.is_long() {
            self.event.span.last_day()
        } else {
            self.event.span.first_day()
        };
        DateValue {
            start: Moment {
                date: self.event.span.first_day(),
                time,
            },
            end: Some(last.into()),
            remind: None,
        }
    }

    fn clock(&self) -> Option<SharedString> {
        match self.event.span {
            Span::Days { .. } => None,
            Span::Times { start, .. } => Some(start.strftime("%H:%M").to_string().into()),
        }
    }
}

enum Popup {
    Event(Box<ShownEvent>),
    /// Every event of a day that has too many for its place.
    Day(Date),
    /// Which calendars are shown.
    Calendars,
}

pub(crate) struct CalendarView {
    library: Entity<Library>,
    span: CalendarSpan,
    around: Date,
    events: Rc<Vec<ShownEvent>>,
    /// The days and the version of the calendars that `events` are for.
    found_for: Option<(Date, Date, u64)>,
    finding: Option<Task<()>>,
    popup: Option<(Popup, Point<Pixels>)>,
    /// The size of the weeks of a month.
    grid: Rc<Cell<Size<Pixels>>>,
    hours: ScrollHandle,
    /// Whether the hours of a week were scrolled to the day once.
    is_scrolled: bool,
    focus: FocusHandle,
    _library_changed: Subscription,
    _clock: Task<()>,
}

impl EventEmitter<CalendarViewEvent> for CalendarView {}

impl Focusable for CalendarView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The events of all calendars, in order. Slow if there are many.
fn find(calendars: &[ShownCalendar], from: Date, to: Date) -> Vec<ShownEvent> {
    let here = TimeZone::system();
    let mut events: Vec<_> = calendars
        .iter()
        .flat_map(|calendar| {
            let events = calendar.file.between(from, to, &here).into_iter();
            events.map(|event| ShownEvent {
                event,
                calendar: calendar.id,
                calendar_name: calendar.name.clone(),
                color: calendar.color,
            })
        })
        .collect();
    // Each calendar is in order already, and this keeps them in theirs.
    events.sort_by_key(|event| {
        let days = event.days();
        (days.start.date, days.start.time)
    });
    events
}

impl CalendarView {
    pub(crate) fn new(library: Entity<Library>, cx: &mut Context<Self>) -> Self {
        let library_changed = cx.observe(&library, |this, _, cx| {
            this.refresh(cx);
            cx.notify();
        });
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(MINUTE).await;
                // An error here means that the window was closed.
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        let span = library.read(cx).settings().calendar_span;
        let mut this = Self {
            library,
            span,
            around: dates::today(),
            events: Rc::default(),
            found_for: None,
            finding: None,
            popup: None,
            grid: Rc::default(),
            hours: ScrollHandle::new(),
            is_scrolled: false,
            focus: cx.focus_handle(),
            _library_changed: library_changed,
            _clock: clock,
        };
        this.refresh(cx);
        this
    }

    /// Finds the events again if other days are shown, or the calendars changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let weeks = self.span.weeks(self.around);
        let from = weeks.first().copied().unwrap_or(self.around);
        let last = weeks.last().copied().unwrap_or(self.around);
        let to = last.checked_add(6.days()).unwrap_or(last);
        let library = self.library.read(cx);
        let key = (from, to, library.calendars_version());
        if self.found_for == Some(key) {
            return;
        }
        self.found_for = Some(key);
        let calendars = library.shown_calendars();
        // The task before this one stops, so older events can't come later.
        self.finding = Some(cx.spawn(async move |this, cx| {
            let events = cx
                .background_spawn(async move { find(&calendars, from, to) })
                .await;
            // An error here only means the window is closing.
            this.update(cx, |this, cx| {
                this.events = Rc::new(events);
                cx.notify();
            })
            .ok();
        }));
    }

    fn show(&mut self, span: CalendarSpan, around: Date, cx: &mut Context<Self>) {
        self.popup = None;
        self.around = around;
        if self.span != span {
            self.span = span;
            self.library.update(cx, |library, cx| {
                library.update_settings(cx, |settings| settings.calendar_span = span);
            });
        }
        self.refresh(cx);
        cx.notify();
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.show(self.span, self.span.step(self.around, forward), cx);
    }

    fn open_popup(&mut self, popup: Popup, place: Point<Pixels>, cx: &mut Context<Self>) {
        self.popup = Some((popup, place));
        cx.notify();
    }

    fn close_popup(&mut self, cx: &mut Context<Self>) {
        if self.popup.take().is_some() {
            cx.notify();
        }
    }

    fn open_note(&mut self, event: &Event, cx: &mut Context<Self>) {
        self.popup = None;
        let page = self
            .library
            .update(cx, |library, cx| library.note_about(event, cx));
        cx.emit(CalendarViewEvent::OpenNote(page));
        cx.notify();
    }

    // Drawing

    fn title(&self) -> SharedString {
        let month = |date: Date| date.strftime("%B %Y").to_string();
        let title = match self.span {
            CalendarSpan::Month => month(self.around),
            CalendarSpan::Week => {
                let first = tars_data::monday(self.around);
                let last = first.checked_add(6.days()).unwrap_or(first);
                let pattern = if first.month() == last.month() {
                    "%-d"
                } else if first.year() == last.year() {
                    "%-d %B"
                } else {
                    "%-d %B %Y"
                };
                format!(
                    "{} – {}",
                    first.strftime(pattern),
                    last.strftime("%-d %B %Y")
                )
            }
        };
        title.into()
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let step = |id: &'static str, icon, tip: &'static str, keys, forward| {
            Button::new(id)
                .ghost()
                .small()
                .icon(Icon::new(icon))
                .tooltip(SharedString::from(format!("{tip} ({keys})")))
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _, _, cx| this.step(forward, cx)))
        };
        let spans = CalendarSpan::ALL.map(|span| {
            Button::new(span.label())
                .ghost()
                .small()
                .selected(self.span == span)
                .label(span.label())
                .debug_selector(move || format!("calendar-{}", span.label()))
                .on_click(cx.listener(move |this, _, _, cx| this.show(span, this.around, cx)))
        });
        let library = self.library.read(cx);
        let has_problem = library
            .calendars()
            .iter()
            .any(|calendar| matches!(calendar.download, Download::Failed(_)));
        let calendars = Button::new("calendars")
            .ghost()
            .small()
            .icon(Icon::new(if has_problem {
                IconName::TriangleAlert
            } else {
                IconName::ListFilter
            }))
            .label("Calendars")
            .debug_selector(|| "calendars".into())
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                this.open_popup(Popup::Calendars, event.position(), cx);
            }));
        h_flex()
            .flex_none()
            .px_4()
            .py_2()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .when_some(theme::heading_font(cx), |title, font| {
                        title.font_family(font)
                    })
                    .child(theme::label(&self.title(), cx)),
            )
            .child(calendars)
            .child(div().w_2())
            .children(spans)
            .child(div().w_2())
            .child(step(
                "calendar-earlier",
                IconName::ChevronLeft,
                "Earlier",
                "Left",
                false,
            ))
            .child(
                Button::new("calendar-today")
                    .ghost()
                    .small()
                    .label("Today")
                    .tooltip("Today (T)")
                    .on_click(
                        cx.listener(|this, _, _, cx| this.show(this.span, dates::today(), cx)),
                    ),
            )
            .child(step(
                "calendar-later",
                IconName::ChevronRight,
                "Later",
                "Right",
                true,
            ))
    }

    /// Shown until there is a calendar.
    fn welcome(&self, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library.clone();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .child(
                Icon::new(IconName::CalendarDays)
                    .size(rems(2.5))
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Your calendars, next to your notes"),
            )
            .child(
                div()
                    .max_w(rems(26.))
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Add a calendar from Google, Outlook, iCloud or another app with its \
                         link. Tars only reads it, and you can write notes about each event.",
                    ),
            )
            .child(
                Button::new("add-first-calendar")
                    .primary()
                    .label("Add a Calendar")
                    .debug_selector(|| "add-first-calendar".into())
                    .on_click(move |_, window, cx| {
                        settings_view::open_calendars(&library, window, cx);
                    }),
            )
            .into_any_element()
    }

    /// The colour of a calendar, for lines and dots.
    fn line_color(color: Color, cx: &App) -> Hsla {
        theme::tint(color, cx)
    }

    /// The names of the days above the columns.
    fn day_names(week: Date) -> impl Iterator<Item = (Date, SharedString)> {
        (0..7_i64).filter_map(move |day| {
            let day = week.checked_add(day.days()).ok()?;
            Some((day, day.strftime("%a").to_string().into()))
        })
    }

    fn now() -> DateTime {
        dates::now_here()
    }
}

impl Render for CalendarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_empty = self.library.read(cx).calendars().is_empty();
        let area = v_flex()
            .key_context(actions::CALENDAR)
            .track_focus(&self.focus)
            .debug_selector(|| "calendar-page".into())
            .size_full()
            .on_action(cx.listener(|this, _: &PreviousDates, _, cx| this.step(false, cx)))
            .on_action(cx.listener(|this, _: &NextDates, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &GoToToday, _, cx| {
                this.show(this.span, dates::today(), cx);
            }))
            .on_action(cx.listener(|this, _: &ShowMonth, _, cx| {
                this.show(CalendarSpan::Month, this.around, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowWeek, _, cx| {
                this.show(CalendarSpan::Week, this.around, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseEvent, _, cx| this.close_popup(cx)));
        if is_empty {
            return area.child(self.welcome(cx));
        }
        let body = match self.span {
            CalendarSpan::Month => self.month(window, cx),
            CalendarSpan::Week => self.week(window, cx),
        };
        area.child(self.header(cx))
            .child(body)
            .children(self.popup_layer(window, cx))
    }
}

#[cfg(test)]
impl CalendarView {
    /// When the shown events start, with their titles.
    pub(crate) fn shown(&self) -> Vec<String> {
        let events = self.events.iter();
        events
            .map(|shown| {
                let day = shown.event.span.first_day();
                let clock = shown.clock().unwrap_or_default();
                format!("{day} {clock} {}", shown.event.details.title)
            })
            .collect()
    }

    pub(crate) fn go_to(&mut self, span: CalendarSpan, day: Date, cx: &mut Context<Self>) {
        self.show(span, day, cx);
    }
}
