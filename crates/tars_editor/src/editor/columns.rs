//! Draws columns side by side.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use super::{
    Editor,
    places::COLUMN_GAP,
    resize::{Resizing, edge_bar},
    view::remember_place,
};

impl Editor {
    pub(super) fn render_columns(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let widths = self.column_widths(row, window);
        let id = self.rows[row].id;
        let sizes: Vec<_> = widths.iter().map(|(_, width)| *width).collect();
        let last = widths.len().saturating_sub(1);
        let mut line = div().flex().w_full().gap(COLUMN_GAP);
        for (index, (column, width)) in widths.into_iter().enumerate() {
            let rows: Vec<_> = self
                .rows_in(Some(column))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|row| self.render_row(row, window, cx))
                .collect();
            let edge = (index < last && self.can_edit()).then(|| {
                let area = div()
                    .group("edge")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(-COLUMN_GAP / 2. - px(8.))
                    .w(px(16.))
                    .flex()
                    .justify_center()
                    .child(edge_bar(self).w(px(3.)).h_full());
                let from = Resizing::Columns {
                    after: index,
                    widths: sizes.clone(),
                };
                self.resizes(area, ("column-edge", column), id, from, cx)
            });
            line = line.child(
                div()
                    .relative()
                    .flex_none()
                    .w(width)
                    .child(remember_place(cx.entity(), column, px(0.)))
                    .children(rows)
                    .children(edge),
            );
        }
        line.into_any_element()
    }
}
