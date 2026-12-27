//! Pictures and files in the page.

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, ClipboardItem, Context, Corners, Div, ImageSource, ImgResourceLoader,
    MouseButton, Pixels, Point, RenderImage, Resource, Role, SharedString, Size, Stateful, Window,
    canvas, div, img, point, prelude::*, px, size, svg,
};
use tars_core::{
    Align, Block, BlockId, BlockKind, Crop, FileHash, Media, MediaKind, Position, Shape, StoredFile,
};

use super::{
    Ask, Editor, EditorEvent,
    menu::{MenuKind, MenuPlace},
    resize::{Resizing, edge_bar},
};
use crate::host::{Failure, NewFile};

/// What a block without its content is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Waiting {
    Loading,
    /// A new drawing is open in its own window.
    Drawing,
    Failed(Failure),
}

/// Something that a menu or button does to a picture or file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MediaCommand {
    Pick,
    FromLink,
    Open,
    Download,
    CopyPicture,
    Draw,
    FullScreen,
    Caption,
    Alt,
    Link,
    Crop,
    Uncrop,
    Align(Align),
    Shape(Shape),
    OwnSize,
}

/// A file's size in words.
pub fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1000.;
    let mut unit = 0;
    while size >= 999.5 && unit + 1 < UNITS.len() {
        size /= 1000.;
        unit += 1;
    }
    if size < 9.95 {
        format!("{size:.1} {}", UNITS[unit])
    } else {
        format!("{size:.0} {}", UNITS[unit])
    }
}

const fn words(kind: MediaKind) -> (&'static str, &'static str) {
    match kind {
        MediaKind::Image => ("Add a picture", "icons/image.svg"),
        MediaKind::Video => ("Add a video", "icons/video.svg"),
        MediaKind::Audio => ("Add a sound", "icons/volume-2.svg"),
        MediaKind::Pdf => ("Add a PDF", "icons/file-text.svg"),
        MediaKind::File => ("Add a file", "icons/paperclip.svg"),
    }
}

/// How large a picture is on the page, for its natural size and the room there
/// is.
fn shown_size(
    media: &Media,
    width: Option<u16>,
    natural: Size<Pixels>,
    room: Pixels,
) -> Size<Pixels> {
    let crop = media.crop.unwrap_or(Crop::WHOLE);
    let part = size(
        natural.width * (f32::from(crop.right - crop.left) / 1000.),
        natural.height * (f32::from(crop.bottom - crop.top) / 1000.),
    );
    let width = width.map_or(part.width, |width| room * (f32::from(width) / 1000.));
    let width = width.clamp(px(1.), room.max(px(1.)));
    match media.shape {
        Shape::Circle => size(width, width),
        Shape::Rectangle | Shape::Rounded => {
            size(width, width * (part.height / part.width.max(px(1.))))
        }
    }
}

/// Where the whole picture goes so that the cropped part fills `shown`.
fn whole_picture(crop: Crop, natural: Size<Pixels>, shown: Bounds<Pixels>) -> Bounds<Pixels> {
    let part = |from: u16, to: u16| f32::from(to - from) / 1000.;
    let (across, down) = (part(crop.left, crop.right), part(crop.top, crop.bottom));
    // The part covers the shape. A circle may cut some of it off.
    let scale = (shown.size.width / (natural.width * across))
        .max(shown.size.height / (natural.height * down));
    let whole = size(natural.width * scale, natural.height * scale);
    let middle = point(
        whole.width * (f32::from(crop.left) / 1000. + across / 2.),
        whole.height * (f32::from(crop.top) / 1000. + down / 2.),
    );
    Bounds::new(shown.center() - middle, whole)
}

/// Draws a picture that is cut to a shape.
fn cut_picture(image: Arc<RenderImage>, media: &Media, natural: Size<Pixels>) -> impl IntoElement {
    let crop = media.crop.unwrap_or(Crop::WHOLE);
    let shape = media.shape;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let radius = match shape {
                Shape::Rectangle => px(2.),
                Shape::Rounded => bounds.size.width.min(bounds.size.height) * 0.08 + px(4.),
                Shape::Circle => bounds.size.width / 2.,
            };
            let whole = whole_picture(crop, natural, bounds);
            let corners = Corners::all(radius);
            if let Err(error) = window.paint_image(bounds, whole, corners, image, 0, false) {
                tracing::error!("could not draw a picture: {error}");
            }
        },
    )
    .size_full()
}

impl Editor {
    fn media_of(&self, id: BlockId) -> Option<&Media> {
        match &self.document.blocks()[self.document.index_of(id)?].kind {
            BlockKind::Media(media) => Some(media),
            _ => None,
        }
    }

    // Adding files

    /// Lets the user choose a file for an empty block, or another one instead.
    pub(super) fn pick_file(&mut self, id: BlockId, window: &Window, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            // An error means that the dialog went away without an answer.
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                // An error here only means the editor is gone.
                this.update_in(cx, |this, window, cx| {
                    this.fill(id, NewFile::Path(path), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Gets a file and puts it in a block.
    pub(super) fn fill(
        &mut self,
        id: BlockId,
        from: NewFile,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let source = match &from {
            NewFile::Web(url) => Some(url.clone()),
            NewFile::Path(_) | NewFile::Bytes { .. } => None,
        };
        self.set_waiting(id, Some(Waiting::Loading), cx);
        let file = host.add_file(from, cx);
        cx.spawn_in(window, async move |this, cx| {
            let file = file.await;
            // An error here only means the editor is gone. The file is kept
            // until the next start, and then removed if nothing uses it.
            this.update_in(cx, |this, window, cx| match file {
                Ok(file) => {
                    this.set_waiting(id, None, cx);
                    this.set_file(id, file, source, window, cx);
                }
                Err(failure) => this.set_waiting(id, Some(Waiting::Failed(failure)), cx),
            })
            .ok();
        })
        .detach();
    }

    fn set_file(
        &mut self,
        id: BlockId,
        file: StoredFile,
        from: Option<Arc<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            document.change_kind(document.index_of(id)?, selection, |kind| {
                if let BlockKind::Media(media) = kind {
                    let named = MediaKind::of_name(&file.name);
                    // Anything can be attached as a plain file.
                    media.kind = if media.kind == MediaKind::File && media.file.is_none() {
                        MediaKind::File
                    } else {
                        named
                    };
                    media.file = Some(file.clone());
                    media.from.clone_from(&from);
                    media.crop = None;
                }
            })
        });
        self.reveal = false;
    }

    // Drawings

    /// Adds a drawing that has nothing on it yet, and opens it.
    pub(super) fn insert_drawing(
        &mut self,
        typed: &std::ops::Range<Position>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let block = Block::media(Media::empty(MediaKind::Image));
        let id = block.id;
        self.edit(window, cx, |document, selection| {
            document.insert_new(typed, tars_core::NewBlock::Blocks(vec![block]), selection)
        });
        // The edit is refused in a page that can't change.
        if self.document.index_of(id).is_some() {
            self.set_waiting(id, Some(Waiting::Drawing), cx);
            cx.emit(EditorEvent::Draw {
                block: id,
                file: None,
            });
        }
    }

    /// Opens a drawing to change it. Returns whether the block has one.
    pub(super) fn open_drawing(&self, id: BlockId, cx: &mut Context<Self>) -> bool {
        let drawing = self.media_of(id).filter(|media| media.is_drawing());
        let Some(media) = drawing.filter(|_| self.can_edit()) else {
            return false;
        };
        cx.emit(EditorEvent::Draw {
            block: id,
            file: media.file.clone(),
        });
        true
    }

    /// Keeps what was drawn. A drawing with nothing on it goes away. Returns
    /// false if its block is not here any more.
    pub fn set_drawing(
        &mut self,
        id: BlockId,
        file: Option<StoredFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.waiting.remove(&id);
        if self.media_of(id).is_none() {
            return false;
        }
        self.edit(window, cx, |document, selection| {
            document.set_drawing(id, file.as_ref(), selection)
        });
        self.reveal = false;
        self.remeasure_block(id);
        cx.notify();
        true
    }

    pub(super) fn set_waiting(
        &mut self,
        id: BlockId,
        waiting: Option<Waiting>,
        cx: &mut Context<Self>,
    ) {
        match waiting {
            Some(waiting) => self.waiting.insert(id, waiting),
            None => self.waiting.remove(&id),
        };
        self.remeasure_block(id);
        cx.notify();
    }

    /// Adds files where the cursor is, or below `below`.
    pub(super) fn insert_files(
        &mut self,
        files: Vec<NewFile>,
        below: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() || files.is_empty() {
            return;
        }
        let blocks: Vec<_> = files
            .iter()
            .map(|file| {
                let kind = match file {
                    NewFile::Path(path) => {
                        MediaKind::of_name(&path.file_name().unwrap_or_default().to_string_lossy())
                    }
                    NewFile::Bytes { name, .. } => MediaKind::of_name(name),
                    NewFile::Web(url) => MediaKind::of_name(url),
                };
                Block::media(Media::empty(kind))
            })
            .collect();
        let mut ids: Vec<_> = blocks.iter().map(|block| block.id).collect();
        let at = self.selection.range();
        self.edit(window, cx, |document, selection| match below {
            Some(below) => {
                let (edit, pasted) = document.paste_below(below, blocks, selection)?;
                ids = pasted;
                Some(edit)
            }
            None => document.insert_new(&at, tars_core::NewBlock::Blocks(blocks), selection),
        });
        for (id, file) in ids.into_iter().zip(files) {
            // The edit is refused in a page that can't change.
            if self.document.index_of(id).is_some() {
                self.fill(id, file, window, cx);
            }
        }
    }

    /// Files were dropped on the page from another app.
    pub(crate) fn drop_files(
        &mut self,
        paths: &gpui::ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let below = self
            .row_at(window.mouse_position())
            .map(|row| self.document.unit(self.rows[row].block));
        let files = paths.paths().iter().cloned().map(NewFile::Path).collect();
        self.insert_files(files, below, window, cx);
        self.reveal = false;
    }

    // Commands

    pub(super) fn run_on_media(
        &mut self,
        id: BlockId,
        command: MediaCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(media) = self.media_of(id).cloned() else {
            return;
        };
        let file = media.file.clone();
        let host = self.host.clone();
        match command {
            MediaCommand::Pick => self.pick_file(id, window, cx),
            MediaCommand::FromLink => self.ask(Ask::FileAddress(id), "", id, cx),
            MediaCommand::Open => {
                if let (Some(host), Some(file)) = (host, file) {
                    host.open_file(&file, cx);
                }
            }
            MediaCommand::Download => {
                if let (Some(host), Some(file)) = (host, file) {
                    host.save_file(&file, cx);
                }
            }
            MediaCommand::CopyPicture => {
                if let Some(path) = file.and_then(|file| host?.file_path(&file.hash)) {
                    copy_picture(path, cx);
                }
            }
            MediaCommand::FullScreen => {
                if let Some(file) = file {
                    let alt = media.alt;
                    cx.emit(EditorEvent::ShowPicture { file, alt });
                }
            }
            MediaCommand::Draw => {
                self.open_drawing(id, cx);
            }
            MediaCommand::Caption => self.add_caption(id, window, cx),
            MediaCommand::Alt => {
                self.ask(Ask::Alt(id), media.alt.as_deref().unwrap_or(""), id, cx);
            }
            MediaCommand::Link => {
                let link = media.link.as_deref().unwrap_or("");
                self.ask(Ask::PictureLink(id), link, id, cx);
            }
            MediaCommand::Crop => {
                self.chosen = None;
                self.cropping = Some((id, media.crop.unwrap_or(Crop::WHOLE)));
                self.remeasure_block(id);
                cx.notify();
            }
            MediaCommand::Uncrop
            | MediaCommand::Align(_)
            | MediaCommand::Shape(_)
            | MediaCommand::OwnSize => self.change_media(id, window, cx, |media| match command {
                MediaCommand::Uncrop => media.crop = None,
                MediaCommand::Align(align) => media.align = align,
                MediaCommand::Shape(shape) => media.shape = shape,
                MediaCommand::OwnSize => media.width = None,
                MediaCommand::Pick
                | MediaCommand::FromLink
                | MediaCommand::Open
                | MediaCommand::Download
                | MediaCommand::CopyPicture
                | MediaCommand::Draw
                | MediaCommand::FullScreen
                | MediaCommand::Caption
                | MediaCommand::Alt
                | MediaCommand::Link
                | MediaCommand::Crop => {}
            }),
        }
    }

    pub(super) fn change_media(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Media),
    ) {
        self.edit(window, cx, |document, selection| {
            document.change_kind(document.index_of(id)?, selection, |kind| {
                if let BlockKind::Media(media) = kind {
                    change(media);
                }
            })
        });
        self.reveal = false;
    }

    pub(super) fn add_caption(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.chosen = None;
        let block = self.document.index_of(id);
        if let Some(caption) = block.and_then(|block| self.document.caption(block)) {
            let end = Position::new(caption, self.document.len_of(caption));
            return self.move_to((end, false), false, window, cx);
        }
        self.edit(window, cx, |document, selection| {
            document.add_caption(document.index_of(id)?, selection)
        });
    }

    fn finish_cropping(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, crop)) = self.cropping.take() else {
            return;
        };
        if keep {
            let crop = Some(crop).filter(|crop| *crop != Crop::WHOLE);
            self.change_media(id, window, cx, |media| media.crop = crop);
        }
        self.remeasure_block(id);
        cx.notify();
    }

    /// Ends cropping without a change. Returns whether anything was cropped.
    pub(super) fn cancel_cropping(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was_cropping = self.cropping.is_some();
        self.finish_cropping(false, window, cx);
        was_cropping
    }

    /// Shows the one selected picture on the whole screen.
    pub(super) fn show_chosen_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.chosen_picture() {
            self.run_on_media(id, MediaCommand::FullScreen, window, cx);
        }
    }

    pub(super) fn chosen_picture(&self) -> Option<BlockId> {
        let id = self.chosen_head()?;
        let media = self.media_of(id)?;
        (media.kind == MediaKind::Image && media.file.is_some()).then_some(id)
    }

    // Drawing

    /// A stored picture with its size. `None` while it loads.
    pub(super) fn picture(
        &self,
        hash: &FileHash,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<Arc<RenderImage>, Failure>> {
        let missing = || Some(Err(Failure::from("This picture is missing.")));
        let Some(path) = self.host.as_ref().and_then(|host| host.file_path(hash)) else {
            return missing();
        };
        let loaded = window.use_asset::<ImgResourceLoader>(&Resource::Path(path.into()), cx)?;
        match loaded {
            Ok(image) => {
                let natural = image.size(0);
                let natural = size(px(natural.width.0 as f32), px(natural.height.0 as f32));
                self.natural.borrow_mut().insert(hash.clone(), natural);
                Some(Ok(image))
            }
            Err(error) => {
                tracing::warn!("could not show a picture: {error}");
                Some(Err("This picture can't be shown.".into()))
            }
        }
    }

    /// Where a picture is in the room of its block, and how large.
    pub(super) fn picture_place(
        &self,
        row: usize,
        media: &Media,
        window: &Window,
    ) -> Option<(Pixels, Size<Pixels>)> {
        let hash = &media.file.as_ref()?.hash;
        let natural = match media.kind {
            MediaKind::Image => self.natural.borrow().get(hash).copied()?,
            MediaKind::Video => self
                .playback_size(self.rows[row].id)
                .unwrap_or(size(px(960.), px(540.))),
            MediaKind::Audio | MediaKind::Pdf | MediaKind::File => return None,
        };
        let room = self.block_width(row, window);
        let width = self.resized_picture(self.rows[row].id).or(media.width);
        let scale = self.em() / px(16.);
        let scale = if media.is_drawing() {
            scale / StoredFile::DRAWING_SCALE
        } else {
            scale
        };
        let natural = natural.map(|length| length * scale);
        let shown = shown_size(media, width, natural, room);
        let left = match media.align {
            Align::Left => px(0.),
            Align::Center => (room - shown.width) / 2.,
            Align::Right => room - shown.width,
        };
        Some((left, shown))
    }

    /// How far right a caption starts, and how wide it is.
    pub(super) fn caption_place(&self, row: usize, window: &Window) -> (Pixels, Pixels) {
        let above = self.rows[row].parent;
        let picture = above.and_then(|above| match &self.block_of(above).kind {
            BlockKind::Media(media) => self.picture_place(above, media, window),
            _ => None,
        });
        let room = self.block_width(row, window);
        picture.map_or((px(0.), room), |(left, shown)| {
            // A caption under a tiny picture still needs room for words.
            let width = shown.width.max(room.min(px(160.)));
            (left.min(room - width), width)
        })
    }

    pub(super) fn render_caption(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (left, width) = self.caption_place(row, window);
        div()
            .ml(left)
            .w(width)
            .children(self.render_text(self.rows[row].block, window, cx))
            .into_any_element()
    }

    pub(super) fn render_media(
        &self,
        row: usize,
        media: &Media,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        if let Some(waiting) = self.waiting.get(&id) {
            return self.render_waiting(row, media.kind, waiting, cx);
        }
        let Some(file) = &media.file else {
            return self.render_empty(row, media.kind, cx);
        };
        match media.kind {
            MediaKind::Image => self.render_picture(row, media, file, window, cx),
            MediaKind::Video => self.render_video(row, media, file, window, cx),
            MediaKind::Audio => self.render_audio(row, file, cx),
            MediaKind::Pdf => self.render_pdf(row, file, window, cx),
            MediaKind::File => self.render_file(row, file, cx),
        }
    }

    /// A grey box for something that is not there yet.
    pub(super) fn placeholder_box(&self) -> Div {
        div()
            .w_full()
            .px(self.em() * 0.75)
            .py(self.em() * 0.65)
            .flex()
            .items_center()
            .gap(self.em() * 0.6)
            .rounded(px(6.))
            .bg(self.style.code_background)
            .text_size(self.em() * 0.9)
            .text_color(self.style.muted)
    }

    pub(super) fn icon(&self, path: &'static str) -> gpui::Svg {
        svg()
            .path(path)
            .flex_none()
            .size(self.em() * 1.2)
            .text_color(self.style.muted)
    }

    /// A small button with words. Clicks on it don't reach the page.
    pub(super) fn text_button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let label = label.into();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(4.))
            .cursor_pointer()
            .text_color(self.style.text)
            .hover(|button| button.bg(self.style.hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(label)
    }

    /// A small button with a picture. Clicks on it don't reach the page.
    pub(super) fn icon_button(
        &self,
        id: impl Into<gpui::ElementId>,
        icon: &'static str,
        name: &'static str,
        is_on: bool,
    ) -> Stateful<Div> {
        let color = if is_on {
            self.style.accent
        } else {
            self.style.muted
        };
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .flex_none()
            .size(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|button| button.bg(self.style.hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(svg().path(icon).size(px(15.)).text_color(color))
    }

    fn render_empty(&self, row: usize, kind: MediaKind, cx: &Context<Self>) -> AnyElement {
        let id = self.rows[row].id;
        let (label, icon) = words(kind);
        let command = |command| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                this.run_on_media(id, command, window, cx);
            })
        };
        self.placeholder_box()
            .child(self.icon(icon))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .when(self.can_edit(), |line| {
                line.child(
                    self.text_button(("pick-file", row), "Choose a file")
                        .on_click(command(MediaCommand::Pick)),
                )
                .child(
                    self.text_button(("file-link", row), "From a link")
                        .on_click(command(MediaCommand::FromLink)),
                )
            })
            .into_any_element()
    }

    fn render_waiting(
        &self,
        row: usize,
        kind: MediaKind,
        waiting: &Waiting,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let (_, icon) = words(kind);
        let line = self.placeholder_box().child(self.icon(icon));
        match waiting {
            Waiting::Loading => line.child("Adding…").into_any_element(),
            Waiting::Drawing => self
                .placeholder_box()
                .child(self.icon("icons/pencil-ruler.svg"))
                .child("Drawing in its own window…")
                .into_any_element(),
            Waiting::Failed(why) => line
                .child(
                    div()
                        .flex_1()
                        .text_color(self.style.danger)
                        .child(why.clone()),
                )
                .child(
                    self.text_button(("close-error", row), "Try another")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_waiting(id, None, cx);
                        })),
                )
                .into_any_element(),
        }
    }

    fn render_picture(
        &self,
        row: usize,
        media: &Media,
        file: &StoredFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let image = match self.picture(&file.hash, window, cx) {
            None => return self.placeholder_box().child("Loading…").into_any_element(),
            Some(Err(why)) => {
                return self
                    .placeholder_box()
                    .child(self.icon("icons/image.svg"))
                    .child(why)
                    .into_any_element();
            }
            Some(Ok(image)) => image,
        };
        if let Some((_, crop)) = self.cropping.filter(|(cropped, _)| *cropped == id) {
            return self.render_cropping(row, media, image, crop, window, cx);
        }
        let Some((left, shown)) = self.picture_place(row, media, window) else {
            return div().into_any_element();
        };
        let natural = self.natural.borrow().get(&file.hash).copied();
        let is_plain = media.crop.is_none() && media.shape == Shape::Rectangle;
        let picture = if image.frame_count() > 1 && is_plain {
            // Only this element knows how to play an animated picture.
            img(ImageSource::Render(image))
                .id(("picture", row))
                .size_full()
                .into_any_element()
        } else {
            cut_picture(image, media, natural.unwrap_or(shown)).into_any_element()
        };
        self.frame_media(row, media, left, shown, picture, window, cx)
    }

    /// A picture or video with bars to resize it and buttons over it.
    #[expect(
        clippy::too_many_arguments,
        reason = "sizes that the caller just worked out"
    )]
    pub(super) fn frame_media(
        &self,
        row: usize,
        media: &Media,
        left: Pixels,
        shown: Size<Pixels>,
        content: AnyElement,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let room = self.block_width(row, window);
        let is_hovered = self.hovered == Some(row) && self.can_edit() && !self.is_dragging();
        let bar = |on_left: bool| {
            // The other edge moves too while a picture stays in the middle.
            let step = match media.align {
                Align::Center => 2.,
                Align::Left | Align::Right => 1.,
            };
            let area = div()
                .group("edge")
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .map(|area| {
                    if on_left {
                        area.left_0()
                    } else {
                        area.right_0()
                    }
                })
                .child(
                    edge_bar(self)
                        .w(px(5.))
                        .h(shown.height.min(px(48.)) * 0.8)
                        .border_1()
                        .border_color(self.style.popover),
                );
            let from = Resizing::Picture {
                width: shown.width,
                room,
                step: if on_left { -step } else { step },
            };
            let name = if on_left {
                "picture-left"
            } else {
                "picture-right"
            };
            self.resizes(area, (name, row), id, from, cx)
        };
        let has_bar = |on_left: bool| match media.align {
            Align::Left => !on_left,
            Align::Center => true,
            Align::Right => on_left,
        };
        let is_picture = media.kind == MediaKind::Image;
        let is_drawing = media.is_drawing();
        let command = |command| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, window, cx| {
                this.run_on_media(id, command, window, cx);
            })
        };
        let buttons = is_hovered.then(|| {
            div()
                .absolute()
                .top(px(6.))
                .right(px(20.))
                .flex()
                .p(px(2.))
                .rounded(px(6.))
                .bg(self.style.popover)
                .border_1()
                .border_color(self.style.border)
                .when(is_drawing, |line| {
                    line.child(
                        self.icon_button(
                            ("picture-draw", row),
                            "icons/pencil.svg",
                            "Edit drawing",
                            false,
                        )
                        .on_click(command(MediaCommand::Draw)),
                    )
                })
                .when(is_picture, |line| {
                    line.child(
                        self.icon_button(
                            ("picture-full", row),
                            "icons/maximize-2.svg",
                            "Full screen",
                            false,
                        )
                        .on_click(command(MediaCommand::FullScreen)),
                    )
                    .child(
                        self.icon_button(("picture-crop", row), "icons/crop.svg", "Crop", false)
                            .on_click(command(MediaCommand::Crop)),
                    )
                })
                .child(
                    self.icon_button(
                        ("picture-caption", row),
                        "icons/captions.svg",
                        "Caption",
                        false,
                    )
                    .on_click(command(MediaCommand::Caption)),
                )
                .child(
                    self.icon_button(("picture-more", row), "icons/ellipsis.svg", "More", false)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_media_menu(id, window, cx);
                        })),
                )
        });
        let alt = (is_picture && media.alt.is_some() && is_hovered).then(|| {
            div()
                .absolute()
                .bottom(px(6.))
                .right(px(20.))
                .px(px(4.))
                .rounded(px(3.))
                .bg(self.style.popover)
                .text_size(px(11.))
                .text_color(self.style.muted)
                .child("ALT")
        });
        div()
            .relative()
            .ml(left)
            .w(shown.width)
            .h(shown.height)
            .child(content)
            .when(is_hovered, |frame| {
                frame.children(
                    [true, false]
                        .into_iter()
                        .filter(|side| has_bar(*side))
                        .map(bar),
                )
            })
            .children(buttons)
            .children(alt)
            .into_any_element()
    }

    pub(super) fn open_media_menu(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus(window, cx);
        self.open_menu(MenuKind::Media(id), MenuPlace::Block(id), cx);
    }

    /// The whole picture with the part outside the crop darkened.
    fn render_cropping(
        &self,
        row: usize,
        media: &Media,
        image: Arc<RenderImage>,
        crop: Crop,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let room = self.block_width(row, window);
        let whole = Media {
            crop: None,
            shape: Shape::Rectangle,
            width: None,
            ..media.clone()
        };
        let Some((left, shown)) = self.picture_place(row, &whole, window) else {
            return div().into_any_element();
        };
        let left = left.min(room - shown.width);
        let at = |part: u16, length: Pixels| length * (f32::from(part) / 1000.);
        let (x1, x2) = (at(crop.left, shown.width), at(crop.right, shown.width));
        let (y1, y2) = (at(crop.top, shown.height), at(crop.bottom, shown.height));
        let shade = || div().absolute().bg(gpui::black().opacity(0.55));
        let corners = [
            ("crop-1", (true, true)),
            ("crop-2", (false, true)),
            ("crop-3", (true, false)),
            ("crop-4", (false, false)),
        ];
        let handles = corners.map(|(name, (on_left, on_top))| {
            let corner = div()
                .absolute()
                .left(if on_left { x1 } else { x2 } - px(9.))
                .top(if on_top { y1 } else { y2 } - px(9.))
                .size(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .bg(gpui::white())
                        .border_1()
                        .border_color(self.style.accent),
                );
            let from = Resizing::Crop {
                crop,
                on_left,
                on_top,
                shown,
            };
            self.resizes(corner, (name, row), id, from, cx)
        });
        let picture = cut_picture(image, &whole, shown);
        let buttons = div()
            .flex()
            .justify_center()
            .gap(px(4.))
            .pt(px(6.))
            .text_size(self.em() * 0.9)
            .child(
                self.text_button("crop-done", "Done")
                    .text_color(self.style.accent)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.finish_cropping(true, window, cx);
                    })),
            )
            .child(
                self.text_button("crop-whole", "Whole picture")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.cropping = Some((id, Crop::WHOLE));
                        cx.notify();
                    })),
            )
            .child(
                self.text_button("crop-cancel", "Cancel")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.finish_cropping(false, window, cx);
                    })),
            );
        div()
            .child(
                div()
                    .relative()
                    .ml(left)
                    .w(shown.width)
                    .h(shown.height)
                    .child(picture)
                    .child(shade().left_0().top_0().w_full().h(y1))
                    .child(shade().left_0().top(y2).w_full().bottom_0())
                    .child(shade().left_0().top(y1).w(x1).h(y2 - y1))
                    .child(shade().left(x2).top(y1).right_0().h(y2 - y1))
                    .child(
                        div()
                            .absolute()
                            .left(x1)
                            .top(y1)
                            .w(x2 - x1)
                            .h(y2 - y1)
                            .border_1()
                            .border_color(gpui::white()),
                    )
                    .children(handles),
            )
            .child(buttons)
            .into_any_element()
    }

    fn render_file(&self, row: usize, file: &StoredFile, cx: &Context<Self>) -> AnyElement {
        let more = self.more_button(row, cx);
        div()
            .w_full()
            .px(self.em() * 0.3)
            .py(self.em() * 0.2)
            .flex()
            .items_center()
            .gap(self.em() * 0.5)
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|line| line.bg(self.style.hover))
            .text_size(self.em())
            .child(self.icon("icons/paperclip.svg"))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(file.name.clone())),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(self.em() * 0.8)
                    .text_color(self.style.muted)
                    .child(size_label(file.size)),
            )
            .children(more)
            .into_any_element()
    }

    /// The button that opens the menu of a file, while the pointer is on it.
    pub(super) fn more_button(&self, row: usize, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let id = self.rows[row].id;
        let is_shown = self.hovered == Some(row) && self.can_edit() && !self.is_dragging();
        is_shown.then(|| {
            self.icon_button(("file-more", row), "icons/ellipsis.svg", "More", false)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_media_menu(id, window, cx);
                }))
        })
    }

    /// What a click on a picture or file does, if anything.
    pub(super) fn click_media(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.rows[row].id;
        let BlockKind::Media(media) = &self.block_of(row).kind else {
            return;
        };
        match (media.kind, &media.link) {
            (MediaKind::File, _) if media.file.is_some() => {
                self.run_on_media(id, MediaCommand::Open, window, cx);
            }
            (MediaKind::Image, Some(link)) if tars_core::is_safe_link(link) => cx.open_url(link),
            _ => {}
        }
    }
}

/// Puts a picture on the clipboard.
fn copy_picture(path: std::path::PathBuf, cx: &mut Context<Editor>) {
    cx.spawn(async move |_, cx| {
        let image = cx
            .background_spawn(async move {
                let bytes = std::fs::read(path)?;
                let format = image::guess_format(&bytes)
                    .ok()
                    .and_then(|format| gpui::ImageFormat::from_mime_type(format.to_mime_type()))
                    .unwrap_or(gpui::ImageFormat::Svg);
                std::io::Result::Ok(gpui::Image::from_bytes(format, bytes))
            })
            .await;
        match image {
            Ok(image) => cx.update(|cx| {
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
            }),
            Err(error) => tracing::error!("could not copy a picture: {error}"),
        }
    })
    .detach();
}

/// Where a crop's corner goes when it is dragged.
pub(super) fn dragged_crop(
    crop: Crop,
    (on_left, on_top): (bool, bool),
    shown: Size<Pixels>,
    by: Point<Pixels>,
) -> Crop {
    let moved = |from: u16, by: Pixels, length: Pixels, least: u16, most: u16| {
        let to = f32::from(from) + by / length.max(px(1.)) * 1000.;
        (to.max(0.) as u16).clamp(least, most)
    };
    let mut new = crop;
    if on_left {
        new.left = moved(crop.left, by.x, shown.width, 0, crop.right - Crop::SMALLEST);
    } else {
        new.right = moved(
            crop.right,
            by.x,
            shown.width,
            crop.left + Crop::SMALLEST,
            1000,
        );
    }
    if on_top {
        new.top = moved(
            crop.top,
            by.y,
            shown.height,
            0,
            crop.bottom - Crop::SMALLEST,
        );
    } else {
        let least = crop.top + Crop::SMALLEST;
        new.bottom = moved(crop.bottom, by.y, shown.height, least, 1000);
    }
    new.clamped()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_shape_and_fits_the_room() {
        let mut media = Media::empty(MediaKind::Image);
        let natural = size(px(400.), px(200.));
        let shown = |media: &Media| shown_size(media, media.width, natural, px(1000.));
        assert_eq!(shown(&media), natural);
        media.width = Some(500);
        assert_eq!(shown(&media), size(px(500.), px(250.)));
        media.crop = Some(Crop {
            right: 500,
            ..Crop::WHOLE
        });
        assert_eq!(shown(&media), size(px(500.), px(500.)));
        media.shape = Shape::Circle;
        media.width = Some(100);
        assert_eq!(shown(&media), size(px(100.), px(100.)));
        let wide = shown_size(&Media::empty(MediaKind::Image), None, natural, px(100.));
        assert_eq!(wide, size(px(100.), px(50.)));
    }

    #[test]
    fn the_cropped_part_fills_its_place() {
        let crop = Crop {
            left: 500,
            top: 0,
            right: 1000,
            bottom: 1000,
        };
        let shown = Bounds::new(point(px(10.), px(10.)), size(px(100.), px(100.)));
        let whole = whole_picture(crop, size(px(400.), px(200.)), shown);
        assert_eq!(whole.origin, point(px(-90.), px(10.)));
        assert_eq!(whole.size, size(px(200.), px(100.)));
    }

    #[test]
    fn a_dragged_corner_stays_inside_the_picture() {
        let shown = size(px(200.), px(100.));
        let drag = |corner, x, y| dragged_crop(Crop::WHOLE, corner, shown, point(px(x), px(y)));
        let crop = drag((true, true), 20., 50.);
        assert_eq!((crop.left, crop.top), (100, 500));
        assert_eq!((crop.right, crop.bottom), (1000, 1000));
        assert_eq!(drag((true, true), 900., -5.).left, 950);
        assert_eq!(drag((false, false), -900., 40.).right, 50);
    }

    #[test]
    fn sizes_are_short_to_read() {
        assert_eq!(size_label(12), "12 B");
        assert_eq!(size_label(1_234), "1.2 KB");
        assert_eq!(size_label(45_600), "46 KB");
        assert_eq!(size_label(999_999), "1.0 MB");
        assert_eq!(size_label(3_200_000_000), "3.2 GB");
    }
}
