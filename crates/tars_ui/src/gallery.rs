use std::{cell::Cell, collections::HashMap, ops::Range, rc::Rc};

use gpui::{
    Context, Div, Entity, EventEmitter, Pixels, Role, SharedString, Subscription, Task,
    UniformListScrollHandle, Window, canvas, div, img, prelude::*, rems, uniform_list,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, h_flex, scroll::ScrollableElement as _, v_flex,
};
use gpui_kit_assets::IconName;
use jiff::Timestamp;
use tars_core::{NoteSummary, PageId};

use crate::{
    access::pressable,
    dates,
    icons::{SmallPicture, page_icon, thumbnail},
    library::{Library, Source},
    settings::NotesView,
    theme,
};

/// The narrowest a card gets, in rems.
const CARD_WIDTH: f32 = 11.;
const CARD_HEIGHT: f32 = 9.;
/// Everything in a row of cards, with the title, date and space under them.
const ROW_HEIGHT: f32 = 13.5;
const EXCERPT_CHARS: usize = 400;

/// A card was clicked.
pub(crate) struct CardOpened(pub PageId);

struct Excerpt {
    /// The version of the note it was made from.
    edited_at: Timestamp,
    text: SharedString,
}

/// Notes as cards with a small picture of their text.
pub(crate) struct Gallery {
    library: Entity<Library>,
    source: Source,
    pages: Vec<PageId>,
    excerpts: HashMap<PageId, Excerpt>,
    load: Option<Task<()>>,
    width: Rc<Cell<Pixels>>,
    scroll: UniformListScrollHandle,
    _library_changed: Subscription,
}

impl EventEmitter<CardOpened> for Gallery {}

impl Gallery {
    pub(crate) fn new(library: Entity<Library>, source: Source, cx: &mut Context<Self>) -> Self {
        let library_changed = cx.observe(&library, |this, _, cx| this.refresh(cx));
        let mut this = Self {
            library,
            source,
            pages: Vec::new(),
            excerpts: HashMap::new(),
            load: None,
            width: Rc::default(),
            scroll: UniformListScrollHandle::new(),
            _library_changed: library_changed,
        };
        this.refresh(cx);
        this
    }

    pub(crate) fn show(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source != source {
            self.source = source;
            self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            self.refresh(cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        // Showing it changes the settings, which gets here again.
        if library.settings().notes_view != NotesView::Gallery {
            return;
        }
        let notes = library.notes_in(&self.source);
        self.pages = notes.into_iter().map(|note| note.id).collect();
        cx.notify();
    }

    /// Reads the text of cards that came into view.
    fn load(&mut self, pages: &[PageId], cx: &mut Context<Self>) {
        if self.load.is_some() {
            return;
        }
        let library = self.library.read(cx);
        let missing: Vec<(PageId, Timestamp)> = pages
            .iter()
            .filter_map(|page| library.note(*page))
            .filter(|note| {
                self.excerpts
                    .get(&note.id)
                    .is_none_or(|excerpt| excerpt.edited_at != note.edited_at)
            })
            .map(|note| (note.id, note.edited_at))
            .collect();
        if missing.is_empty() {
            return;
        }
        let ids = missing.iter().map(|(page, _)| *page).collect();
        let excerpts = library.excerpts(ids, EXCERPT_CHARS);
        self.load = Some(cx.spawn(async move |this, cx| {
            let excerpts = excerpts.await;
            // An error here only means the window is closing.
            this.update(cx, |this, cx| {
                this.load = None;
                let mut texts: HashMap<_, _> = match excerpts {
                    Ok(excerpts) => excerpts.into_iter().collect(),
                    Err(error) => {
                        tracing::error!(
                            error = &error as &dyn std::error::Error,
                            "could not read notes for the gallery"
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

    fn columns(&self, window: &Window) -> usize {
        let columns = self.width.get() / (window.rem_size() * (CARD_WIDTH + 1.));
        (columns as usize).max(1)
    }

    fn card(&self, note: &NoteSummary, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let id = note.id;
        let picture = note.thumbnail.as_ref();
        let picture = picture.map(|file| thumbnail(file, &self.library, window, cx));
        let picture = match picture {
            Some(SmallPicture::Ready(image)) => Some(image),
            Some(SmallPicture::Loading | SmallPicture::Failed) | None => None,
        };
        let icon = note.icon.as_ref().map(|icon| {
            let color = cx.theme().muted_foreground;
            page_icon(Some(icon), 1., color, self.library.read(cx), cx)
        });
        let theme = cx.theme();
        let excerpt = self.excerpts.get(&id).map(|excerpt| excerpt.text.clone());
        let title = SharedString::from(note.display_title().to_owned());
        let hover = theme.muted_foreground;
        v_flex().flex_1().min_w_0().px_1().child(
            v_flex()
                .id(SharedString::from(format!("card-{id}")))
                .map(|card| pressable(card, Role::Button, title.clone(), cx))
                // Room for the line around the card that has the keys.
                .p_1()
                .rounded(theme.radius)
                .cursor_pointer()
                .gap_1()
                .child(
                    div()
                        .h(rems(CARD_HEIGHT))
                        .p_3()
                        .overflow_hidden()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .hover(|card| card.border_color(hover))
                        .bg(theme::card(cx))
                        .text_size(rems(0.5))
                        .line_height(rems(0.75))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_size(rems(0.65))
                                .pb_1()
                                .child(title.clone()),
                        )
                        .map(|card| match picture {
                            Some(image) => card.child(
                                img(image)
                                    .w_full()
                                    .h(rems(CARD_HEIGHT - 2.8))
                                    .rounded(gpui::px(4.))
                                    .object_fit(gpui::ObjectFit::Cover),
                            ),
                            None => card.children(excerpt),
                        }),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .justify_center()
                        .text_sm()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .when(note.pinned, |row| {
                            row.child(Icon::new(IconName::Pin).xsmall())
                        })
                        .children(icon)
                        .child(div().min_w_0().truncate().child(title)),
                )
                .child(
                    div()
                        .text_center()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(dates::short(note.edited_at, dates::today())),
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(CardOpened(id)))),
        )
    }

    fn rows(
        &mut self,
        rows: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let columns = self.columns(window);
        let start = (rows.start * columns).min(self.pages.len());
        let end = (rows.end * columns).min(self.pages.len());
        let shown = self.pages[start..end].to_vec();
        self.load(&shown, cx);
        rows.map(|row| {
            let pages = self.pages.iter().skip(row * columns).take(columns);
            let library = self.library.read(cx);
            let notes: Vec<_> = pages
                .filter_map(|page| library.note(*page).cloned())
                .collect();
            let cards: Vec<_> = notes
                .iter()
                .map(|note| self.card(note, window, cx))
                .collect();
            // Empty places keep the last row's cards as wide as the others.
            let empty = columns.saturating_sub(cards.len());
            h_flex()
                .items_start()
                .w_full()
                .h(rems(ROW_HEIGHT))
                .px_4()
                .children(cards)
                .children((0..empty).map(|_| div().flex_1().px_2()))
        })
        .collect()
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self.width.clone();
        let gallery = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                if width.replace(bounds.size.width) != bounds.size.width {
                    // Drawing goes on now, and would lose the request to draw again.
                    window.defer(cx, move |_, cx| gallery.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let rows = self.pages.len().div_ceil(self.columns(window));
        div().relative().size_full().child(measure).map(|area| {
            if self.pages.is_empty() {
                return area.child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .pt(rems(6.))
                        .text_color(cx.theme().muted_foreground)
                        .child("No Notes"),
                );
            }
            area.child(
                uniform_list(
                    "gallery",
                    rows,
                    cx.processor(|this, rows: Range<usize>, window, cx| {
                        this.rows(rows, window, cx)
                    }),
                )
                .track_scroll(&self.scroll)
                .size_full()
                .pt_4(),
            )
            .vertical_scrollbar(&self.scroll)
        })
    }
}

#[cfg(test)]
impl Gallery {
    pub(crate) fn texts(&self) -> Vec<String> {
        let texts = self.pages.iter().filter_map(|page| self.excerpts.get(page));
        texts.map(|excerpt| excerpt.text.to_string()).collect()
    }
}
