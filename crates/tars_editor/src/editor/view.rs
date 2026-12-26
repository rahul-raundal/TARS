//! Draws the page: every block with its marker, background and buttons.

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, Div, Element, ElementId,
    ElementInputHandler, Entity, FontWeight, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, SharedString, Stateful, Style, Window, canvas, div, fill, list, point, prelude::*, px,
    relative, rems, size, svg,
};
use tars_core::{BlockKind, Level, Mark, PageRole, TextKind, Tint, number_label};

use super::{Editor, menu::MenuPlace};
use crate::{
    actions::*,
    element::BlockText,
    layout::{Metrics, Source},
    movement,
};

/// Space above and below the text of each block, in rems.
const BLOCK_GAP: f32 = 0.125;
/// How far inside a block goes, compared with the text size.
const STEP: f32 = 1.6;
/// Room for the line beside a quote, compared with the text size.
const QUOTE_STEP: f32 = 1.;
/// Space between a callout's edge and its content, compared with the text size.
const CALLOUT_PADDING: f32 = 0.7;
/// Space around a callout, compared with the text size.
const CALLOUT_GAP: f32 = 0.25;
/// How far a block's background sticks out beside it.
const BACKGROUND_EDGE: Pixels = px(4.);

/// The size of each kind of text.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sizes {
    pub(super) text: Metrics,
    headings: [Metrics; 3],
}

impl Sizes {
    pub(super) const fn of(&self, kind: &TextKind) -> &Metrics {
        match kind {
            TextKind::Heading(level) | TextKind::ToggleHeading { level, .. } => match level {
                Level::One => &self.headings[0],
                Level::Two => &self.headings[1],
                Level::Three => &self.headings[2],
            },
            TextKind::Paragraph
            | TextKind::Bullet
            | TextKind::Number
            | TextKind::ToDo { .. }
            | TextKind::Toggle { .. }
            | TextKind::Quote
            | TextKind::Callout { .. } => &self.text,
        }
    }
}

/// Where a block is in the column of text.
#[derive(Debug, Clone, Copy)]
struct Insets {
    /// From the column's left edge to the block.
    left: Pixels,
    /// Room for a bullet, checkbox or the like.
    marker: Pixels,
    /// From the text to the column's right edge, without the margin.
    right: Pixels,
}

/// Space above and below a block's text.
struct Spacing {
    /// Outside the block, such as above a heading.
    above: Pixels,
    top: Pixels,
    bottom: Pixels,
}

/// A colour behind a block and everything inside it, or a line beside it.
struct Behind {
    row: usize,
    is_first: bool,
    is_last: bool,
    /// From the row's bottom edge, where a box around this one ends too.
    bottom: Pixels,
}

const fn placeholder(kind: &TextKind) -> &'static str {
    match kind {
        TextKind::Paragraph => "Type / for commands",
        TextKind::Heading(level) => match level {
            Level::One => "Heading 1",
            Level::Two => "Heading 2",
            Level::Three => "Heading 3",
        },
        TextKind::ToggleHeading { level, .. } => match level {
            Level::One => "Toggle heading 1",
            Level::Two => "Toggle heading 2",
            Level::Three => "Toggle heading 3",
        },
        TextKind::Bullet | TextKind::Number => "List",
        TextKind::ToDo { .. } => "To-do",
        TextKind::Toggle { .. } => "Toggle",
        TextKind::Quote => "Quote",
        TextKind::Callout { .. } => "Type something",
    }
}

impl Editor {
    // Sizes

    fn em(&self) -> Pixels {
        self.sizes
            .as_ref()
            .map_or(px(16.), |sizes| sizes.text.font_size)
    }

    pub(super) fn indent_width(&self) -> Pixels {
        self.em() * STEP
    }

    pub(super) fn margin(&self, window: &Window) -> Pixels {
        self.style.margin.to_pixels(window.rem_size())
    }

    fn kind_of(&self, row: usize) -> Option<&TextKind> {
        self.document.blocks()[self.rows[row].block].text_kind()
    }

    fn marker_width(&self, row: usize) -> Pixels {
        match self.kind_of(row) {
            None | Some(TextKind::Paragraph | TextKind::Heading(_)) => px(0.),
            Some(
                TextKind::Bullet
                | TextKind::Number
                | TextKind::ToDo { .. }
                | TextKind::Toggle { .. }
                | TextKind::ToggleHeading { .. },
            ) => self.indent_width(),
            Some(TextKind::Quote) => self.em() * QUOTE_STEP,
            Some(TextKind::Callout { .. }) => self.indent_width() + self.em() * CALLOUT_PADDING,
        }
    }

    /// How much further right the blocks inside this one start.
    fn child_step(&self, row: usize) -> Pixels {
        match self.marker_width(row) {
            Pixels::ZERO => self.indent_width(),
            width => width,
        }
    }

    /// The row and every row that it is inside, outermost first.
    fn chain(&self, row: usize) -> Vec<usize> {
        let mut chain: Vec<_> =
            std::iter::successors(Some(row), |row| self.rows[*row].parent).collect();
        chain.reverse();
        chain
    }

    fn insets(&self, row: usize) -> Insets {
        let mut left = px(0.);
        let mut right = px(0.);
        for around in self.chain(row) {
            if around != row {
                left += self.child_step(around);
            }
            if matches!(self.kind_of(around), Some(TextKind::Callout { .. })) {
                right += self.em() * CALLOUT_PADDING;
            }
        }
        Insets {
            left,
            marker: self.marker_width(row),
            right,
        }
    }

    /// Where each depth starts, without the margin, for a block under `above`.
    pub(super) fn lefts_below(&self, above: Option<usize>) -> Vec<Pixels> {
        let mut lefts = vec![px(0.)];
        for around in above.map(|row| self.chain(row)).unwrap_or_default() {
            let left = lefts.last().copied().unwrap_or_default();
            lefts.push(left + self.child_step(around));
        }
        lefts
    }

    /// The width of a row's text.
    pub(super) fn content_width(&self, row: usize, window: &Window) -> Pixels {
        let page = self.viewport.size.width;
        let column = self
            .style
            .column_width()
            .map_or(page, |width| width.to_pixels(window.rem_size()).min(page));
        let insets = self.insets(row);
        let used = self.margin(window) * 2. + insets.left + insets.marker + insets.right;
        (column - used).max(px(1.))
    }

    /// Whether a point is left or right of a row's block.
    pub(super) fn is_beside(&self, row: usize, x: Pixels, window: &Window) -> bool {
        let margin = self.margin(window);
        self.painted_rows.get(&row).is_some_and(|bounds| {
            x < bounds.left() + margin + self.insets(row).left || x > bounds.right() - margin
        })
    }

    fn is_inside_last(&self, row: usize, around: usize) -> bool {
        self.rows
            .get(row + 1)
            .is_none_or(|next| next.depth <= self.rows[around].depth)
    }

    fn spacing(&self, row: usize, window: &Window) -> (Spacing, Vec<Behind>) {
        let em = self.em();
        let gap = rems(BLOCK_GAP).to_pixels(window.rem_size());
        let is_callout = |row| matches!(self.kind_of(row), Some(TextKind::Callout { .. }));

        let mut bottom = px(0.);
        let mut behind = Vec::new();
        for around in self.chain(row) {
            let is_last = self.is_inside_last(row, around);
            if is_last && is_callout(around) {
                bottom += em * CALLOUT_GAP;
            }
            behind.push(Behind {
                row: around,
                is_first: around == row,
                is_last,
                bottom,
            });
            if is_last && is_callout(around) {
                bottom += em * CALLOUT_PADDING;
            }
        }
        let above = match self.kind_of(row) {
            // The title is above the first row, with its own space.
            _ if row == 0 => px(0.),
            Some(TextKind::Heading(level) | TextKind::ToggleHeading { level, .. }) => match level {
                Level::One => em * 1.4,
                Level::Two => em * 1.1,
                Level::Three => em * 0.8,
            },
            Some(TextKind::Callout { .. }) => em * CALLOUT_GAP,
            _ => px(0.),
        };
        let top = if is_callout(row) {
            gap + em * CALLOUT_PADDING
        } else {
            gap
        };
        let spacing = Spacing {
            above,
            top,
            bottom: bottom + gap,
        };
        (spacing, behind)
    }

    fn update_sizes(&mut self, window: &Window) {
        let mut font = window.text_style().font();
        if let Some(family) = &self.style.font {
            font.family = family.clone();
        }
        let text_size = self.style.text_size.to_pixels(window.rem_size());
        let text = Metrics {
            font: font.clone(),
            font_size: text_size,
            line_height: window.pixel_snap(text_size * self.style.line_height),
        };
        font.weight = FontWeight::SEMIBOLD;
        let headings = [1.875, 1.5, 1.25].map(|scale| Metrics {
            font: font.clone(),
            font_size: text_size * scale,
            line_height: window.pixel_snap(text_size * scale * 1.3),
        });
        let sizes = Sizes { text, headings };
        if self.sizes.as_ref() != Some(&sizes) {
            self.sizes = Some(sizes);
            // Every block may have a new height.
            self.list.remeasure();
            self.estimate_heights();
        }
    }

    // Blocks

    /// Grey text for an empty block, if it should have any.
    fn placeholder(&self, block: usize) -> Option<Source> {
        let kind = self.document.blocks()[block].text_kind()?;
        if self.document.len_of(block) > 0 {
            return None;
        }
        let text: SharedString = if self.document.is_blank() {
            self.placeholder.clone()
        } else if *kind == TextKind::Paragraph {
            // Only where the user is typing, or every empty line would have it.
            let is_here = self.can_edit()
                && self.chosen.is_none()
                && self.selection == tars_core::Selection::cursor(self.selection.head)
                && self.selection.head.block == block;
            if !is_here {
                return None;
            }
            placeholder(kind).into()
        } else {
            placeholder(kind).into()
        };
        let metrics = self.sizes.as_ref()?.of(kind);
        Some(Source::placeholder(text, &self.style, metrics))
    }

    fn render_row(&self, row: usize, window: &Window, cx: &Context<Self>) -> AnyElement {
        let Some(shown) = self.rows.get(row) else {
            return div().into_any_element();
        };
        let block = &self.document.blocks()[shown.block];
        let margin = self.margin(window);
        let insets = self.insets(row);
        let (spacing, behind) = self.spacing(row, window);
        let left = margin + insets.left;
        let content = match &block.kind {
            BlockKind::Text { .. } => self
                .placeholder(shown.block)
                .or_else(|| self.source(shown.block))
                .map(|source| BlockText::new(cx.entity(), shown.block, source).into_any_element()),
            BlockKind::Divider => Some(
                div()
                    .h(self.em())
                    .flex()
                    .items_center()
                    .child(div().w_full().h(px(1.)).bg(self.style.border))
                    .into_any_element(),
            ),
            BlockKind::Page { title, role, .. } => Some(self.render_page(title, *role)),
            BlockKind::Unknown { .. } => Some(
                div()
                    .text_size(self.style.text_size * 0.85)
                    .text_color(self.style.muted)
                    .child("This part needs a newer version of Tars.")
                    .into_any_element(),
            ),
        };
        let line_height = self
            .sizes
            .as_ref()
            .map_or(px(0.), |sizes| match &block.kind {
                BlockKind::Text { kind, .. } => sizes.of(kind).line_height,
                BlockKind::Page { .. } => sizes.text.line_height,
                BlockKind::Divider | BlockKind::Unknown { .. } => self.em(),
            });
        let beside = |x: Pixels, width: Pixels| {
            div()
                .absolute()
                .left(x)
                .top(spacing.above + spacing.top)
                .w(width)
                .h(line_height)
                .flex()
                .items_center()
        };
        let editor = cx.entity();
        let column = div()
            .relative()
            .w_full()
            .min_w_0()
            .when_some(self.style.column_width(), |column, width| {
                column.max_w(width)
            })
            .pt(spacing.above + spacing.top)
            .pb(spacing.bottom)
            .pl(left + insets.marker)
            .pr(margin + insets.right)
            .when(self.is_moving(shown.block), |column| column.opacity(0.4))
            .children(
                behind
                    .iter()
                    .filter_map(|behind| self.render_behind(behind, &spacing, margin)),
            )
            .child(remember_place(editor, row))
            .children(self.render_marker(row, beside(left, insets.marker), cx))
            .children(content)
            .when(self.is_chosen(row), |column| {
                column.child(
                    div()
                        .absolute()
                        .left(left - BACKGROUND_EDGE)
                        .right(margin - BACKGROUND_EDGE)
                        .top(spacing.above)
                        .bottom_0()
                        .bg(self.style.selection),
                )
            })
            .when(self.hovered == Some(row) && !self.is_dragging(), |column| {
                let width = margin.min(px(44.));
                let buttons = beside(left - width - BACKGROUND_EDGE, width);
                column.child(self.render_buttons(row, buttons, cx))
            });
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(column)
            .into_any_element()
    }

    /// Another page, as a line that opens it.
    fn render_page(&self, title: &std::sync::Arc<str>, role: PageRole) -> AnyElement {
        let em = self.em();
        let arrow = (role == PageRole::Link).then(|| {
            div().absolute().right(-em * 0.15).bottom(-em * 0.1).child(
                svg()
                    .path("icons/arrow-up-right.svg")
                    .size(em * 0.7)
                    .text_color(self.style.text),
            )
        });
        div()
            .flex()
            .items_center()
            .gap(em * 0.4)
            .text_size(em)
            .rounded(px(3.))
            .cursor_pointer()
            .hover(|line| line.bg(self.style.hover))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        svg()
                            .path("icons/file-text.svg")
                            .size(em * 1.15)
                            .text_color(self.style.muted),
                    )
                    .children(arrow),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .border_b_1()
                    .border_color(self.style.border)
                    .child(SharedString::from(title.clone())),
            )
            .into_any_element()
    }

    fn render_behind(&self, behind: &Behind, spacing: &Spacing, margin: Pixels) -> Option<Div> {
        let block = &self.document.blocks()[self.rows[behind.row].block];
        let insets = self.insets(behind.row);
        let left = margin + insets.left;
        let is_quote = block.text_kind() == Some(&TextKind::Quote);
        let is_callout = matches!(block.text_kind(), Some(TextKind::Callout { .. }));
        let color = match block.tint {
            Some(Tint::Background(color)) => Some(self.style.background_tint(color)),
            Some(Tint::Text(_)) | None => is_callout.then_some(self.style.code_background),
        };
        if color.is_none() && !is_quote {
            return None;
        }
        let edge = if is_callout { px(0.) } else { BACKGROUND_EDGE };
        // A callout's own padding is inside its box.
        let right = if is_callout {
            insets.right - self.em() * CALLOUT_PADDING
        } else {
            insets.right
        };
        let round = if is_callout { px(6.) } else { px(3.) };
        let area = div()
            .absolute()
            .left(left - edge)
            .right(margin + right - edge)
            .top(if behind.is_first {
                spacing.above
            } else {
                px(0.)
            })
            .bottom(behind.bottom)
            .when_some(color, Div::bg)
            .when(behind.is_first, |area| area.rounded_t(round))
            .when(behind.is_last, |area| area.rounded_b(round))
            .when(is_quote, |area| {
                area.child(
                    div()
                        .absolute()
                        .left(edge)
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(self.text_color(block.tint)),
                )
            });
        Some(area)
    }

    const fn text_color(&self, tint: Option<Tint>) -> Hsla {
        match tint {
            Some(Tint::Text(color)) => self.style.text_tint(color),
            Some(Tint::Background(_)) | None => self.style.text,
        }
    }

    fn render_marker(&self, row: usize, place: Div, cx: &Context<Self>) -> Option<AnyElement> {
        let shown = &self.rows[row];
        let block = shown.block;
        let color = self.text_color(self.document.blocks()[block].tint);
        let em = self.em();
        let id = |name: &'static str| ElementId::NamedInteger(name.into(), row as u64);
        let place = place.text_size(em).text_color(color);
        let marker = match self.kind_of(row)? {
            TextKind::Paragraph | TextKind::Heading(_) | TextKind::Quote => return None,
            TextKind::Bullet => {
                let shape = div().size(em * 0.36);
                let shape = match shown.list_level % 3 {
                    0 => shape.rounded_full().bg(color),
                    1 => shape.rounded_full().border_1().border_color(color),
                    _ => shape.bg(color),
                };
                place.child(div().w(em).flex().justify_center().child(shape))
            }
            TextKind::Number => {
                // Long numbers grow to the left, into the margin.
                let label = number_label(shown.number, shown.list_level);
                place
                    .justify_end()
                    .pr(em * 0.4)
                    .child(div().flex_none().whitespace_nowrap().child(label))
            }
            TextKind::ToDo { checked } => {
                let checked = *checked;
                let style = &self.style;
                let square = div()
                    .id(id("check"))
                    .size(em)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(3.))
                    .border_1()
                    .cursor_pointer()
                    .map(|square| {
                        if checked {
                            square.bg(style.accent).border_color(style.accent).child(
                                svg()
                                    .path("icons/check.svg")
                                    .size(em * 0.8)
                                    .text_color(style.accent_text),
                            )
                        } else {
                            square.border_color(style.muted)
                        }
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.set_checked(&[block], !checked, window, cx);
                        }),
                    );
                place.child(square)
            }
            TextKind::Toggle { open } | TextKind::ToggleHeading { open, .. } => {
                let open = *open;
                let icon = if open {
                    "icons/chevron-down.svg"
                } else {
                    "icons/chevron-right.svg"
                };
                place.child(
                    div()
                        .id(id("fold"))
                        .size(em * 1.25)
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.))
                        .cursor_pointer()
                        .hover(|button| button.bg(self.style.hover))
                        .child(svg().path(icon).size(em).text_color(color))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.set_open(block, !open, cx);
                            }),
                        ),
                )
            }
            TextKind::Callout { icon } => {
                let block_id = shown.id;
                place.pl(em * CALLOUT_PADDING).child(
                    div()
                        .id(id("icon"))
                        .rounded(px(3.))
                        .cursor_pointer()
                        .hover(|button| button.bg(self.style.hover))
                        .child(SharedString::from(icon.clone()))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.focus(window, cx);
                                this.open_icons(block_id, cx);
                            }),
                        ),
                )
            }
        };
        Some(marker.into_any_element())
    }

    /// The buttons beside the row under the pointer.
    fn render_buttons(&self, row: usize, place: Div, cx: &Context<Self>) -> Div {
        let block = self.rows[row].block;
        let button = |id: &'static str, icon: &'static str| {
            div()
                .id(id)
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.))
                .hover(|button| button.bg(self.style.hover))
                .child(svg().path(icon).size(px(16.)).text_color(self.style.muted))
        };
        place
            .justify_end()
            .child(
                button("add-block", "icons/plus.svg")
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            this.add_block(block, event.modifiers.alt, window, cx);
                        }),
                    ),
            )
            .child(
                button("handle", "icons/grip-vertical.svg")
                    .cursor(CursorStyle::OpenHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event, window, cx| {
                            this.handle_down(row, event, window, cx);
                        }),
                    ),
            )
    }

    // The page

    /// Runs once a frame, before the blocks are drawn.
    fn start_frame(&mut self, bounds: Bounds<Pixels>) {
        self.viewport = bounds;
        self.forget_places();
        // The list forgets its height estimates when its width changes.
        if self.estimated_width != bounds.size.width {
            self.estimated_width = bounds.size.width;
            self.estimate_heights();
        }
    }

    /// Text input and mouse tracking for the whole page. It covers the page even
    /// when the cursor's block is scrolled away, so typing always works.
    fn input_area(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let editor = cx.entity();
        let measured = editor.clone();
        let focus = self.focus.clone();
        canvas(
            move |bounds, _, cx| {
                measured.update(cx, |editor, _| editor.start_frame(bounds));
            },
            move |bounds, (), window, cx| {
                // Rows that scrolled away while being placed are forgotten.
                editor.update(cx, |editor, _| editor.forget_places());
                window.handle_input(&focus, ElementInputHandler::new(bounds, editor.clone()), cx);
                // Selecting continues when the pointer leaves the page.
                window.on_mouse_event({
                    let editor = editor.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble {
                            editor.update(cx, |editor, cx| editor.mouse_move(event, window, cx));
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        let alt = event.modifiers.alt;
                        editor.update(cx, |editor, cx| editor.mouse_up(alt, window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The line that shows where dragged blocks will go.
    fn render_guide_line(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let editor = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, cx| {
                let editor = editor.read(cx);
                if let Some(line) = editor.guide_line() {
                    window.paint_quad(fill(line, editor.style.accent.opacity(0.7)));
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Where a menu goes, in the window. `None` if that part is not drawn.
    fn place_of_menu(&self, place: MenuPlace) -> Option<Bounds<Pixels>> {
        match place {
            MenuPlace::Text(position) => {
                let painted = self.painted.get(&position.block)?;
                let spot = crate::layout::Spot {
                    offset: position.offset,
                    at_row_end: false,
                };
                let origin = painted.bounds.origin + painted.layout.point_of(spot);
                Some(Bounds::new(
                    origin,
                    size(px(1.), painted.layout.line_height()),
                ))
            }
            MenuPlace::Selection => {
                let range = self.selection.range();
                self.painted
                    .range(range.start.block..=range.end.block)
                    .next()?;
                Some(self.bounds_of(&range))
            }
            MenuPlace::Row(id) => {
                let row = self.rows.iter().position(|row| row.id == id)?;
                let bounds = self.painted_rows.get(&row)?;
                let left = px(48.) + self.insets(row).left;
                Some(Bounds::new(
                    bounds.origin + point(left, px(0.)),
                    size(px(1.), bounds.size.height.min(px(40.))),
                ))
            }
        }
    }
}

/// Tells the editor where a row was drawn.
fn remember_place(editor: Entity<Editor>, row: usize) -> impl IntoElement {
    let painted = editor.clone();
    canvas(
        move |bounds, _, cx| {
            editor.update(cx, |editor, _| editor.painted_rows.insert(row, bounds));
        },
        move |bounds, (), _, cx| {
            painted.update(cx, |editor, _| editor.painted_rows.insert(row, bounds));
        },
    )
    .absolute()
    .inset_0()
}

/// Something drawn over the page, beside the text it belongs to.
pub(super) struct Popup {
    editor: Entity<Editor>,
    place: MenuPlace,
    prefers_above: bool,
    content: Option<AnyElement>,
}

impl Popup {
    pub(super) fn new(
        editor: Entity<Editor>,
        place: MenuPlace,
        prefers_above: bool,
        content: impl IntoElement,
    ) -> Self {
        Self {
            editor,
            place,
            prefers_above,
            content: Some(content.into_any_element()),
        }
    }
}

/// Puts a box under or over `beside`, whichever fits, inside the window.
fn fit(
    beside: Bounds<Pixels>,
    content: gpui::Size<Pixels>,
    window: gpui::Size<Pixels>,
    prefers_above: bool,
) -> Point<Pixels> {
    const GAP: Pixels = px(6.);
    let above = beside.top() - GAP - content.height;
    let below = beside.bottom() + GAP;
    let lowest = window.height - GAP - content.height;
    let y = match (above >= GAP, below <= lowest) {
        (true, false) => above,
        (true, true) if prefers_above => above,
        (_, true) => below,
        (false, false) => lowest.max(px(0.)),
    };
    let rightmost = (window.width - GAP - content.width).max(GAP);
    point(beside.left().clamp(GAP, rightmost), y)
}

impl Element for Popup {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: gpui::Position::Absolute,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(beside) = self.editor.read(cx).place_of_menu(self.place) else {
            return;
        };
        let Some(mut content) = self.content.take() else {
            return;
        };
        let available = window.viewport_size();
        let content_size = content.layout_as_root(available.map(Into::into), window, cx);
        let origin = fit(beside, content_size, available, self.prefers_above);
        window.defer_draw(content, origin, 1, None);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.update_sizes(window);
        let cursor = if self.guide_line().is_some() {
            CursorStyle::ClosedHand
        } else if self.pointer_on_link {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        let page = div()
            .id("editor")
            .relative()
            .size_full()
            .key_context(self.key_context())
            .track_focus(&self.focus)
            .cursor(cursor)
            .line_height(relative(self.style.line_height))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down));
        add_actions(page, cx)
            .child(self.input_area(cx))
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, row, window, cx| this.render_row(row, window, cx)),
                )
                .size_full(),
            )
            .child(self.render_guide_line(cx))
            .children(self.render_menu(cx))
            .children(self.render_toolbar(window, cx))
    }
}

fn add_actions(page: Stateful<Div>, cx: &Context<Editor>) -> Stateful<Div> {
    /// Adds a move and its selecting version, and how many rows it goes when
    /// whole blocks are selected.
    macro_rules! moves {
        ($page:expr, $($move:ident, $select:ident, $rows:expr => |$this:ident, $extend:ident, $window:ident, $cx:ident| $body:expr;)*) => {
            $page$(
                .on_action(cx.listener(|$this: &mut Editor, _: &$move, $window, $cx| {
                    if $this.chosen.is_some() {
                        return $this.move_chosen($rows, false, $cx);
                    }
                    let $extend = false;
                    $body
                }))
                .on_action(cx.listener(|$this: &mut Editor, _: &$select, $window, $cx| {
                    if $this.chosen.is_some() {
                        return $this.move_chosen($rows, true, $cx);
                    }
                    let $extend = true;
                    $body
                }))
            )*
        };
    }
    /// Adds shortcuts that turn a mark on or off.
    macro_rules! marks {
        ($page:expr, $($action:ident => $mark:ident;)*) => {
            $page$(.on_action(cx.listener(|this: &mut Editor, _: &$action, window, cx| {
                this.toggle(Mark::$mark, window, cx);
            })))*
        };
    }

    let page = moves!(page,
        MoveLeft, SelectLeft, 0 => |this, extend, window, cx| {
            // Without Shift, the first press only drops the selection.
            if extend || this.selection.is_cursor() {
                this.step(extend, window, cx, movement::left);
            } else {
                this.move_to((this.selection.range().start, false), false, window, cx);
            }
        };
        MoveRight, SelectRight, 0 => |this, extend, window, cx| {
            if extend || this.selection.is_cursor() {
                this.step(extend, window, cx, movement::right);
            } else {
                this.move_to((this.selection.range().end, false), false, window, cx);
            }
        };
        MoveWordLeft, SelectWordLeft, 0 => |this, extend, window, cx| {
            this.step(extend, window, cx, movement::word_left);
        };
        MoveWordRight, SelectWordRight, 0 => |this, extend, window, cx| {
            this.step(extend, window, cx, movement::word_right);
        };
        MoveUp, SelectUp, -1 => |this, extend, window, cx| {
            this.move_rows(-1, extend, window, cx);
        };
        MoveDown, SelectDown, 1 => |this, extend, window, cx| {
            this.move_rows(1, extend, window, cx);
        };
        MovePageUp, SelectPageUp, -10 => |this, extend, window, cx| {
            this.move_pages(-1, extend, window, cx);
        };
        MovePageDown, SelectPageDown, 10 => |this, extend, window, cx| {
            this.move_pages(1, extend, window, cx);
        };
        MoveToRowStart, SelectToRowStart, 0 => |this, extend, window, cx| {
            this.move_to_row_edge(false, extend, window, cx);
        };
        MoveToRowEnd, SelectToRowEnd, 0 => |this, extend, window, cx| {
            this.move_to_row_edge(true, extend, window, cx);
        };
        MoveToPageStart, SelectToPageStart, isize::MIN => |this, extend, window, cx| {
            this.move_to((this.page_start(), false), extend, window, cx);
        };
        MoveToPageEnd, SelectToPageEnd, isize::MAX => |this, extend, window, cx| {
            this.move_to((this.page_end(), false), extend, window, cx);
        };
    );
    let page = marks!(page,
        ToggleBold => Bold;
        ToggleItalic => Italic;
        ToggleUnderline => Underline;
        ToggleStrikethrough => Strikethrough;
        ToggleCode => Code;
    );
    /// Adds shortcuts that turn blocks into another kind.
    macro_rules! kinds {
        ($page:expr, $($action:ident => $kind:expr;)*) => {
            $page$(.on_action(cx.listener(|this: &mut Editor, _: &$action, window, cx| {
                this.turn_into(&$kind, window, cx);
            })))*
        };
    }
    let page = kinds!(page,
        TurnIntoText => TextKind::Paragraph;
        TurnIntoHeading1 => TextKind::Heading(Level::One);
        TurnIntoHeading2 => TextKind::Heading(Level::Two);
        TurnIntoHeading3 => TextKind::Heading(Level::Three);
        TurnIntoToDo => TextKind::ToDo { checked: false };
        TurnIntoBullet => TextKind::Bullet;
        TurnIntoNumber => TextKind::Number;
        TurnIntoToggle => TextKind::Toggle { open: true };
    );
    page.on_action(cx.listener(Editor::escape))
        .on_action(cx.listener(Editor::turn_into_page))
        .on_action(cx.listener(Editor::indent))
        .on_action(cx.listener(Editor::outdent))
        .on_action(cx.listener(Editor::activate))
        .on_action(cx.listener(Editor::duplicate))
        .on_action(cx.listener(Editor::toggle_all))
        .on_action(cx.listener(Editor::repeat_color))
        .on_action(cx.listener(|this, _: &MoveBlockUp, window, cx| {
            this.move_blocks_by_one(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &MoveBlockDown, window, cx| {
            this.move_blocks_by_one(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &OpenActions, _, cx| this.open_actions(cx)))
        .on_action(cx.listener(|this, _: &MenuUp, _, cx| this.move_in_menu(0, -1, cx)))
        .on_action(cx.listener(|this, _: &MenuDown, _, cx| this.move_in_menu(0, 1, cx)))
        .on_action(cx.listener(|this, _: &MenuLeft, _, cx| this.move_in_menu(-1, 0, cx)))
        .on_action(cx.listener(|this, _: &MenuRight, _, cx| this.move_in_menu(1, 0, cx)))
        .on_action(cx.listener(|this, _: &MenuPick, window, cx| this.pick_in_menu(window, cx)))
        .on_action(cx.listener(|this, _: &MenuClose, _, cx| this.close_menu(cx)))
        .on_action(cx.listener(Editor::select_all))
        .on_action(cx.listener(|this, _: &DeleteBack, window, cx| {
            this.delete(window, cx, false, movement::backspace);
        }))
        .on_action(cx.listener(|this, _: &DeleteForward, window, cx| {
            this.delete(window, cx, true, movement::right);
        }))
        .on_action(cx.listener(|this, _: &DeleteWordBack, window, cx| {
            this.delete(window, cx, false, movement::word_left);
        }))
        .on_action(cx.listener(|this, _: &DeleteWordForward, window, cx| {
            this.delete(window, cx, true, movement::word_right);
        }))
        .on_action(cx.listener(Editor::new_block))
        .on_action(cx.listener(Editor::new_line))
        .on_action(cx.listener(Editor::copy))
        .on_action(cx.listener(Editor::cut))
        .on_action(cx.listener(Editor::paste))
        .on_action(cx.listener(Editor::paste_plain))
        .on_action(cx.listener(Editor::undo))
        .on_action(cx.listener(Editor::redo))
        .on_action(cx.listener(Editor::edit_link))
}
