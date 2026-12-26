use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, ObjectFit, SharedString, Window,
    anchored, deferred, div, img, point, prelude::*, px,
};
use gpui_component::{Icon, Sizable as _, h_flex};
use tars_core::StoredFile;

use crate::{
    actions::{self, ClosePicture},
    library::{Library, files},
};

pub(crate) struct PictureClosed;

/// One picture on the whole window.
pub(crate) struct PictureView {
    library: Entity<Library>,
    file: StoredFile,
    alt: Option<SharedString>,
    focus: FocusHandle,
}

impl EventEmitter<PictureClosed> for PictureView {}

impl Focusable for PictureView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PictureView {
    pub(crate) fn new(
        library: Entity<Library>,
        file: StoredFile,
        alt: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            library,
            file,
            alt,
            focus,
        }
    }
}

impl Render for PictureView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let path = self.library.read(cx).file_path(&self.file.hash);
        let room = window.viewport_size();
        let white = gpui::white();
        let button = |id: &'static str, icon| {
            div()
                .id(id)
                .p_2()
                .rounded_full()
                .cursor_pointer()
                .text_color(white)
                .hover(|button| button.bg(white.opacity(0.2)))
                .child(Icon::new(icon).small())
        };
        let content = div()
            .key_context(actions::PICTURE_VIEW)
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &ClosePicture, _, cx| cx.emit(PictureClosed)))
            .id("picture-view")
            .occlude()
            .w(room.width)
            .h(room.height)
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .p_6()
            .bg(gpui::black().opacity(0.9))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PictureClosed)))
            .child(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_1()
                    .child(
                        button("save-picture", gpui_kit_assets::IconName::Download).on_click(
                            cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                files::save_file(&this.library, &this.file, cx);
                            }),
                        ),
                    )
                    .child(
                        button("close-picture", gpui_kit_assets::IconName::X)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PictureClosed))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(img(path).size_full().object_fit(ObjectFit::ScaleDown)),
            )
            .children(
                self.alt
                    .clone()
                    .map(|alt| div().text_sm().text_color(white.opacity(0.8)).child(alt)),
            );
        deferred(anchored().position(point(px(0.), px(0.))).child(content)).with_priority(1)
    }
}
