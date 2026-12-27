//! A calendar with the rows on their days.

use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, MouseButton, MouseDownEvent, Pixels, SharedString,
    Window, canvas, div, prelude::*, px, relative, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::PopupMenuItem,
    v_flex,
};
use gpui_kit_assets::IconName;
use jiff::{
    ToSpan as _,
    civil::{Date, Weekday},
};
use tars_core::{PageId, PropertyId};
use tars_data::{
    CalendarSpan, DateValue, Edit, Lane, Property, PropertyType, Schema, Value, View, days_between,
    lanes, time_of_row,
};

use super::{
    DatabaseView, Place, act,
    cell::{Lines, render_value},
    table::row_color,
};
use crate::{
    dates,
    drag::DragLabel,
    library::databases::{NewRow, clock},
    theme,
};

/// Rows of items in one week of a month, before the rest is one click away.
const MONTH_LANES: usize = 5;
/// The most values shown under the title of an item.
const VALUES: usize = 3;
/// In rems: the line with the day, and the lines of an item.
const DAY_HEAD: f32 = 1.9;
const TITLE: f32 = 1.45;
const VALUE: f32 = 1.3;
const MOST_IN_MENU: usize = 100;
const DAY_MINUTES: i64 = 24 * 60;

/// The part of a calendar that is shown.
#[derive(Default)]
pub(super) struct Days {
    /// A day in the shown month or week. Today if there is none.
    around: Option<Date>,
    /// Weeks that show all of their items.
    long: HashSet<Date>,
    /// Where the weeks are on the screen.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// The day of an item where the mouse went down.
    grabbed: Option<Date>,
}

/// Rows with their times, kept until the rows change.
#[derive(Default)]
pub(super) struct Times {
    key: Option<(u64, PropertyId, Option<PropertyId>)>,
    pub found: Rc<Vec<(PageId, DateValue)>>,
    /// Rows that have no date yet.
    pub without: Rc<Vec<PageId>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    All,
    Start,
    End,
}

/// An item, or the edge of one, on the way to another day.
#[derive(Clone)]
struct DraggedDay {
    database: tars_core::PageId,
    row: PageId,
    date: DateValue,
    part: Part,
}

/// What the items of one calendar have in common.
struct Shape {
    /// What is written under the titles.
    properties: Vec<Property>,
    columns: usize,
    /// Whether the date is one that can be set.
    can_move: bool,
}

impl DatabaseView {
    /// The time of each shown row.
    pub(super) fn read_times(
        &mut self,
        start: &Property,
        end: Option<&Property>,
        cx: &Context<Self>,
    ) {
        let key = (self.shown_version, start.id, end.map(|end| end.id));
        if self.times.key == Some(key) {
            return;
        }
        let zone = clock().zone;
        let (mut found, mut without) = (Vec::new(), Vec::new());
        for page in self.shown_rows() {
            let Some(row) = self.row(page, cx) else {
                continue;
            };
            match time_of_row(&row, start, end, &zone) {
                Some(date) => found.push((page, date)),
                None => without.push(page),
            }
        }
        self.times = Times {
            key: Some(key),
            found: Rc::new(found),
            without: Rc::new(without),
        };
    }

    /// Shown instead of a calendar or timeline that has nothing to go by.
    pub(super) fn needs_date(&self, cx: &mut Context<Self>) -> AnyElement {
        let can_change = self.access(cx).properties;
        h_flex()
            .px(rems(self.margin()))
            .py_3()
            .gap_2()
            .text_color(cx.theme().muted_foreground)
            .child("This view needs a date property.")
            .when(can_change, |line| {
                line.child(
                    Button::new("add-date")
                        .small()
                        .label("Add a date")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.change_schema(cx, |schema| {
                                schema.add_property(PropertyType::Date);
                            });
                        })),
                )
            })
            .into_any_element()
    }

    fn show_days(&mut self, around: Option<Date>, cx: &mut Context<Self>) {
        self.days.around = around;
        self.days.long.clear();
        cx.notify();
    }

    pub(super) fn calendar(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let calendar = &view.calendar;
        let Some(date) = schema.date_or_first(calendar.date).cloned() else {
            return self.needs_date(cx);
        };
        self.read_times(&date, None, cx);
        let can_edit = self.access(cx).rows;
        let columns = schema.visible_columns(view).into_iter();
        let properties = columns
            .filter(|(_, property)| !property.is_title() && property.id != date.id)
            .map(|(_, property)| property.clone())
            .collect();
        let shape = Shape {
            can_move: can_edit && date.kind.kind() == PropertyType::Date,
            properties,
            columns: if calendar.weekends { 7 } else { 5 },
        };
        let today = dates::today();
        let around = self.days.around.unwrap_or(today);
        let weeks = calendar.span.weeks(around);
        let margin = self.margin();
        let head = self.calendar_head(calendar.span, around, &weeks, cx);
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let first = weeks.first().copied().unwrap_or(today);
        let names = (0..shape.columns).filter_map(|day| {
            let day = first.checked_add((day as i64).days()).ok()?;
            let name = SharedString::from(day.strftime("%a").to_string());
            Some(div().flex_1().text_center().child(name))
        });
        let names = h_flex()
            .flex_none()
            .pb_1()
            .text_xs()
            .text_color(muted)
            .children(names);
        let place = self.days.place.clone();
        let measure = canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| {})
            .absolute()
            .size_full();
        let weeks: Vec<_> = weeks
            .into_iter()
            .map(|week| self.week(week, around, calendar.span, &shape, window, cx))
            .collect();
        let is_page = self.place == Place::Page;
        let grid = v_flex()
            .relative()
            .w_full()
            .when(is_page, |grid| grid.min_h_full())
            .border_t_1()
            .border_l_1()
            .border_color(border)
            .child(measure)
            .children(weeks);
        v_flex()
            .debug_selector(|| "calendar".into())
            .w_full()
            .px(rems(margin))
            .pb_2()
            .when(is_page, |area| area.flex_1().min_h_0())
            .child(head)
            .child(names)
            .child(if is_page {
                div()
                    .id("weeks")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(grid)
                    .into_any_element()
            } else {
                grid.into_any_element()
            })
            .into_any_element()
    }

    fn calendar_head(
        &self,
        span: CalendarSpan,
        around: Date,
        weeks: &[Date],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = match (span, weeks.first()) {
            (CalendarSpan::Week, Some(first)) => {
                let last = first.checked_add(6.days()).unwrap_or(*first);
                let pattern = if first.month() == last.month() {
                    "%-d"
                } else {
                    "%-d %B"
                };
                format!(
                    "{} – {}",
                    first.strftime(pattern),
                    last.strftime("%-d %B %Y")
                )
            }
            (CalendarSpan::Month | CalendarSpan::Week, _) => around.strftime("%B %Y").to_string(),
        };
        let without = self.times.without.len();
        let step = |id: &'static str, icon, forward| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(icon)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show_days(Some(span.step(around, forward)), cx);
                }))
        };
        let earlier = step("earlier", IconName::ChevronLeft, false);
        let later = step("later", IconName::ChevronRight, true);
        h_flex()
            .flex_none()
            .py_1p5()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(SharedString::from(title)),
            )
            .when(without > 0, |line| line.child(self.without_button(cx)))
            .child(earlier)
            .child(
                Button::new("today")
                    .ghost()
                    .xsmall()
                    .label("Today")
                    .on_click(cx.listener(|this, _, _, cx| this.show_days(None, cx))),
            )
            .child(later)
            .into_any_element()
    }

    /// Leads to the rows that have no date yet.
    pub(super) fn without_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let without = self.times.without.clone();
        Button::new("without-date")
            .ghost()
            .xsmall()
            .label(format!("No date ({})", without.len()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.rows_menu(&without, event.position(), window, cx);
            }))
    }

    /// Rows by their titles, to open one of them.
    pub(super) fn rows_menu(
        &mut self,
        rows: &[PageId],
        place: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let named: Vec<_> = rows
            .iter()
            .take(MOST_IN_MENU)
            .filter_map(|row| Some((*row, self.row_label(&self.row(*row, cx)?))))
            .collect();
        let left = rows.len().saturating_sub(MOST_IN_MENU);
        let view = cx.weak_entity();
        self.open_menu(place, window, cx, move |menu, _, _| {
            let menu = named.into_iter().fold(menu, |menu, (row, name)| {
                let item = PopupMenuItem::new(name);
                menu.item(item.on_click(act(&view, move |this, window, cx| {
                    this.open_row(row, this.open_in(cx), window, cx);
                })))
            });
            let menu = menu.scrollable(true);
            if left > 0 {
                menu.label(format!("and {left} more"))
            } else {
                menu
            }
        });
    }

    /// The day of a place in the calendar.
    fn day_under(&self, week: Date, x: Pixels, columns: usize) -> Option<Date> {
        let place = self.days.place.get();
        let share = (x - place.left()) / place.size.width;
        let day = (share * columns as f32).clamp(0., columns as f32 - 1.) as i64;
        week.checked_add(day.days()).ok()
    }

    fn week(
        &self,
        week: Date,
        around: Date,
        span: CalendarSpan,
        shape: &Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let columns = shape.columns;
        let last = columns - 1;
        let end = week.checked_add(6.days()).unwrap_or(week);
        let found = self.times.found.clone();
        let items: Vec<_> = found
            .iter()
            .filter(|(_, date)| date.start.date <= end && date.last().date >= week)
            .copied()
            .collect();
        let times: Vec<_> = items.iter().map(|(_, date)| *date).collect();
        let placed: Vec<_> = items
            .iter()
            .zip(lanes(week, &times))
            .filter_map(|((row, date), lane)| {
                // Without weekends some items have no day left.
                let lane = lane.filter(|lane| lane.first <= last)?;
                Some((*row, *date, lane))
            })
            .collect();
        let count = placed.iter().map(|(_, _, lane)| lane.lane + 1).max();
        let count = count.unwrap_or(0);
        let is_long = span == CalendarSpan::Week || self.days.long.contains(&week);
        let shown = if is_long || count <= MONTH_LANES {
            count
        } else {
            MONTH_LANES - 1
        };

        let mut values = 0;
        let mut drawn = Vec::new();
        for (row, date, lane) in placed.iter().filter(|(_, _, lane)| lane.lane < shown) {
            let under = self.item_values(*row, shape, window, cx);
            values = values.max(under.len());
            drawn.push((*row, *date, *lane, under));
        }
        let height = TITLE + VALUE * values as f32;
        let step = height + 0.2;
        let bars: Vec<_> = drawn
            .into_iter()
            .map(|(row, date, lane, under)| {
                let lane = Lane {
                    last: lane.last.min(last),
                    goes_on: lane.goes_on || lane.last > last,
                    ..lane
                };
                let top = DAY_HEAD + step * lane.lane as f32;
                self.day_item(row, date, lane, under, week, shape, cx)
                    .absolute()
                    .top(rems(top))
                    .h(rems(height))
                    .left(relative(lane.first as f32 / columns as f32))
                    .w(relative(
                        (lane.last + 1 - lane.first) as f32 / columns as f32,
                    ))
            })
            .collect();

        let hidden = (0..columns).filter_map(|day| {
            let more = placed.iter().filter(|(_, _, lane)| {
                lane.lane >= shown && (lane.first..=lane.last).contains(&day)
            });
            let more = more.count();
            (more > 0).then(|| {
                div()
                    .id(("more", day))
                    .debug_selector(move || format!("more-{week}-{day}"))
                    .absolute()
                    .top(rems(DAY_HEAD + step * shown as f32))
                    .left(relative(day as f32 / columns as f32))
                    .w(relative(1. / columns as f32))
                    .px_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .cursor_pointer()
                    .child(SharedString::from(format!("{more} more")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.days.long.insert(week);
                        cx.notify();
                    }))
            })
        });
        let hidden: Vec<_> = hidden.collect();
        let least = match span {
            CalendarSpan::Month => 6.4,
            CalendarSpan::Week => 20.,
        };
        let more = if shown < count { 1.4 } else { 0.4 };
        let days: Vec<_> = (0..columns)
            .filter_map(|day| week.checked_add((day as i64).days()).ok())
            .map(|day| self.day(day, around, span, shape, cx))
            .collect();
        div()
            .relative()
            .flex()
            .flex_1()
            .w_full()
            .min_h(rems((DAY_HEAD + step * shown as f32 + more).max(least)))
            .children(days)
            .children(bars)
            .children(hidden)
            .into_any_element()
    }

    fn day(
        &self,
        day: Date,
        around: Date,
        span: CalendarSpan,
        shape: &Shape,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let is_today = day == dates::today();
        let is_other = span == CalendarSpan::Month && day.month() != around.month();
        let is_weekend = matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
        let label = if day.day() == 1 {
            day.strftime("%-d %b").to_string()
        } else {
            day.day().to_string()
        };
        let can_move = shape.can_move;
        div()
            .id(SharedString::from(format!("day-{day}")))
            .debug_selector(|| format!("day-{day}"))
            .group("day")
            .flex_1()
            .min_w_0()
            .border_r_1()
            .border_b_1()
            .border_color(border)
            .when(is_weekend, |area| area.bg(theme.muted.opacity(0.35)))
            .child(
                h_flex()
                    .h(rems(DAY_HEAD))
                    .px_1()
                    .justify_between()
                    .child(div().size(rems(1.4)).when(can_move, |slot| {
                        slot.child(
                            Button::new("add-here")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Plus)
                                .debug_selector(move || format!("add-{day}"))
                                .invisible()
                                .group_hover("day", |button| button.visible())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.add_on(day, window, cx);
                                })),
                        )
                    }))
                    .child(
                        div()
                            .min_w(rems(1.4))
                            .px_1()
                            .text_xs()
                            .text_center()
                            .rounded_full()
                            .when(is_other, |label| label.text_color(muted.opacity(0.6)))
                            .when(is_today, |label| {
                                label.bg(theme::link(cx)).text_color(theme::on_link(cx))
                            })
                            .child(SharedString::from(label)),
                    ),
            )
            .when(can_move, |area| {
                area.drag_over::<DraggedDay>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                    .on_drop(cx.listener(move |this, dragged: &DraggedDay, _, cx| {
                        this.drop_on_day(dragged, day, cx);
                    }))
            })
            .into_any_element()
    }

    fn add_on(&mut self, day: Date, window: &mut Window, cx: &mut Context<Self>) {
        let schema = self.schema(cx);
        let date = schema.as_ref().and_then(|schema| {
            let view = schema.view(self.view)?;
            schema.date_or_first(view.calendar.date)
        });
        let Some(date) = date.map(|date| date.id) else {
            return;
        };
        let new = NewRow {
            cells: BTreeMap::from([(date, Value::Date(DateValue::on(day.into())))]),
            ..NewRow::default()
        };
        self.add_and_edit(new, window, cx);
    }

    fn drop_on_day(&mut self, dragged: &DraggedDay, day: Date, cx: &mut Context<Self>) {
        let grabbed = self.days.grabbed.take();
        if dragged.database != self.page {
            return;
        }
        let date = dragged.date;
        let minutes = |from: Date| i64::from(days_between(from, day)) * DAY_MINUTES;
        let new = match dragged.part {
            Part::All => date.moved(minutes(grabbed.unwrap_or(date.start.date))),
            Part::Start => date.resized(false, minutes(date.start.date)),
            Part::End => date.resized(true, minutes(date.last().date)),
        };
        if let Some(new) = new.filter(|new| *new != date) {
            self.set_time(dragged.row, new, cx);
        }
    }

    /// Changes the date that a calendar or timeline goes by.
    pub(super) fn set_time(&self, row: PageId, new: DateValue, cx: &mut Context<Self>) {
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(view) = schema.view(self.view) else {
            return;
        };
        let (start, end) = match view.layout {
            tars_data::Layout::Timeline => (
                view.timeline.start,
                view.timeline
                    .end
                    .filter(|end| schema.property(*end).is_some()),
            ),
            tars_data::Layout::Table
            | tars_data::Layout::Board
            | tars_data::Layout::List
            | tars_data::Layout::Gallery
            | tars_data::Layout::Calendar
            | tars_data::Layout::Chart
            | tars_data::Layout::Form => (view.calendar.date, None),
        };
        let Some(start) = schema.date_or_first(start) else {
            return;
        };
        let mut edit = Edit::default();
        let one = |property, date| tars_data::CellChange {
            row,
            property,
            value: Some(Value::Date(date)),
        };
        match end {
            None => edit.cells.push(one(start.id, new)),
            Some(end) => {
                edit.cells.push(one(start.id, DateValue::on(new.start)));
                edit.cells.push(one(end, DateValue::on(new.last())));
            }
        }
        self.edit(edit, cx);
    }

    /// What is written under the title of an item.
    fn item_values(
        &self,
        row: PageId,
        shape: &Shape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(values) = self.row(row, cx).filter(|_| !shape.properties.is_empty()) else {
            return Vec::new();
        };
        let library = self.library.clone();
        let zone = clock().zone;
        let mut out = Vec::new();
        for property in &shape.properties {
            let value = values.cell(property, &zone);
            let shown = render_value(
                row,
                property,
                value.as_deref(),
                Lines::One,
                &library,
                window,
                cx,
            );
            out.extend(shown);
            if out.len() == VALUES {
                break;
            }
        }
        out
    }

    #[expect(clippy::too_many_arguments, reason = "all of it is about one item")]
    fn day_item(
        &self,
        row: PageId,
        date: DateValue,
        lane: Lane,
        values: Vec<AnyElement>,
        week: Date,
        shape: &Shape,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let Some(shown) = self.row(row, cx) else {
            return div();
        };
        let label = self.row_label(&shown);
        let time = date.start.time.filter(|_| !lane.from_before);
        let time = time.map(|time| SharedString::from(time.strftime("%H:%M").to_string()));
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let color = self.shown.colors.get(&row).and_then(|colors| colors.row);
        let color = color.map(|color| row_color(color, cx));
        let columns = shape.columns;
        let dragged = move |part| DraggedDay {
            database: self.page,
            row,
            date,
            part,
        };
        let edge = |part: Part, is_there: bool| {
            let label = label.clone();
            (shape.can_move && is_there).then(|| {
                div()
                    .id(if part == Part::Start { "start" } else { "end" })
                    .debug_selector(|| {
                        let part = if part == Part::Start { "start" } else { "end" };
                        format!("{part}-{label}")
                    })
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(6.))
                    .map(|edge| match part {
                        Part::Start => edge.left_0(),
                        Part::End | Part::All => edge.right_0(),
                    })
                    .cursor_ew_resize()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_drag(dragged(part), move |_, _, _, cx| {
                        cx.stop_propagation();
                        DragLabel::new(label.clone(), cx)
                    })
            })
        };
        let edges = [
            edge(Part::Start, !lane.from_before),
            edge(Part::End, !lane.goes_on),
        ];
        let moving = label.clone();
        let drag = dragged(Part::All);
        div().px_1().child(
            v_flex()
                .id(SharedString::from(format!("on-{week}-{row}")))
                .debug_selector(|| format!("on-day-{label}"))
                .relative()
                .size_full()
                .px_1p5()
                .border_1()
                .border_color(border)
                .bg(theme::card(cx))
                .shadow_xs()
                .map(|item| {
                    // An open end shows that it goes on.
                    let item = if lane.from_before {
                        item.border_l_0()
                    } else {
                        item.rounded_l(px(4.))
                    };
                    if lane.goes_on {
                        item.border_r_0()
                    } else {
                        item.rounded_r(px(4.))
                    }
                })
                .overflow_hidden()
                .text_xs()
                .cursor_pointer()
                .hover(|item| item.border_color(muted.opacity(0.6)))
                .children(color.map(|color| div().absolute().inset_0().bg(color)))
                .child(
                    h_flex()
                        .h(rems(TITLE))
                        .flex_none()
                        .gap_1()
                        .children(time.map(|time| div().flex_none().text_color(muted).child(time)))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(label.clone()),
                        ),
                )
                .children(values.into_iter().map(|value| {
                    div()
                        .h(rems(VALUE))
                        .flex_none()
                        .overflow_hidden()
                        .child(value)
                }))
                .children(edges.into_iter().flatten())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_row(row, this.open_in(cx), window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, _| {
                        this.days.grabbed = this.day_under(week, event.position.x, columns);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.row_menu(row, event.position, window, cx);
                    }),
                )
                .when(shape.can_move, |item| {
                    item.on_drag(drag, move |_, _, _, cx| DragLabel::new(moving.clone(), cx))
                }),
        )
    }
}
