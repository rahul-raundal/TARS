//! Rows as cards on a board or in a gallery, and as a simple list.

use std::{collections::HashMap, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, ClickEvent, Context, Div, MouseButton, MouseDownEvent, ObjectFit, Role,
    SharedString, Stateful, Window, div, img, list, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use jiff::Timestamp;
use tars_core::{FileHash, PageId};
use tars_data::{
    CardPreview, CardSize, Cards, GroupKey, Grouping, Layout, Property, PropertyKind, Row, Schema,
    Value, View,
};

use super::{
    At, DatabaseView, DraggedRow, Excerpt, INLINE_ITEMS, Item, Place,
    cell::{Lines, first_picture, render_value, tag_color},
    measure,
    panels::{DraggedGroup, Which},
    table::row_color,
};
use crate::{
    access::pressable,
    drag::DragLabel,
    icons::{SmallPicture, page_icon, symbol, thumbnail},
    library::databases::clock,
    page_head::render_cover,
    theme,
};

const EXCERPT_CHARS: usize = 300;
/// Cards in a column of a board inside a page before it scrolls by itself.
const INLINE_CARDS: usize = 8;
/// In rems.
const INLINE_HEIGHT: f32 = 34.;
const CARD_GAP: f32 = 0.6;
/// Cards in one part of a column, if the board has groups in both directions.
const LANE_CARDS: usize = 30;

const fn card_width(size: CardSize) -> f32 {
    match size {
        CardSize::Small => 11.,
        CardSize::Medium => 15.,
        CardSize::Large => 20.,
    }
}

const fn preview_height(size: CardSize) -> f32 {
    match size {
        CardSize::Small => 6.,
        CardSize::Medium => 8.,
        CardSize::Large => 12.,
    }
}

/// What every card or line needs to know.
struct CardShape {
    layout: Layout,
    cards: Cards,
    /// The visible properties, apart from the title.
    properties: Vec<Property>,
    shows_title: bool,
    /// Whether rows can have others under them.
    is_nested: bool,
    can_edit: bool,
}

impl DatabaseView {
    fn card_shape(&self, schema: &Schema, view: &View, cx: &Context<Self>) -> Rc<CardShape> {
        let columns = schema.visible_columns(view);
        let shows_title = columns.iter().any(|(_, property)| property.is_title());
        let properties = columns
            .into_iter()
            .filter(|(_, property)| !property.is_title())
            .map(|(_, property)| property.clone())
            .collect();
        Rc::new(CardShape {
            layout: view.layout,
            cards: view.cards,
            properties,
            shows_title,
            is_nested: self.is_nested(schema, view),
            can_edit: self.access(cx).rows,
        })
    }

    // List and gallery

    pub(super) fn lines(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let shape = self.card_shape(schema, view, cx);
        let margin = self.margin();
        if view.layout == Layout::Gallery {
            let room = self.cards_place.get().size.width / window.rem_size();
            let width = card_width(view.cards.size);
            let fitting = ((room + CARD_GAP) / (width + CARD_GAP)) as usize;
            if self.cards_in_row != fitting.max(1) {
                self.cards_in_row = fitting.max(1);
                self.build_items(cx);
            }
        }
        let measure = measure(self.cards_place.clone(), cx);
        let is_page = self.place == Place::Page;
        let area = div()
            .debug_selector(|| "cards".into())
            .relative()
            .w_full()
            .when(is_page, |area| area.flex_1().min_h_0())
            .px(rems(margin));
        if !is_page && self.items.len() <= INLINE_ITEMS {
            let items = self.items.clone();
            let items: Vec<_> = items
                .into_iter()
                .map(|item| self.line_item(item, &shape, window, cx))
                .collect();
            return area
                .child(div().relative().child(measure).children(items))
                .into_any_element();
        }
        let scroll = self.list.clone();
        let rows = list(
            self.list.clone(),
            cx.processor(move |this, index: usize, window, cx| {
                let item = this.items.get(index).copied();
                item.map_or_else(
                    || div().into_any_element(),
                    |item| this.line_item(item, &shape, window, cx),
                )
            }),
        )
        .size_full();
        area.when(!is_page, |area| {
            area.h(rems(INLINE_HEIGHT))
                .on_scroll(|_, _, cx| cx.stop_propagation())
        })
        .child(div().relative().size_full().child(measure).child(rows))
        .vertical_scrollbar(&scroll)
        .into_any_element()
    }

    fn line_item(
        &mut self,
        item: Item,
        shape: &Rc<CardShape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match item {
            Item::Heading(at) => self.heading(at, cx),
            Item::Row { at, row, depth } => self.list_row(row, at, depth, shape, window, cx),
            Item::Cards { at, first } => {
                let in_row = self.cards_in_row;
                let rows: Vec<_> = self
                    .group_at(at)
                    .map(|group| {
                        let rows = group.rows.iter().skip(first).take(in_row);
                        rows.copied().collect()
                    })
                    .unwrap_or_default();
                let empty = in_row - rows.len().min(in_row);
                let cards: Vec<_> = rows
                    .into_iter()
                    .map(|row| {
                        let card = self.card(row, at, shape, window, cx);
                        div().flex_1().min_w_0().child(card)
                    })
                    .collect();
                h_flex()
                    .w_full()
                    .items_stretch()
                    .gap(rems(CARD_GAP))
                    .pb(rems(CARD_GAP))
                    .children(cards)
                    .children((0..empty).map(|_| div().flex_1().min_w_0()))
                    .into_any_element()
            }
            Item::New(at) => self.new_line(at, 0., cx),
            Item::NewChild { parent, depth } => self.new_child(parent, depth, 0., cx),
            Item::Lane(_) | Item::Totals(_) => div().into_any_element(),
        }
    }

    fn list_row(
        &self,
        row: PageId,
        at: At,
        depth: u8,
        shape: &CardShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.row(row, cx) else {
            return div().into_any_element();
        };
        let toggle = shape
            .is_nested
            .then(|| self.nest_toggle(row, self.nest(row, depth), "line", cx));
        let title = self.title_line(&values, cx);
        let library = self.library.clone();
        let zone = clock().zone;
        let properties: Vec<_> = shape
            .properties
            .iter()
            .filter_map(|property| {
                let value = values.cell(property, &zone);
                let value = value.as_deref();
                let shown = match &property.kind {
                    PropertyKind::Button(button) => self.row_button(row, property.id, button, cx),
                    PropertyKind::Title
                    | PropertyKind::Text
                    | PropertyKind::Number(_)
                    | PropertyKind::Select(_)
                    | PropertyKind::MultiSelect(_)
                    | PropertyKind::Status(_)
                    | PropertyKind::Date(_)
                    | PropertyKind::Checkbox
                    | PropertyKind::Url
                    | PropertyKind::Email
                    | PropertyKind::Phone
                    | PropertyKind::Files
                    | PropertyKind::CreatedTime(_)
                    | PropertyKind::EditedTime(_)
                    | PropertyKind::UniqueId { .. }
                    | PropertyKind::Relation(_)
                    | PropertyKind::Rollup(_)
                    | PropertyKind::Formula(_)
                    | PropertyKind::Place => {
                        render_value(row, property, value, Lines::One, &library, window, cx)?
                    }
                };
                Some(
                    div()
                        .when_some(self.cell_color(row, property, cx), |cell, color| {
                            cell.px_1().rounded_sm().bg(color)
                        })
                        .flex_none()
                        .max_w(rems(14.))
                        .overflow_hidden()
                        .child(shown),
                )
            })
            .collect();
        let hover = cx.theme().accent;
        let muted = cx.theme().muted_foreground;
        let color = self.row_background(row, cx);
        self.opens(
            h_flex()
                .id(SharedString::from(format!("line-{}-{row}", at.name())))
                .group("line")
                .debug_selector(|| format!("row-{}", values.title))
                .w_full()
                .min_h(rems(2.1))
                .px_1p5()
                .gap_3()
                .rounded(cx.theme().radius)
                .when_some(color, |line, color| line.bg(color))
                .hover(move |line| line.bg(hover))
                .child(
                    h_flex()
                        .flex_1()
                        .min_w(rems(6.))
                        .gap_1()
                        .children(toggle)
                        .child(title),
                )
                .child(
                    h_flex()
                        .min_w_0()
                        .gap_3()
                        .overflow_hidden()
                        .text_color(muted)
                        .children(properties),
                ),
            &values,
            at,
            shape.can_edit,
            cx,
        )
        .into_any_element()
    }

    /// The colour that a rule gives a row.
    fn row_background(&self, row: PageId, cx: &Context<Self>) -> Option<gpui::Hsla> {
        let color = self.shown.colors.get(&row)?.row?;
        Some(row_color(color, cx))
    }

    fn cell_color(
        &self,
        row: PageId,
        property: &Property,
        cx: &Context<Self>,
    ) -> Option<gpui::Hsla> {
        let cells = &self.shown.colors.get(&row)?.cells;
        let (_, color) = cells.iter().find(|(id, _)| *id == property.id)?;
        Some(row_color(*color, cx))
    }

    /// The icon and the title of a row.
    pub(super) fn title_line(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        let is_untitled = row.title.trim().is_empty();
        let note = self.library.read(cx).note(row.page);
        let icon = note
            .and_then(|note| note.icon.clone())
            .map(|icon| page_icon(Some(&icon), 0.95, muted, self.library.read(cx), cx));
        h_flex().min_w_0().gap_1p5().children(icon).child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(gpui::FontWeight::MEDIUM)
                .when(is_untitled, |title| title.text_color(muted))
                .child(self.row_label(row)),
        )
    }

    /// Makes something open its row, show the row's menu and be dragged.
    pub(super) fn opens(
        &self,
        area: Stateful<Div>,
        row: &Row,
        at: At,
        can_edit: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let page = row.page;
        let label = self.row_label(row);
        let keys = self.keys_at(at);
        let dragged = DraggedRow {
            database: self.page,
            row: page,
            groups: keys.clone(),
        };
        pressable(area, Role::Button, label.clone(), cx)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_row(page, this.open_in(cx), window, cx);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.row_menu(page, event.position, window, cx);
                }),
            )
            .when(can_edit, |area| {
                area.on_drag(dragged, move |_, _, _, cx| {
                    DragLabel::new(label.clone(), cx)
                })
                .drag_over::<DraggedRow>(|style, _, _, cx| {
                    style.border_color(theme::link(cx)).border_1()
                })
                .on_drop(cx.listener(
                    move |this, dragged: &DraggedRow, window, cx| {
                        // The column around it takes rows as well.
                        cx.stop_propagation();
                        this.drop_row(dragged, Some(page), &keys, window, cx);
                    },
                ))
            })
    }

    // Cards

    fn card(
        &mut self,
        row: PageId,
        at: At,
        shape: &CardShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(values) = self.row(row, cx) else {
            return div().into_any_element();
        };
        let preview = self.preview(&values, shape, window, cx);
        let library = self.library.clone();
        let zone = clock().zone;
        let muted = cx.theme().muted_foreground;
        let properties: Vec<_> = shape
            .properties
            .iter()
            .filter_map(|property| {
                let value = values.cell(property, &zone);
                let value = value.as_deref();
                if property.kind == PropertyKind::Checkbox {
                    // A box alone doesn't say what it is about.
                    let shown =
                        render_value(row, property, value, Lines::One, &library, window, cx);
                    let name = SharedString::from(property.name.clone());
                    return Some(h_flex().gap_1p5().children(shown).child(name));
                }
                let shown = match &property.kind {
                    PropertyKind::Button(button) => self.row_button(row, property.id, button, cx),
                    PropertyKind::Title
                    | PropertyKind::Text
                    | PropertyKind::Number(_)
                    | PropertyKind::Select(_)
                    | PropertyKind::MultiSelect(_)
                    | PropertyKind::Status(_)
                    | PropertyKind::Date(_)
                    | PropertyKind::Checkbox
                    | PropertyKind::Url
                    | PropertyKind::Email
                    | PropertyKind::Phone
                    | PropertyKind::Files
                    | PropertyKind::CreatedTime(_)
                    | PropertyKind::EditedTime(_)
                    | PropertyKind::UniqueId { .. }
                    | PropertyKind::Relation(_)
                    | PropertyKind::Rollup(_)
                    | PropertyKind::Formula(_)
                    | PropertyKind::Place => {
                        render_value(row, property, value, Lines::Wrap, &library, window, cx)?
                    }
                };
                let color = self.cell_color(row, property, cx);
                Some(
                    h_flex().child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .when_some(color, |cell, color| cell.px_1().rounded_sm().bg(color))
                            .child(shown),
                    ),
                )
            })
            .collect();
        let color = self.row_background(row, cx);
        let theme = cx.theme();
        let hover = theme.accent.opacity(0.5);
        let title = shape.shows_title.then(|| self.title_line(&values, cx));
        let theme = cx.theme();
        let card = v_flex()
            .id(SharedString::from(format!("card-{}-{row}", at.name())))
            .debug_selector(|| format!("card-{}", values.title))
            .group("card")
            .relative()
            .w_full()
            .h_full()
            .overflow_hidden()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .when_some(color, |card, color| card.bg(color))
            .shadow_xs()
            .hover(move |card| card.bg(hover))
            .children(preview)
            .child(
                v_flex().px_2().py_1p5().gap_1().children(title).child(
                    v_flex()
                        .gap_1()
                        .text_xs()
                        .text_color(muted)
                        .children(properties),
                ),
            );
        self.opens(card, &values, at, shape.can_edit, cx)
            .into_any_element()
    }

    fn preview(
        &mut self,
        row: &Row,
        shape: &CardShape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let height = rems(preview_height(shape.cards.size));
        let fit = shape.cards.fit;
        let library = self.library.clone();
        let muted = cx.theme().muted_foreground;
        let background = cx.theme().muted.opacity(0.5);
        let frame = div()
            .flex_none()
            .w_full()
            .h(height)
            .overflow_hidden()
            .bg(background);
        let picture = |file: &FileHash, window: &mut Window, cx: &mut Context<Self>| match thumbnail(
            file, &library, window, cx,
        ) {
            SmallPicture::Ready(image) => Some(
                img(image)
                    .size_full()
                    .object_fit(if fit {
                        ObjectFit::Contain
                    } else {
                        ObjectFit::Cover
                    })
                    .into_any_element(),
            ),
            SmallPicture::Loading | SmallPicture::Failed => None,
        };
        let content = match shape.cards.preview {
            CardPreview::None => return None,
            CardPreview::Cover => {
                let cover = library.read(cx).note(row.page)?.cover.clone();
                cover.map(|cover| {
                    library.update(cx, |library, cx| render_cover(&cover, library, window, cx))
                })
            }
            CardPreview::Files(property) => {
                let files = row.values.cells.get(&property);
                let file = match files {
                    Some(Value::Files(files)) => first_picture(files),
                    _ => None,
                };
                file.and_then(|file| picture(file, window, cx))
            }
            CardPreview::Content => {
                let file = library.read(cx).note(row.page)?.thumbnail.clone();
                match file {
                    Some(file) => picture(&file, window, cx),
                    None => {
                        self.load_excerpt(row, cx);
                        let excerpt = self.excerpts.get(&row.page);
                        excerpt.map(|excerpt| {
                            div()
                                .p_2()
                                .text_xs()
                                .text_color(muted)
                                .child(excerpt.text.clone())
                                .into_any_element()
                        })
                    }
                }
            }
        };
        // Cards in rows line up, even those without a picture.
        let is_board = shape.layout == Layout::Board;
        (content.is_some() || !is_board).then(|| frame.children(content).into_any_element())
    }

    /// Reads the start of a page for its card, together with the cards around
    /// it.
    fn load_excerpt(&mut self, row: &Row, cx: &mut Context<Self>) {
        let is_current = |this: &Self, page: PageId, edited_at: Timestamp| {
            this.excerpts
                .get(&page)
                .is_some_and(|excerpt| excerpt.edited_at == edited_at)
        };
        if self.excerpts_load.is_some() || is_current(self, row.page, row.edited_at) {
            return;
        }
        let rows: Vec<_> = self.shown_rows();
        let start = rows.iter().position(|one| *one == row.page).unwrap_or(0);
        let library = self.library.read(cx);
        let missing: Vec<_> = rows
            .into_iter()
            .skip(start)
            .take(40)
            .chain([row.page])
            .filter_map(|page| Some((page, library.note(page)?.edited_at)))
            .filter(|(page, edited_at)| !is_current(self, *page, *edited_at))
            .collect();
        let pages = missing.iter().map(|(page, _)| *page).collect();
        let excerpts = library.excerpts(pages, EXCERPT_CHARS);
        self.excerpts_load = Some(cx.spawn(async move |this, cx| {
            let excerpts = excerpts.await;
            // An error here means the view was closed.
            this.update(cx, |this, cx| {
                this.excerpts_load = None;
                let mut texts: HashMap<_, _> = match excerpts {
                    Ok(excerpts) => excerpts.into_iter().collect(),
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not read pages for their cards"
                        );
                        HashMap::new()
                    }
                };
                // Even without text, so a failure isn't tried again and again.
                for (page, edited_at) in missing {
                    let text = texts.remove(&page).unwrap_or_default().into();
                    this.excerpts.insert(page, Excerpt { edited_at, text });
                }
                cx.notify();
            })
            .ok();
        }));
    }

    // Board

    pub(super) fn board(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grouping = view.grouping.as_ref();
        let Some((grouping, property)) =
            grouping.and_then(|grouping| Some((grouping, schema.property(grouping.property)?)))
        else {
            let muted = cx.theme().muted_foreground;
            return div()
                .px(rems(self.margin()))
                .py_2()
                .text_color(muted)
                .child("Choose a property to group this board by.")
                .child(
                    Button::new("choose-group")
                        .small()
                        .label("Group by…")
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            let panel = super::panels::Panel::Group;
                            this.open_panel(panel, event.position(), window, cx);
                        })),
                )
                .into_any_element();
        };
        let shape = self.card_shape(schema, view, cx);
        let groups = self.shown.groups.len();
        if self
            .shown
            .groups
            .iter()
            .any(|group| !group.inner.is_empty())
        {
            return self.lanes(grouping, property, &shape, window, cx);
        }
        let columns: Vec<_> = (0..groups)
            .map(|group| self.board_column(group, grouping, property, &shape, window, cx))
            .collect();
        let hidden = self.hidden_groups(cx);
        let is_page = self.place == Place::Page;
        div()
            .id("board")
            .debug_selector(|| "board".into())
            .w_full()
            .when(is_page, |area| area.flex_1().min_h_0())
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.sideways)
            .px(rems(self.margin()))
            .pb_2()
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .when(is_page, |row| row.h_full())
                    .children(columns)
                    .children(hidden),
            )
            .into_any_element()
    }

    /// The background of a column.
    fn column_color(
        &self,
        group: usize,
        grouping: &Grouping,
        property: &Property,
        shape: &CardShape,
        cx: &Context<Self>,
    ) -> gpui::Hsla {
        let key = self.shown.groups.get(group);
        let key = key.and_then(|group| group.key.as_ref());
        let color = key
            .and_then(|key| grouping.color(key, property))
            .filter(|_| shape.cards.color_columns);
        color.map_or_else(
            || cx.theme().muted.opacity(0.5),
            |color| tag_color(color, cx).opacity(0.10),
        )
    }

    fn column_heading(
        &self,
        group: usize,
        grouping: &Grouping,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let (key, label) = self.group_label(At::group(group), cx)?;
        let access = self.access(cx);
        let total = self.shown.groups[group].total.clone();
        let muted = cx.theme().muted_foreground;
        let name = SharedString::from(self.key_name(grouping, &key, cx));
        let dragged = DraggedGroup {
            database: self.page,
            which: Which::Outer,
            key: key.clone(),
        };
        let menu = key.clone();
        let heading = h_flex()
            .id(("column-heading", group))
            .group("column-heading")
            .flex_none()
            .px_1()
            .gap_1p5()
            .h(rems(1.75))
            .child(div().min_w_0().child(label))
            .child(div().text_color(muted).child(SharedString::from(total)))
            .child(div().flex_1())
            .child(
                h_flex()
                    .invisible()
                    .group_hover("column-heading", |buttons| buttons.visible())
                    .when(access.views, |row| {
                        row.child(
                            Button::new("column-menu")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Ellipsis)
                                .on_click(cx.listener(
                                    move |this, event: &ClickEvent, window, cx| {
                                        let place = event.position();
                                        this.group_menu(Which::Outer, &menu, place, window, cx);
                                    },
                                )),
                        )
                    }),
            );
        Some(heading.when(access.views, |heading| {
            heading
                .on_drag(dragged, move |_, _, _, cx| DragLabel::new(name.clone(), cx))
                .drag_over::<DraggedGroup>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                .on_drop(cx.listener(move |this, dragged: &DraggedGroup, _, cx| {
                    if dragged.database == this.page && dragged.which == Which::Outer {
                        this.move_group(Which::Outer, &dragged.key, &key, cx);
                    }
                }))
        }))
    }

    /// The line under the cards that adds another one.
    fn new_card(&self, at: At, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let hover = cx.theme().accent;
        let keys = self.keys_at(at);
        let name = at.name();
        h_flex()
            .id("add-card")
            .debug_selector(|| format!("new-{name}"))
            .flex_none()
            .px_1p5()
            .py_1()
            .gap_1p5()
            .rounded(cx.theme().radius)
            .text_color(muted)
            .cursor_pointer()
            .hover(move |line| line.bg(hover))
            .child(symbol("plus", 0.85, muted))
            .child("New")
            .on_click(cx.listener(move |this, _, window, cx| this.add_in(&keys, window, cx)))
            .into_any_element()
    }

    /// Lets rows be dropped into a column, after the others.
    fn takes_rows(
        &self,
        area: Stateful<Div>,
        keys: Vec<GroupKey>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        area.drag_over::<DraggedRow>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedRow, window, cx| {
                this.drop_row(dragged, None, &keys, window, cx);
            }))
    }

    fn board_column(
        &mut self,
        group: usize,
        grouping: &Grouping,
        property: &Property,
        shape: &Rc<CardShape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(heading) = self.column_heading(group, grouping, cx) else {
            return div().into_any_element();
        };
        let at = At::group(group);
        let access = self.access(cx);
        let count = self.shown.groups[group].rows.len();
        let background = self.column_color(group, grouping, property, shape, cx);
        let is_page = self.place == Place::Page;
        let is_long = is_page || count > INLINE_CARDS;
        let cards = if is_long {
            let Some(state) = self.columns.get(group).cloned() else {
                return div().into_any_element();
            };
            let shape = shape.clone();
            let cards = list(
                state.clone(),
                cx.processor(move |this, index: usize, window, cx| {
                    let row = this
                        .group_at(at)
                        .and_then(|group| group.rows.get(index).copied());
                    let card = row.map(|row| this.card(row, at, &shape, window, cx));
                    div().pb_1p5().children(card).into_any_element()
                }),
            )
            .size_full();
            div()
                .relative()
                .map(|area| {
                    if is_page {
                        area.flex_1().min_h_0()
                    } else {
                        area.h(rems(INLINE_HEIGHT))
                            .on_scroll(|_, _, cx| cx.stop_propagation())
                    }
                })
                .child(cards)
                .vertical_scrollbar(&state)
                .into_any_element()
        } else {
            let rows = self.shown.groups[group].rows.clone();
            let cards: Vec<_> = rows
                .into_iter()
                .map(|row| self.card(row, at, shape, window, cx))
                .collect();
            v_flex().gap_1p5().children(cards).into_any_element()
        };
        let new = access.rows.then(|| self.new_card(at, cx));
        let column = v_flex()
            .id(("board-column", group))
            .debug_selector(|| format!("board-column-{group}"))
            .flex_none()
            .w(rems(card_width(shape.cards.size) + 1.))
            .when(is_page, |column| column.max_h_full().h_full())
            .p_1p5()
            .gap_1p5()
            .rounded(cx.theme().radius_lg)
            .bg(background)
            .child(heading)
            .child(cards)
            .children(new);
        self.takes_rows(column, self.keys_at(at), cx)
            .into_any_element()
    }

    // A board with groups in both directions

    fn lanes(
        &mut self,
        grouping: &Grouping,
        property: &Property,
        shape: &Rc<CardShape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_page = self.place == Place::Page;
        let count = self.shown.groups.len();
        let width = card_width(shape.cards.size) + 1.;
        let colors: Rc<[_]> = (0..count)
            .map(|group| self.column_color(group, grouping, property, shape, cx))
            .collect();
        let headings: Vec<_> = (0..count)
            .map(|group| {
                let heading = self.column_heading(group, grouping, cx);
                div().flex_none().w(rems(width)).children(heading)
            })
            .collect();
        // In rems, with the space between the columns.
        let all = (width + 0.5) * count as f32;
        let lanes = if !is_page && self.items.len() <= INLINE_CARDS {
            let lanes: Vec<_> = (0..self.items.len())
                .map(|lane| self.lane(lane, shape, &colors, window, cx))
                .collect();
            v_flex().children(lanes).into_any_element()
        } else {
            let scroll = self.list.clone();
            let shape = shape.clone();
            let lanes = list(
                self.list.clone(),
                cx.processor(move |this, lane: usize, window, cx| {
                    this.lane(lane, &shape, &colors, window, cx)
                }),
            )
            .size_full();
            div()
                .relative()
                .map(|area| {
                    if is_page {
                        area.flex_1().min_h_0()
                    } else {
                        area.h(rems(INLINE_HEIGHT))
                    }
                })
                .child(lanes)
                .vertical_scrollbar(&scroll)
                .into_any_element()
        };
        div()
            .id("board")
            .debug_selector(|| "board".into())
            .w_full()
            .when(is_page, |area| area.flex_1().min_h_0())
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&self.sideways)
            .px(rems(self.margin()))
            .pb_2()
            .child(
                v_flex()
                    .w(rems(all))
                    .when(is_page, |area| area.h_full())
                    .child(h_flex().flex_none().gap_2().children(headings))
                    .child(lanes),
            )
            .into_any_element()
    }

    fn lane(
        &mut self,
        lane: usize,
        shape: &CardShape,
        colors: &[gpui::Hsla],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let first = At {
            group: 0,
            inner: Some(lane),
        };
        let schema = self.schema(cx);
        let closed = schema
            .as_ref()
            .and_then(|schema| schema.view(self.view)?.sub_grouping.as_ref())
            .map(|grouping| &grouping.closed);
        let key = self.group_at(first).and_then(|group| group.key.clone());
        let is_closed = closed
            .zip(key)
            .is_some_and(|(closed, key)| closed.contains(&key));
        let heading = self.heading(first, cx);
        if is_closed {
            return heading;
        }
        let can_add = self.access(cx).rows;
        let muted = cx.theme().muted_foreground;
        let columns: Vec<_> = colors
            .iter()
            .enumerate()
            .map(|(group, color)| {
                let at = At {
                    group,
                    inner: Some(lane),
                };
                let mut rows = self.group_at(at).map(|one| one.rows.clone());
                let rows = rows.get_or_insert_default();
                let more = rows.len().saturating_sub(LANE_CARDS);
                if more > 0 && !self.long_lanes.contains(&at) {
                    rows.truncate(LANE_CARDS);
                }
                let is_cut = more > 0 && !self.long_lanes.contains(&at);
                let cards: Vec<_> = rows
                    .iter()
                    .map(|row| self.card(*row, at, shape, window, cx))
                    .collect();
                let new = can_add.then(|| self.new_card(at, cx));
                let name = at.name();
                let column = v_flex()
                    .id(SharedString::from(format!("board-column-{name}")))
                    .debug_selector(|| format!("board-column-{name}"))
                    .flex_none()
                    .w(rems(card_width(shape.cards.size) + 1.))
                    .p_1p5()
                    .gap_1p5()
                    .rounded(cx.theme().radius_lg)
                    .bg(*color)
                    .children(cards)
                    .when(is_cut, |column| {
                        column.child(
                            div()
                                .id("more")
                                .px_1p5()
                                .text_color(muted)
                                .cursor_pointer()
                                .child(format!("Show {more} more"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.long_lanes.insert(at);
                                    // The lane has another height now.
                                    this.list.splice(lane..lane + 1, 1);
                                    cx.notify();
                                })),
                        )
                    })
                    .children(new);
                self.takes_rows(column, self.keys_at(at), cx)
            })
            .collect();
        v_flex()
            .w_full()
            .child(heading)
            .child(h_flex().items_stretch().gap_2().children(columns))
            .into_any_element()
    }

    /// The columns that the user hid, which can be shown again.
    fn hidden_groups(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.shown.hidden.is_empty() || !self.access(cx).views {
            return None;
        }
        let muted = cx.theme().muted_foreground;
        let rows: Vec<_> = self
            .shown
            .hidden
            .iter()
            .enumerate()
            .map(|(index, (key, count))| {
                let label = self.key_label(Which::Outer, key, cx);
                let shown = key.clone();
                h_flex()
                    .id(("hidden", index))
                    .gap_1p5()
                    .py_1()
                    .cursor_pointer()
                    .children(label)
                    .child(div().text_color(muted).child(count.to_string()))
                    .child(symbol("eye", 0.8, muted))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_group(Which::Outer, &shown, cx)
                    }))
            })
            .collect();
        let column = v_flex()
            .flex_none()
            .w(rems(12.))
            .p_1p5()
            .child(
                h_flex()
                    .gap_1p5()
                    .text_color(muted)
                    .child(symbol("eye-off", 0.8, muted))
                    .child("Hidden groups"),
            )
            .children(rows);
        Some(column.into_any_element())
    }
}
