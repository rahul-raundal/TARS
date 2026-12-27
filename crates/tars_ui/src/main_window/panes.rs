//! Going from one part of the window to the next with the keyboard. In the text,
//! Tab moves a block to the right, so it can't be the way out of a note.

use gpui::{Context, Focusable as _, Window};

use super::MainWindow;
use crate::{settings::NotesView, sidebar::Place};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Sidebar,
    List,
    /// The note, or what is there instead of it.
    Content,
}

impl MainWindow {
    /// The parts of the window, from left to right.
    fn panes(&self, cx: &Context<Self>) -> Vec<Pane> {
        let has_list = match self.sidebar.read(cx).place() {
            Place::Notes(_) => {
                self.attachments.is_none() && self.applied.notes_view == NotesView::List
            }
            Place::Graph | Place::Calendar => false,
        };
        let mut panes = Vec::with_capacity(3);
        panes.extend(self.applied.sidebar_open.then_some(Pane::Sidebar));
        panes.extend(has_list.then_some(Pane::List));
        panes.push(Pane::Content);
        panes
    }

    pub(super) fn step_pane(
        &mut self,
        is_forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panes = self.panes(cx);
        let has_keys = |handle: gpui::FocusHandle| handle.contains_focused(window, cx);
        let now = if has_keys(self.sidebar.focus_handle(cx)) {
            Pane::Sidebar
        } else if has_keys(self.list.focus_handle(cx)) {
            Pane::List
        } else {
            Pane::Content
        };
        let now = panes.iter().position(|pane| *pane == now);
        let now = now.unwrap_or(panes.len() - 1);
        let next = if is_forward {
            now + 1
        } else {
            now + panes.len() - 1
        };
        match panes[next % panes.len()] {
            Pane::Sidebar => self.sidebar.focus_handle(cx).focus(window, cx),
            Pane::List => self.list.focus_handle(cx).focus(window, cx),
            Pane::Content => self.focus_content(window, cx),
        }
        cx.notify();
    }

    pub(super) fn focus_content(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.sidebar.read(cx).place() {
            Place::Graph => self.graph.focus_handle(cx).focus(window, cx),
            Place::Calendar => self.calendar.focus_handle(cx).focus(window, cx),
            Place::Notes(_) => {
                let shows_note = self.attachments.is_none()
                    && match self.applied.notes_view {
                        NotesView::List => true,
                        NotesView::Gallery => self.note_covers_gallery,
                    };
                if shows_note {
                    self.note
                        .update(cx, |note, cx| note.focus_content(window, cx));
                } else {
                    // Tab goes on to the first card.
                    self.cards_focus.focus(window, cx);
                }
            }
        }
    }
}
