//! Draws the page: every block with its marker, background and buttons.

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, DispatchPhase, Div, Element, ElementId,
    ElementInputHandler, Entity, ExternalPaths, FontWeight, GlobalElementId, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Role, SharedString, Stateful, Style, Toggled, Window, canvas, div,
    fill, list, point, prelude::*, px, relative, rems, size, svg,
};
use tars_core::{BlockKind, Level, Mark, PageId, PageRole, TextKind, Tint, number_label};

use super::{
    Editor,
    menu::MenuPlace,
    places::{CALLOUT_PADDING, CODE_HEADER, CODE_PADDING, COLUMN_GAP},
};
use crate::{
    actions::*,
    element::BlockText,
    layout::{Metrics, Source},
    movement,
};

/// Space above and below the text of each block, in rems.
const BLOCK_GAP: f32 = 0.125;
/// Space around a callout, compared with the text size.
const CALLOUT_GAP: f32 = 0.25;
/// How far a block's background sticks out beside it.
const BACKGROUND_EDGE: Pixels = px(4.);

/// The size of each kind of text.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Sizes {
    pub(super) text: Metrics,
    pub(super) code: Metrics,
    caption: Metrics,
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
            TextKind::Code { .. } => &self.code,
            TextKind::Caption => &self.caption,
            TextKind::Paragraph
            | TextKind::Bullet
            | TextKind::Number
            | TextKind::ToDo { .. }
            | TextKind::Toggle { .. }
            | TextKind::Quote
            | TextKind::Callout { .. }
            | TextKind::Cell(_) => &self.text,
        }
    }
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
        TextKind::Code { .. } => "Type or paste code",
        TextKind::Caption => "Write a caption",
        TextKind::Cell(_) => "",
    }
}

impl Editor {
    // Sizes

    fn is_inside_last(&self, row: usize, around: usize) -> bool {
        self.rows
            .get(self.row_after(row))
            .is_none_or(|next| next.depth <= self.rows[around].depth)
    }

    fn spacing(&self, row: usize, window: &Window) -> (Spacing, Vec<Behind>) {
        let em = self.em();
        let gap = rems(BLOCK_GAP).to_pixels(window.rem_size());
        let is_callout = |row| self.is_callout(row);
        let is_first = row == 0
            || self
                .frame_of(row)
                .is_some_and(|frame| self.rows_in(Some(frame)).next() == Some(row));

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
            // The title, or the top of a column, has its own space.
            _ if is_first => px(0.),
            Some(TextKind::Heading(level) | TextKind::ToggleHeading { level, .. }) => match level {
                Level::One => em * 1.4,
                Level::Two => em * 1.1,
                Level::Three => em * 0.8,
            },
            Some(TextKind::Callout { .. } | TextKind::Code { .. }) => em * CALLOUT_GAP,
            _ => px(0.),
        };
        let mut top = gap;
        if is_callout(row) {
            top += em * CALLOUT_PADDING;
        }
        if matches!(self.kind_of(row), Some(TextKind::Code { .. })) {
            top += em * (CODE_PADDING + CODE_HEADER);
            bottom += em * CODE_PADDING;
        }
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
        if let Some(family) = &self.style.heading_font {
            font.family = family.clone();
        }
        let headings = [1.875, 1.5, 1.25].map(|scale| Metrics {
            font: font.clone(),
            font_size: text_size * scale,
            line_height: window.pixel_snap(text_size * scale * 1.3),
        });
        let code_size = text_size * 0.875;
        let code = Metrics {
            font: gpui::font(self.style.code_font.clone()),
            font_size: code_size,
            line_height: window.pixel_snap(code_size * 1.5),
        };
        let caption = Metrics {
            font: text.font.clone(),
            font_size: code_size,
            line_height: window.pixel_snap(code_size * 1.4),
        };
        let sizes = Sizes {
            text,
            code,
            caption,
            headings,
        };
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
        if kind.is_part() && *kind != TextKind::Caption {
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

    /// Draws one item of the page's list.
    fn render_item(
        &mut self,
        item: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(first) = self.items.get(item).copied() else {
            return div().into_any_element();
        };
        for row in first..self.row_after(first) {
            self.prepare_drawing(row, window, cx);
            self.prepare_player(row, cx);
            self.prepare_emoji(row, window, cx);
            self.prepare_spelling(row, cx);
        }
        div()
            .w_full()
            .flex()
            .justify_center()
            .child(
                self.render_row(first, window, cx)
                    .when_some(self.style.column_width(), |column, width| {
                        column.max_w(width)
                    }),
            )
            .into_any_element()
    }

    /// Draws a block with its marker and buttons, as wide as its frame. On the
    /// page itself, that includes the margins.
    pub(super) fn render_row(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = &self.rows[row];
        let block = &self.document.blocks()[shown.block];
        let in_column = self.frame_of(row).is_some();
        let margin = if in_column {
            px(0.)
        } else {
            self.margin(window)
        };
        // Buttons beside the block are drawn in this space.
        let gutter = if in_column { COLUMN_GAP } else { margin };
        let insets = self.insets(row);
        let (spacing, behind) = self.spacing(row, window);
        let left = margin + insets.left;
        let is_code = matches!(self.kind_of(row), Some(TextKind::Code { .. }));
        let content = match &block.kind {
            BlockKind::Text { kind, .. } => match kind {
                TextKind::Code { .. } => Some(self.render_code(row, window, cx)),
                TextKind::Caption => Some(self.render_caption(row, window, cx)),
                _ => self.render_text(shown.block, window, cx),
            },
            BlockKind::Divider => Some(
                div()
                    .h(self.em())
                    .flex()
                    .items_center()
                    .child(div().w_full().h(px(1.)).bg(self.style.border))
                    .into_any_element(),
            ),
            BlockKind::Page { page, title, role } => {
                let whole = (*role == PageRole::Inline)
                    .then(|| self.render_inline(*page, window, cx))
                    .flatten();
                Some(whole.unwrap_or_else(|| self.render_page(*page, title, *role, cx)))
            }
            BlockKind::Columns => Some(self.render_columns(row, window, cx)),
            BlockKind::Table(table) => Some(self.render_table(row, table, window, cx)),
            BlockKind::Synced { sync, role } => Some(self.render_synced(row, *sync, *role, cx)),
            BlockKind::Contents => Some(self.render_contents(row, cx)),
            BlockKind::Breadcrumb => Some(self.render_breadcrumb(row, cx)),
            BlockKind::Media(media) => Some(self.render_media(row, media, window, cx)),
            BlockKind::Bookmark(bookmark) => Some(self.render_bookmark(row, bookmark, window, cx)),
            BlockKind::Embed(embed) => Some(self.render_embed(row, embed, window, cx)),
            BlockKind::Equation(source) => Some(self.render_equation(row, source, window, cx)),
            BlockKind::Button(steps) => Some(self.render_button(row, steps, cx)),
            // Their table or columns draw these.
            BlockKind::Column { .. } | BlockKind::Row => None,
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
                BlockKind::Page { .. }
                | BlockKind::Contents
                | BlockKind::Breadcrumb
                | BlockKind::Media(_)
                | BlockKind::Table(_)
                | BlockKind::Bookmark(_)
                | BlockKind::Embed(_)
                | BlockKind::Equation(_)
                | BlockKind::Button(_) => sizes.text.line_height,
                BlockKind::Divider
                | BlockKind::Columns
                | BlockKind::Column { .. }
                | BlockKind::Row
                | BlockKind::Synced { .. }
                | BlockKind::Unknown { .. } => self.em(),
            });
        let beside = |x: Pixels, width: Pixels| {
            div()
                .absolute()
                .left(x)
                .top(spacing.above + if is_code { px(4.) } else { spacing.top })
                .w(width)
                .h(line_height)
                .flex()
                .items_center()
        };
        let editor = cx.entity();
        let marker = self.render_marker(row, beside(left, insets.marker), cx);
        let hovered = self
            .hovered
            .filter(|row| *row < self.rows.len())
            .map(|row| self.unit_row(row));
        let has_buttons = hovered == Some(row)
            && self.can_edit()
            && !self.is_dragging()
            && !matches!(block.kind, BlockKind::Columns | BlockKind::Synced { .. })
            && !matches!(self.kind_of(row), Some(TextKind::Caption));
        div()
            .relative()
            .w_full()
            .min_w_0()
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
            .child(remember_place(editor, row, gutter - margin))
            .children(marker)
            .children(content)
            .children(self.render_comments(block.id, cx))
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
            .when(has_buttons, |column| {
                let width = gutter.min(px(44.));
                let buttons = beside(left - width - BACKGROUND_EDGE, width);
                column.child(self.render_buttons(row, buttons, cx))
            })
    }

    /// Whether the pointer is on a block that is not text.
    fn is_over_card(&self) -> bool {
        self.hovered
            .filter(|row| *row < self.rows.len())
            .is_some_and(|row| {
                matches!(
                    self.block_of(row).kind,
                    BlockKind::Media(_)
                        | BlockKind::Bookmark(_)
                        | BlockKind::Embed(_)
                        | BlockKind::Equation(_)
                        | BlockKind::Button(_)
                )
            })
    }

    /// The text of a block, or what to type there while it is empty.
    pub(super) fn render_text(
        &self,
        block: usize,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let source = self
            .placeholder(block)
            .or_else(|| self.source(block, window))?;
        Some(BlockText::new(cx.entity(), block, source).into_any_element())
    }

    /// A database that is shown whole. It handles its own mouse and keys.
    fn render_inline(
        &self,
        page: PageId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.host.clone()?.inline_view(page, window, cx)?;
        let inside = div()
            .id("inline-view")
            .w_full()
            .cursor(CursorStyle::Arrow)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(view);
        Some(inside.into_any_element())
    }

    /// Another page, as a line that opens it.
    fn render_page(
        &self,
        page: PageId,
        title: &std::sync::Arc<str>,
        role: PageRole,
        cx: &App,
    ) -> AnyElement {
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
                    .child(self.render_page_icon(page, em * 1.15, cx))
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
        let is_code = matches!(block.text_kind(), Some(TextKind::Code { .. }));
        let is_callout = is_code || matches!(block.text_kind(), Some(TextKind::Callout { .. }));
        // A caption is below the box around its code.
        if is_code && !behind.is_first {
            return None;
        }
        let is_synced =
            matches!(block.kind, BlockKind::Synced { .. }) && self.shows_sync(behind.row);
        let color = match block.tint {
            Some(Tint::Background(color)) => Some(self.style.background_tint(color)),
            Some(Tint::Text(_)) | None => is_callout.then_some(self.style.code_background),
        };
        if color.is_none() && !is_quote && !is_synced {
            return None;
        }
        let edge = if is_callout { px(0.) } else { BACKGROUND_EDGE };
        // A callout's own padding is inside its box.
        let right = if is_callout {
            insets.right
                - self.em()
                    * if is_code {
                        CODE_PADDING
                    } else {
                        CALLOUT_PADDING
                    }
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
            .bottom(if is_code { px(0.) } else { behind.bottom })
            .when_some(color, Div::bg)
            .when(is_synced, |area| {
                area.border_color(self.style.synced)
                    .border_l_1()
                    .border_r_1()
                    .when(behind.is_first, Div::border_t_1)
                    .when(behind.is_last, Div::border_b_1)
            })
            .when(behind.is_first, |area| area.rounded_t(round))
            .when(behind.is_last || is_code, |area| area.rounded_b(round))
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
            TextKind::Paragraph
            | TextKind::Heading(_)
            | TextKind::Quote
            | TextKind::Code { .. }
            | TextKind::Cell(_)
            | TextKind::Caption => return None,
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
                    .role(Role::CheckBox)
                    .aria_label("Done")
                    .aria_toggled(Toggled::from(checked))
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
                        .role(Role::DisclosureTriangle)
                        .aria_label("What is inside")
                        .aria_expanded(open)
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
                        .role(Role::Button)
                        .aria_label("Change the icon")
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
        let button = |id: &'static str, icon: &'static str, name: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name)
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
                button("add-block", "icons/plus.svg", "Add a block")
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
                button("handle", "icons/grip-vertical.svg", "Block menu")
                    .debug_selector(|| "handle".into())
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
    pub(super) fn place_of_menu(&self, place: MenuPlace) -> Option<Bounds<Pixels>> {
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
            MenuPlace::Block(id) => {
                let row = self.rows.iter().position(|row| row.id == id)?;
                let bounds = *self.painted_rows.get(&row)?;
                let shown = bounds.intersect(&self.viewport);
                // The menu of a tall block opens near its top.
                Some(Bounds::new(
                    shown.origin + point(px(48.), px(0.)),
                    size(px(1.), shown.size.height.min(px(40.))),
                ))
            }
            MenuPlace::Row(id) => {
                let row = self.rows.iter().position(|row| row.id == id)?;
                let bounds = self.painted_rows.get(&row)?;
                let gutter = if self.frame_of(row).is_some() {
                    COLUMN_GAP
                } else {
                    px(48.)
                };
                let left = gutter + self.insets(row).left;
                Some(Bounds::new(
                    bounds.origin + point(left, px(0.)),
                    size(px(1.), bounds.size.height.min(px(40.))),
                ))
            }
        }
    }
}

/// Tells the editor where a row was drawn, with `gutter` on its left.
pub(super) fn remember_place(
    editor: Entity<Editor>,
    row: usize,
    gutter: Pixels,
) -> impl IntoElement {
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
    .top_0()
    .bottom_0()
    .right_0()
    .left(-gutter)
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
        self.drawings.drop_unused(window);
        self.update_web_pages(cx);
        let cursor = if self.guide_line().is_some() {
            CursorStyle::ClosedHand
        } else if self.pointer_on_link || self.is_over_card() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        let role = if self.can_edit() {
            Role::MultilineTextInput
        } else {
            Role::Document
        };
        let spoken = window.is_a11y_active().then(|| self.spoken());
        let page = div()
            .id("editor")
            .role(role)
            .aria_label("Note")
            .when_some(spoken, |page, spoken| {
                page.a11y_synthetic_children(|builder| spoken.tell(builder))
            })
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .cursor(cursor)
            .line_height(relative(self.style.line_height))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_click))
            .drag_over::<ExternalPaths>(|page, _, _, _| page.opacity(0.85))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.drop_files(paths, window, cx);
            }));
        // A database inside the page has its own keys.
        let is_elsewhere =
            self.focus.contains_focused(window, cx) && !self.focus.is_focused(window);
        let page = if is_elsewhere {
            page
        } else {
            add_actions(page.key_context(self.key_context()), cx)
        };
        page.child(self.input_area(cx))
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this, item, window, cx| this.render_item(item, window, cx)),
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
        .on_action(cx.listener(|this, _: &AddEquation, _, cx| this.ask_equation(cx)))
        .on_action(cx.listener(|this, _: &ShowPicture, window, cx| {
            this.show_chosen_picture(window, cx);
        }))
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
        .on_action(cx.listener(|this, _: &AddComment, window, cx| {
            this.comment_on(None, window, cx);
        }))
}
