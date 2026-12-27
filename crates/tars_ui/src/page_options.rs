//! The menu with the look of a page and how much is on it.

use gpui::{App, Context, Entity, WeakEntity, prelude::FluentBuilder as _};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use tars_core::{PageFont, PageId, PageLook, TextCount};
use tars_data::{Layout, Schema};

use crate::{
    library::{Library, transfer::ExportScope},
    locks,
    note_pane::{NotePane, copy_page_link},
    note_window, transfer_view,
};

type Change = fn(&mut PageLook);

fn count(number: usize, name: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {name}{plural}")
}

pub(crate) fn page_menu(
    menu: PopupMenu,
    library: &Entity<Library>,
    pane: &WeakEntity<NotePane>,
    page: PageId,
    size: TextCount,
    is_blank: bool,
    cx: &Context<PopupMenu>,
) -> PopupMenu {
    let note = library.read(cx).note(page);
    let look = note.map(|note| note.look).unwrap_or_default();
    let locked = note.is_some_and(|note| note.locked);
    let schema = library.read(cx).schema(page).cloned();
    let is_template = note.is_some_and(|note| note.is_template);
    let is_row = library.read(cx).database_of(page).is_some();
    let sealed = note.is_some_and(|note| note.sealed);
    let archived = note.is_some_and(|note| note.archived_at.is_some());
    let can_be_locked = schema.is_none() && !is_template && !is_row;
    let favorite = note.is_some_and(|note| note.favorite.is_some());
    let action = |label: &'static str, is_on, run: fn(&Entity<Library>, PageId, &mut App)| {
        let library = library.clone();
        PopupMenuItem::new(label)
            .checked(is_on)
            .on_click(move |_, _, cx| run(&library, page, cx))
    };
    let option = |label: &'static str, is_on: bool, change: Change| {
        let library = library.clone();
        PopupMenuItem::new(label)
            .checked(is_on)
            .on_click(move |_, _, cx| {
                library.update(cx, |library, cx| library.change_look(page, cx, change));
            })
    };
    let fonts: [(PageFont, Change); 3] = [
        (PageFont::Default, |look| look.font = PageFont::Default),
        (PageFont::Serif, |look| look.font = PageFont::Serif),
        (PageFont::Mono, |look| look.font = PageFont::Mono),
    ];
    let menu = menu.label("Font");
    fonts
        .into_iter()
        .fold(menu, |menu, (font, change)| {
            menu.item(option(font.label(), look.font == font, change))
        })
        .separator()
        .item(option("Small text", look.small_text, |look| {
            look.small_text = !look.small_text;
        }))
        .item(option("Full width", look.full_width, |look| {
            look.full_width = !look.full_width;
        }))
        .item({
            let library = library.clone();
            let shown = library.read(cx).settings().show_outline;
            PopupMenuItem::new("Page outline")
                .checked(shown)
                .on_click(move |_, _, cx| {
                    library.update(cx, |library, cx| {
                        library.update_settings(cx, |settings| settings.show_outline = !shown);
                    });
                })
        })
        .map(|menu| match &schema {
            Some(schema) => {
                let lock = |label: &'static str, is_on, change: fn(&mut Schema)| {
                    let library = library.clone();
                    PopupMenuItem::new(label)
                        .checked(is_on)
                        .on_click(move |_, _, cx| {
                            library.update(cx, |library, cx| {
                                library.change_schema(page, cx, change);
                            });
                        })
                };
                menu.item(lock("Lock database", schema.locked, |schema| {
                    schema.locked = !schema.locked;
                }))
                .item(lock("Lock views", schema.views_locked, |schema| {
                    schema.views_locked = !schema.views_locked;
                }))
            }
            None => menu.item(action("Lock page", locked, |library, page, cx| {
                library.update(cx, |library, cx| library.toggle_lock(page, cx));
            })),
        })
        .when(is_blank && schema.is_none() && !locked && !sealed, |menu| {
            menu.item(action("Turn into database", false, |library, page, cx| {
                library.update(cx, |library, cx| {
                    library.turn_into_database(page, Schema::new(Layout::Table), cx);
                });
            }))
        })
        .separator()
        .item(action("Favourite", favorite, |library, page, cx| {
            library.update(cx, |library, cx| library.toggle_favorite(page, cx));
        }))
        .item(action("Copy link", false, |_, page, cx| {
            copy_page_link(page, cx);
        }))
        .when(schema.is_none(), |menu| {
            let pane = pane.clone();
            menu.item(
                PopupMenuItem::new("Version history").on_click(move |_, window, cx| {
                    // An error here only means the window is closing.
                    pane.update(cx, |pane, cx| pane.show_versions(window, cx))
                        .ok();
                }),
            )
        })
        .when(can_be_locked, |menu| {
            let library = library.clone();
            let label = if sealed {
                "Remove password lock…"
            } else {
                "Lock with password…"
            };
            menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                if sealed {
                    locks::unlock_for_good(&library, page, window, cx);
                } else {
                    locks::lock(&library, page, window, cx);
                }
            }))
        })
        .item(action("Archive", archived, |library, page, cx| {
            library.update(cx, |library, cx| {
                let is_archived = library.note(page).is_some_and(|note| !note.is_listed());
                if is_archived {
                    library.unarchive(page, cx);
                } else {
                    library.archive(page, cx);
                }
            });
        }))
        .when(!is_template && !is_row && !sealed, |menu| {
            menu.item(action("Save as template", false, |library, page, cx| {
                library.update(cx, |library, cx| library.save_as_template(page, cx));
            }))
        })
        .item(action("Open in new window", false, |library, page, cx| {
            note_window::open(library.clone(), page, cx);
        }))
        .separator()
        .item({
            let library = library.clone();
            PopupMenuItem::new("Export…").on_click(move |_, window, cx| {
                let scope = ExportScope::Page {
                    page,
                    with_inside: true,
                };
                transfer_view::open_export(&library, scope, window, cx);
            })
        })
        .item(action("Print…", false, |library, page, cx| {
            transfer_view::print(library, page, cx);
        }))
        .separator()
        .label(count(size.words, "word"))
        .label(count(size.characters, "character"))
}
