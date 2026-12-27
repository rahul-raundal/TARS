use gpui::{
    AnyElement, ClickEvent, Context, Div, Role, SharedString, Window, div, point, prelude::*, px,
    relative, rems,
};
use gpui_component::{ActiveTheme as _, h_flex, scroll::ScrollableElement as _, v_flex};
use jiff::civil::{Date, DateTime, Weekday};
use tars_calendar::{Span, columns};

use super::{CalendarView, Popup, ShownEvent, month::LANE};
use crate::{
    access::pressable,
    database::tag_color,
    library::calendars::{title_of, when},
    theme,
};

/// The height of an hour, in rems.
const HOUR: f32 = 3.;
/// The hours at the left.
const GUTTER: f32 = 3.4;
const DAY_MINUTES: u16 = 24 * 60;
/// Shorter events are drawn as if they took this long, so that their title fits.
const LEAST_MINUTES: u16 = 25;
/// Events from this length have room for the time under the title.
const TWO_LINES: u16 = 50;
/// Most days start here.
const MORNING: i8 = 7;
const MOST_LANES: usize = 6;

/// The part of an event that is on a day, in minutes.
fn minutes_on(day: Date, start: DateTime, end: DateTime) -> Option<(u16, u16)> {
    let minutes = |time: DateTime| {
        u16::from(time.hour().unsigned_abs()) * 60 + u16::from(time.minute().unsigned_abs())
    };
    let from = match start.date() {
        date if date < day => 0,
        date if date == day => minutes(start),
        _ => return None,
    };
    let to = match end.date() {
        date if date > day => DAY_MINUTES,
        date if date == day => minutes(end),
        _ => return None,
    };
    // What ends at midnight is not on the next day.
    if to == 0 && from == 0 && start.date() < day {
        return None;
    }
    let from = from.min(DAY_MINUTES - LEAST_MINUTES);
    Some((from, to.max(from + LEAST_MINUTES)))
}

fn height(minutes: u16) -> f32 {
    f32::from(minutes) / 60. * HOUR
}

impl CalendarView {
    pub(super) fn week(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let week = tars_data::monday(self.around);
        let now = Self::now();
        if !self.is_scrolled {
            self.is_scrolled = true;
            let hour = now.hour();
            // Early or late, the present is more useful than the morning.
            let first = if (MORNING..18).contains(&hour) {
                MORNING
            } else {
                (hour - 3).max(0)
            };
            let top = window.rem_size() * (f32::from(first) * HOUR - 0.5).max(0.);
            self.hours.set_offset(point(px(0.), -top));
        }
        let border = cx.theme().border;
        let days: Vec<_> = Self::day_names(week)
            .map(|(day, _)| self.hours_of(day, now, cx))
            .collect();
        let lines = (1..24).map(|hour| {
            div()
                .absolute()
                .top(rems(f32::from(hour as i8) * HOUR))
                .left(rems(GUTTER))
                .right_0()
                .border_t_1()
                .border_color(border.opacity(0.6))
        });
        let labels = (1..24).map(|hour| {
            div()
                .absolute()
                .top(rems(f32::from(hour as i8) * HOUR - 0.55))
                .right_2()
                .child(SharedString::from(format!("{hour:02}:00")))
        });
        let hours = div()
            .id("week-hours")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.hours)
            .child(
                h_flex()
                    .relative()
                    .items_start()
                    .w_full()
                    .h(rems(24. * HOUR))
                    .children(lines)
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w(rems(GUTTER))
                            .h_full()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .children(labels),
                    )
                    .children(days),
            );
        v_flex()
            .debug_selector(|| "calendar-week".into())
            .flex_1()
            .min_h_0()
            .px_4()
            .pb_4()
            .child(Self::week_head(week, now.date(), cx))
            .children(self.long_events(week, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(border)
                    .child(hours)
                    .vertical_scrollbar(&self.hours),
            )
            .into_any_element()
    }

    fn week_head(week: Date, today: Date, cx: &Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let days = Self::day_names(week).map(|(day, name)| {
            let is_today = day == today;
            h_flex()
                .flex_1()
                .justify_center()
                .gap_1()
                .child(theme::label(&name, cx))
                .child(
                    div()
                        .min_w(rems(1.5))
                        .px_1()
                        .text_center()
                        .rounded_full()
                        .map(|number| {
                            if is_today {
                                number.bg(theme::link(cx)).text_color(theme::on_link(cx))
                            } else {
                                number.text_color(cx.theme().foreground)
                            }
                        })
                        .child(SharedString::from(day.day().to_string())),
                )
        });
        h_flex()
            .flex_none()
            .pb_1()
            .pl(rems(GUTTER))
            .text_sm()
            .text_color(muted)
            .children(days)
    }

    /// Events of whole days, above the hours.
    fn long_events(&self, week: Date, cx: &mut Context<Self>) -> Option<AnyElement> {
        let placed = self.lanes_of(week, ShownEvent::is_long);
        let count = placed.iter().map(|(_, lane)| lane.lane + 1).max()?;
        let bars: Vec<_> = placed
            .iter()
            .map(|(event, lane)| Self::placed(self.bar(event, *lane, week, cx), *lane, 0.))
            .collect();
        let area = h_flex()
            .flex_none()
            .items_start()
            .py_1()
            .child(
                div()
                    .flex_none()
                    .w(rems(GUTTER))
                    .pr_2()
                    .text_xs()
                    .text_right()
                    .text_color(cx.theme().muted_foreground)
                    .child("All day"),
            )
            .child(
                div()
                    .id("long-events")
                    .flex_1()
                    .min_w_0()
                    .max_h(rems(LANE * MOST_LANES as f32))
                    .overflow_y_scroll()
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(rems(LANE * count as f32))
                            .children(bars),
                    ),
            );
        Some(area.into_any_element())
    }

    /// One column with the events that have a time.
    fn hours_of(&self, day: Date, now: DateTime, cx: &mut Context<Self>) -> AnyElement {
        let events: Vec<_> = self
            .events
            .iter()
            .filter(|shown| !shown.is_long())
            .filter_map(|shown| match shown.event.span {
                Span::Times { start, end } => Some((shown, minutes_on(day, start, end)?)),
                Span::Days { .. } => None,
            })
            .collect();
        let times: Vec<_> = events.iter().map(|(_, minutes)| *minutes).collect();
        let blocks: Vec<_> = events
            .iter()
            .zip(columns(&times))
            .map(|((shown, (from, to)), column)| {
                let share = 1. / column.of as f32;
                div()
                    .absolute()
                    .top(rems(height(*from)))
                    .h(rems(height(to - from)))
                    .left(relative(column.index as f32 * share))
                    .w(relative(share))
                    .pr(px(2.))
                    .pb(px(1.))
                    .child(self.block(shown, day, to - from, cx))
            })
            .collect();
        let theme = cx.theme();
        let is_weekend = matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday);
        let line = (now.date() == day).then(|| {
            let minutes =
                u16::from(now.hour().unsigned_abs()) * 60 + u16::from(now.minute().unsigned_abs());
            div()
                .absolute()
                .top(rems(height(minutes)))
                .left_0()
                .right_0()
                .border_t_2()
                .border_color(theme.danger)
        });
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(2.))
            .border_l_1()
            .border_color(theme.border)
            .when(is_weekend, |area| area.bg(theme.muted.opacity(0.35)))
            .children(blocks)
            .children(line)
            .into_any_element()
    }

    fn block(
        &self,
        shown: &ShownEvent,
        day: Date,
        minutes: u16,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let line = Self::line_color(shown.color, cx);
        let title = title_of(&shown.event);
        let key = &shown.event.key;
        let id = format!(
            "hour-{}-{}-{}-{day}",
            shown.calendar, key.uid, key.occurrence
        );
        let name = SharedString::from(format!("{title}, {}", when(&shown.event.span)));
        let clock = match shown.event.span {
            Span::Times { start, end } => Some(SharedString::from(format!(
                "{} – {}",
                start.strftime("%H:%M"),
                end.strftime("%H:%M")
            ))),
            Span::Days { .. } => None,
        };
        let opened = shown.clone();
        let named = title.clone();
        let is_tentative = shown.event.details.is_tentative;
        v_flex()
            .id(SharedString::from(id))
            .map(|block| pressable(block, Role::Button, name, cx))
            .debug_selector(move || format!("event-{named}"))
            .size_full()
            .overflow_hidden()
            .px_1p5()
            .py(px(1.))
            .rounded(theme.radius.min(px(6.)))
            .bg(tag_color(shown.color, cx))
            .border_color(line)
            .map(|block| {
                if is_tentative {
                    block.border_1().border_dashed()
                } else {
                    block.border_l(px(3.))
                }
            })
            .text_xs()
            .cursor_pointer()
            .hover(|block| block.opacity(0.8))
            .child(
                div()
                    .flex_none()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(title),
            )
            .when(minutes >= TWO_LINES, |block| {
                block.children(clock.map(|clock| div().flex_none().truncate().child(clock)))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let popup = Popup::Event(Box::new(opened.clone()));
                this.open_popup(popup, event.position(), cx);
            }))
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, datetime};

    use super::*;

    #[test]
    fn an_event_over_midnight_is_on_both_days() {
        let day = date(2026, 1, 5);
        let next = date(2026, 1, 6);
        let start = datetime(2026, 1, 5, 22, 0, 0, 0);
        let end = datetime(2026, 1, 6, 1, 30, 0, 0);
        assert_eq!(minutes_on(day, start, end), Some((1320, 1440)));
        assert_eq!(minutes_on(next, start, end), Some((0, 90)));
        assert_eq!(minutes_on(date(2026, 1, 7), start, end), None);
        // Until midnight is only on the first day.
        let midnight = datetime(2026, 1, 6, 0, 0, 0, 0);
        assert_eq!(minutes_on(day, start, midnight), Some((1320, 1440)));
        assert_eq!(minutes_on(next, start, midnight), None);
        // A short one just before midnight still fits into its day.
        let late = datetime(2026, 1, 5, 23, 55, 0, 0);
        assert_eq!(minutes_on(day, late, late), Some((1415, 1440)));
    }
}
