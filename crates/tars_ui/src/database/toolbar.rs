//! The views of a database, and the buttons that change what they show.

use gpui::{
    AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, Role, SharedString, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{PageId, ViewId};
use tars_data::{Layout, OpenIn, Schema, View};

use super::{DatabaseView, Place, cell::type_icon, filters::filter_text, panels::Panel};
use crate::{access::pressable, drag::DragLabel, icons::symbol, library::databases::NewRow, theme};

/// A view being dragged to another place among the tabs.
#[derive(Clone, Copy)]
struct DraggedView {
    database: PageId,
    view: ViewId,
}

pub(super) const fn layout_icon(layout: Layout) -> &'static str {
    match layout {
        Layout::Table => "table-2",
        Layout::Board => "square-kanban",
        Layout::List => "layout-list",
        Layout::Gallery => "layout-grid",
        Layout::Calendar => "calendar-days",
        Layout::Timeline => "chart-gantt",
        Layout::Chart => "chart-column",
        Layout::Form => "clipboard-list",
    }
}

impl DatabaseView {
    pub(super) fn toolbar(&self, _: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(schema) = self.schema(cx) else {
            return div().into_any_element();
        };
        let access = self.access(cx);
        let tabs: Vec<_> = schema
            .views
            .iter()
            .map(|view| self.tab(view, access.views, cx))
            .collect();
        let view = schema.view(self.view);
        let is_filtered =
            view.is_some_and(|view| !view.filters.is_empty() || !view.advanced.is_empty());
        let is_sorted = view.is_some_and(|view| !view.sorts.is_empty());
        let is_locked = schema.locked || schema.views_locked;
        let muted = cx.theme().muted_foreground;
        let margin = self.margin();

        let tabs = h_flex()
            .id("views")
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .overflow_x_scroll()
            .children(tabs)
            .when(access.views, |row| {
                row.child(
                    Button::new("add-view")
                        .ghost()
                        .xsmall()
                        .icon(IconName::Plus)
                        .tooltip("Add a view")
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.new_view_menu(event.position(), window, cx);
                        })),
                )
            });
        let button = |id: &'static str, icon: IconName, hint: &'static str| {
            Button::new(id).ghost().xsmall().icon(icon).tooltip(hint)
        };
        let search = if self.is_searching {
            h_flex()
                .gap_0p5()
                .child(
                    Input::new(&self.search)
                        .xsmall()
                        .w(rems(10.))
                        .prefix(symbol("search", 0.8, muted)),
                )
                .child(
                    button("end-search", IconName::X, "Stop searching")
                        .on_click(cx.listener(|this, _, window, cx| this.end_search(window, cx))),
                )
        } else {
            h_flex().child(
                button("search", IconName::Search, "Search in this database").on_click(
                    cx.listener(|this, _, window, cx| {
                        this.is_searching = true;
                        this.search
                            .update(cx, |search, cx| search.focus(window, cx));
                        cx.notify();
                    }),
                ),
            )
        };
        let buttons = h_flex()
            .flex_none()
            .gap_0p5()
            .when(is_locked, |row| row.child(symbol("lock", 0.8, muted)))
            .when(access.views, |row| {
                row.child(
                    button("filter", IconName::ListFilter, "Filter")
                        .selected(is_filtered)
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.new_filter_menu(event.position(), window, cx);
                        })),
                )
                .child(
                    button("sort", IconName::ArrowUpDown, "Sort")
                        .selected(is_sorted)
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.open_sorts(event.position(), window, cx);
                        })),
                )
            })
            .child(search)
            .child(
                button("view-options", IconName::SlidersHorizontal, "View options").on_click(
                    cx.listener(|this, event: &ClickEvent, window, cx| {
                        this.view_options_menu(event.position(), window, cx);
                    }),
                ),
            )
            .when(access.rows, |row| {
                row.child(
                    Button::new("new-row")
                        .primary()
                        .xsmall()
                        .label("New")
                        .on_click(cx.listener(|this, _, window, cx| {
                            if let Some(row) = this.add_row(NewRow::default(), cx) {
                                this.open_row(row, this.open_in(cx), window, cx);
                            }
                        })),
                )
                .child(
                    div().debug_selector(|| "templates".into()).child(
                        Button::new("templates")
                            .primary()
                            .xsmall()
                            .icon(IconName::ChevronDown)
                            .tooltip("Templates")
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                this.template_menu(event, window, cx);
                            })),
                    ),
                )
            });
        v_flex()
            .flex_none()
            .w_full()
            .px(rems(margin))
            .gap_1()
            .pb_1()
            .when(self.place == Place::Inline, |area| {
                area.child(self.name_line(access.rows, cx))
            })
            .child(h_flex().gap_2().child(tabs).child(buttons))
            .children(view.and_then(|view| self.chips(&schema, view, access.views, cx)))
            .into_any_element()
    }

    /// The space beside the rows, in rems. On its own page a database lines up
    /// with the title above it.
    pub(super) const fn margin(&self) -> f32 {
        match self.place {
            Place::Page => 3.,
            Place::Inline | Place::Row(_) => 0.,
        }
    }

    fn end_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_searching = false;
        self.search
            .update(cx, |search, cx| search.set_value("", window, cx));
        self.focus.focus(window, cx);
        self.refresh(cx);
    }

    /// The name of a database inside a page, which opens it by itself.
    fn name_line(&self, can_edit: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let page = self.page;
        let muted = cx.theme().muted_foreground;
        let is_linked = self.library.read(cx).is_linked(page);
        h_flex()
            .group("database-name")
            .w_full()
            .gap_1()
            .when(is_linked, |line| {
                line.child(symbol("arrow-up-right", 0.95, muted))
            })
            .child(
                Input::new(&self.name)
                    .appearance(false)
                    .readonly(!can_edit)
                    .px_0()
                    .text_size(rems(1.15))
                    .font_weight(gpui::FontWeight::SEMIBOLD),
            )
            .child(
                Button::new("open-database")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Maximize2)
                    .tooltip("Open as a full page")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_row(page, OpenIn::Full, window, cx);
                    })),
            )
    }

    fn tab(&self, view: &View, can_change: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = view.id;
        let is_open = id == self.view;
        let theme = cx.theme();
        let (hover, foreground, muted) = (theme.accent, theme.foreground, theme.muted_foreground);
        let color = if is_open { foreground } else { muted };
        let name = SharedString::from(view.name.clone());
        let label = name.clone();
        let database = self.page;
        h_flex()
            .id(SharedString::from(format!("view-{id}")))
            .map(|tab| pressable(tab, Role::Tab, name.clone(), cx))
            .aria_selected(is_open)
            .debug_selector(|| format!("view-{name}"))
            .flex_none()
            .max_w(rems(12.))
            .gap_1p5()
            .px_2()
            .py_1()
            .rounded(theme.radius)
            .text_color(color)
            .cursor_pointer()
            .when(is_open, |tab| tab.bg(theme.muted))
            .hover(move |tab| tab.bg(hover))
            .child(symbol(layout_icon(view.layout), 0.9, color))
            .child(div().min_w_0().truncate().child(name))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if this.view == id && can_change {
                    this.tab_menu(id, event.position(), window, cx);
                } else {
                    this.close_popup(window, cx);
                    this.choose_view(id, cx);
                }
            }))
            .when(can_change, |tab| {
                tab.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.tab_menu(id, event.position, window, cx);
                    }),
                )
                .on_drag(DraggedView { database, view: id }, move |_, _, _, cx| {
                    DragLabel::new(label.clone(), cx)
                })
                .drag_over::<DraggedView>(|style, _, _, cx| style.bg(cx.theme().drop_target))
                .on_drop(cx.listener(move |this, dragged: &DraggedView, _, cx| {
                    if dragged.database == this.page {
                        this.change_schema(cx, |schema| schema.move_view(dragged.view, id));
                    }
                }))
            })
            .into_any_element()
    }

    /// The sorting and filters of the view, which open their panels.
    fn chips(
        &self,
        schema: &Schema,
        view: &View,
        can_change: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if view.sorts.is_empty() && view.filters.is_empty() && view.advanced.is_empty() {
            return None;
        }
        let blue = theme::link(cx);
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let chip = |id: SharedString, icon: &'static str, label: String, is_on: bool| {
            let color = if is_on { blue } else { muted };
            h_flex()
                .id(id)
                .map(|chip| pressable(chip, Role::Button, label.clone(), cx))
                .max_w(rems(18.))
                .gap_1()
                .px_2()
                .py_0p5()
                .rounded_full()
                .border_1()
                .border_color(if is_on { blue.opacity(0.4) } else { border })
                .text_xs()
                .text_color(color)
                .child(symbol(icon, 0.75, color))
                .child(div().min_w_0().truncate().child(SharedString::from(label)))
                .when(can_change, |chip| {
                    chip.cursor_pointer()
                        .child(symbol("chevron-down", 0.75, color))
                })
        };
        let sorts = (!view.sorts.is_empty()).then(|| {
            let first = schema.property(view.sorts[0].property);
            let label = match (view.sorts.len(), first) {
                (1, Some(property)) => property.name.to_string(),
                (count, _) => format!("{count} sorts"),
            };
            let icon = if view.sorts[0].descending {
                "arrow-down"
            } else {
                "arrow-up"
            };
            chip("sorts".into(), icon, label, true).when(can_change, |chip| {
                chip.on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.open_sorts(event.position(), window, cx);
                }))
            })
        });
        let filters: Vec<_> = view
            .filters
            .iter()
            .enumerate()
            .filter_map(|(index, filter)| {
                let property = schema.property(filter.property)?;
                let label = filter_text(filter, property, self.library.read(cx));
                let kind = property.kind.kind();
                let id = format!("filter-{index}").into();
                let chip = chip(id, type_icon(kind), label, filter.is_ready());
                Some(chip.when(can_change, |chip| {
                    chip.on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                        this.open_filter(index, event.position(), window, cx);
                    }))
                }))
            })
            .collect();
        let count = view.advanced.count();
        let advanced = (!view.advanced.is_empty()).then(|| {
            let label = match count {
                1 => "1 rule".into(),
                _ => format!("{count} rules"),
            };
            chip("advanced".into(), "list-tree", label, true).when(can_change, |chip| {
                chip.on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    this.open_advanced(event.position(), window, cx);
                }))
            })
        });
        let row = h_flex()
            .flex_wrap()
            .gap_1()
            .children(sorts)
            .children(filters)
            .children(advanced)
            .when(can_change, |row| {
                row.child(
                    Button::new("add-filter")
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(IconName::Plus))
                        .label("Filter")
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.new_filter_menu(event.position(), window, cx);
                        })),
                )
            });
        Some(row.into_any_element())
    }

    pub(super) fn open_sorts(
        &mut self,
        place: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_sorts = self
            .schema(cx)
            .and_then(|schema| Some(!schema.view(self.view)?.sorts.is_empty()));
        if has_sorts == Some(true) {
            self.open_panel(Panel::Sorts, place, window, cx);
        } else {
            self.new_sort_menu(place, window, cx);
        }
    }
}
