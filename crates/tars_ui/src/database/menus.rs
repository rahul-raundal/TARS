//! The menus of a database.

use std::rc::Rc;

use gpui::{Context, Pixels, Point, WeakEntity, Window, div, prelude::*};
use gpui_component::{
    Icon, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{PopupMenu, PopupMenuItem},
};
use tars_core::{PageId, PropertyId, ViewId, now};
use tars_data::{
    Filter, GroupKey, GroupUnit, Grouping, Layout, OpenIn, Operator, Property, PropertyType, Sort,
    Total,
};

use super::{
    DatabaseView, Place, act,
    cell::type_icon,
    csv_form,
    filters::can_filter,
    panels::{Panel, Which},
    toolbar::layout_icon,
};
use crate::{
    automation_form::open_automations, library::databases::NewRow, note_pane::copy_page_link,
};

pub(crate) fn icon(name: &str) -> Icon {
    Icon::empty().path(format!("icons/{name}.svg"))
}

/// Calls back with the kind of property that was chosen.
type Chosen<T> = Rc<dyn Fn(&mut DatabaseView, T, &mut Window, &mut Context<DatabaseView>)>;

fn type_items(
    menu: PopupMenu,
    view: &WeakEntity<DatabaseView>,
    now: Option<PropertyType>,
    chosen: &Chosen<PropertyType>,
) -> PopupMenu {
    PropertyType::NEW.into_iter().fold(menu, |menu, kind| {
        let chosen = chosen.clone();
        menu.item(
            PopupMenuItem::new(kind.label())
                .icon(icon(type_icon(kind)))
                .checked(now == Some(kind))
                .on_click(act(view, move |this, window, cx| {
                    chosen(this, kind, window, cx);
                })),
        )
    })
}

/// A menu with some of the properties.
fn property_items(
    menu: PopupMenu,
    view: &WeakEntity<DatabaseView>,
    properties: &[Property],
    chosen: &Chosen<PropertyId>,
) -> PopupMenu {
    properties.iter().fold(menu, |menu, property| {
        let (chosen, id) = (chosen.clone(), property.id);
        menu.item(
            PopupMenuItem::new(gpui::SharedString::from(property.name.clone()))
                .icon(icon(type_icon(property.kind.kind())))
                .on_click(act(view, move |this, window, cx| {
                    chosen(this, id, window, cx);
                })),
        )
    })
}

impl DatabaseView {
    fn live_properties(&self, cx: &Context<Self>) -> Vec<Property> {
        self.schema(cx)
            .map(|schema| schema.live().cloned().collect())
            .unwrap_or_default()
    }

    // Views

    pub(super) fn new_view_menu(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        self.open_menu(place, window, cx, |menu, _, _| {
            Layout::ALL.into_iter().fold(menu, |menu, layout| {
                menu.item(
                    PopupMenuItem::new(layout.label())
                        .icon(icon(layout_icon(layout)))
                        .on_click(act(&view, move |this, _, cx| this.add_view(layout, cx))),
                )
            })
        });
    }

    pub(super) fn add_view(&mut self, layout: Layout, cx: &mut Context<Self>) {
        let new = self.change_schema(cx, |schema| {
            let id = schema.add_view(layout);
            let is_grouped = schema.view(id).is_some_and(|view| view.grouping.is_some());
            if layout == Layout::Board && !is_grouped {
                // Adds a status, as nothing else can group it.
                schema.set_layout(id, layout);
            }
            id
        });
        if let Some(new) = new {
            self.choose_view(new, cx);
        }
    }

    pub(super) fn tab_menu(
        &mut self,
        id: ViewId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_view(id, cx);
        let view = cx.weak_entity();
        let can_delete = self.schema(cx).is_some_and(|schema| schema.views.len() > 1);
        self.open_menu(place, window, cx, |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Rename")
                    .icon(icon("pencil"))
                    .on_click(act(&view, move |this, window, cx| {
                        this.open_rename(id, place, window, cx);
                    })),
            )
            .item(
                PopupMenuItem::new("Layout…")
                    .icon(icon("sliders-horizontal"))
                    .on_click(act(&view, move |this, window, cx| {
                        this.open_panel(Panel::Layout, place, window, cx);
                    })),
            )
            .item(
                PopupMenuItem::new("Duplicate")
                    .icon(icon("copy"))
                    .on_click(act(&view, move |this, _, cx| {
                        let new = this.change_schema(cx, |schema| schema.duplicate_view(id));
                        if let Some(new) = new.flatten() {
                            this.choose_view(new, cx);
                        }
                    })),
            )
            .separator()
            .item(
                PopupMenuItem::new("Delete view")
                    .icon(icon("trash"))
                    .danger()
                    .disabled(!can_delete)
                    .on_click(act(&view, move |this, _, cx| {
                        this.change_schema(cx, |schema| schema.delete_view(id));
                    })),
            )
        });
    }

    pub(super) fn view_options_menu(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let access = self.access(cx);
        let Some(schema) = self.schema(cx) else {
            return;
        };
        self.open_menu(place, window, cx, |menu, _, _| {
            let open = |label: &'static str, name: &'static str, panel: fn() -> Panel| {
                PopupMenuItem::new(label)
                    .icon(icon(name))
                    .disabled(!access.views)
                    .on_click(act(&view, move |this, window, cx| {
                        this.open_panel(panel(), place, window, cx);
                    }))
            };
            menu.item(open("Layout", "layout-grid", || Panel::Layout))
                .item(open("Properties", "list", || Panel::Properties))
                .item(
                    PopupMenuItem::new("Filter")
                        .icon(icon("list-filter"))
                        .disabled(!access.views)
                        .on_click(act(&view, move |this, window, cx| {
                            this.new_filter_menu(place, window, cx);
                        })),
                )
                .item(
                    PopupMenuItem::new("Sort")
                        .icon(icon("arrow-up-down"))
                        .disabled(!access.views)
                        .on_click(act(&view, move |this, window, cx| {
                            this.open_sorts(place, window, cx);
                        })),
                )
                .item(open("Group", "group", || Panel::Group))
                .item(
                    PopupMenuItem::new("Colour rows")
                        .icon(icon("palette"))
                        .disabled(!access.views)
                        .on_click(act(&view, move |this, window, cx| {
                            this.open_colors(place, window, cx);
                        })),
                )
                .item(open("Sub-items", "list-tree", || Panel::SubItems))
                .item(
                    PopupMenuItem::new("Dependencies")
                        .icon(icon("corner-down-right"))
                        .disabled(!access.properties)
                        .on_click(act(&view, move |this, window, cx| {
                            this.open_panel(Panel::Dependencies, place, window, cx);
                        })),
                )
                .item(
                    PopupMenuItem::new("Automations")
                        .icon(icon("zap"))
                        .disabled(!access.properties)
                        .on_click(act(&view, |this, window, cx| {
                            open_automations(this.library.clone(), this.page, window, cx);
                        })),
                )
                .item(
                    PopupMenuItem::new("Import CSV…")
                        .icon(icon("file-down"))
                        .disabled(!access.rows)
                        .on_click(act(&view, |this, window, cx| {
                            csv_form::open(this.library.clone(), this.page, window, cx);
                        })),
                )
                .separator()
                .item(
                    PopupMenuItem::new("Lock database")
                        .checked(schema.locked)
                        .disabled(!access.rows)
                        .on_click(act(&view, |this, _, cx| {
                            this.change_schema(cx, |schema| schema.locked = !schema.locked);
                        })),
                )
                .item(
                    PopupMenuItem::new("Lock views")
                        .checked(schema.views_locked)
                        .disabled(!access.rows)
                        .on_click(act(&view, |this, _, cx| {
                            this.change_schema(cx, |schema| {
                                schema.views_locked = !schema.views_locked;
                            });
                        })),
                )
        });
    }

    // Filters, sorts and groups

    pub(super) fn new_filter_menu(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let mut properties = self.live_properties(cx);
        properties.retain(can_filter);
        let chosen: Chosen<PropertyId> = Rc::new(move |this, id, window, cx| {
            this.add_filter(id, place, window, cx);
        });
        self.open_menu(place, window, cx, |menu, _, _| {
            property_items(menu.label("Filter by"), &view, &properties, &chosen)
                .separator()
                .item(
                    PopupMenuItem::new("Advanced filter…")
                        .icon(icon("list-tree"))
                        .on_click(act(&view, move |this: &mut Self, window, cx| {
                            this.open_advanced(place, window, cx);
                        })),
                )
                .scrollable(true)
        });
    }

    fn add_filter(
        &mut self,
        property: PropertyId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view;
        let index = self.change_schema(cx, |schema| {
            let filter = Filter::new(schema.property(property)?);
            let filters = &mut schema.view_mut(view)?.filters;
            filters.push(filter);
            Some(filters.len() - 1)
        });
        if let Some(index) = index.flatten() {
            self.open_filter(index, place, window, cx);
        }
    }

    pub(super) fn new_sort_menu(
        &mut self,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let sorted: Vec<_> = self
            .schema(cx)
            .and_then(|schema| Some(schema.view(self.view)?.sorts.clone()))
            .unwrap_or_default();
        let mut properties = self.live_properties(cx);
        properties.retain(|one| {
            one.kind.kind() != PropertyType::Button
                && sorted.iter().all(|sort| sort.property != one.id)
        });
        let chosen: Chosen<PropertyId> = Rc::new(move |this, property, window, cx| {
            this.change_view(cx, |view| {
                view.sorts.push(Sort {
                    property,
                    descending: false,
                });
            });
            this.open_panel(Panel::Sorts, place, window, cx);
        });
        self.open_menu(place, window, cx, |menu, _, _| {
            property_items(menu.label("Sort by"), &view, &properties, &chosen).scrollable(true)
        });
    }

    /// Makes this the only sort, as from the menu of a column.
    fn sort_by(&self, property: PropertyId, descending: bool, cx: &mut Context<Self>) {
        self.change_view(cx, |view| {
            view.sorts = vec![Sort {
                property,
                descending,
            }];
        });
    }

    pub(super) fn group_by(
        &self,
        which: Which,
        property: Option<PropertyId>,
        cx: &mut Context<Self>,
    ) {
        let view = self.view;
        self.change_schema(cx, |schema| {
            let grouping = property
                .and_then(|property| schema.property(property))
                .and_then(Grouping::new);
            if let Some(view) = schema.view_mut(view) {
                match which {
                    Which::Outer => {
                        // The same groups inside each other make no sense.
                        let inner = view.sub_grouping.as_ref();
                        if property.is_none() || inner.map(|one| one.property) == property {
                            view.sub_grouping = None;
                        }
                        view.grouping = grouping;
                    }
                    Which::Inner => view.sub_grouping = grouping,
                }
            }
        });
    }

    pub(super) fn group_menu(
        &mut self,
        which: Which,
        key: &GroupKey,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let key = key.clone();
        self.open_menu(place, window, cx, |menu, _, _| {
            menu.item(
                PopupMenuItem::new("Hide group")
                    .icon(icon("eye-off"))
                    .on_click(act(&view, move |this, _, cx| {
                        this.toggle_group(which, &key, cx)
                    })),
            )
            .item(
                PopupMenuItem::new("Group settings…")
                    .icon(icon("sliders-horizontal"))
                    .on_click(act(&view, move |this, window, cx| {
                        this.open_panel(Panel::Group, place, window, cx);
                    })),
            )
        });
    }

    /// Hides a group or shows it again.
    pub(super) fn toggle_group(&self, which: Which, key: &GroupKey, cx: &mut Context<Self>) {
        self.change_view(cx, |view| {
            if let Some(grouping) = which.of_view_mut(view) {
                grouping.toggle_hidden(key);
            }
        });
    }

    pub(super) fn total_menu(
        &mut self,
        property: PropertyId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let Some((kind, now)) = self.total_of(property, cx) else {
            return;
        };
        self.open_menu(place, window, cx, |menu, _, _| {
            total_items(menu, &view, property, kind, now).scrollable(true)
        });
    }

    fn total_of(
        &self,
        property: PropertyId,
        cx: &Context<Self>,
    ) -> Option<(PropertyType, Option<Total>)> {
        let schema = self.schema(cx)?;
        let kind = schema.property(property)?.kind.acts_as();
        let now = schema.view(self.view)?.totals.get(&property).copied();
        Some((kind, now))
    }

    // Properties

    /// Adds a property, beside another one or at the end.
    pub(super) fn new_property_menu(
        &mut self,
        beside: Option<(PropertyId, bool)>,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.weak_entity();
        let chosen: Chosen<PropertyType> = Rc::new(move |this, kind, window, cx| {
            this.add_property(kind, beside, place, window, cx);
        });
        self.open_menu(place, window, cx, |menu, _, _| {
            type_items(menu.label("New property"), &view, None, &chosen).scrollable(true)
        });
    }

    fn add_property(
        &mut self,
        kind: PropertyType,
        beside: Option<(PropertyId, bool)>,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.view;
        let new = self.change_schema(cx, |schema| {
            let id = schema.add_property(kind);
            match beside {
                Some((beside, after)) => schema.place_column(view, id, beside, after),
                // Other layouts hide new properties until they are asked for.
                None => schema.change_column(view, id, |column| column.visible = true),
            }
            id
        });
        if let Some(id) = new {
            self.open_property(id, place, window, cx);
        }
    }

    pub(super) fn property_menu(
        &mut self,
        id: PropertyId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let access = self.access(cx);
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let (Some(property), Some(view)) = (schema.property(id), schema.view(self.view)) else {
            return;
        };
        let kind = property.kind.kind();
        let is_title = property.is_title();
        let is_frozen = view.freeze == Some(id);
        let columns = schema.columns(view);
        let is_wrapped = columns
            .iter()
            .any(|(column, _)| column.property == id && column.wrap);
        let is_table = view.layout == Layout::Table && !matches!(self.place, Place::Row(_));
        let acts_as = property.kind.acts_as();
        let can_group = !GroupUnit::for_type(acts_as).is_empty();
        // A button has nothing to compare.
        let has_values = !Operator::for_type(acts_as).is_empty();
        let total = view.totals.get(&id).copied();
        let weak = cx.weak_entity();
        self.open_menu(place, window, cx, move |menu, window, cx| {
            let item = |label: &'static str, name: &'static str| {
                PopupMenuItem::new(label).icon(icon(name))
            };
            let mut menu = menu.item(
                item("Edit property…", "sliders-horizontal")
                    .disabled(!access.properties)
                    .on_click(act(&weak, move |this, window, cx| {
                        this.open_property(id, place, window, cx);
                    })),
            );
            if !is_title && access.properties {
                let view = weak.clone();
                menu = menu.submenu_with_icon(
                    Some(icon("replace")),
                    "Change type",
                    window,
                    cx,
                    move |menu, _, _| {
                        let chosen: Chosen<PropertyType> = Rc::new(move |this, to, window, cx| {
                            this.change_type(id, to, window, cx);
                        });
                        type_items(menu, &view, Some(kind), &chosen).scrollable(true)
                    },
                );
            }
            if is_table && access.views {
                menu = menu
                    .separator()
                    .item(
                        item("Filter", "list-filter")
                            .disabled(!has_values)
                            .on_click(act(&weak, move |this, window, cx| {
                                this.add_filter(id, place, window, cx);
                            })),
                    )
                    .item(
                        item("Sort ascending", "arrow-up")
                            .disabled(!has_values)
                            .on_click(act(&weak, move |this, _, cx| this.sort_by(id, false, cx))),
                    )
                    .item(
                        item("Sort descending", "arrow-down")
                            .disabled(!has_values)
                            .on_click(act(&weak, move |this, _, cx| this.sort_by(id, true, cx))),
                    );
                if can_group {
                    menu = menu.item(item("Group by this", "group").on_click(act(
                        &weak,
                        move |this, _, cx| {
                            this.group_by(Which::Outer, Some(id), cx);
                        },
                    )));
                }
                let view = weak.clone();
                menu = menu
                    .submenu_with_icon(
                        Some(icon("sigma")),
                        "Calculate",
                        window,
                        cx,
                        move |menu, _, _| {
                            total_items(menu, &view, id, acts_as, total).scrollable(true)
                        },
                    )
                    .separator()
                    .item(
                        item(
                            if is_frozen {
                                "Unfreeze columns"
                            } else {
                                "Freeze up to here"
                            },
                            "pin",
                        )
                        .on_click(act(&weak, move |this, _, cx| {
                            this.change_view(cx, |view| {
                                view.freeze = (!is_frozen).then_some(id);
                            });
                        })),
                    )
                    .item(
                        item("Wrap text", "text-wrap")
                            .checked(is_wrapped)
                            .on_click(act(&weak, move |this, _, cx| {
                                let view = this.view;
                                this.change_schema(cx, |schema| {
                                    schema.change_column(view, id, |column| {
                                        column.wrap = !is_wrapped;
                                    });
                                });
                            })),
                    );
                if !is_title {
                    menu = menu.item(
                        item("Hide", "eye-off")
                            .on_click(act(&weak, move |this, _, cx| this.toggle_property(id, cx))),
                    );
                }
            }
            if access.properties {
                menu = menu.separator();
                if is_table {
                    for (label, name, after) in [
                        ("Insert left", "arrow-left", false),
                        ("Insert right", "arrow-right", true),
                    ] {
                        menu = menu.item(item(label, name).on_click(act(
                            &weak,
                            move |this, window, cx| {
                                this.new_property_menu(Some((id, after)), place, window, cx);
                            },
                        )));
                    }
                }
                if !is_title {
                    menu = menu
                        .item(item("Duplicate property", "copy").on_click(act(
                            &weak,
                            move |this, _, cx| {
                                let view = this.view;
                                this.change_schema(cx, |schema| {
                                    schema.duplicate_property(id, view)
                                });
                            },
                        )))
                        .item(
                            item("Delete property", "trash")
                                .danger()
                                .on_click(act(&weak, move |this, _, cx| {
                                    this.delete_property(id, cx)
                                })),
                        );
                }
            }
            menu
        });
    }

    pub(super) fn delete_property(&self, id: PropertyId, cx: &mut Context<Self>) {
        self.change_schema(cx, |schema| schema.delete_property(id, now()));
    }

    /// Shows a property in this view or hides it.
    pub(super) fn toggle_property(&self, id: PropertyId, cx: &mut Context<Self>) {
        let view = self.view;
        self.change_schema(cx, |schema| {
            schema.change_column(view, id, |column| column.visible = !column.visible);
        });
    }

    /// Changes the kind of a property, and asks first if values would go.
    pub(super) fn change_type(
        &mut self,
        id: PropertyId,
        to: PropertyType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let library = self.library.read(cx);
        let Some(conversion) = library.conversion(self.page, id, to) else {
            return;
        };
        if conversion.lost == 0 {
            return self.edit(conversion.edit, cx);
        }
        self.close_popup(window, cx);
        let view = cx.weak_entity();
        let (lost, filled) = (conversion.lost, conversion.filled);
        let text = format!(
            "{lost} of {filled} {} can't be kept as {}. Undo brings them back until Tars is closed.",
            if filled == 1 { "value" } else { "values" },
            to.label(),
        );
        window.open_dialog(cx, move |dialog, _, _| {
            let change = act(&view, move |this, window, cx| {
                window.close_dialog(cx);
                // Worked out again, as the rows may have changed since.
                let conversion = this.library.read(cx).conversion(this.page, id, to);
                if let Some(conversion) = conversion {
                    this.edit(conversion.edit, cx);
                }
            });
            dialog
                .title("Some values will be lost")
                .child(div().text_sm().child(text.clone()))
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-type")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("change-type")
                                .danger()
                                .label("Change type")
                                .on_click(change),
                        ),
                )
        });
    }

    // Rows

    /// The keys of the groups that a row is in, if it is in only one place.
    fn keys_of(&self, row: PageId) -> Vec<GroupKey> {
        let mut groups = &self.shown.groups;
        let mut keys = Vec::new();
        while let Some(group) = groups.iter().find(|group| group.rows.contains(&row)) {
            keys.extend(group.key.clone());
            groups = &group.inner;
        }
        keys
    }

    pub(super) fn row_menu(
        &mut self,
        row: PageId,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let access = self.access(cx);
        let is_table = self
            .schema(cx)
            .and_then(|schema| Some(schema.view(self.view)?.layout))
            == Some(Layout::Table);
        let is_sorted = self
            .schema(cx)
            .and_then(|schema| Some(!schema.view(self.view)?.sorts.is_empty()))
            .unwrap_or_default();
        let keys = self.keys_of(row);
        let has_sub_items = self
            .schema(cx)
            .is_some_and(|schema| schema.sub_items().is_some());
        // More than one row can be selected.
        let marked = self.marked.as_ref().map(|marked| marked.rows.clone());
        let rows: Vec<_> = marked
            .filter(|rows| rows.contains(&row))
            .map_or_else(|| vec![row], |rows| rows.into_iter().collect());
        let count = rows.len();
        let view = cx.weak_entity();
        self.open_menu(place, window, cx, |menu, _, _| {
            let open = |label: &'static str, name: &'static str, how: OpenIn| {
                PopupMenuItem::new(label).icon(icon(name)).on_click(act(
                    &view,
                    move |this, window, cx| {
                        this.open_row(row, how, window, cx);
                    },
                ))
            };
            let menu = menu
                .item(open("Open in side peek", "panel-right", OpenIn::Side))
                .item(open("Open in centre peek", "square", OpenIn::Center))
                .item(open("Open as full page", "maximize-2", OpenIn::Full))
                .item(
                    PopupMenuItem::new("Copy link")
                        .icon(icon("link"))
                        .on_click(move |_, _, cx| copy_page_link(row, cx)),
                );
            if !access.rows {
                return menu;
            }
            let menu = menu.separator();
            let menu = if is_table && !is_sorted {
                [
                    ("Insert above", "arrow-up", false),
                    ("Insert below", "arrow-down", true),
                ]
                .into_iter()
                .fold(menu, |menu, (label, name, after)| {
                    let keys = keys.clone();
                    menu.item(PopupMenuItem::new(label).icon(icon(name)).on_click(act(
                        &view,
                        move |this, window, cx| {
                            let new = NewRow {
                                groups: &keys,
                                beside: Some((row, after)),
                                ..NewRow::default()
                            };
                            this.add_and_edit(new, window, cx);
                        },
                    )))
                })
            } else {
                menu
            };
            let menu = if has_sub_items {
                menu.item(
                    PopupMenuItem::new("Add sub-item")
                        .icon(icon("corner-down-right"))
                        .on_click(act(&view, move |this, window, cx| {
                            this.add_child(row, window, cx);
                        })),
                )
            } else {
                menu
            };
            menu.item(
                PopupMenuItem::new("Save as template")
                    .icon(icon("layout-template"))
                    .on_click(act(&view, move |this, window, cx| {
                        let page = this.page;
                        let new = this
                            .library
                            .update(cx, |library, cx| library.add_template(page, Some(row), cx));
                        if let Some(new) = new {
                            this.open_row(new, OpenIn::Center, window, cx);
                        }
                    })),
            )
            .item(
                PopupMenuItem::new("Duplicate")
                    .icon(icon("copy"))
                    .on_click(act(&view, move |this, _, cx| {
                        this.library
                            .update(cx, |library, cx| library.duplicate_row(row, cx));
                    })),
            )
            .item(
                PopupMenuItem::new(if count > 1 {
                    format!("Delete {count} rows")
                } else {
                    "Delete".into()
                })
                .icon(icon("trash"))
                .danger()
                .on_click(act(&view, move |this, _, cx| this.trash_rows(&rows, cx))),
            )
        });
    }
}

fn total_items(
    menu: PopupMenu,
    view: &WeakEntity<DatabaseView>,
    property: PropertyId,
    kind: PropertyType,
    now: Option<Total>,
) -> PopupMenu {
    let item = |label: &'static str, total: Option<Total>| {
        PopupMenuItem::new(label)
            .checked(now == total)
            .on_click(act(view, move |this, _, cx| {
                this.change_view(cx, |view| {
                    match total {
                        Some(total) => view.totals.insert(property, total),
                        None => view.totals.remove(&property),
                    };
                });
            }))
    };
    Total::for_type(kind)
        .into_iter()
        .fold(menu.item(item("None", None)), |menu, total| {
            menu.item(item(total.label(), Some(total)))
        })
}
