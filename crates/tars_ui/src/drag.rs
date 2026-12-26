use gpui::{App, Context, Entity, SharedString, Window, div, prelude::*};
use gpui_component::ActiveTheme as _;
use tars_core::{FolderId, PageId};

/// A note being dragged from the notes list.
#[derive(Clone, Copy)]
pub(crate) struct DraggedNote(pub PageId);

/// A folder being dragged in the sidebar.
#[derive(Clone, Copy)]
pub(crate) struct DraggedFolder(pub FolderId);

/// The label that follows the pointer during a drag.
pub(crate) struct DragLabel(SharedString);

impl DragLabel {
    pub(crate) fn new(label: SharedString, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self(label))
    }
}

impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .px_2()
            .py_1()
            .text_sm()
            .rounded(theme.radius)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.0.clone())
    }
}
