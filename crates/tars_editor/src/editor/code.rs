//! Code, with its colours and buttons, and diagrams made from it.

use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, Pixels, SharedString, Size, Window, div,
    img, prelude::*, px,
};
use tars_core::{BlockId, BlockKind, CodeView, RichText, TextKind};
use tars_media::language_name;

use super::{
    Editor,
    menu::{MenuKind, MenuPlace},
    places::{CODE_HEADER, CODE_PADDING},
    tables::reveal,
};
use crate::layout::Spot;

/// The name of a language as people write it.
pub(super) fn language_label(language: &str) -> &str {
    match language {
        "" => "Plain text",
        "mermaid" => "Mermaid",
        _ => language_name(language).unwrap_or(language),
    }
}

impl Editor {
    pub(super) fn code_block(&self, row: usize) -> Option<(&Arc<str>, bool, CodeView)> {
        match self.kind_of(row)? {
            TextKind::Code {
                language,
                wrap,
                view,
            } => Some((language, *wrap, *view)),
            _ => None,
        }
    }

    pub(super) fn change_code(
        &mut self,
        id: BlockId,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl Fn(&mut Arc<str>, &mut bool, &mut CodeView),
    ) {
        self.edit(window, cx, |document, selection| {
            document.change_kind(document.index_of(id)?, selection, |kind| {
                if let BlockKind::Text {
                    kind:
                        TextKind::Code {
                            language,
                            wrap,
                            view,
                        },
                    ..
                } = kind
                {
                    change(language, wrap, view);
                }
            })
        });
        self.reveal = false;
    }

    /// Picks a language by its name in a menu.
    pub(crate) fn set_language(
        &mut self,
        id: BlockId,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name: Arc<str> = match name {
            "Plain text" => "".into(),
            "Mermaid" => "mermaid".into(),
            name => name.into(),
        };
        self.change_code(id, window, cx, |language, _, _| language.clone_from(&name));
    }

    pub(super) fn render_code(
        &self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((_, wrap, view)) = self.code_block(row) else {
            return div().into_any_element();
        };
        let block = self.rows[row].block;
        let room = self.content_width(row, window);
        let is_diagram = self.kind_of(row).is_some_and(TextKind::is_diagram);
        let text = self.is_text_shown(row).then(|| {
            let text = self.render_text(block, window, cx);
            if wrap {
                return div().children(text).into_any_element();
            }
            let layout = self.shape(block, window);
            let width = layout.as_ref().map_or(room, |layout| layout.size().width);
            // The cursor needs room at the end of the longest line.
            let width = (width + px(4.)).max(room);
            let scroll = self.scroll_of(self.rows[row].id);
            if self.reveal
                && self.selection.head.block == block
                && let Some(layout) = layout
            {
                let spot = Spot {
                    offset: self.selection.head.offset,
                    at_row_end: false,
                };
                let x = layout.point_of(spot).x;
                reveal(&scroll, x, x + px(4.), room);
            }
            div()
                .id(("code", row))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .child(div().flex_none().w(width).children(text))
                .into_any_element()
        });
        let diagram = (is_diagram && view != CodeView::Code)
            .then(|| self.render_diagram(row, text.is_some(), room));
        div()
            .relative()
            .child(self.render_code_header(row, cx))
            .children(text)
            .children(diagram)
            .into_any_element()
    }

    fn render_diagram(&self, row: usize, is_below: bool, room: Pixels) -> Div {
        let id = self.rows[row].id;
        let shown = self
            .drawings
            .diagrams
            .get(&id)
            .and_then(|diagram| diagram.shown.as_ref());
        let area = div()
            .w_full()
            .flex()
            .justify_center()
            .when(is_below, |area| {
                area.mt(px(10.))
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(self.style.border)
            });
        let is_empty = self.document.len_of(self.rows[row].block) == 0;
        match shown {
            _ if is_empty => area
                .text_color(self.style.muted)
                .child("The diagram appears here."),
            None => area.text_color(self.style.muted).child("Drawing…"),
            Some(Err(why)) => area
                .justify_start()
                .text_size(self.em() * 0.85)
                .text_color(self.style.danger)
                .child(why.clone()),
            Some(Ok((image, natural))) => {
                let size = fit_width(*natural, room);
                area.child(img(image.clone()).w(size.width).h(size.height))
            }
        }
    }

    fn render_code_header(&self, row: usize, cx: &Context<Self>) -> Div {
        let id = self.rows[row].id;
        let block = self.rows[row].block;
        let Some((language, wrap, view)) = self.code_block(row) else {
            return div();
        };
        let is_diagram = language.as_ref() == "mermaid";
        let is_hovered = self.hovered == Some(row) && !self.is_dragging();
        let label = SharedString::from(language_label(language).to_owned());
        let language = self
            .text_button(("language", row), label)
            .text_color(self.style.muted)
            .when(self.can_edit(), |button| {
                button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.focus(window, cx);
                    this.open_menu(MenuKind::Language(id), MenuPlace::Block(id), cx);
                }))
            });
        let views = [
            (CodeView::Code, "Code"),
            (CodeView::Preview, "Preview"),
            (CodeView::Split, "Split"),
        ];
        let views = views
            .into_iter()
            .filter(|_| is_diagram && self.can_edit())
            .map(|(new, label)| {
                self.text_button((label, row), label)
                    .when(view != new, |button| button.text_color(self.style.muted))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.change_code(id, window, cx, |_, _, view| *view = new);
                    }))
            });
        let buttons = is_hovered.then(|| {
            div()
                .flex()
                .items_center()
                .child(
                    self.icon_button(("copy-code", row), "icons/copy.svg", "Copy the code", false)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            if let Some(text) = this.document.text(block).map(RichText::as_str) {
                                let text = text.to_owned();
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                            }
                        })),
                )
                .when(self.can_edit(), |buttons| {
                    buttons
                        .child(
                            self.icon_button(
                                ("wrap-code", row),
                                "icons/text-wrap.svg",
                                "Wrap long lines",
                                wrap,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.change_code(id, window, cx, |_, wrap, _| *wrap = !*wrap);
                                },
                            )),
                        )
                        .child(
                            self.icon_button(
                                ("caption-code", row),
                                "icons/captions.svg",
                                "Caption",
                                false,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| {
                                    this.add_caption(id, window, cx);
                                },
                            )),
                        )
                })
        });
        let em = self.em();
        // It is drawn in the space above the code.
        div()
            .absolute()
            .left(-px(8.))
            .right(-em * CODE_PADDING + px(4.))
            .top(-em * (CODE_PADDING + CODE_HEADER) + px(4.))
            .h(px(24.))
            .flex()
            .items_center()
            .text_size(em * 0.8)
            .child(language)
            .child(div().flex_1())
            .children(views)
            .children(buttons)
    }
}

/// As large as it is, or smaller if there is not enough room.
pub(super) fn fit_width(natural: Size<Pixels>, room: Pixels) -> Size<Pixels> {
    if natural.width <= room {
        return natural;
    }
    let scale = room / natural.width.max(px(1.));
    natural.map(|length| length * scale)
}
