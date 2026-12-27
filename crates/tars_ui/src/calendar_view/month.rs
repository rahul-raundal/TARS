use gpui::{
    AnyElement, ClickEvent, Context, Div, Role, SharedString, Stateful, Window, canvas, div,
    prelude::*, relative, rems,
};
use gpui_component::{ActiveTheme as _, h_flex, v_flex};
use jiff::{
    ToSpan as _,
    civil::{Date, Weekday},
};
use tars_data::{CalendarSpan, Lane, lanes};

use super::{CalendarView, Popup, ShownEvent};
use crate::{
    access::pressable,
    database::tag_color,
    dates,
    library::calendars::{title_of, when},
    theme,
};

/// The number of the day, in rems.
const DAY_HEAD: f32 = 1.8;
/// One event with the space under it.
pub(super) const LANE: f32 = 1.45;
const BAR: f32 = 1.3;
/// The least that a week can be, with two events.
const LEAST_WEEK: f32 = DAY_HEAD + 2. * LANE;

impl CalendarView {
    pub(super) fn month(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let weeks = self.span.weeks(self.around);
        let first = weeks.first().copied().unwrap_or(self.around);
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let names = Self::day_names(first)
            .map(|(_, name)| div().flex_1().text_center().child(theme::label(&name, cx)));
        let names = h_flex()
            .flex_none()
            .pb_1()
            .text_xs()
            .text_color(muted)
            .children(names);
        let height = self.grid.get().height / window.rem_size() / weeks.len() as f32;
        let height = height.max(LEAST_WEEK);
        let room = ((height - DAY_HEAD) / LANE).floor() as usize;
        let grid = self.grid.clone();
        let this = cx.entity();
        // How many events fit is known after the first time.
        let measure = canvas(
            move |bounds, window, cx| {
                if grid.replace(bounds.size) != bounds.size {
                    // Drawing goes on now, and would lose the request to draw again.
                    window.defer(cx, move |_, cx| this.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let weeks: Vec<_> = weeks
            .into_iter()
            .map(|week| self.month_week(week, room, cx))
            .collect();
        v_flex()
            .debug_selector(|| "calendar-month".into())
            .flex_1()
            .min_h_0()
            .px_4()
            .pb_4()
            .child(names)
            .child(
                div().relative().flex_1().min_h_0().child(measure).child(
                    v_flex()
                        .id("month-weeks")
                        .size_full()
                        .overflow_y_scroll()
                        .border_t_1()
                        .border_l_1()
                        .border_color(border)
                        .children(weeks),
                ),
            )
            .into_any_element()
    }

    /// One week of a month. `room` is how many events fit below each other.
    fn month_week(&self, week: Date, room: usize, cx: &mut Context<Self>) -> AnyElement {
        let placed = self.lanes_of(week, |_| true);
        let count = placed.iter().map(|(_, lane)| lane.lane + 1).max();
        let count = count.unwrap_or(0);
        // The last line tells how many more there are.
        let shown = if count > room {
            room.saturating_sub(1)
        } else {
            count
        };
        let bars: Vec<_> = placed
            .iter()
            .filter(|(_, lane)| lane.lane < shown)
            .map(|(event, lane)| Self::placed(self.bar(event, *lane, week, cx), *lane, DAY_HEAD))
            .collect();
        let more = Self::day_names(week)
            .enumerate()
            .filter_map(|(day, (date, _))| {
                let hidden = placed.iter().filter(|(_, lane)| {
                    lane.lane >= shown && (lane.first..=lane.last).contains(&day)
                });
                let hidden = hidden.count();
                (hidden > 0).then(|| {
                    let label = SharedString::from(format!("{hidden} more"));
                    div()
                        .id(SharedString::from(format!("more-events-{date}")))
                        .map(|line| pressable(line, Role::Button, label.clone(), cx))
                        .debug_selector(move || format!("more-events-{date}"))
                        .absolute()
                        .top(rems(DAY_HEAD + LANE * shown as f32))
                        .left(relative(day as f32 / 7.))
                        .w(relative(1. / 7.))
                        .px_2()
                        .truncate()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .cursor_pointer()
                        .hover(|line| line.underline())
                        .child(label)
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.open_popup(Popup::Day(date), event.position(), cx);
                        }))
                })
            });
        let more: Vec<_> = more.collect();
        let days: Vec<_> = Self::day_names(week)
            .map(|(day, _)| self.month_day(day, cx))
            .collect();
        div()
            .relative()
            .flex()
            .flex_1()
            .w_full()
            .min_h(rems(LEAST_WEEK))
            .children(days)
            .children(bars)
            .children(more)
            .into_any_element()
    }

    fn month_day(&self, day: Date, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let is_today = day == dates::today();
        let is_other = day.month() != self.around.month();
        let is_weekend = matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
        let label = if day.day() == 1 {
            day.strftime("%-d %b").to_string()
        } else {
            day.day().to_string()
        };
        let muted = theme.muted_foreground;
        let name = SharedString::from(day.strftime("Week of %-d %B").to_string());
        div()
            .flex_1()
            .min_w_0()
            .border_r_1()
            .border_b_1()
            .border_color(theme.border)
            .when(is_weekend, |area| area.bg(theme.muted.opacity(0.35)))
            .child(
                h_flex().h(rems(DAY_HEAD)).px_1().justify_end().child(
                    div()
                        .id(SharedString::from(format!("calendar-day-{day}")))
                        .map(|label| pressable(label, Role::Button, name, cx))
                        .debug_selector(move || format!("calendar-day-{day}"))
                        .min_w(rems(1.4))
                        .px_1()
                        .text_xs()
                        .text_center()
                        .rounded_full()
                        .cursor_pointer()
                        .when(is_other, |label| label.text_color(muted.opacity(0.6)))
                        .when(is_today, |label| {
                            label.bg(theme::link(cx)).text_color(theme::on_link(cx))
                        })
                        .when(!is_today, |label| {
                            label.hover(|label| label.bg(theme.accent))
                        })
                        .child(SharedString::from(label))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show(CalendarSpan::Week, day, cx);
                        })),
                ),
            )
            .into_any_element()
    }

    /// The events of a week with their places below each other.
    pub(super) fn lanes_of(
        &self,
        week: Date,
        is_wanted: impl Fn(&ShownEvent) -> bool,
    ) -> Vec<(ShownEvent, Lane)> {
        let end = week.checked_add(6.days()).unwrap_or(week);
        let events: Vec<_> = self
            .events
            .iter()
            .filter(|shown| shown.event.span.is_within(week, end) && is_wanted(shown))
            .collect();
        let days: Vec<_> = events.iter().map(|event| event.days()).collect();
        let lanes = lanes(week, &days).into_iter();
        lanes
            .zip(events)
            .filter_map(|(lane, event)| Some((event.clone(), lane?)))
            .collect()
    }

    /// Puts a bar where it belongs in its week, below `top` rems.
    pub(super) fn placed(bar: Stateful<Div>, lane: Lane, top: f32) -> Div {
        div()
            .absolute()
            .top(rems(top + LANE * lane.lane as f32))
            .h(rems(BAR))
            .left(relative(lane.first as f32 / 7.))
            .w(relative((lane.last + 1 - lane.first) as f32 / 7.))
            .when(!lane.from_before, |place| place.pl_1())
            .when(!lane.goes_on, |place| place.pr_1())
            .child(bar)
    }

    /// An event as a line of text, or as a bar if it takes whole days.
    pub(super) fn bar(
        &self,
        shown: &ShownEvent,
        lane: Lane,
        week: Date,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let line = Self::line_color(shown.color, cx);
        let fill = tag_color(shown.color, cx);
        let title = title_of(&shown.event);
        let is_bar = shown.is_long() || lane.first != lane.last || lane.from_before;
        let is_tentative = shown.event.details.is_tentative;
        let key = &shown.event.key;
        let id = format!(
            "event-{}-{}-{}-{week}",
            shown.calendar, key.uid, key.occurrence
        );
        let radius = theme.radius.min(gpui::px(6.));
        let name = SharedString::from(format!("{title}, {}", when(&shown.event.span)));
        let opened = shown.clone();
        let named = title.clone();
        h_flex()
            .id(SharedString::from(id))
            .map(|bar| pressable(bar, Role::Button, name, cx))
            .debug_selector(move || format!("event-{named}"))
            .size_full()
            .gap_1()
            .px_1p5()
            .text_xs()
            .cursor_pointer()
            .when(!lane.from_before, |bar| bar.rounded_l(radius))
            .when(!lane.goes_on, |bar| bar.rounded_r(radius))
            .map(|bar| {
                if is_bar {
                    bar.bg(fill)
                        .hover(|bar| bar.opacity(0.8))
                        .when(is_tentative, |bar| {
                            bar.border_1().border_dashed().border_color(line)
                        })
                } else {
                    bar.hover(|bar| bar.bg(fill))
                        .child(
                            div()
                                .flex_none()
                                .size(rems(0.45))
                                .rounded_full()
                                .map(|dot| {
                                    if is_tentative {
                                        dot.border_1().border_color(line)
                                    } else {
                                        dot.bg(line)
                                    }
                                }),
                        )
                        .children(shown.clock().map(|clock| {
                            div()
                                .flex_none()
                                .text_color(theme.muted_foreground)
                                .child(clock)
                        }))
                }
            })
            .child(div().flex_1().min_w_0().truncate().child(title))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let popup = Popup::Event(Box::new(opened.clone()));
                this.open_popup(popup, event.position(), cx);
            }))
    }
}
