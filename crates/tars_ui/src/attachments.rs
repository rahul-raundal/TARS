use std::{cell::Cell, ops::Range, rc::Rc};

use gpui::{
    AnyElement, Context, Div, Entity, EventEmitter, ObjectFit, Pixels, Role, SharedString,
    Subscription, UniformListScrollHandle, Window, canvas, div, img, prelude::*, px, rems,
    uniform_list,
};
use gpui_component::{
    ActiveTheme as _, Icon, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenuItem},
    scroll::ScrollableElement as _,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{BlockId, MediaKind, PageFile, PageFileKind, PageId, PageLink, StoredFile};
use tars_editor::size_label;

use crate::{
    access::pressable,
    icons::{SmallPicture, thumbnail},
    library::{Library, Source, files},
};

/// The narrowest a card gets, in rems.
const CARD_WIDTH: f32 = 9.;
const PICTURE_HEIGHT: f32 = 7.;
/// A row of cards with the names under them.
const ROW_HEIGHT: f32 = 11.;

pub(crate) enum AttachmentsEvent {
    /// Shows a file or website in its note.
    Show(PageLink),
    Closed,
}

/// The kinds of attachments, as Apple Notes groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Pictures,
    Audio,
    Documents,
    Websites,
}

impl Group {
    const ALL: [Self; 4] = [Self::Pictures, Self::Audio, Self::Documents, Self::Websites];

    /// The group of a file. Previews of websites are in none.
    const fn of(kind: PageFileKind) -> Option<Self> {
        match kind {
            PageFileKind::Media(MediaKind::Image | MediaKind::Video) => Some(Self::Pictures),
            PageFileKind::Media(MediaKind::Audio) => Some(Self::Audio),
            PageFileKind::Media(MediaKind::Pdf | MediaKind::File) => Some(Self::Documents),
            PageFileKind::Website => Some(Self::Websites),
            PageFileKind::Preview => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Pictures => "Photos & Videos",
            Self::Audio => "Audio",
            Self::Documents => "Documents",
            Self::Websites => "Websites",
        }
    }

    const fn nothing(self) -> &'static str {
        match self {
            Self::Pictures => "No Photos or Videos",
            Self::Audio => "No Audio",
            Self::Documents => "No Documents",
            Self::Websites => "No Websites",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Item {
    page: PageId,
    file: PageFile,
}

impl Item {
    fn stored(&self) -> Option<StoredFile> {
        Some(StoredFile {
            hash: self.file.hash.clone()?,
            name: self.file.title.clone(),
            size: self.file.size,
        })
    }

    const fn place(&self) -> (PageId, BlockId) {
        (self.page, self.file.block)
    }
}

/// Everything that is attached to the notes of a place.
pub(crate) struct Attachments {
    library: Entity<Library>,
    source: Source,
    group: Group,
    items: Vec<Item>,
    width: Rc<Cell<Pixels>>,
    scroll: UniformListScrollHandle,
    _library_changed: Subscription,
}

impl EventEmitter<AttachmentsEvent> for Attachments {}

impl Attachments {
    pub(crate) fn new(library: Entity<Library>, source: Source, cx: &mut Context<Self>) -> Self {
        let library_changed = cx.observe(&library, |this, _, cx| this.refresh(cx));
        let mut this = Self {
            library,
            source,
            group: Group::Pictures,
            items: Vec::new(),
            width: Rc::default(),
            scroll: UniformListScrollHandle::new(),
            _library_changed: library_changed,
        };
        this.refresh(cx);
        // Start with something to look at.
        let first = Group::ALL.into_iter().find(|group| this.count(*group) > 0);
        this.group = first.unwrap_or(Group::Pictures);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let items: Vec<_> = library
            .attachments(&self.source)
            .into_iter()
            .map(|(page, file)| Item {
                page,
                file: file.clone(),
            })
            .collect();
        if items != self.items {
            self.items = items;
            cx.notify();
        }
    }

    fn shown(&self) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(|item| Group::of(item.file.kind) == Some(self.group))
    }

    fn count(&self, group: Group) -> usize {
        let items = self.items.iter();
        items
            .filter(|item| Group::of(item.file.kind) == Some(group))
            .count()
    }

    fn columns(&self, window: &Window) -> usize {
        let columns = self.width.get() / (window.rem_size() * (CARD_WIDTH + 1.));
        (columns as usize).max(1)
    }

    /// The picture of a card, or an icon for its kind.
    fn picture(&self, item: &Item, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let icon = |name| Icon::new(name).large().text_color(muted).into_any_element();
        let file = &item.file;
        let hash = file.hash.as_ref();
        let small = match file.kind {
            PageFileKind::Media(MediaKind::Image) | PageFileKind::Website => {
                hash.map(|hash| thumbnail(hash, &self.library, window, cx))
            }
            PageFileKind::Media(_) | PageFileKind::Preview => None,
        };
        match small {
            Some(SmallPicture::Ready(image)) => {
                return img(image)
                    .size_full()
                    .rounded(cx.theme().radius)
                    .object_fit(ObjectFit::Cover)
                    .into_any_element();
            }
            Some(SmallPicture::Loading) => return div().into_any_element(),
            Some(SmallPicture::Failed) | None => {}
        }
        match file.kind {
            PageFileKind::Media(MediaKind::Image) => icon(IconName::Image),
            PageFileKind::Media(MediaKind::Video) => icon(IconName::Film),
            PageFileKind::Media(MediaKind::Audio) => icon(IconName::Music),
            PageFileKind::Media(MediaKind::Pdf) => icon(IconName::FileText),
            PageFileKind::Media(MediaKind::File) => icon(IconName::File),
            PageFileKind::Website | PageFileKind::Preview => icon(IconName::Globe),
        }
    }

    fn card(&self, item: &Item, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let picture = self.picture(item, window, cx);
        let theme = cx.theme();
        let (page, block) = item.place();
        let link = PageLink {
            page,
            block: Some(block),
        };
        let title = SharedString::from(item.file.title.clone());
        let note = self
            .library
            .read(cx)
            .note(page)
            .map(|note| SharedString::from(note.display_title().to_owned()))
            .unwrap_or_default();
        let detail = if item.file.size > 0 {
            SharedString::from(format!("{} · {note}", size_label(item.file.size)))
        } else {
            note
        };
        let hover = theme.muted_foreground;
        let stored = item.stored();
        let url = item.file.url.clone();
        let this = cx.weak_entity();
        let library = self.library.clone();
        let is_website = item.file.kind == PageFileKind::Website;
        v_flex().flex_1().min_w_0().px_2().child(
            v_flex()
                .id(SharedString::from(format!("attachment-{block}")))
                .map(|card| pressable(card, Role::Button, title.clone(), cx))
                .cursor_pointer()
                .gap_1()
                .child(
                    div()
                        .h(rems(PICTURE_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .rounded(theme.radius)
                        .border_1()
                        .border_color(theme.border)
                        .hover(|card| card.border_color(hover))
                        .bg(theme.popover)
                        .child(picture),
                )
                .child(div().truncate().text_sm().text_center().child(title))
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_center()
                        .text_color(theme.muted_foreground)
                        .child(detail),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(AttachmentsEvent::Show(link));
                }))
                .context_menu(move |menu, _, _| {
                    let this = this.clone();
                    let menu =
                        menu.item(PopupMenuItem::new("Show in note").on_click(move |_, _, cx| {
                            // An error here only means the window is closing.
                            this.update(cx, |_, cx| cx.emit(AttachmentsEvent::Show(link)))
                                .ok();
                        }));
                    if is_website {
                        let Some(url) = url.clone() else {
                            return menu;
                        };
                        return menu.item(
                            PopupMenuItem::new("Open in browser")
                                .on_click(move |_, _, cx| cx.open_url(&url)),
                        );
                    }
                    let Some(file) = stored.clone() else {
                        return menu;
                    };
                    let item = |label: &'static str, run: fn(&Entity<Library>, &StoredFile, &mut gpui::App)| {
                        let (library, file) = (library.clone(), file.clone());
                        PopupMenuItem::new(label)
                            .on_click(move |_, _, cx| run(&library, &file, cx))
                    };
                    menu.item(item("Open", files::open_file))
                        .item(item("Save a copy…", files::save_file))
                }),
        )
    }

    fn rows(
        &mut self,
        rows: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let columns = self.columns(window);
        let count = rows.len() * columns;
        let items: Vec<_> = self
            .shown()
            .skip(rows.start * columns)
            .take(count)
            .cloned()
            .collect();
        items
            .chunks(columns)
            .map(|items| {
                let cards: Vec<_> = items
                    .iter()
                    .map(|item| self.card(item, window, cx))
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

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let groups = Group::ALL.into_iter().map(|group| {
            let count = self.count(group);
            Button::new(group.label())
                .small()
                .ghost()
                .selected(self.group == group)
                .label(format!("{} {count}", group.label()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.group = group;
                    this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                }))
        });
        h_flex()
            .px_4()
            .py_2()
            .gap_1()
            .children(groups)
            .child(div().flex_1())
            .child(
                Button::new("close-attachments")
                    .small()
                    .ghost()
                    .icon(Icon::new(IconName::X))
                    .tooltip("Back to the notes")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(AttachmentsEvent::Closed))),
            )
    }
}

impl Render for Attachments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = self.width.clone();
        let this = cx.entity();
        let measure = canvas(
            move |bounds, window, cx| {
                if width.replace(bounds.size.width) != bounds.size.width {
                    // Drawing goes on now, and would lose the request to draw again.
                    window.defer(cx, move |_, cx| this.update(cx, |_, cx| cx.notify()));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let rows = self.count(self.group).div_ceil(self.columns(window));
        let body = div().relative().flex_1().min_h_0().child(measure);
        v_flex()
            .size_full()
            .child(self.header(cx))
            .child(if rows == 0 {
                body.child(
                    v_flex()
                        .size_full()
                        .items_center()
                        .pt(rems(5.))
                        .text_color(cx.theme().muted_foreground)
                        .child(self.group.nothing()),
                )
                .into_any_element()
            } else {
                body.child(
                    uniform_list(
                        "attachments",
                        rows,
                        cx.processor(|this, rows: Range<usize>, window, cx| {
                            this.rows(rows, window, cx)
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full()
                    .pt(px(8.)),
                )
                .vertical_scrollbar(&self.scroll)
                .into_any_element()
            })
    }
}

#[cfg(test)]
impl Attachments {
    pub(crate) fn names(&self) -> Vec<String> {
        self.items
            .iter()
            .map(|item| item.file.title.to_string())
            .collect()
    }
}
