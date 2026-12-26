//! A chart of the shown rows. It is drawn as one picture, which also becomes
//! the saved files.

use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context, Div, Image, ImageFormat,
    MouseMoveEvent, Pixels, Point, RenderImage, SharedString, Task, Window, anchored, deferred,
    div, img, point, prelude::*, px, rems, rgb, uniform_list,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, PropertyId};
use tars_data::{
    Chart, ChartAxis, ChartColors, ChartData, ChartDrawing, ChartGrid, ChartHeight, ChartInk,
    ChartKind, ChartSort, ChartSpot, GroupUnit, Property, Query, Schema, Total, View,
};
use tars_editor::to_image;

use super::{
    DatabaseView, POPUP, Place, act, measure,
    panels::{colors, labels, row, select, title},
    settings::toggle,
};
use crate::library::{databases::clock, files};

/// Lines in the box at the mouse.
const MOST_VALUES: usize = 8;
/// In rems.
const ROW: f32 = 2.;
const MOST_ROWS: usize = 8;
/// Groups that can be hidden one by one in the settings.
const MOST_GROUPS: usize = 40;
/// Files are drawn larger than the screen, so that they can be printed.
const FILE_SCALE: f32 = 2.;

/// Everything that the picture depends on.
#[derive(Clone, PartialEq)]
struct Key {
    version: u64,
    chart: Chart,
    width: f32,
    scale: f32,
    ink: ChartInk,
}

struct Drawn {
    key: Key,
    drawing: ChartDrawing,
}

#[derive(Default)]
pub(super) struct ChartState {
    drawn: Option<Drawn>,
    /// The last picture. It stays until the next one is ready.
    image: Option<Arc<RenderImage>>,
    drawer: Option<Task<()>>,
    place: Rc<Cell<Bounds<Pixels>>>,
    /// What the mouse is over.
    hover: Option<(ChartSpot, Point<Pixels>)>,
    /// The rows behind a part that was clicked.
    rows: Option<(SharedString, Rc<Vec<PageId>>)>,
}

impl ChartState {
    /// Forgets what was clicked, but not the picture: only a window can.
    pub(super) fn leave(&mut self) {
        self.hover = None;
        self.rows = None;
    }
}

fn ink(is_file: bool, cx: &App) -> ChartInk {
    let theme = cx.theme();
    let background = gpui::Rgba::from(theme.background);
    let part = |value: f32, shift: u32| ((value * 255.).round() as u32) << shift;
    ChartInk {
        is_dark: theme.mode.is_dark(),
        surface: part(background.r, 16) | part(background.g, 8) | part(background.b, 0),
        is_filled: is_file,
    }
}

/// Totals that are numbers, as dates have no size.
fn totals_of(property: &Property) -> Vec<Total> {
    let mut totals = Total::for_type(property.kind.acts_as());
    totals.retain(|total| {
        !matches!(
            total,
            Total::Earliest | Total::Latest | Total::DateRange | Total::CountAll
        )
    });
    // The usual one first.
    if let Some(sum) = totals.iter().position(|total| *total == Total::Sum) {
        totals.swap(0, sum);
    }
    totals
}

fn axes(schema: &Schema, except: Option<PropertyId>) -> Vec<(SharedString, Option<ChartAxis>)> {
    let fitting = schema.live().filter(|one| Some(one.id) != except);
    fitting
        .filter_map(|property| {
            let axis = ChartAxis::new(property)?;
            Some((property.name.clone().into(), Some(axis)))
        })
        .collect()
}

impl DatabaseView {
    /// The axis in use, even if none was chosen.
    fn chart_axis(&self, schema: &Arc<Schema>, chart: &Chart) -> Option<ChartAxis> {
        let query = Query {
            schema: schema.clone(),
            view: self.view,
            search: String::new(),
            clock: clock(),
        };
        query.chart_by(chart)
    }

    pub(super) fn chart(
        &mut self,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(data) = self.shown.chart.clone() else {
            return div().into_any_element();
        };
        self.draw_chart(&view.chart, &data, window, cx);
        let has_parts = view.chart.kind == ChartKind::Number || !data.parts.is_empty();
        let muted = cx.theme().muted_foreground;
        let is_page = self.place == Place::Page;
        let content = v_flex()
            .w_full()
            .gap_2()
            .child(self.chart_tools(view, &data, cx))
            .child(if has_parts {
                self.chart_picture(&view.chart, &data, cx)
            } else {
                div()
                    .py_4()
                    .text_color(muted)
                    .child(
                        "There is nothing to draw. Add rows, or choose what to show in the layout.",
                    )
                    .into_any_element()
            })
            .children(self.chart_rows(cx));
        div()
            .id("chart")
            .debug_selector(|| "chart".into())
            .w_full()
            .px(rems(self.margin()))
            .pb_3()
            .when(is_page, |area| area.flex_1().min_h_0().overflow_y_scroll())
            .child(content)
            .into_any_element()
    }

    /// Makes the picture again if something changed. Turning it into pixels
    /// happens on another thread.
    fn draw_chart(
        &mut self,
        chart: &Chart,
        data: &ChartData,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let width = f32::from(self.chart.place.get().size.width).floor();
        if width <= 0. {
            return;
        }
        let key = Key {
            version: self.shown_version,
            chart: chart.clone(),
            width,
            scale: window.scale_factor(),
            ink: ink(false, cx),
        };
        if self
            .chart
            .drawn
            .as_ref()
            .is_some_and(|drawn| drawn.key == key)
        {
            return;
        }
        let drawing = chart.draw(data, width, key.ink);
        let (svg, scale) = (drawing.svg.clone(), key.scale);
        self.chart.hover = None;
        self.chart.drawn = Some(Drawn { key, drawing });
        let picture = cx.background_spawn(async move { tars_media::chart(&svg, scale) });
        // A newer picture replaces this task.
        self.chart.drawer = Some(cx.spawn_in(window, async move |this, cx| {
            let picture = match picture.await {
                Ok(picture) => to_image(picture),
                Err(error) => {
                    tracing::warn!("could not draw a chart: {error}");
                    None
                }
            };
            // An error here means the view was closed.
            this.update_in(cx, |this, window, cx| {
                let old = std::mem::replace(&mut this.chart.image, picture);
                if let Some(Err(error)) = old.map(|old| window.drop_image(old)) {
                    tracing::warn!("could not forget a picture: {error}");
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn chart_picture(&self, chart: &Chart, data: &ChartData, cx: &mut Context<Self>) -> AnyElement {
        let place = self.chart.place.clone();
        let measure = measure(place, cx);
        let drawing = self.chart.drawn.as_ref().map(|drawn| &drawn.drawing);
        let band = self.chart.hover.and_then(|(spot, _)| match spot {
            ChartSpot::Part { part, .. } => drawing?.bands.get(part).copied(),
            ChartSpot::Total | ChartSpot::Legend(_) => None,
        });
        let mark = cx.theme().foreground.opacity(0.06);
        let can_click = self.chart.hover.is_some();
        div()
            .id("picture")
            .debug_selector(|| "chart-picture".into())
            .relative()
            .w_full()
            .h(px(chart.height(data)))
            .when(can_click, |area| area.cursor_pointer())
            .child(measure)
            .children(band.map(|band| {
                div()
                    .absolute()
                    .left(px(band.x))
                    .top(px(band.y))
                    .w(px(band.width))
                    .h(px(band.height))
                    .rounded(px(4.))
                    .bg(mark)
            }))
            .children(
                self.chart
                    .image
                    .clone()
                    .zip(drawing)
                    .map(|(image, drawing)| {
                        img(image)
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(drawing.width))
                            .h(px(drawing.height))
                    }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let spot = this.chart_spot(event.position);
                let is_same = this.chart.hover.map(|(spot, _)| spot) == spot;
                this.chart.hover = spot.map(|spot| (spot, event.position));
                if !is_same || spot.is_some() {
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|this, is_over: &bool, _, cx| {
                if !is_over {
                    this.chart.hover = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if let Some(spot) = this.chart_spot(event.position()) {
                    this.click_chart(spot, cx);
                }
            }))
            .children(self.chart_tip(chart, data, cx))
            .into_any_element()
    }

    fn chart_spot(&self, at: Point<Pixels>) -> Option<ChartSpot> {
        let at = at - self.chart.place.get().origin;
        let drawing = &self.chart.drawn.as_ref()?.drawing;
        drawing.spot_at(at.x.into(), at.y.into())
    }

    /// The values under the mouse.
    fn chart_tip(&self, chart: &Chart, data: &ChartData, cx: &Context<Self>) -> Option<AnyElement> {
        let (ChartSpot::Part { part, split }, at) = self.chart.hover? else {
            return None;
        };
        let one = data.parts.get(part)?;
        let theme = cx.theme();
        let is_split = data.splits.iter().any(|split| split.key.is_some());
        let ink = ink(false, cx);
        let value = |number: f64| SharedString::from(data.format.text(number));
        let line = |color: Option<u32>, name: SharedString, value: SharedString, is_it: bool| {
            h_flex()
                .gap_1p5()
                .when(is_it, |line| line.font_weight(gpui::FontWeight::SEMIBOLD))
                .children(
                    color.map(|color| div().flex_none().size(px(9.)).rounded_sm().bg(rgb(color))),
                )
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(div().flex_none().pl_3().child(value))
        };
        let mut lines = Vec::new();
        if is_split {
            let values = one.values.iter().enumerate();
            let mut values: Vec<_> = values.filter(|(_, value)| **value != 0.).collect();
            // The one under the mouse is there in any case.
            values.sort_by_key(|(index, _)| Some(*index) != split);
            let left = values.len().saturating_sub(MOST_VALUES);
            values.truncate(MOST_VALUES);
            values.sort_by_key(|(index, _)| *index);
            for (index, number) in values {
                let color = chart.color_at(data, part, Some(index), ink);
                let name = data.splits.get(index)?.name.clone().into();
                lines.push(line(
                    Some(color),
                    name,
                    value(*number),
                    Some(index) == split,
                ));
            }
            if left > 0 {
                lines.push(line(
                    None,
                    format!("and {left} more").into(),
                    "".into(),
                    false,
                ));
            }
            if chart.adds_up() && chart.kind != ChartKind::Line {
                lines.push(line(None, "Total".into(), value(one.sum()), false));
            }
        } else {
            let sum = one.sum();
            let color = chart.color_at(
                data,
                part,
                (chart.kind == ChartKind::Line).then_some(0),
                ink,
            );
            let name = data.value_name.clone().into();
            lines.push(line(Some(color), name, value(sum), false));
            if chart.kind == ChartKind::Donut {
                let total: f64 = data.parts.iter().map(|part| part.sum().max(0.)).sum();
                let share = if total > 0. { sum.max(0.) / total } else { 0. };
                let share = format!("{:.1}%", share * 100.).into();
                lines.push(line(None, "Share".into(), share, false));
            }
        }
        let tip = v_flex()
            .debug_selector(|| "chart-tip".into())
            .min_w(rems(9.))
            .max_w(rems(20.))
            .px_2()
            .py_1p5()
            .gap_0p5()
            .text_xs()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow_md()
            .child(
                div()
                    .truncate()
                    .text_color(theme.muted_foreground)
                    .child(SharedString::from(one.name.clone())),
            )
            .children(lines);
        let tip = anchored()
            .position(at + point(px(14.), px(14.)))
            .snap_to_window_with_margin(px(8.))
            .child(tip);
        Some(deferred(tip).with_priority(POPUP).into_any_element())
    }

    pub(super) fn click_chart(&mut self, spot: ChartSpot, cx: &mut Context<Self>) {
        let Some(data) = &self.shown.chart else {
            return;
        };
        let (name, rows) = match spot {
            ChartSpot::Legend(index) => {
                let key = data.legend_key(index);
                if let Some((key, is_split)) = key.map(|(key, is_split)| (key.clone(), is_split)) {
                    self.toggle_part(&key, is_split, cx);
                }
                return;
            }
            ChartSpot::Total => (data.value_name.clone(), data.rows.clone()),
            ChartSpot::Part { part, split } => {
                let Some(one) = data.parts.get(part) else {
                    return;
                };
                let split = split.filter(|_| data.splits.iter().any(|one| one.key.is_some()));
                match split.and_then(|split| Some((data.splits.get(split)?, one.rows.get(split)?)))
                {
                    Some((split, rows)) => (
                        format!("{} · {}", one.name, split.name).into(),
                        rows.clone(),
                    ),
                    None => (one.name.clone(), one.rows.concat()),
                }
            }
        };
        self.chart.hover = None;
        self.chart.rows = Some((name.into(), Rc::new(rows)));
        cx.notify();
    }

    /// Hides a group of a chart, or shows it again.
    pub(super) fn toggle_part(
        &self,
        key: &tars_data::GroupKey,
        is_split: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(schema) = self.schema(cx).filter(|_| self.access(cx).views) else {
            return;
        };
        let usual = schema
            .view(self.view)
            .and_then(|view| self.chart_axis(&schema, &view.chart));
        self.change_view(cx, |view| {
            let axis = if is_split {
                &mut view.chart.split
            } else {
                view.chart.by = usual;
                &mut view.chart.by
            };
            if let Some(axis) = axis {
                match axis.hidden.iter().position(|hidden| hidden == key) {
                    Some(index) => {
                        axis.hidden.remove(index);
                    }
                    None => axis.hidden.push(key.clone()),
                }
            }
        });
    }

    fn chart_tools(&self, view: &View, data: &ChartData, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let hidden = |axis: &Option<ChartAxis>| axis.as_ref().map_or(0, |axis| axis.hidden.len());
        let hidden = hidden(&view.chart.by) + hidden(&view.chart.split);
        let can_change = self.access(cx).views;
        let left_out = (data.left_out > 0).then(|| {
            let count = data.left_out;
            let text = format!("{count} more groups don't fit");
            div()
                .text_xs()
                .text_color(muted)
                .child(SharedString::from(text))
        });
        let this = cx.weak_entity();
        let has_parts = view.chart.kind == ChartKind::Number || !data.parts.is_empty();
        h_flex()
            .w_full()
            .min_h(rems(1.8))
            .gap_2()
            .when(hidden > 0 && can_change, |line| {
                line.child(
                    Button::new("show-hidden")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Eye)
                        .label(format!("Show {hidden} hidden"))
                        .debug_selector(|| "show-hidden".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.change_view(cx, |view| {
                                let chart = &mut view.chart;
                                let axes = [&mut chart.by, &mut chart.split];
                                for axis in axes.into_iter().flatten() {
                                    axis.hidden.clear();
                                }
                            });
                        })),
                )
            })
            .children(left_out)
            .child(div().flex_1())
            .when(has_parts, |line| {
                line.child(
                    Button::new("save-chart")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Download)
                        .debug_selector(|| "save-chart".into())
                        .dropdown_menu(move |menu, _, _| {
                            let item =
                                |label: &'static str, run: fn(&mut Self, &mut Context<Self>)| {
                                    PopupMenuItem::new(label)
                                        .on_click(act(&this, move |this, _, cx| run(this, cx)))
                                };
                            menu.item(item("Copy picture", Self::copy_chart))
                                .item(item("Save as PNG", |this, cx| this.save_chart(true, cx)))
                                .item(item("Save as SVG", |this, cx| this.save_chart(false, cx)))
                        }),
                )
            })
            .into_any_element()
    }

    /// The chart as it goes into a file.
    pub(super) fn chart_file(&self, cx: &App) -> Option<String> {
        let schema = self.schema(cx)?;
        let chart = &schema.view(self.view)?.chart;
        let width = self.chart.drawn.as_ref()?.key.width;
        let data = self.shown.chart.as_ref()?;
        Some(chart.draw(data, width, ink(true, cx)).svg)
    }

    fn copy_chart(&mut self, cx: &mut Context<Self>) {
        let Some(svg) = self.chart_file(cx) else {
            return;
        };
        let png = cx.background_spawn(async move { tars_media::chart_png(&svg, FILE_SCALE) });
        cx.spawn(async move |_, cx| match png.await {
            Ok(png) => cx.update(|cx| {
                let image = Image::from_bytes(ImageFormat::Png, png);
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
            }),
            Err(error) => tracing::warn!("could not draw a chart: {error}"),
        })
        .detach();
    }

    fn save_chart(&mut self, is_png: bool, cx: &mut Context<Self>) {
        let Some(svg) = self.chart_file(cx) else {
            return;
        };
        let schema = self.schema(cx);
        let name = schema
            .as_ref()
            .and_then(|schema| Some(schema.view(self.view)?.name.clone()))
            .filter(|name| !name.trim().is_empty());
        let name = name.unwrap_or_else(|| "Chart".into());
        let library = self.library.clone();
        if is_png {
            let make =
                move || tars_media::chart_png(&svg, FILE_SCALE).map_err(std::io::Error::other);
            files::save_new(&library, &format!("{name}.png"), make, cx);
        } else {
            files::save_new(
                &library,
                &format!("{name}.svg"),
                || Ok(svg.into_bytes()),
                cx,
            );
        }
    }

    /// The rows behind the part that was clicked.
    fn chart_rows(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (name, rows) = self.chart.rows.clone()?;
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.accent);
        let count = rows.len();
        let head = h_flex()
            .px_2()
            .py_1()
            .gap_2()
            .border_b_1()
            .border_color(border)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .text_color(muted)
                    .child(SharedString::from(count.to_string())),
            )
            .child(
                Button::new("close-rows")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .debug_selector(|| "close-rows".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.chart.rows = None;
                        cx.notify();
                    })),
            );
        let lines = uniform_list(
            "chart-rows",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let shown = rows.get(range).unwrap_or_default().to_vec();
                shown
                    .into_iter()
                    .map(|page| {
                        let line = h_flex()
                            .id(SharedString::from(format!("behind-{page}")))
                            .h(rems(ROW))
                            .px_2()
                            .cursor_pointer()
                            .hover(move |line| line.bg(hover))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_row(page, this.open_in(cx), window, cx);
                            }));
                        match this.row(page, cx) {
                            Some(values) => {
                                let title = this.title_line(&values, cx);
                                line.debug_selector(|| format!("behind-{}", values.title))
                                    .child(title)
                            }
                            None => line,
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .h(rems(ROW * count.clamp(1, MOST_ROWS) as f32));
        Some(
            v_flex()
                .w_full()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(border)
                .child(head)
                .child(lines)
                .into_any_element(),
        )
    }

    // Settings

    fn change_chart(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Chart)) {
        self.change_view(cx, |view| change(&mut view.chart));
    }

    pub(super) fn chart_settings(
        &self,
        panel: Div,
        schema: &Schema,
        view: &View,
        cx: &mut Context<Self>,
    ) -> Div {
        let chart = &view.chart;
        let is_number = chart.kind == ChartKind::Number;
        let kind = row().child("Kind of chart").child(select(
            "chart-kind",
            &chart.kind,
            labels(ChartKind::ALL, ChartKind::label),
            cx,
            |this: &mut Self, kind, _, cx| this.change_chart(cx, |chart| chart.kind = kind),
        ));
        let mut panel = panel
            .child(kind)
            .child(self.value_setting(schema, chart, cx));
        if is_number {
            return panel;
        }
        let axis = self
            .schema(cx)
            .and_then(|schema| self.chart_axis(&schema, chart));
        let by = axis.as_ref().map(|axis| axis.property);
        panel = panel
            .child(title("What to show", cx))
            .child(self.axis_setting(
                ("chart-by", "chart-by-unit"),
                "For each",
                schema,
                axis.as_ref(),
                axes(schema, None),
                cx,
                |chart, axis| {
                    // Rows can't be split by the same property again.
                    if chart.split.as_ref().map(|one| one.property)
                        == axis.as_ref().map(|one| one.property)
                    {
                        chart.split = None;
                    }
                    chart.by = axis;
                },
            ));
        if chart.kind != ChartKind::Donut {
            let mut splits = axes(schema, by);
            splits.insert(0, ("None".into(), None));
            panel = panel.child(self.axis_setting(
                ("chart-split", "chart-split-unit"),
                "Split by",
                schema,
                chart.split.as_ref(),
                splits,
                cx,
                |chart, axis| chart.split = axis,
            ));
        }
        panel = panel.child(row().child("Order").child(select(
            "chart-sort",
            &chart.sort,
            labels(ChartSort::ALL, ChartSort::label),
            cx,
            |this: &mut Self, sort, _, cx| this.change_chart(cx, |chart| chart.sort = sort),
        )));
        if chart.kind != ChartKind::Donut {
            panel = panel.child(toggle(
                "omit-zero",
                "Leave out empty groups",
                chart.omit_zero,
                cx,
                |this, is_on, cx| this.change_chart(cx, |chart| chart.omit_zero = is_on),
            ));
        }
        if chart.can_run() {
            panel = panel.child(toggle(
                "running",
                "Running total",
                chart.running,
                cx,
                |this, is_on, cx| this.change_chart(cx, |chart| chart.running = is_on),
            ));
        }
        panel = panel.children(self.part_settings(cx));
        self.style_settings(panel, chart, cx)
    }

    /// What the size of a bar means.
    fn value_setting(&self, schema: &Schema, chart: &Chart, cx: &mut Context<Self>) -> Div {
        let mut values = vec![(SharedString::from("Number of rows"), None)];
        values.extend(
            schema
                .live()
                .filter(|one| !totals_of(one).is_empty())
                .map(|property| {
                    let name = SharedString::from(property.name.clone());
                    (name, Some(property.id))
                }),
        );
        let chosen = chart
            .value
            .and_then(|(id, total)| Some((schema.property(id)?, total)));
        let id = chosen.map(|(property, _)| property.id);
        let value = row().child("Value").child(select(
            "chart-value",
            &id,
            values,
            cx,
            |this: &mut Self, id, _, cx| {
                let schema = this.schema(cx);
                let property = id.and_then(|id| schema.as_ref()?.property(id));
                let value = property.and_then(|property| {
                    Some((property.id, totals_of(property).first().copied()?))
                });
                this.change_chart(cx, |chart| chart.value = value);
            },
        ));
        v_flex()
            .gap_1()
            .child(value)
            .children(chosen.map(|(property, total)| {
                let id = property.id;
                row().child("Worked out as").child(select(
                    "chart-total",
                    &total,
                    labels(totals_of(property), Total::label),
                    cx,
                    move |this: &mut Self, total, _, cx| {
                        this.change_chart(cx, |chart| chart.value = Some((id, total)));
                    },
                ))
            }))
    }

    #[expect(clippy::too_many_arguments, reason = "both axes are set the same way")]
    fn axis_setting(
        &self,
        ids: (&'static str, &'static str),
        label: &'static str,
        schema: &Schema,
        axis: Option<&ChartAxis>,
        axes: Vec<(SharedString, Option<ChartAxis>)>,
        cx: &mut Context<Self>,
        set: fn(&mut Chart, Option<ChartAxis>),
    ) -> Div {
        let same = |other: &Option<ChartAxis>| {
            other.as_ref().map(|other| other.property) == axis.map(|axis| axis.property)
        };
        // The choice shows its name even with another unit or hidden groups.
        let chosen = axes.iter().find(|(_, other)| same(other));
        let chosen = chosen.and_then(|(_, axis)| axis.clone());
        let property = axis.and_then(|axis| schema.property(axis.property));
        let units = property.map_or(&[][..], |property| {
            GroupUnit::for_type(property.kind.acts_as())
        });
        let unit = property.zip(axis).filter(|_| units.len() > 1);
        v_flex()
            .gap_1()
            .child(row().child(label).child(select(
                ids.0,
                &chosen,
                axes,
                cx,
                move |this: &mut Self, axis, _, cx| {
                    this.change_chart(cx, |chart| set(chart, axis));
                },
            )))
            .children(unit.map(|(property, axis)| {
                let kind = property.kind.acts_as();
                let units = units.iter().map(|unit| (unit.label(kind).into(), *unit));
                let axis = axis.clone();
                row().child("By").child(select(
                    ids.1,
                    &axis.unit.clone(),
                    units.collect(),
                    cx,
                    move |this: &mut Self, unit, _, cx| {
                        let axis = ChartAxis {
                            unit,
                            hidden: Vec::new(),
                            ..axis.clone()
                        };
                        this.change_chart(cx, |chart| set(chart, Some(axis)));
                    },
                ))
            }))
    }

    /// The groups, to hide some of them.
    fn part_settings(&self, cx: &mut Context<Self>) -> Option<Div> {
        let data = self.shown.chart.as_ref()?;
        let shown = data.parts.iter().map(|part| (&part.key, &part.name, true));
        let hidden = data.hidden.iter().map(|(key, name)| (key, name, false));
        let parts: Vec<_> = hidden.chain(shown).take(MOST_GROUPS).collect();
        if parts.is_empty() {
            return None;
        }
        let lines = parts
            .into_iter()
            .enumerate()
            .map(|(index, (key, name, is_shown))| {
                let key = key.clone();
                h_flex()
                    .px_1()
                    .gap_2()
                    .when(!is_shown, |line| line.opacity(0.6))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(name.clone())),
                    )
                    .child(
                        Button::new(("part", index))
                            .ghost()
                            .xsmall()
                            .icon(if is_shown {
                                IconName::Eye
                            } else {
                                IconName::EyeOff
                            })
                            .debug_selector(|| format!("part-{name}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_part(&key, false, cx);
                            })),
                    )
            });
        let lines: Vec<_> = lines.collect();
        Some(v_flex().child(title("Groups", cx)).children(lines))
    }

    fn style_settings(&self, panel: Div, chart: &Chart, cx: &mut Context<Self>) -> Div {
        let style = &chart.style;
        let mut all = vec![
            (SharedString::from("Automatic"), ChartColors::Auto),
            ("Colourful".into(), ChartColors::Colorful),
        ];
        let single = colors().into_iter();
        all.extend(single.map(|(name, color)| (name, ChartColors::One(color))));
        let mut panel = panel
            .child(title("Style", cx))
            .child(row().child("Colours").child(select(
                "chart-colors",
                &style.colors,
                all,
                cx,
                |this: &mut Self, colors, _, cx| {
                    this.change_chart(cx, |chart| chart.style.colors = colors);
                },
            )))
            .child(row().child("Height").child(select(
                "chart-height",
                &style.height,
                labels(ChartHeight::ALL, ChartHeight::label),
                cx,
                |this: &mut Self, height, _, cx| {
                    this.change_chart(cx, |chart| chart.style.height = height);
                },
            )));
        let has_axes = chart.kind != ChartKind::Donut;
        if has_axes {
            panel = panel
                .child(row().child("Grid lines").child(select(
                    "chart-grid",
                    &style.grid,
                    labels(ChartGrid::ALL, ChartGrid::label),
                    cx,
                    |this: &mut Self, grid, _, cx| {
                        this.change_chart(cx, |chart| chart.style.grid = grid);
                    },
                )))
                .child(toggle(
                    "axis-names",
                    "Names of the axes",
                    style.axis_names,
                    cx,
                    |this, is_on, cx| this.change_chart(cx, |chart| chart.style.axis_names = is_on),
                ));
        }
        panel = panel
            .child(toggle(
                "chart-labels",
                "Values",
                style.labels,
                cx,
                |this, is_on, cx| this.change_chart(cx, |chart| chart.style.labels = is_on),
            ))
            .child(toggle(
                "chart-legend",
                "Names of the colours",
                style.legend,
                cx,
                |this, is_on, cx| this.change_chart(cx, |chart| chart.style.legend = is_on),
            ));
        match chart.kind {
            ChartKind::Line => panel
                .child(toggle(
                    "chart-smooth",
                    "Smooth line",
                    style.smooth,
                    cx,
                    |this, is_on, cx| this.change_chart(cx, |chart| chart.style.smooth = is_on),
                ))
                .child(toggle(
                    "chart-area",
                    "Fill the area",
                    style.area,
                    cx,
                    |this, is_on, cx| this.change_chart(cx, |chart| chart.style.area = is_on),
                )),
            ChartKind::Donut => panel.child(toggle(
                "chart-center",
                "Total in the middle",
                style.center,
                cx,
                |this, is_on, cx| this.change_chart(cx, |chart| chart.style.center = is_on),
            )),
            ChartKind::Bars | ChartKind::SideBars | ChartKind::Number => panel,
        }
    }
}
