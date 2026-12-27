//! The box that searches every note, or jumps to a recent one.

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, FontWeight, HighlightStyle, MouseMoveEvent,
    Role, ScrollHandle, SharedString, Stateful, StyledText, Subscription, Task, WeakEntity, Window,
    div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{DateRange, Days, PageId, SearchWords, read_search};
use tars_store::{SearchHit, SearchOrder, SearchQuery};

use crate::{
    access::pressable,
    actions::{self, CloseSearch, NextResult, PreviousResult},
    dates,
    icons::page_icon,
    library::{Library, NoteKind, SearchFilter, Source},
    theme,
};

const LONGEST_RESULTS: usize = 50;
const RECENT_NOTES: usize = 8;

pub(crate) enum SearchBoxEvent {
    Opened(PageId),
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Row {
    Page(SearchHit),
    Suggestion(NoteKind),
}

pub(crate) struct SearchBox {
    library: Entity<Library>,
    text: Entity<InputState>,
    filter: SearchFilter,
    title_only: bool,
    /// Whether the typed words are searched for as they are.
    is_literal: bool,
    order: SearchOrder,
    rows: Vec<Row>,
    highlighted: usize,
    /// Replacing this cancels the search that is running.
    search: Option<Task<()>>,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl EventEmitter<SearchBoxEvent> for SearchBox {}

const fn order_label(order: SearchOrder) -> &'static str {
    match order {
        SearchOrder::BestMatch => "Best match",
        SearchOrder::Edited => "Last edited",
        SearchOrder::Created => "Newest",
    }
}

/// What was understood of a search, such as `Created 14 Dec – 20 Dec 2026`.
fn understood(words: &SearchWords) -> Option<String> {
    let days = |verb: &str, days: Option<Days>| {
        Some(match days?.first.zip(days?.last) {
            Some((first, last)) if first == last => format!("{verb} {}", dates::typed(first)),
            Some((first, last)) => {
                format!("{verb} {} – {}", dates::typed(first), dates::typed(last))
            }
            None => match (days?.first, days?.last) {
                (Some(first), _) => format!("{verb} since {}", dates::typed(first)),
                (None, Some(last)) => format!("{verb} until {}", dates::typed(last)),
                (None, None) => return None,
            },
        })
    };
    let having = words
        .having
        .map(|having| NoteKind::from(having).label().to_owned());
    let parts: Vec<_> = [
        having,
        days("Created", words.created),
        days("Edited", words.edited),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

type SetRange = fn(&mut SearchFilter, Option<DateRange>);

impl SearchBox {
    pub(crate) fn new(
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("Search all notes"));
        text.update(cx, |text, cx| text.focus(window, cx));
        let subscription = cx.subscribe(&text, |this, _, event, cx| match event {
            InputEvent::Change => {
                if this.typed(cx).is_empty() {
                    this.is_literal = false;
                }
                this.update(cx);
            }
            InputEvent::PressEnter { .. } => this.pick(cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let mut this = Self {
            library,
            text,
            filter: SearchFilter::default(),
            title_only: false,
            is_literal: false,
            order: SearchOrder::default(),
            rows: Vec::new(),
            highlighted: 0,
            search: None,
            scroll: ScrollHandle::new(),
            _subscription: subscription,
        };
        this.update(cx);
        this
    }

    fn typed(&self, cx: &Context<Self>) -> SharedString {
        self.text.read(cx).value()
    }

    /// Finds notes for what is typed and chosen now.
    fn update(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let typed = self.typed(cx);
        let words = (!self.is_literal).then_some(&typed);
        let words = words.and_then(|typed| read_search(typed, dates::today()));
        let text = match &words {
            Some(words) => words.text.clone(),
            None => typed.to_string(),
        };
        self.filter.words = words.unwrap_or_default();
        if text.trim().is_empty() {
            self.search = None;
            let is_filtered = self.filter != SearchFilter::default();
            let limit = if is_filtered {
                LONGEST_RESULTS
            } else {
                RECENT_NOTES
            };
            let notes = self.library.read(cx).recent(&self.filter, limit);
            let pages = notes.into_iter().map(|note| {
                Row::Page(SearchHit {
                    page: note.id,
                    excerpt: note.preview.clone(),
                    found: Vec::new(),
                    file: None,
                })
            });
            let suggestions = NoteKind::ALL.into_iter().filter(|_| !is_filtered);
            let rows = pages.chain(suggestions.map(Row::Suggestion)).collect();
            self.set_rows(rows);
            return;
        }
        let query = SearchQuery {
            text,
            title_only: self.title_only,
            order: self.order,
            limit: LONGEST_RESULTS,
        };
        let hits = self.library.read(cx).search(query, &self.filter);
        self.search = Some(cx.spawn(async move |this, cx| {
            let hits = hits.await;
            // An error here only means the box was closed.
            this.update(cx, |this, cx| {
                match hits {
                    Ok(hits) => this.set_rows(hits.into_iter().map(Row::Page).collect()),
                    Err(error) => {
                        tracing::error!(error = &error as &dyn std::error::Error, "search failed");
                        this.set_rows(Vec::new());
                    }
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn set_rows(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.highlighted = 0;
        self.scroll.scroll_to_item(0);
    }

    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        change(self);
        self.update(cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let count = self.rows.len();
        if count > 0 {
            let step = if forward { 1 } else { count - 1 };
            self.highlighted = (self.highlighted + step) % count;
            // The heading above the first row is an item too, as is the one
            // above the suggestions.
            let first_suggestion = self.first_suggestion();
            let headings = 1 + usize::from(self.highlighted >= first_suggestion);
            let item = if self.highlighted == 0 {
                0
            } else {
                self.highlighted + headings
            };
            self.scroll.scroll_to_item(item);
            cx.notify();
        }
    }

    fn first_suggestion(&self) -> usize {
        self.rows
            .iter()
            .position(|row| matches!(row, Row::Suggestion(_)))
            .unwrap_or(self.rows.len())
    }

    fn pick(&mut self, cx: &mut Context<Self>) {
        match self.rows.get(self.highlighted) {
            Some(Row::Page(hit)) => cx.emit(SearchBoxEvent::Opened(hit.page)),
            Some(Row::Suggestion(kind)) => {
                let kind = *kind;
                self.change(cx, |this| this.filter.kind = Some(kind));
            }
            None => {}
        }
    }

    // Drawing

    fn heading(text: &'static str, cx: &Context<Self>) -> AnyElement {
        div()
            .flex_none()
            .px_3()
            .pt_2()
            .pb_1()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child(text)
            .into_any_element()
    }

    fn row(&self, index: usize, name: SharedString, cx: &Context<Self>) -> Stateful<Div> {
        let is_highlighted = self.highlighted == index;
        h_flex()
            .id(("result", index))
            .map(|row| pressable(row, Role::ListBoxOption, name, cx))
            .aria_selected(is_highlighted)
            .flex_none()
            .mx_1()
            .px_2()
            .py(rems(0.4))
            .gap_2()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .when(is_highlighted, |row| row.bg(cx.theme().accent))
            .on_mouse_move(cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
                if this.highlighted != index {
                    this.highlighted = index;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.highlighted = index;
                this.pick(cx);
            }))
    }

    fn page_row(&self, index: usize, hit: &SearchHit, cx: &Context<Self>) -> AnyElement {
        let library = self.library.read(cx);
        let Some(note) = library.note(hit.page) else {
            return div().into_any_element();
        };
        let title = SharedString::from(note.display_title().to_owned());
        let place = library.place_name(note);
        let date = dates::short(note.edited_at, dates::today());
        let muted = cx.theme().muted_foreground;
        let highlight = HighlightStyle {
            color: Some(theme::accent(cx)),
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let found = hit.found.iter().map(|range| (range.clone(), highlight));
        let excerpt = StyledText::new(hit.excerpt.clone()).with_highlights(found);
        let file = hit.file.clone().map(|file| {
            h_flex()
                .gap_1()
                .text_xs()
                .text_color(muted)
                .child(Icon::new(IconName::Paperclip).xsmall())
                .child(div().min_w_0().truncate().child(SharedString::from(file)))
        });
        self.row(index, title.clone(), cx)
            .items_start()
            .child(
                div()
                    .mt(rems(0.1))
                    .child(page_icon(note.icon.as_ref(), 1., muted, library, cx)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(place),
                            )
                            .child(div().flex_none().text_xs().text_color(muted).child(date)),
                    )
                    .children(file)
                    .when(!hit.excerpt.is_empty(), |column| {
                        column.child(div().truncate().text_xs().text_color(muted).child(excerpt))
                    }),
            )
            .into_any_element()
    }

    fn results(&self, cx: &Context<Self>) -> Div {
        let is_search = !self.typed(cx).trim().is_empty();
        let first_suggestion = self.first_suggestion();
        let mut items = Vec::with_capacity(self.rows.len() + 2);
        for (index, row) in self.rows.iter().enumerate() {
            if index == first_suggestion {
                items.push(Self::heading("Suggested searches", cx));
            } else if index == 0 {
                let is_recent = !is_search && self.filter == SearchFilter::default();
                let heading = if is_recent { "Recent" } else { "Notes" };
                items.push(Self::heading(heading, cx));
            }
            items.push(match row {
                Row::Page(hit) => self.page_row(index, hit, cx),
                Row::Suggestion(kind) => self
                    .row(index, kind.label().into(), cx)
                    .text_sm()
                    .child(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(kind.label())
                    .into_any_element(),
            });
        }
        let is_empty = items.is_empty();
        div()
            .child(
                v_flex()
                    .id("results")
                    .max_h(rems(26.))
                    .pb_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(items),
            )
            .when(is_empty, |area| {
                area.child(
                    div()
                        .p_4()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No notes found"),
                )
            })
    }

    /// A menu item that changes the search.
    fn option(
        this: &WeakEntity<Self>,
        label: impl Into<SharedString>,
        is_on: bool,
        change: impl Fn(&mut Self) + 'static,
    ) -> PopupMenuItem {
        let this = this.clone();
        PopupMenuItem::new(label)
            .checked(is_on)
            .on_click(move |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.change(cx, &change);
                    this.text.update(cx, |text, cx| text.focus(window, cx));
                })
                // An error here only means the box was closed.
                .ok();
            })
    }

    fn filter_button(
        id: &'static str,
        label: impl Into<SharedString>,
        is_on: bool,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .label(label)
            .when(is_on, |button| button.bg(cx.theme().accent))
    }

    fn date_button(
        id: &'static str,
        name: &'static str,
        current: Option<DateRange>,
        set: SetRange,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let label = current.map_or_else(
            || name.to_owned(),
            |range| format!("{name}: {}", range.label()),
        );
        let this = cx.weak_entity();
        Self::filter_button(id, label, current.is_some(), cx).dropdown_menu(move |menu, _, _| {
            let any = Self::option(&this, "Any time", current.is_none(), move |this| {
                set(&mut this.filter, None);
            });
            DateRange::ALL
                .into_iter()
                .fold(menu.item(any), |menu, range| {
                    let is_on = current == Some(range);
                    menu.item(Self::option(&this, range.label(), is_on, move |this| {
                        set(&mut this.filter, Some(range));
                    }))
                })
        })
    }

    fn places(&self, cx: &Context<Self>) -> Vec<(SharedString, Option<Source>)> {
        let library = self.library.read(cx);
        let mut places = vec![
            ("All notes".into(), None),
            ("Notes".into(), Some(Source::Notes)),
        ];
        let folders = library.all_folders();
        places.extend(folders.map(|folder| {
            let source = Source::Folder(folder.id);
            (folder.name.clone().into(), Some(source))
        }));
        places
    }

    fn filters(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let order = self.order;
        let sort = {
            let this = this.clone();
            let is_on = order != SearchOrder::default();
            Self::filter_button("order", format!("Sort: {}", order_label(order)), is_on, cx)
                .dropdown_menu(move |menu, _, _| {
                    SearchOrder::ALL.into_iter().fold(menu, |menu, other| {
                        let label = order_label(other);
                        menu.item(Self::option(&this, label, order == other, move |this| {
                            this.order = other;
                        }))
                    })
                })
        };
        let places = self.places(cx);
        let place = self.filter.place.clone();
        let label = places
            .iter()
            .find(|(_, source)| *source == place && place.is_some())
            .map_or_else(|| "In".to_owned(), |(name, _)| format!("In: {name}"));
        let location = Self::filter_button("place", label, place.is_some(), cx).dropdown_menu(
            move |menu, _, _| {
                places.iter().fold(menu, |menu, (name, source)| {
                    let is_on = place == *source;
                    let source = source.clone();
                    menu.item(Self::option(&this, name.clone(), is_on, move |this| {
                        this.filter.place.clone_from(&source);
                    }))
                })
            },
        );
        let title_only = Self::filter_button("title-only", "Title only", self.title_only, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                this.change(cx, |this| this.title_only = !this.title_only);
            }));
        let kind = self.filter.kind.map(|kind| {
            Self::filter_button("kind", format!("{}  ×", kind.label()), true, cx).on_click(
                cx.listener(|this, _, _, cx| this.change(cx, |this| this.filter.kind = None)),
            )
        });
        let words = understood(&self.filter.words).map(|label| {
            Self::filter_button("words", format!("{label}  ×"), true, cx)
                .tooltip("Search for the typed words instead")
                .debug_selector(|| "search-words".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change(cx, |this| this.is_literal = true);
                }))
        });
        h_flex()
            .px_2()
            .py_1()
            .gap_1()
            .flex_wrap()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(words)
            .children(kind)
            .child(sort)
            .child(title_only)
            .child(location)
            .child(Self::date_button(
                "created",
                "Created",
                self.filter.created,
                |filter, range| filter.created = range,
                cx,
            ))
            .child(Self::date_button(
                "edited",
                "Edited",
                self.filter.edited,
                |filter, range| filter.edited = range,
                cx,
            ))
    }
}

impl Render for SearchBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .key_context(actions::SEARCH_BOX)
            .on_action(cx.listener(|_, _: &CloseSearch, _, cx| cx.emit(SearchBoxEvent::Closed)))
            .on_action(cx.listener(|this, _: &NextResult, _, cx| this.step(true, cx)))
            .on_action(cx.listener(|this, _: &PreviousResult, _, cx| this.step(false, cx)))
            .occlude()
            .w(rems(40.))
            .max_w_full()
            .overflow_hidden()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius_lg)
            .shadow_xl()
            .child(
                h_flex()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .child(
                        Icon::new(IconName::Search)
                            .small()
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.text).appearance(false)),
                    ),
            )
            .child(self.filters(cx))
            .child(self.results(cx))
    }
}

#[cfg(test)]
impl SearchBox {
    /// The titles of the notes that were found.
    pub(crate) fn titles(&self, cx: &gpui::App) -> Vec<String> {
        let library = self.library.read(cx);
        let pages = self.rows.iter().filter_map(|row| match row {
            Row::Page(hit) => library.note(hit.page),
            Row::Suggestion(_) => None,
        });
        pages.map(|note| note.title.clone()).collect()
    }
}
