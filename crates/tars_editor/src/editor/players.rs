//! Video, sound and PDF files in the page.

use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

use gpui::{
    AnyElement, Context, DragMoveEvent, Empty, MouseButton, MouseDownEvent, Pixels, RenderImage,
    ScrollHandle, SharedString, Size, Task, Window, div, img, prelude::*, px, size,
};
use tars_core::{BlockId, Media, StoredFile};
use tars_media::{Pdf, Player, PlayerState};

use super::{Editor, drawings::to_image};
use crate::host::Failure;

/// How often the time of a playing sound is shown again.
const TICK: Duration = Duration::from_millis(250);
/// Space around the pages of a PDF.
const PAGE_GAP: Pixels = px(10.);
/// Pages further from the visible ones are forgotten.
const PAGES_KEPT: usize = 3;

pub(super) struct Playback {
    status: PlaybackStatus,
    frame: Option<Arc<RenderImage>>,
    /// Start as soon as it is open.
    starts: bool,
    _open: Task<()>,
    _tick: Option<Task<()>>,
}

enum PlaybackStatus {
    Opening,
    Ready(Player),
    Failed(Failure),
}

pub(super) struct PdfView {
    status: PdfStatus,
    scroll: ScrollHandle,
    pages: HashMap<usize, PdfPage>,
}

enum PdfStatus {
    Opening,
    Ready {
        pdf: Arc<Pdf>,
        /// Width and height of each page.
        sizes: Vec<(f32, f32)>,
    },
    Failed(Failure),
}

struct PdfPage {
    width: u32,
    image: Option<Arc<RenderImage>>,
    _task: Option<Task<()>>,
}

/// The media type of a file from its name. Attachments have no extension.
fn media_type(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    match extension.to_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/avi",
        "wmv" => "video/x-ms-wmv",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "ogg" => "audio/ogg",
        "wma" => "audio/x-ms-wma",
        _ => "",
    }
}

/// A time such as `1:05` or `2:03:07`.
fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The part of a slider that is being dragged.
struct Slider(BlockId);

impl Editor {
    fn stored_path(&self, file: &StoredFile) -> Option<PathBuf> {
        self.host.as_ref()?.file_path(&file.hash)
    }

    /// Stops everything that plays, such as when another page opens.
    pub(super) fn stop_playing(&mut self) {
        for (_, playback) in self.players.drain() {
            if let Some(frame) = playback.frame {
                self.drawings.discard(frame);
            }
        }
        for (_, view) in self.pdfs.drain() {
            for image in view.pages.into_values().filter_map(|page| page.image) {
                self.drawings.discard(image);
            }
        }
    }

    pub(super) fn playback_size(&self, id: BlockId) -> Option<Size<Pixels>> {
        let frame = self.players.get(&id)?.frame.as_ref()?.size(0);
        Some(size(px(frame.width.0 as f32), px(frame.height.0 as f32)))
    }

    /// Opens a file to play it. Does nothing if it is open.
    fn open_player(
        &mut self,
        id: BlockId,
        file: &StoredFile,
        starts: bool,
        cx: &mut Context<Self>,
    ) {
        if self.players.contains_key(&id) {
            return;
        }
        let Some(path) = self.stored_path(file) else {
            return;
        };
        let kind = media_type(&file.name);
        // One waiting message is enough, as only the newest frame matters.
        let (tell, changed) = async_channel::bounded(1);
        let open = cx.background_spawn(async move {
            Player::open(&path, kind, move || {
                // Full or closed: the window already knows, or is gone.
                let _known = tell.try_send(());
            })
        });
        let task = cx.spawn(async move |this, cx| {
            let opened = open.await;
            let is_there = this.update(cx, |this, cx| {
                let Some(playback) = this.players.get_mut(&id) else {
                    return;
                };
                playback.status = match opened {
                    Ok(player) => PlaybackStatus::Ready(player),
                    Err(error) => {
                        tracing::warn!("could not open a media file: {error}");
                        PlaybackStatus::Failed("This file can't be played.".into())
                    }
                };
                if playback.starts {
                    this.play(id, true, cx);
                }
                cx.notify();
            });
            if is_there.is_err() {
                return;
            }
            while changed.recv().await.is_ok() {
                if this
                    .update(cx, |this, cx| this.show_newest_frame(id, cx))
                    .is_err()
                {
                    return;
                }
            }
        });
        self.players.insert(
            id,
            Playback {
                status: PlaybackStatus::Opening,
                frame: None,
                starts,
                _open: task,
                _tick: None,
            },
        );
    }

    fn show_newest_frame(&mut self, id: BlockId, cx: &mut Context<Self>) {
        let Some(playback) = self.players.get_mut(&id) else {
            return;
        };
        let PlaybackStatus::Ready(player) = &playback.status else {
            return;
        };
        if let Some(frame) = player.take_frame().and_then(to_image) {
            let is_first = playback.frame.is_none();
            if let Some(old) = playback.frame.replace(frame) {
                self.drawings.discard(old);
            }
            if is_first {
                // Now its size is known.
                self.remeasure_block(id);
            }
        }
        cx.notify();
    }

    fn with_player(
        &self,
        id: BlockId,
        act: impl FnOnce(&Player) -> tars_media::Result<()>,
        cx: &mut Context<Self>,
    ) {
        if let Some(Playback {
            status: PlaybackStatus::Ready(player),
            ..
        }) = self.players.get(&id)
        {
            if let Err(error) = act(player) {
                tracing::warn!("a player did not do as asked: {error}");
            }
            cx.notify();
        }
    }

    fn play(&mut self, id: BlockId, plays: bool, cx: &mut Context<Self>) {
        if plays {
            // Two sounds at once are never wanted.
            let others: Vec<_> = self
                .players
                .keys()
                .copied()
                .filter(|other| *other != id)
                .collect();
            for other in others {
                self.with_player(other, Player::pause, cx);
            }
        }
        self.with_player(id, if plays { Player::play } else { Player::pause }, cx);
        let tick = plays.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    // An error here only means the editor is gone.
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
        if let Some(playback) = self.players.get_mut(&id) {
            playback._tick = tick;
        }
    }

    /// Call before drawing a row that shows a video or PDF.
    pub(super) fn prepare_player(&mut self, row: usize, cx: &mut Context<Self>) {
        let tars_core::BlockKind::Media(media) = &self.block_of(row).kind else {
            return;
        };
        let Some(file) = media.file.clone() else {
            return;
        };
        let id = self.rows[row].id;
        match media.kind {
            tars_core::MediaKind::Video => self.open_player(id, &file, false, cx),
            tars_core::MediaKind::Pdf => self.open_pdf(id, &file, cx),
            tars_core::MediaKind::Audio
            | tars_core::MediaKind::Image
            | tars_core::MediaKind::File => {}
        }
    }

    fn player_state(&self, id: BlockId) -> (PlayerState, Option<&Failure>) {
        match self.players.get(&id).map(|playback| &playback.status) {
            Some(PlaybackStatus::Ready(player)) => (player.state(), None),
            Some(PlaybackStatus::Failed(why)) => (PlayerState::default(), Some(why)),
            Some(PlaybackStatus::Opening) | None => (PlayerState::default(), None),
        }
    }

    /// Play, time, sound and speed.
    fn render_controls(&self, row: usize, file: &StoredFile, cx: &Context<Self>) -> AnyElement {
        let id = self.rows[row].id;
        let (state, failure) = self.player_state(id);
        if failure.is_some() || state.has_failed {
            let why: SharedString = failure
                .cloned()
                .unwrap_or_else(|| "Windows can't play this kind of file.".into());
            return div()
                .flex_1()
                .text_color(self.style.danger)
                .child(why)
                .into_any_element();
        }
        let is_playing = state.is_playing;
        let done = if state.length.is_zero() {
            0.
        } else {
            (state.position.as_secs_f32() / state.length.as_secs_f32()).min(1.)
        };
        let seek = move |this: &mut Self, part: f32, cx: &mut Context<Self>| {
            this.with_player(
                id,
                |player| player.seek(player.state().length.mul_f32(part.clamp(0., 1.))),
                cx,
            );
        };
        let bar = div()
            .id(("seek", row))
            .relative()
            .flex_1()
            .h(px(20.))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(8.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(self.style.border)
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(self.style.accent)
                            .w(gpui::relative(done)),
                    ),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.bar_clicks(row, seek, cx))
            .on_drag(Slider(id), |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<Slider>, _, cx| {
                    if event.drag(cx).0 == id {
                        let bounds = event.bounds;
                        let part = (event.event.position.x - bounds.left()) / bounds.size.width;
                        seek(this, part, cx);
                    }
                }),
            );
        let opened = file.clone();
        let play = self
            .icon_button(
                ("play", row),
                if is_playing {
                    "icons/pause.svg"
                } else {
                    "icons/play.svg"
                },
                if is_playing { "Pause" } else { "Play" },
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_player(id, &opened, true, cx);
                this.play(id, !is_playing, cx);
            }));
        let sound = self
            .icon_button(
                ("sound", row),
                if state.is_muted {
                    "icons/volume-x.svg"
                } else {
                    "icons/volume-2.svg"
                },
                if state.is_muted {
                    "Turn the sound on"
                } else {
                    "Turn the sound off"
                },
                false,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.with_player(id, |player| player.set_muted(!player.state().is_muted), cx);
            }));
        let speed = self
            .text_button(("speed", row), format!("{}×", state.speed))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.with_player(
                    id,
                    |player| player.set_speed(next_speed(player.state().speed)),
                    cx,
                );
            }));
        let time = if state.length.is_zero() {
            "0:00".to_owned()
        } else {
            format!("{} / {}", clock(state.position), clock(state.length))
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(self.em() * 0.8)
            .child(play)
            .child(div().flex_none().child(time))
            .child(bar)
            .child(speed)
            .child(sound)
            .into_any_element()
    }

    /// Goes to where the bar was clicked.
    fn bar_clicks(
        &self,
        row: usize,
        seek: impl Fn(&mut Self, f32, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let editor = cx.entity();
        let seek = std::rc::Rc::new(seek);
        gpui::canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |bounds, hitbox, window, _| {
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    let is_here = phase == gpui::DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window);
                    if is_here {
                        let part = (event.position.x - bounds.left()) / bounds.size.width;
                        editor.update(cx, |editor, cx| {
                            // The row may be gone since this was drawn.
                            if row < editor.rows.len() {
                                seek(editor, part, cx);
                            }
                        });
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    pub(super) fn render_audio(
        &self,
        row: usize,
        file: &StoredFile,
        cx: &Context<Self>,
    ) -> AnyElement {
        div()
            .w_full()
            .px(self.em() * 0.6)
            .py(self.em() * 0.4)
            .rounded(px(6.))
            .bg(self.style.code_background)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.em() * 0.4)
                    .text_size(self.em() * 0.9)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(file.name.clone())),
                    )
                    .children(self.more_button(row, cx)),
            )
            .child(self.render_controls(row, file, cx))
            .into_any_element()
    }

    pub(super) fn render_video(
        &self,
        row: usize,
        media: &Media,
        file: &StoredFile,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let Some((left, shown)) = self.picture_place(row, media, window) else {
            return div().into_any_element();
        };
        let frame = self
            .players
            .get(&id)
            .and_then(|playback| playback.frame.clone());
        let is_playing = self.player_state(id).0.is_playing;
        let picture = div()
            .size_full()
            .rounded(px(4.))
            .overflow_hidden()
            .bg(gpui::black())
            .children(frame.map(|frame| img(frame).size_full()));
        let opened = file.clone();
        let big_button = (!is_playing).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    self.icon_button(("big-play", row), "icons/play.svg", "Play", false)
                        .size(px(48.))
                        .rounded_full()
                        .bg(self.style.popover)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_player(id, &opened, true, cx);
                            this.play(id, true, cx);
                        })),
                )
        });
        let content = div()
            .size_full()
            .child(picture)
            .children(big_button)
            .into_any_element();
        let controls = div()
            .ml(left)
            .w(shown.width)
            .pt(px(4.))
            .flex()
            .child(self.render_controls(row, file, cx));
        div()
            .child(self.frame_media(row, media, left, shown, content, window, cx))
            .child(controls)
            .into_any_element()
    }

    // PDF

    fn open_pdf(&mut self, id: BlockId, file: &StoredFile, cx: &mut Context<Self>) {
        if self.pdfs.contains_key(&id) {
            return;
        }
        let Some(path) = self.stored_path(file) else {
            return;
        };
        let view = PdfView {
            status: PdfStatus::Opening,
            scroll: ScrollHandle::new(),
            pages: HashMap::new(),
        };
        self.pdfs.insert(id, view);
        cx.spawn(async move |this, cx| {
            let opened = cx
                .background_spawn(async move {
                    let pdf = Pdf::open(&path)?;
                    let sizes = pdf.pages();
                    Ok::<_, tars_media::MediaError>((Arc::new(pdf), sizes))
                })
                .await;
            // An error here only means the editor is gone.
            this.update(cx, |this, cx| {
                if let Some(view) = this.pdfs.get_mut(&id) {
                    view.status = match opened {
                        Ok((pdf, sizes)) => PdfStatus::Ready { pdf, sizes },
                        Err(error) => {
                            tracing::warn!("could not open a PDF: {error}");
                            PdfStatus::Failed("This PDF can't be shown.".into())
                        }
                    };
                }
                this.remeasure_block(id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Draws the pages that can be seen, and forgets those far away.
    fn draw_pages(
        &mut self,
        id: BlockId,
        seen: std::ops::Range<usize>,
        width: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.pdfs.get_mut(&id) else {
            return;
        };
        let PdfStatus::Ready { pdf, .. } = &view.status else {
            return;
        };
        let near = seen.start.saturating_sub(PAGES_KEPT)..seen.end + PAGES_KEPT;
        for (_, page) in view.pages.extract_if(|index, _| !near.contains(index)) {
            if let Some(image) = page.image {
                self.drawings.discard(image);
            }
        }
        for index in seen {
            let old = view.pages.get(&index);
            if old.is_some_and(|page| page.width == width) {
                continue;
            }
            let image = old.and_then(|page| page.image.clone());
            let pdf = pdf.clone();
            let task = cx.spawn(async move |this, cx| {
                let drawn = cx
                    .background_spawn(async move { pdf.draw(index, width) })
                    .await;
                let drawn = match drawn {
                    Ok(picture) => to_image(picture),
                    Err(error) => {
                        tracing::warn!("could not draw a page of a PDF: {error}");
                        None
                    }
                };
                // An error here only means the editor is gone.
                this.update(cx, |this, cx| {
                    let page = this
                        .pdfs
                        .get_mut(&id)
                        .and_then(|view| view.pages.get_mut(&index));
                    if let Some(page) = page
                        && let Some(old) = std::mem::replace(&mut page.image, drawn)
                    {
                        this.drawings.discard(old);
                    }
                    cx.notify();
                })
                .ok();
            });
            let page = PdfPage {
                width,
                image,
                _task: Some(task),
            };
            view.pages.insert(index, page);
        }
    }

    pub(super) fn render_pdf(
        &self,
        row: usize,
        file: &StoredFile,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        let room = self.block_width(row, window);
        let count;
        let content = match self.pdfs.get(&id) {
            Some(PdfView {
                status: PdfStatus::Ready { sizes, .. },
                scroll,
                pages,
            }) => {
                count = Some(sizes.len());
                let width = (room - PAGE_GAP * 2. - px(2.)).max(px(1.));
                let mut top = PAGE_GAP;
                let mut tops = Vec::with_capacity(sizes.len());
                for (across, down) in sizes {
                    let height = width * (down / across.max(1.));
                    tops.push((top, height));
                    top += height + PAGE_GAP;
                }
                let height = top.min(self.em() * 32.);
                let from = -scroll.offset().y;
                let first = tops.partition_point(|(top, height)| *top + *height < from);
                let last = tops.partition_point(|(top, _)| *top < from + height);
                let seen = first..last.max(first);
                let wanted = (f32::from(width) * window.scale_factor()).round() as u32;
                let shown: Vec<_> = seen
                    .clone()
                    .map(|index| {
                        let (top, height) = tops[index];
                        let image = pages.get(&index).and_then(|page| page.image.clone());
                        div()
                            .absolute()
                            .left(PAGE_GAP)
                            .top(top)
                            .w(width)
                            .h(height)
                            .bg(gpui::white())
                            .children(image.map(|image| img(image).size_full()))
                    })
                    .collect();
                // Drawing starts after this frame, as this can't change now.
                let editor = cx.weak_entity();
                window.defer(cx, move |_, cx| {
                    // An error here only means the editor is gone.
                    editor
                        .update(cx, |this, cx| this.draw_pages(id, seen, wanted, cx))
                        .ok();
                });
                let scrolled = scroll.clone();
                div()
                    .id(("pdf", row))
                    .h(height)
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .on_scroll(cx.listener(move |_, _, _, cx| {
                        // The note would scroll too. It may when all of the PDF is shown.
                        if scrolled.max_offset().y > px(0.) {
                            cx.stop_propagation();
                        }
                        cx.notify();
                    }))
                    .child(div().relative().w_full().h(top).children(shown))
                    .into_any_element()
            }
            Some(PdfView {
                status: PdfStatus::Failed(why),
                ..
            }) => {
                count = None;
                div()
                    .p(PAGE_GAP)
                    .text_color(self.style.danger)
                    .child(why.clone())
                    .into_any_element()
            }
            Some(PdfView {
                status: PdfStatus::Opening,
                ..
            })
            | None => {
                count = None;
                div().p(PAGE_GAP).child("Opening…").into_any_element()
            }
        };
        let label = count.map(|count| {
            if count == 1 {
                "1 page".to_owned()
            } else {
                format!("{count} pages")
            }
        });
        div()
            .w_full()
            .rounded(px(6.))
            .border_1()
            .border_color(self.style.border)
            .bg(self.style.code_background)
            .overflow_hidden()
            .text_size(self.em() * 0.9)
            .child(
                div()
                    .h(px(34.))
                    .px(PAGE_GAP)
                    .flex()
                    .items_center()
                    .gap(self.em() * 0.5)
                    .child(self.icon("icons/file-text.svg"))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(file.name.clone())),
                    )
                    .child(div().flex_1().text_color(self.style.muted).children(label))
                    .children(self.more_button(row, cx)),
            )
            .child(content)
            .into_any_element()
    }
}

/// The speeds that a click goes through.
fn next_speed(now: f64) -> f64 {
    const SPEEDS: [f64; 5] = [1., 1.25, 1.5, 2., 0.5];
    let at = SPEEDS
        .iter()
        .position(|speed| (speed - now).abs() < 0.01)
        .unwrap_or(SPEEDS.len() - 1);
    SPEEDS[(at + 1) % SPEEDS.len()]
}

#[cfg(test)]
mod tests {
    use gpui::{Modifiers, ScrollDelta, ScrollEvent, TestAppContext, point};
    use tars_core::{Block, Media};

    use super::*;
    use crate::{page_tests::open_blocks, tests::Harness};

    /// A PDF of one empty page, 200 points wide.
    fn pdf_of_height(height: u32) -> Vec<u8> {
        let page = format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 {height}] >>");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            &page,
        ];
        let mut file = "%PDF-1.4\n".to_owned();
        let mut places = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            places.push(file.len());
            file += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
        }
        let table = file.len();
        file += "xref\n0 4\n0000000000 65535 f \n";
        for place in places {
            file += &format!("{place:010} 00000 n \n");
        }
        file += &format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF");
        file.into_bytes()
    }

    /// A note with a PDF, and enough text below it to scroll.
    fn note_with_pdf(height: u32, cx: &mut TestAppContext) -> Harness {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("letter.pdf");
        std::fs::write(&path, pdf_of_height(height)).unwrap();
        let file = StoredFile {
            hash: "ab".repeat(32).parse().unwrap(),
            name: "letter.pdf".into(),
            size: 300,
        };
        let mut blocks = vec![Block::media(Media::of(file))];
        blocks.extend((0..30).map(|_| Block::paragraph("below")));
        let (mut note, pages) = open_blocks(blocks, cx);
        *pages.file.borrow_mut() = Some(path);
        note.input(|_, _, cx| cx.notify());
        note
    }

    /// Turns the wheel over the PDF. Returns how far the PDF and the note have
    /// scrolled since they were opened.
    fn wheel_over_pdf(note: &mut Harness, lines: f32) -> (Pixels, Pixels) {
        let position = point(px(200.), px(120.));
        note.cx
            .simulate_mouse_move(position, None, Modifiers::default());
        note.cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., -lines)),
            ..ScrollEvent::default()
        });
        note.editor.read_with(&note.cx, |editor, _| {
            let pdf = editor.pdfs.values().next().expect("the PDF is open");
            assert!(matches!(pdf.status, PdfStatus::Ready { .. }));
            let note = editor.list.logical_scroll_top();
            assert_eq!(note.item_ix, 0);
            (-pdf.scroll.offset().y, note.offset_in_item)
        })
    }

    #[gpui::test]
    fn the_wheel_over_a_pdf_scrolls_only_the_pdf(cx: &mut TestAppContext) {
        let mut note = note_with_pdf(1000, cx);
        let (first, moved) = wheel_over_pdf(&mut note, 3.);
        assert!(first > px(0.));
        assert_eq!(moved, px(0.));

        // Not at the end of the PDF either.
        wheel_over_pdf(&mut note, 1000.);
        let (end, moved) = wheel_over_pdf(&mut note, 3.);
        assert!(end > first);
        assert_eq!(moved, px(0.));
    }

    #[gpui::test]
    fn the_wheel_over_a_short_pdf_scrolls_the_note(cx: &mut TestAppContext) {
        let mut note = note_with_pdf(100, cx);
        let (pdf, moved) = wheel_over_pdf(&mut note, 1.);
        assert_eq!(pdf, px(0.));
        assert!(moved > px(0.));
    }

    #[test]
    fn times_and_speeds_read_well() {
        assert_eq!(clock(Duration::from_secs(65)), "1:05");
        assert_eq!(clock(Duration::from_secs(7387)), "2:03:07");
        assert_eq!(next_speed(1.).to_string(), "1.25");
        assert_eq!(next_speed(2.).to_string(), "0.5");
        assert_eq!(next_speed(0.5).to_string(), "1");
    }
}
