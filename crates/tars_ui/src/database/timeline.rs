//! Rows as bars along a line of time, with a table of their titles beside it.

use std::{cell::Cell, collections::HashMap, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, MouseButton, MouseDownEvent, MouseMoveEvent,
    PathBuilder, Pixels, Point, ScrollEvent, SharedString, Window, canvas, div, list, point,
    prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};
use gpui_kit_assets::IconName;
use jiff::{
    ToSpan as _,
    civil::{Date, DateTime, Weekday},
};
use tars_core::PageId;
use tars_data::{
    DateValue, Edit, Property, PropertyType, Scale, Schema, Value, View, days_after, days_between,
};

use super::{
    At, DatabaseView, INLINE_ITEMS, Item, Place, calendar::Part, labels, measure, select,
    table::row_color,
};
use crate::{dates, drag::DragLabel, theme};

/// In rems: a line, the table beside it, and both lines with the dates.
const LINE: f32 = 2.2;
const TABLE: f32 = 15.;
const DATES: f32 = 2.9;
/// The height of a longer timeline inside a page.
const INLINE_HEIGHT: f32 = 34.;
/// So that a short item can still be seen and grabbed.
const LEAST_BAR: f32 = 8.;
const DAY_MINUTES: i64 = 24 * 60;

struct TimeDrag {
    row: PageId,
    date: DateValue,
    part: Part,
    from: Pixels,
    minutes: i64,
}

impl TimeDrag {
    fn changed(&self) -> Option<DateValue> {
        match self.part {
            Part::All => self.date.moved(self.minutes),
            Part::Start => self.date.resized(false, self.minutes),
            Part::End => self.date.resized(true, self.minutes),
        }
    }
}

#[derive(Default)]
pub(super) struct TimelineState {
    /// How many days the left edge is after today. Close to today at first.
    left: Option<f64>,
    place: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<TimeDrag>,
}

/// An arrow that is drawn from one item to the one that waits for it.
#[derive(Clone)]
struct DraggedLink {
    database: PageId,
    row: PageId,
}

/// What all lines of a timeline have in common.
struct Shape {
    scale: Scale,
    today: Date,
    left: f64,
    width: f32,
    times: HashMap<PageId, DateValue>,
    is_nested: bool,
    has_table: bool,
    can_edit: bool,
    can_move: bool,
    can_link: bool,
}

impl Shape {
    fn x(&self, at: DateTime) -> f32 {
        ((days_after(self.today, at) - self.left) * f64::from(self.scale.day_width())) as f32
    }

    /// The left and the right end of an item.
    fn ends(&self, date: &DateValue) -> (f32, f32) {
        let start = self.x(date.start.at());
        (start, self.x(date.over()).max(start + LEAST_BAR))
    }
}

/// Minutes that something was dragged, in steps that fit the scale.
fn dragged_minutes(by: f32, scale: Scale) -> i64 {
    let minutes = f64::from(by / scale.day_width()) * DAY_MINUTES as f64;
    let step = match scale {
        Scale::Hours | Scale::Day => 15.,
        Scale::Week => 60.,
        Scale::TwoWeeks | Scale::Month | Scale::Quarter | Scale::Year => DAY_MINUTES as f64,
    };
    ((minutes / step).round() * step) as i64
}

impl DatabaseView {
    fn left_edge(&self, scale: Scale) -> f64 {
        self.timeline.left.unwrap_or_else(|| {
            let width = self.timeline.place.get().size.width;
            -f64::from(width / px(scale.day_width())) * 0.2
        })
    }

    /// Goes to another time, by a part of what is shown.
    fn step_time(&mut self, scale: Scale, by: f64, cx: &mut Context<Self>) {
        let shown = f64::from(self.timeline.place.get().size.width / px(scale.day_width()));
        self.timeline.left = Some(self.left_edge(scale) + shown * by);
        cx.notify();
    }

    pub(super) fn timeline(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let settings = &view.timeline;
        let Some(start) = schema.date_or_first(settings.start).cloned() else {
            return self.needs_date(cx);
        };
        let end = settings.end.and_then(|end| schema.property(end)).cloned();
        self.read_times(&start, end.as_ref(), cx);
        let access = self.access(cx);
        let is_own = |property: &Property| property.kind.kind() == PropertyType::Date;
        let mut times: HashMap<_, _> = self.times.found.iter().copied().collect();
        if let Some(drag) = &self.timeline.drag
            && let Some(date) = drag.changed()
        {
            times.insert(drag.row, date);
        }
        let scale = settings.scale;
        let width = f32::from(self.timeline.place.get().size.width);
        let shape = Rc::new(Shape {
            scale,
            today: dates::today(),
            left: self.left_edge(scale),
            width,
            times,
            is_nested: self.is_nested(schema, view),
            has_table: settings.table,
            can_edit: access.rows,
            can_move: access.rows && is_own(&start) && end.as_ref().is_none_or(is_own),
            can_link: access.rows && schema.dependencies().is_some(),
        });
        let head = self.timeline_head(scale, access.views, cx);
        let dates = self.dates_line(&shape, access.views, cx);
        let is_page = self.place == Place::Page;
        let is_short = !is_page && self.items.len() <= INLINE_ITEMS;
        let lines = if is_short {
            let items = self.items.clone();
            let items: Vec<_> = items
                .into_iter()
                .map(|item| self.time_line(item, &shape, cx))
                .collect();
            v_flex().w_full().children(items).into_any_element()
        } else {
            let shape = shape.clone();
            list(
                self.list.clone(),
                cx.processor(move |this, index: usize, _, cx| {
                    let item = this.items.get(index).copied();
                    item.map_or_else(
                        || div().into_any_element(),
                        |item| this.time_line(item, &shape, cx),
                    )
                }),
            )
            .size_full()
            .into_any_element()
        };
        let arrows = self.arrows(schema, &shape, is_short, window, cx);
        let border = cx.theme().border;
        let beside = if shape.has_table { TABLE } else { 0. };
        // Behind and over the lines, but not over the table.
        let layer = || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(rems(beside))
                .right_0()
                .overflow_hidden()
        };
        let is_dragging = self.timeline.drag.is_some();
        v_flex()
            .debug_selector(|| "timeline".into())
            .w_full()
            .px(rems(self.margin()))
            .pb_2()
            .map(|area| {
                if is_page {
                    area.flex_1().min_h_0()
                } else {
                    area
                }
            })
            .child(head)
            .child(
                v_flex()
                    .relative()
                    .w_full()
                    .when(is_page, |area| area.flex_1().min_h_0())
                    .when(!is_page && !is_short, |area| area.h(rems(INLINE_HEIGHT)))
                    .border_t_1()
                    .border_b_1()
                    .border_color(border)
                    .child(layer().child(self.time_grid(&shape, cx)))
                    .child(dates)
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .when(!is_short, |area| area.flex_1().min_h_0())
                            .child(lines)
                            .child(layer().child(arrows)),
                    )
                    .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, cx| {
                        let by = event.delta.pixel_delta(window.line_height());
                        // Shift turns the wheel sideways.
                        let by = if event.modifiers.shift && by.x == px(0.) {
                            by.y
                        } else {
                            by.x
                        };
                        if by != px(0.) {
                            cx.stop_propagation();
                            let days = f64::from(by / px(scale.day_width()));
                            this.timeline.left = Some(this.left_edge(scale) - days);
                            cx.notify();
                        }
                    }))
                    .when(is_dragging, |area| {
                        area.on_mouse_move(cx.listener(
                            move |this, event: &MouseMoveEvent, _, cx| {
                                this.drag_time(event, scale, cx);
                            },
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| this.drop_time(window, cx)),
                        )
                        .on_mouse_up_out(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| this.drop_time(window, cx)),
                        )
                    }),
            )
            .into_any_element()
    }

    fn timeline_head(&self, scale: Scale, can_change: bool, cx: &mut Context<Self>) -> AnyElement {
        let old = scale;
        let left = self.left_edge(scale);
        let first = dates::today().checked_add((left.ceil() as i64).days());
        let title = first.map_or_else(
            |_| String::new(),
            |first| first.strftime("%B %Y").to_string(),
        );
        let step = |id: &'static str, icon, by: f64| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(icon)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _, _, cx| this.step_time(scale, by, cx)))
        };
        let earlier = step("earlier", IconName::ChevronLeft, -0.5);
        let later = step("later", IconName::ChevronRight, 0.5);
        let without = self.times.without.len();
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
            .when(can_change, |line| {
                line.child(select(
                    "scale",
                    &scale,
                    labels(Scale::ALL, Scale::label),
                    cx,
                    move |this: &mut Self, scale, _, cx| {
                        // What is in the middle stays there.
                        let width = f64::from(f32::from(this.timeline.place.get().size.width));
                        if let Some(left) = &mut this.timeline.left {
                            let half = |scale: Scale| width / 2. / f64::from(scale.day_width());
                            *left += half(old) - half(scale);
                        }
                        this.change_view(cx, |view| view.timeline.scale = scale);
                    },
                ))
            })
            .child(earlier)
            .child(
                Button::new("today")
                    .ghost()
                    .xsmall()
                    .label("Today")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.timeline.left = None;
                        cx.notify();
                    })),
            )
            .child(later)
            .into_any_element()
    }

    /// The names of the months and days over the lines.
    fn dates_line(&self, shape: &Shape, can_change: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let (from, to) = shown_days(shape);
        let (large, small) = shape.scale.marks(from, to);
        let nows = days_after(shape.today, clock_now());
        let next = |marks: &[tars_data::Mark], index: usize| {
            marks
                .get(index + 1)
                .map_or(shape.width, |mark| shape.x(mark.at))
        };
        let large_names = (0..large.len()).map(|index| {
            // The first one stays in sight as long as it is true.
            let start = shape.x(large[index].at).max(0.);
            let width = (next(&large, index) - start).max(0.);
            div()
                .absolute()
                .left(px(start))
                .w(px(width))
                .pl_1p5()
                .truncate()
                .child(SharedString::from(large[index].label.clone()))
        });
        let small_names = (0..small.len()).map(|index| {
            let start = shape.x(small[index].at);
            let is_now = {
                let from = days_after(shape.today, small[index].at);
                let to = small.get(index + 1);
                let to = to.map_or(f64::MAX, |mark| days_after(shape.today, mark.at));
                (from..to).contains(&nows)
            };
            div()
                .absolute()
                .left(px(start))
                .w(px((next(&small, index) - start).max(0.)))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px_1()
                        .rounded_full()
                        .whitespace_nowrap()
                        .when(is_now, |name| {
                            name.bg(theme::link(cx)).text_color(theme::on_link(cx))
                        })
                        .child(SharedString::from(small[index].label.clone())),
                )
        });
        let place = self.timeline.place.clone();
        let measure = measure(place, cx);
        let has_table = shape.has_table;
        let toggle = Button::new("toggle-table")
            .ghost()
            .xsmall()
            .icon(if has_table {
                IconName::ChevronsLeft
            } else {
                IconName::ChevronsRight
            })
            .debug_selector(|| "toggle-table".into())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_view(cx, |view| view.timeline.table = !has_table);
            }));
        let (inside, outside) = if has_table {
            (Some(toggle), None)
        } else {
            (None, Some(toggle))
        };
        h_flex()
            .flex_none()
            .w_full()
            .h(rems(DATES))
            .border_b_1()
            .border_color(border)
            .text_xs()
            .text_color(muted)
            .when(has_table, |line| {
                line.child(
                    h_flex()
                        .flex_none()
                        .w(rems(TABLE))
                        .h_full()
                        .px_1()
                        .justify_between()
                        .border_r_1()
                        .border_color(border)
                        .child("Name")
                        .children(inside.filter(|_| can_change)),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .child(measure)
                    .child(div().absolute().top(rems(0.2)).children(large_names))
                    .child(div().absolute().top(rems(1.5)).children(small_names))
                    .children(outside.filter(|_| can_change).map(|toggle| {
                        div()
                            .absolute()
                            .right_0()
                            .top_0()
                            .child(theme::cover(cx))
                            .child(toggle)
                    })),
            )
            .into_any_element()
    }

    /// The lines between the days, the weekends and the present moment.
    fn time_grid(&self, shape: &Shape, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (from, to) = shown_days(shape);
        let day = shape.scale.day_width();
        let (large, small) = shape.scale.marks(from, to);
        // Lines closer than this are only noise.
        let lines = if day >= 30. { &small } else { &large };
        let lines = lines.iter().map(|mark| {
            div()
                .absolute()
                .top_0()
                .h_full()
                .w(px(1.))
                .left(px(shape.x(mark.at)))
                .bg(theme.border.opacity(0.5))
        });
        let count = days_between(from, to).max(0);
        let weekends = (0..=count)
            .filter(|_| day >= 10.)
            .filter_map(|index| from.checked_add(index.days()).ok())
            .filter(|day| matches!(day.weekday(), Weekday::Saturday | Weekday::Sunday))
            .map(|date| {
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(day))
                    .left(px(shape.x(date.at(0, 0, 0, 0))))
                    .bg(theme.muted.opacity(0.35))
            });
        div()
            .absolute()
            .top(rems(DATES))
            .bottom_0()
            .left_0()
            .right_0()
            .children(weekends)
            .children(lines)
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .w(px(2.))
                    .left(px(shape.x(clock_now()) - 1.))
                    .bg(theme::link(cx).opacity(0.7)),
            )
            .into_any_element()
    }

    fn time_line(&mut self, item: Item, shape: &Rc<Shape>, cx: &mut Context<Self>) -> AnyElement {
        let line = h_flex()
            .w_full()
            .h(rems(LINE))
            .flex_none()
            .overflow_hidden();
        match item {
            Item::Row { at, row, depth } => self.time_row(row, at, depth, shape, cx),
            Item::Heading(at) => line
                .items_end()
                .child(self.heading(at, cx))
                .into_any_element(),
            Item::New(at) => line.child(self.new_line(at, 0., cx)).into_any_element(),
            Item::NewChild { parent, depth } => line
                .child(self.new_child(parent, depth, 0., cx))
                .into_any_element(),
            Item::Cards { .. } | Item::Lane(_) | Item::Totals(_) => line.into_any_element(),
        }
    }

    fn time_row(
        &self,
        row: PageId,
        at: At,
        depth: u8,
        shape: &Rc<Shape>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.row(row, cx) else {
            return div().h(rems(LINE)).into_any_element();
        };
        let border = cx.theme().border;
        let title = shape.has_table.then(|| {
            let toggle = shape
                .is_nested
                .then(|| self.nest_toggle(row, self.nest(row, depth), "time", cx));
            let title = self.title_line(&values, cx);
            self.opens(
                h_flex()
                    .id("title")
                    .debug_selector(|| format!("row-{}", values.title))
                    .flex_none()
                    .w(rems(TABLE))
                    .h_full()
                    .px_1()
                    .gap_1()
                    .border_r_1()
                    .border_color(border)
                    .overflow_hidden()
                    .children(toggle)
                    .child(title),
                &values,
                at,
                shape.can_edit,
                cx,
            )
        });
        let date = shape.times.get(&row).copied();
        let label = self.row_label(&values);
        let inside: Vec<AnyElement> = match date {
            Some(date) => self.time_bar(row, date, label.clone(), shape, cx),
            None => Vec::new(),
        };
        let theme = cx.theme();
        let hover = theme.accent.opacity(0.4);
        let color = self.shown.colors.get(&row).and_then(|colors| colors.row);
        let color = color.map(|color| row_color(color, cx).opacity(0.5));
        let scale = shape.scale;
        let (left, today) = (shape.left, shape.today);
        h_flex()
            .id(SharedString::from(format!("time-{}-{row}", at.name())))
            .group("time")
            .w_full()
            .h(rems(LINE))
            .hover(move |line| line.bg(hover))
            .children(title)
            .child(
                div()
                    .id("track")
                    .debug_selector(|| format!("track-{label}"))
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_hidden()
                    .when_some(color, |track, color| track.bg(color))
                    .children(inside)
                    .when(date.is_none() && shape.can_move, |track| {
                        // A click gives it a date.
                        track.cursor_pointer().on_click(cx.listener(
                            move |this, event: &ClickEvent, _, cx| {
                                let x = event.position().x - this.timeline.place.get().left();
                                let days = left + f64::from(x / px(scale.day_width()));
                                let day = today.checked_add((days.floor() as i64).days());
                                if let Ok(day) = day {
                                    this.set_time(row, DateValue::on(day.into()), cx);
                                }
                            },
                        ))
                    })
                    .when(shape.can_link, |track| {
                        track
                            .drag_over::<DraggedLink>(|style, _, _, cx| {
                                style.bg(cx.theme().drop_target)
                            })
                            .on_drop(cx.listener(move |this, dragged: &DraggedLink, _, cx| {
                                this.link_items(dragged, row, cx);
                            }))
                    }),
            )
            .into_any_element()
    }

    /// The bar of an item with its title, or an arrow that leads to it.
    fn time_bar(
        &self,
        row: PageId,
        date: DateValue,
        label: SharedString,
        shape: &Shape,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (start, end) = shape.ends(&date);
        let theme = cx.theme();
        let (muted, border, surface) = (theme.muted_foreground, theme.border, theme::card(cx));
        let is_before = end < 0.;
        if is_before || start > shape.width {
            let scale = shape.scale;
            let begins = days_after(shape.today, date.start.at());
            let button = Button::new("go-there")
                .ghost()
                .xsmall()
                .icon(if is_before {
                    IconName::ArrowLeft
                } else {
                    IconName::ArrowRight
                })
                .debug_selector(|| format!("go-to-{label}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let width = this.timeline.place.get().size.width;
                    let shown = f64::from(width / px(scale.day_width()));
                    this.timeline.left = Some(begins - shown * 0.2);
                    cx.notify();
                }));
            return vec![
                h_flex()
                    .absolute()
                    .top_0()
                    .h_full()
                    .map(|side| {
                        if is_before {
                            side.left_1()
                        } else {
                            side.right_1()
                        }
                    })
                    .child(button)
                    .into_any_element(),
            ];
        }
        let grab = |part: Part| {
            cx.listener(move |this: &mut Self, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.close_popup(window, cx);
                this.timeline.drag = Some(TimeDrag {
                    row,
                    date,
                    part,
                    from: event.position.x,
                    minutes: 0,
                });
                cx.notify();
            })
        };
        let edge = |part: Part| {
            let name = if part == Part::Start { "start" } else { "end" };
            let label = label.clone();
            div()
                .id(name)
                .debug_selector(move || format!("{name}-{label}"))
                .absolute()
                .top_0()
                .h_full()
                .w(px(7.))
                .map(|edge| match part {
                    Part::Start => edge.left_0(),
                    Part::End | Part::All => edge.right_0(),
                })
                .cursor_ew_resize()
                .on_mouse_down(MouseButton::Left, grab(part))
        };
        let bar = div()
            .id("bar")
            .debug_selector(|| format!("bar-{label}"))
            .absolute()
            .top(rems(0.3))
            .h(rems(LINE - 0.6))
            .left(px(start))
            .w(px(end - start))
            .rounded(px(5.))
            .border_1()
            .border_color(border)
            .bg(surface)
            .shadow_xs()
            .cursor_pointer()
            .hover(|bar| bar.border_color(muted.opacity(0.7)))
            .on_mouse_down(MouseButton::Left, grab(Part::All))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.row_menu(row, event.position, window, cx);
                }),
            )
            .when(shape.can_move, |bar| {
                bar.child(edge(Part::Start)).child(edge(Part::End))
            });
        // The title may be longer than the bar.
        let title = div()
            .absolute()
            .top_0()
            .h_full()
            .left(px(start.max(0.) + 8.))
            .flex()
            .items_center()
            .text_xs()
            .font_weight(gpui::FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(label.clone());
        let mut out = vec![bar.into_any_element(), title.into_any_element()];
        if shape.can_link {
            let link = DraggedLink {
                database: self.page,
                row,
            };
            let name = label.clone();
            out.push(
                div()
                    .id("link")
                    .debug_selector(|| format!("link-{label}"))
                    .absolute()
                    .top(rems(LINE / 2. - 0.35))
                    .left(px(end + 3.))
                    .size(rems(0.7))
                    .rounded_full()
                    .border_2()
                    .border_color(theme::link(cx))
                    .bg(surface)
                    .cursor_grab()
                    .invisible()
                    .group_hover("time", |dot| dot.visible())
                    .on_drag(link, move |_, _, _, cx| {
                        DragLabel::new(format!("{name} blocks…").into(), cx)
                    })
                    .into_any_element(),
            );
        }
        out
    }

    fn drag_time(&mut self, event: &MouseMoveEvent, scale: Scale, cx: &mut Context<Self>) {
        let can_move = self.access(cx).rows && self.can_set_time(cx);
        let Some(drag) = &mut self.timeline.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            // The button went up somewhere else.
            self.timeline.drag = None;
        } else if can_move {
            drag.minutes = dragged_minutes((event.position.x - drag.from).into(), scale);
        }
        cx.notify();
    }

    /// Whether the dates of the timeline are ones that a user can set.
    fn can_set_time(&self, cx: &Context<Self>) -> bool {
        let Some(schema) = self.schema(cx) else {
            return false;
        };
        let Some(view) = schema.view(self.view) else {
            return false;
        };
        let end = view.timeline.end.and_then(|end| schema.property(end));
        let start = schema.date_or_first(view.timeline.start);
        let is_own = |property: &Property| property.kind.kind() == PropertyType::Date;
        start.is_some_and(is_own) && end.is_none_or(is_own)
    }

    fn drop_time(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.timeline.drag.take() else {
            return;
        };
        match drag.changed().filter(|new| *new != drag.date) {
            Some(new) => self.set_time(drag.row, new, cx),
            // It was only a click.
            None if drag.minutes == 0 && drag.part == Part::All => {
                self.open_row(drag.row, self.open_in(cx), window, cx);
            }
            None => {}
        }
        cx.notify();
    }

    /// Makes one item wait for another.
    fn link_items(&self, dragged: &DraggedLink, row: PageId, cx: &mut Context<Self>) {
        let dependencies = self.schema(cx).and_then(|schema| schema.dependencies());
        let Some(dependencies) = dependencies.filter(|_| dragged.database == self.page) else {
            return;
        };
        let mut waits_for = self.pages_in(row, dependencies.blocked_by, cx);
        if dragged.row == row || waits_for.contains(&dragged.row) {
            return;
        }
        waits_for.push(dragged.row);
        let value = Some(Value::Pages(waits_for));
        self.edit(Edit::cell(row, dependencies.blocked_by, value), cx);
    }

    fn pages_in(
        &self,
        row: PageId,
        property: tars_core::PropertyId,
        cx: &Context<Self>,
    ) -> Vec<PageId> {
        let row = self.library.read(cx).row(row);
        match row.and_then(|row| row.values.cells.get(&property).cloned()) {
            Some(Value::Pages(pages)) => pages,
            _ => Vec::new(),
        }
    }

    /// Arrows from items to the ones that wait for them.
    fn arrows(
        &self,
        schema: &Schema,
        shape: &Shape,
        is_short: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(dependencies) = schema.dependencies() else {
            return div().into_any_element();
        };
        let line = f32::from(window.rem_size()) * LINE;
        let scrolled = if is_short {
            0.
        } else {
            let top = self.list.logical_scroll_top();
            top.item_ix as f32 * line + f32::from(top.offset_in_item)
        };
        let place = |index: usize| index as f32 * line + line / 2. - scrolled;
        let lines = self.items.iter().enumerate();
        let places: HashMap<PageId, f32> = lines
            .filter_map(|(index, item)| match item {
                Item::Row { row, .. } => Some((*row, place(index))),
                Item::Heading(_)
                | Item::Cards { .. }
                | Item::Lane(_)
                | Item::New(_)
                | Item::NewChild { .. }
                | Item::Totals(_) => None,
            })
            .collect();
        let height = f32::from(window.viewport_size().height);
        let is_near = |y: f32| (-line..height + line).contains(&y);
        let mut arrows = Vec::new();
        for (row, to_y) in &places {
            // Only what can be seen, or there would be too many.
            if !is_near(*to_y) {
                continue;
            }
            let Some(date) = shape.times.get(row) else {
                continue;
            };
            for from in self.pages_in(*row, dependencies.blocked_by, cx) {
                if let (Some(from_y), Some(from)) = (places.get(&from), shape.times.get(&from)) {
                    let is_late = from.over() > date.start.at();
                    let start = point(px(shape.ends(from).1), px(*from_y));
                    let end = point(px(shape.ends(date).0), px(*to_y));
                    arrows.push((start, end, is_late));
                }
            }
        }
        let theme = cx.theme();
        let (usual, late) = (theme.muted_foreground.opacity(0.8), theme.danger);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                for (from, to, is_late) in arrows {
                    let color = if is_late { late } else { usual };
                    paint_arrow(bounds.origin + from, bounds.origin + to, color, window);
                }
            },
        )
        .size_full()
        .into_any_element()
    }
}

fn clock_now() -> DateTime {
    let now = DateValue::of_time(jiff::Timestamp::now(), &jiff::tz::TimeZone::system());
    now.start.at()
}

/// The first and the last day that can be seen.
fn shown_days(shape: &Shape) -> (Date, Date) {
    let shown = f64::from(shape.width / shape.scale.day_width());
    let at = |days: f64| {
        let day = shape.today.checked_add((days as i64).days());
        day.unwrap_or(shape.today)
    };
    (at(shape.left.floor()), at((shape.left + shown).ceil()))
}

fn paint_arrow(from: Point<Pixels>, to: Point<Pixels>, color: gpui::Hsla, window: &mut Window) {
    let bend = px(8.);
    let mut line = PathBuilder::stroke(px(1.5));
    line.move_to(from);
    if to.x >= from.x + bend * 2. {
        let middle = to.x - bend;
        line.line_to(point(middle, from.y));
        line.line_to(point(middle, to.y));
    } else {
        // Around both items, as the second one starts too early.
        let half = from.y + (to.y - from.y) / 2.;
        line.line_to(point(from.x + bend, from.y));
        line.line_to(point(from.x + bend, half));
        line.line_to(point(to.x - bend, half));
        line.line_to(point(to.x - bend, to.y));
    }
    line.line_to(point(to.x - px(3.), to.y));
    let mut head = PathBuilder::fill();
    head.move_to(to);
    head.line_to(point(to.x - px(6.), to.y - px(4.)));
    head.line_to(point(to.x - px(6.), to.y + px(4.)));
    head.close();
    for path in [line.build(), head.build()] {
        match path {
            Ok(path) => window.paint_path(path, color),
            Err(error) => tracing::warn!("could not draw an arrow: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_goes_in_steps_that_fit_the_scale() {
        assert_eq!(dragged_minutes(36., Scale::Month), DAY_MINUTES);
        assert_eq!(dragged_minutes(-10., Scale::Month), 0);
        assert_eq!(dragged_minutes(80., Scale::Hours), 60);
        assert_eq!(dragged_minutes(-21., Scale::Hours), -15);
        assert_eq!(dragged_minutes(70., Scale::Week), DAY_MINUTES / 2);
    }
}
