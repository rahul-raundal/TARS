//! The boxes that choose the icon and the cover of a page.

use std::ops::Range;

use gpui::{
    Anchor, AnyElement, App, Background, Bounds, ClickEvent, Context, Entity, EventEmitter,
    FocusHandle, PathPromptOptions, Pixels, Point, SharedString, Subscription,
    UniformListScrollHandle, Window, anchored, canvas, deferred, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rems, rgb, uniform_list,
};
use gpui_component::{
    ActiveTheme as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    v_flex,
};
use tars_core::{Color, Cover, CoverPicture, FileHash, PageIcon, PageId, normalize_link};
use tars_editor::{Failure, NewFile, SYMBOLS, search_emojis};

use crate::{
    actions::{self, ClosePicker},
    icons::symbol,
    library::Library,
    theme,
};

/// Emojis or symbols in a row.
const COLUMNS: usize = 9;

/// Top left and bottom right of each cover that comes with Tars.
const GRADIENTS: [(u32, u32); 12] = [
    (0xf6d365, 0xfda085),
    (0xff9a9e, 0xfecfef),
    (0xa18cd1, 0xfbc2eb),
    (0x84fab0, 0x8fd3f4),
    (0x4facfe, 0x00f2fe),
    (0x43e97b, 0x38f9d7),
    (0xfa709a, 0xfee140),
    (0x30cfd0, 0x330867),
    (0xe2d1c3, 0xfdfcfb),
    (0x667eea, 0x764ba2),
    (0x09203f, 0x537895),
    (0x434343, 0x141414),
];

/// The colours of a cover, or the first ones if a newer version has more.
fn gradient(number: u8) -> Background {
    let (from, to) = GRADIENTS
        .get(usize::from(number))
        .copied()
        .unwrap_or(GRADIENTS[0]);
    linear_gradient(
        135.,
        linear_color_stop(rgb(from), 0.),
        linear_color_stop(rgb(to), 1.),
    )
}

/// Where a picture goes to fill `room`, and which part of what sticks out is
/// above it.
fn filling(room: Bounds<Pixels>, picture: gpui::Size<Pixels>, position: u16) -> Bounds<Pixels> {
    let scale = (room.size.width / picture.width).max(room.size.height / picture.height);
    let size = picture.map(|length| length * scale);
    let hidden = room.size.height - size.height;
    let origin = Point {
        x: room.origin.x + (room.size.width - size.width) / 2.,
        y: room.origin.y + hidden * (f32::from(position.min(1000)) / 1000.),
    };
    Bounds { origin, size }
}

/// Draws a cover as large as its parent.
pub(crate) fn render_cover(
    cover: &Cover,
    library: &Library,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use gpui::{ImgResourceLoader, Resource};

    let hash = match &cover.picture {
        CoverPicture::Gradient(number) => {
            return div().size_full().bg(gradient(*number)).into_any_element();
        }
        CoverPicture::Image(hash) => hash,
    };
    let muted = cx.theme().muted;
    let empty = || div().size_full().bg(muted).into_any_element();
    let path = Resource::Path(library.file_path(hash).into());
    // Drawn once it is loaded. A missing picture stays empty.
    let Some(Ok(image)) = window.use_asset::<ImgResourceLoader>(&path, cx) else {
        return empty();
    };
    let natural = image.size(0);
    if natural.width.0 == 0 || natural.height.0 == 0 {
        return empty();
    }
    let natural = natural.map(|length| px(length.0 as f32));
    let position = cover.position;
    canvas(
        |_, _, _| {},
        move |room, (), window, _| {
            let place = filling(room, natural, position);
            let corners = gpui::Corners::default();
            if let Err(error) = window.paint_image(room, place, corners, image, 0, false) {
                tracing::warn!("could not draw a cover: {error:#}");
            }
        },
    )
    .size_full()
    .into_any_element()
}

pub(crate) struct PickerClosed;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerKind {
    Icon,
    Cover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Emoji,
    Symbols,
    Gradients,
    /// A file, or the address of one.
    Picture,
}

impl Tab {
    const fn label(self) -> &'static str {
        match self {
            Self::Emoji => "Emoji",
            Self::Symbols => "Icons",
            Self::Gradients => "Colours",
            Self::Picture => "Picture",
        }
    }
}

enum Adding {
    No,
    Busy,
    Failed(Failure),
}

/// Chooses the icon or the cover of a page.
pub(crate) struct PagePicker {
    library: Entity<Library>,
    page: PageId,
    kind: PickerKind,
    /// The bottom left of the button that opened it.
    place: Point<Pixels>,
    tab: Tab,
    color: Option<Color>,
    search: Entity<InputState>,
    address: Entity<InputState>,
    emojis: Vec<&'static str>,
    scroll: UniformListScrollHandle,
    adding: Adding,
    focus: FocusHandle,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PickerClosed> for PagePicker {}

impl PagePicker {
    pub(crate) fn new(
        library: Entity<Library>,
        page: PageId,
        kind: PickerKind,
        place: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        let address =
            cx.new(|cx| InputState::new(window, cx).placeholder("Web address of a picture"));
        let subscriptions = [
            cx.subscribe_in(&search, window, |this, search, event, _, cx| match event {
                InputEvent::Change => {
                    let typed = search.read(cx).value();
                    this.emojis = search_emojis(&typed);
                    this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    if let Some(first) = this.emojis.first() {
                        this.set_icon(Some(PageIcon::Emoji((*first).into())), cx);
                    }
                }
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.subscribe_in(&address, window, |this, _, event, _, cx| match event {
                InputEvent::PressEnter { .. } => this.add_address(cx),
                InputEvent::Change => {
                    this.adding = Adding::No;
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => {}
            }),
        ];
        let tab = match kind {
            PickerKind::Icon => Tab::Emoji,
            PickerKind::Cover => Tab::Gradients,
        };
        let mut this = Self {
            library,
            page,
            kind,
            place,
            tab,
            focus: cx.focus_handle(),
            color: None,
            search,
            address,
            emojis: search_emojis(""),
            scroll: UniformListScrollHandle::new(),
            adding: Adding::No,
            _subscriptions: subscriptions,
        };
        this.open_tab(tab, window, cx);
        this
    }

    const fn tabs(&self) -> &'static [Tab] {
        match self.kind {
            PickerKind::Icon => &[Tab::Emoji, Tab::Symbols, Tab::Picture],
            PickerKind::Cover => &[Tab::Gradients, Tab::Picture],
        }
    }

    fn set_icon(&self, icon: Option<PageIcon>, cx: &mut Context<Self>) {
        let page = self.page;
        self.library
            .update(cx, |library, cx| library.set_icon(page, icon, cx));
        cx.emit(PickerClosed);
    }

    fn set_cover(&self, picture: Option<CoverPicture>, cx: &mut Context<Self>) {
        let page = self.page;
        let cover = picture.map(|picture| Cover {
            picture,
            position: 500,
        });
        self.library
            .update(cx, |library, cx| library.set_cover(page, cover, cx));
        cx.emit(PickerClosed);
    }

    fn remove(&self, cx: &mut Context<Self>) {
        match self.kind {
            PickerKind::Icon => self.set_icon(None, cx),
            PickerKind::Cover => self.set_cover(None, cx),
        }
    }

    fn set_picture(&self, hash: FileHash, cx: &mut Context<Self>) {
        match self.kind {
            PickerKind::Icon => self.set_icon(Some(PageIcon::Image(hash)), cx),
            PickerKind::Cover => self.set_cover(Some(CoverPicture::Image(hash)), cx),
        }
    }

    fn add_address(&mut self, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).value();
        match normalize_link(typed.trim()).filter(|url| url.starts_with("http")) {
            Some(url) => self.add(NewFile::Web(url.as_str().into()), cx),
            None => {
                self.adding = Adding::Failed("This is not a web address.".into());
                cx.notify();
            }
        }
    }

    fn choose_file(cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            // An error means that the dialog went away without an answer.
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            // An error here only means the picker was closed.
            this.update(cx, |this, cx| this.add(NewFile::Path(path), cx))
                .ok();
        })
        .detach();
    }

    fn add(&mut self, file: NewFile, cx: &mut Context<Self>) {
        self.adding = Adding::Busy;
        cx.notify();
        let added = self
            .library
            .update(cx, |library, cx| library.add_file(file, cx));
        let library = self.library.clone();
        cx.spawn(async move |this, cx| {
            let added = match added.await {
                Ok(file) => {
                    let hash = file.hash.clone();
                    let path = library.read_with(cx, |library, _| library.file_path(&hash));
                    let is_picture = cx
                        .background_executor()
                        .spawn(async move { tars_media::thumbnail(&path, 16).is_ok() })
                        .await;
                    if is_picture {
                        Ok(hash)
                    } else {
                        Err("This is not a picture that Tars can show.".into())
                    }
                }
                Err(failure) => Err(failure),
            };
            // An error here only means the picker was closed.
            this.update(cx, |this, cx| match added {
                Ok(hash) => this.set_picture(hash, cx),
                Err(failure) => {
                    this.adding = Adding::Failed(failure);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn has_one(&self, cx: &Context<Self>) -> bool {
        self.library
            .read(cx)
            .note(self.page)
            .is_some_and(|note| match self.kind {
                PickerKind::Icon => note.icon.is_some(),
                PickerKind::Cover => note.cover.is_some(),
            })
    }

    fn cell(id: String, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let hover = cx.theme().accent;
        h_flex()
            .id(SharedString::from(id))
            .size(rems(2.))
            .justify_center()
            .rounded(cx.theme().radius)
            .cursor_pointer()
            .hover(|cell| cell.bg(hover))
    }

    fn emoji_rows(&self, rows: Range<usize>, cx: &Context<Self>) -> Vec<gpui::Div> {
        rows.map(|row| {
            let emojis = self.emojis.iter().skip(row * COLUMNS).take(COLUMNS);
            h_flex().children(emojis.map(|emoji| {
                let emoji = *emoji;
                Self::cell(format!("emoji-{emoji}"), cx)
                    .text_size(rems(1.25))
                    .child(emoji)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_icon(Some(PageIcon::Emoji(emoji.into())), cx);
                    }))
            }))
        })
        .collect()
    }

    fn emoji_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.emojis.len().div_ceil(COLUMNS);
        let library = self.library.read(cx);
        let own = library.emoji_like(&self.search.read(cx).value());
        let own: Vec<_> = own
            .into_iter()
            .map(|(name, hash)| {
                Self::cell(format!("own-emoji-{name}"), cx)
                    .child(img(library.file_path(&hash)).size(rems(1.4)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_icon(Some(PageIcon::Image(hash.clone())), cx);
                    }))
            })
            .collect();
        v_flex()
            .gap_2()
            .child(Input::new(&self.search).small())
            .when(!own.is_empty(), |tab| {
                tab.child(h_flex().flex_wrap().children(own))
            })
            .child(
                div()
                    .relative()
                    .h(rems(16.))
                    .child(
                        uniform_list(
                            "emojis",
                            rows,
                            cx.processor(|this, rows, _, cx| this.emoji_rows(rows, cx)),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .vertical_scrollbar(&self.scroll),
            )
            .into_any_element()
    }

    fn symbols_tab(&self, cx: &Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let color = self.color.map_or(muted, |color| theme::tint(color, cx));
        let choices = std::iter::once(None).chain(Color::ALL.map(Some));
        let colors = choices.map(|choice| {
            let shown = choice.map_or(muted, |color| theme::tint(color, cx));
            let name = choice.map_or("none", Color::name);
            Self::cell(format!("color-{name}"), cx)
                .when(self.color == choice, |cell| cell.bg(cx.theme().accent))
                .size(rems(1.6))
                .child(div().size(rems(0.9)).rounded_full().bg(shown))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.color = choice;
                    cx.notify();
                }))
        });
        let symbols = SYMBOLS.into_iter().map(|name| {
            Self::cell(format!("symbol-{name}"), cx)
                .child(symbol(name, 1.25, color))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let icon = PageIcon::Symbol {
                        name: name.into(),
                        color: this.color,
                    };
                    this.set_icon(Some(icon), cx);
                }))
        });
        v_flex()
            .gap_2()
            .child(h_flex().children(colors))
            .child(h_flex().flex_wrap().children(symbols))
            .into_any_element()
    }

    fn gradients_tab(cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        h_flex()
            .flex_wrap()
            .gap_2()
            .children((0..).zip(GRADIENTS).map(|(number, _)| {
                div()
                    .id(("gradient", usize::from(number)))
                    .w(rems(5.6))
                    .h(rems(3.2))
                    .rounded(theme.radius)
                    .cursor_pointer()
                    .hover(|card| card.opacity(0.8))
                    .bg(gradient(number))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_cover(Some(CoverPicture::Gradient(number)), cx);
                    }))
            }))
            .into_any_element()
    }

    fn picture_tab(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let busy = matches!(self.adding, Adding::Busy);
        v_flex()
            .gap_2()
            .child(
                Button::new("choose-picture")
                    .small()
                    .label("Choose a picture…")
                    .on_click(cx.listener(|_, _, _, cx| Self::choose_file(cx))),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.address).small()),
                    )
                    .child(
                        Button::new("add-address")
                            .small()
                            .primary()
                            .label("Add")
                            .loading(busy)
                            .on_click(cx.listener(|this, _, _, cx| this.add_address(cx))),
                    ),
            )
            .map(|column| match &self.adding {
                Adding::No => column,
                Adding::Busy => column.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Adding the picture…"),
                ),
                Adding::Failed(failure) => column.child(
                    div()
                        .text_sm()
                        .text_color(theme.danger)
                        .child(failure.clone()),
                ),
            })
            .into_any_element()
    }

    fn open_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = tab;
        match tab {
            Tab::Picture => self.address.update(cx, |field, cx| field.focus(window, cx)),
            Tab::Emoji => self.search.update(cx, |field, cx| field.focus(window, cx)),
            // Without a text box, Escape still has to get here.
            Tab::Symbols | Tab::Gradients => self.focus.focus(window, cx),
        }
        cx.notify();
    }
}

impl Render for PagePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.tab {
            Tab::Emoji => self.emoji_tab(cx),
            Tab::Symbols => self.symbols_tab(cx),
            Tab::Gradients => Self::gradients_tab(cx),
            Tab::Picture => self.picture_tab(cx),
        };
        let theme = cx.theme();
        let tabs = self.tabs().iter().map(|tab| {
            let tab = *tab;
            Button::new(tab.label())
                .small()
                .ghost()
                .selected(self.tab == tab)
                .label(tab.label())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_tab(tab, window, cx);
                }))
        });
        let content = v_flex()
            .key_context(actions::PAGE_PICKER)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &ClosePicker, _, cx| cx.emit(PickerClosed)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PickerClosed)))
            .occlude()
            .w(rems(COLUMNS as f32 * 2. + 1.5))
            .p_2()
            .gap_2()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_lg()
            .child(h_flex().gap_1().children(tabs).child(div().flex_1()).when(
                self.has_one(cx),
                |row| {
                    row.child(
                        Button::new("remove")
                            .small()
                            .ghost()
                            .label("Remove")
                            .on_click(cx.listener(|this, _, _, cx| this.remove(cx))),
                    )
                },
            ))
            .child(body);
        deferred(
            anchored()
                .anchor(Anchor::TopLeft)
                .position(self.place)
                .snap_to_window_with_margin(px(8.))
                .child(content),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    #[test]
    fn a_tall_picture_fills_the_cover_and_moves() {
        let room = Bounds::new(point(px(10.), px(20.)), size(px(200.), px(100.)));
        let picture = size(px(100.), px(100.));
        // It is drawn 200 by 200, so 100 pixels of it are hidden.
        for (position, top) in [(0, 20.), (500, -30.), (1000, -80.)] {
            let place = filling(room, picture, position);
            assert_eq!(place.origin, point(px(10.), px(top)));
            assert_eq!(place.size, size(px(200.), px(200.)));
        }
    }

    #[test]
    fn a_wide_picture_is_centred() {
        let room = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(100.)));
        let place = filling(room, size(px(400.), px(100.)), 0);
        assert_eq!(place.origin, point(px(-100.), px(0.)));
    }
}
