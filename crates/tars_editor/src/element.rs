//! Draws the text of one block, with its cursor and selection.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, Entity, GlobalElementId, InspectorElementId,
    LayoutId, Pixels, Point, Size, Style, Window, fill, point, px, relative, size,
};

use crate::{
    editor::Editor,
    layout::{BlockLayout, Source},
};

const CURSOR_WIDTH: Pixels = px(1.5);

pub(crate) struct BlockText {
    editor: Entity<Editor>,
    block: usize,
    source: Rc<Source>,
}

impl BlockText {
    pub(crate) fn new(editor: Entity<Editor>, block: usize, source: Source) -> Self {
        Self {
            editor,
            block,
            source: Rc::new(source),
        }
    }
}

/// The layout for the last width that was tried.
type Measured = Rc<RefCell<Option<Rc<BlockLayout>>>>;

fn available_width(known: Size<Option<Pixels>>, available: Size<AvailableSpace>) -> Option<Pixels> {
    known.width.or(match available.width {
        AvailableSpace::Definite(width) => Some(width),
        AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
    })
}

impl Element for BlockText {
    type RequestLayoutState = Measured;
    type PrepaintState = Rc<BlockLayout>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, Measured) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let measured = Measured::default();
        let source = self.source.clone();
        let result = measured.clone();
        let layout = window.request_measured_layout(style, move |known, available, window, _| {
            let layout = source.shape(available_width(known, available), window);
            let size = layout.size();
            result.replace(Some(Rc::new(layout)));
            size
        });
        (layout, measured)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Measured,
        window: &mut Window,
        cx: &mut App,
    ) -> Rc<BlockLayout> {
        let layout = measured
            .take()
            .unwrap_or_else(|| Rc::new(self.source.shape(Some(bounds.size.width), window)));
        if let Some(spot) = self.editor.read(cx).spot_to_reveal(self.block) {
            let cursor = Bounds::new(
                bounds.origin + layout.point_of(spot),
                size(CURSOR_WIDTH, layout.line_height()),
            );
            window.request_autoscroll(cursor);
        }
        // Menus are placed before anything is painted, and need to know this.
        self.editor.update(cx, |editor, _| {
            editor.place(self.block, bounds, layout.clone())
        });
        layout
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Measured,
        layout: &mut Rc<BlockLayout>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let editor = self.editor.read(cx);
        let selection = editor.selection_in(self.block);
        let selection_color = editor.style().selection;
        let (found, found_now) = (editor.style().found, editor.style().found_now);
        let matches: Vec<_> = editor.found_in(self.block).collect();
        let cursor = editor
            .cursor_in(self.block, window)
            .map(|spot| (layout.point_of(spot), editor.style().text));

        layout.paint_backgrounds(bounds.origin, window, cx);
        for (range, is_shown) in matches {
            let color = if is_shown { found_now } else { found };
            for (origin, size) in layout.rectangles(&range, false) {
                let area = Bounds::new(bounds.origin + origin, size);
                window.paint_quad(fill(area, color));
            }
        }
        if let Some((range, past_end)) = selection {
            for (origin, size) in layout.rectangles(&range, past_end) {
                let area = Bounds::new(bounds.origin + origin, size);
                window.paint_quad(fill(area, selection_color));
            }
        }
        layout.paint_text(bounds.origin, window, cx);
        if let Some((at, color)) = cursor {
            window.paint_quad(fill(cursor_bounds(bounds.origin + at, layout), color));
        }

        let layout = layout.clone();
        self.editor
            .update(cx, |editor, _| editor.painted(self.block, bounds, layout));
    }
}

/// A little shorter than the line, so cursors on two lines never touch.
fn cursor_bounds(origin: Point<Pixels>, layout: &BlockLayout) -> Bounds<Pixels> {
    let gap = layout.line_height() * 0.1;
    Bounds::new(
        point(origin.x, origin.y + gap),
        size(CURSOR_WIDTH, layout.line_height() - gap * 2.),
    )
}
