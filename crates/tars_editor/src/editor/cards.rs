//! Equations, web pages, synced blocks, the list of headings and the breadcrumb.

use std::{ops::Range, sync::Arc};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Div, FontWeight, ObjectFit, Pixels, Role,
    SharedString, Window, div, img, prelude::*, px,
};
use tars_core::{
    BlockId, BlockKind, Bookmark, EditKind, Embed, Level, Mention, PageId, PageLink, Position,
    RichText, SyncId, SyncRole, TextKind, is_safe_link, normalize_link,
};

use super::{
    Editor, EditorEvent,
    code::fit_width,
    media::Waiting,
    menu::{MenuKind, MenuPlace},
    resize::{Resizing, edge_bar},
};
use crate::{
    host::{NewFile, WebPage},
    icon::render_page_icon,
    movement,
};

/// Something that the user writes in a box beside the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// A formula in LaTeX for an equation block.
    Equation(BlockId),
    /// A formula in LaTeX that replaces this text.
    InlineEquation(Range<Position>),
    /// The address of a bookmark or web page.
    WebAddress(BlockId),
    /// The address of a picture or file to download.
    FileAddress(BlockId),
    /// What a picture shows.
    Alt(BlockId),
    /// What a click on a picture opens.
    PictureLink(BlockId),
}

/// The user should be asked for something. Answer with [`Editor::answer`].
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub ask: Ask,
    pub current: SharedString,
    /// What it is about, in the window.
    pub bounds: Bounds<Pixels>,
}

/// A heading of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub id: BlockId,
    pub level: Level,
    pub title: SharedString,
}

/// Whether an address can be shown inside a page.
fn is_web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The name of the site in an address, such as `example.com`.
fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let site = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    site.strip_prefix("www.").unwrap_or(site)
}

impl Editor {
    // Asking

    pub(super) fn ask(&mut self, ask: Ask, current: &str, id: BlockId, cx: &mut Context<Self>) {
        if !self.can_edit() {
            return;
        }
        let bounds = self
            .document
            .index_of(id)
            .and_then(|block| self.painted_rows.get(&self.row_of(block)?))
            .copied()
            .unwrap_or(self.viewport);
        cx.emit(EditorEvent::Ask(Question {
            ask,
            current: current.to_owned().into(),
            bounds,
        }));
    }

    /// Does what the user answered. Returns what is wrong with the answer, if
    /// it can't be used.
    pub fn answer(
        &mut self,
        ask: &Ask,
        answer: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        const NO_ADDRESS: &str = "This is not a web address.";
        let answer = answer.trim();
        let web = || {
            normalize_link(answer)
                .filter(|url| is_web_address(url))
                .map(Arc::<str>::from)
                .ok_or(NO_ADDRESS)
        };
        match ask {
            Ask::Equation(id) => self.set_equation(*id, answer, window, cx),
            Ask::InlineEquation(range) => {
                let text = if answer.is_empty() {
                    Vec::new()
                } else {
                    let source = answer.into();
                    let style = self.typing_style(&(range.start..range.start));
                    vec![RichText::mention(Mention::Equation { source }, &style)]
                };
                self.replace(range.clone(), text, EditKind::Other, window, cx);
            }
            Ask::WebAddress(id) => {
                let url = web()?;
                self.set_address(*id, &url, window, cx);
            }
            Ask::FileAddress(id) => self.fill(*id, NewFile::Web(web()?), window, cx),
            Ask::Alt(id) => {
                let alt: Option<Arc<str>> = (!answer.is_empty()).then(|| answer.into());
                self.change_media(*id, window, cx, |media| media.alt.clone_from(&alt));
            }
            Ask::PictureLink(id) => {
                let link: Option<Arc<str>> = if answer.is_empty() {
                    None
                } else {
                    Some(normalize_link(answer).ok_or(NO_ADDRESS)?.into())
                };
                self.change_media(*id, window, cx, |media| media.link.clone_from(&link));
            }
        }
        Ok(())
    }

    // Equations

    fn set_equation(
        &mut self,
        id: BlockId,
        source: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(window, cx, |document, selection| {
            document.change_kind(document.index_of(id)?, selection, |kind| {
                if let BlockKind::Equation(old) = kind {
                    *old = source.into();
                }
            })
        });
    }

    /// Asks for a formula to replace the selected text, or for a new one.
    pub(super) fn ask_equation(&mut self, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let accepts = |block: usize| {
            self.document.blocks()[block]
                .text_kind()
                .is_some_and(TextKind::accepts_marks)
        };
        if !self.can_edit()
            || self.chosen.is_some()
            || range.start.block != range.end.block
            || !accepts(range.start.block)
        {
            return;
        }
        let current = self
            .document
            .text(range.start.block)
            .map(|text| {
                text.slice(range.start.offset..range.end.offset)
                    .to_text()
                    .into_owned()
            })
            .unwrap_or_default();
        self.ask_inline(range, &current, cx);
    }

    fn ask_inline(&self, range: Range<Position>, current: &str, cx: &mut Context<Self>) {
        let mut bounds = self.bounds_of(&range);
        if range.start == range.end
            && let Some(cursor) = self.place_of_menu(MenuPlace::Text(range.start))
        {
            bounds = cursor;
        }
        cx.emit(EditorEvent::Ask(Question {
            bounds,
            current: current.to_owned().into(),
            ask: Ask::InlineEquation(range),
        }));
    }

    /// Edits the equation at a place in the text.
    pub(super) fn edit_equation_at(&mut self, at: Position, source: &str, cx: &mut Context<Self>) {
        if let Some(text) = self.document.text(at.block).filter(|_| self.can_edit()) {
            let end = movement::next_grapheme(text.as_str(), at.offset);
            self.ask_inline(at..Position::new(at.block, end), source, cx);
        }
    }

    pub(super) fn render_equation(
        &self,
        row: usize,
        source: &Arc<str>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        if source.trim().is_empty() {
            return self
                .placeholder_box()
                .cursor_pointer()
                .child(self.icon("icons/sigma.svg"))
                .child("Add an equation")
                .into_any_element();
        }
        let drawn = self
            .drawings
            .equation(source, true, self.em(), self.style.text, window);
        let area = div()
            .id(("equation", row))
            .w_full()
            .flex()
            .justify_center()
            .py(self.em() * 0.4)
            .rounded(px(4.))
            .when(self.can_edit(), |area| {
                area.cursor_pointer()
                    .hover(|area| area.bg(self.style.hover))
            });
        match drawn {
            Ok(equation) => {
                let size = fit_width(equation.size, self.block_width(row, window));
                area.child(img(equation.image.clone()).w(size.width).h(size.height))
                    .into_any_element()
            }
            Err(why) => {
                let _unused = (id, cx);
                area.flex_col()
                    .items_center()
                    .text_size(self.em() * 0.9)
                    .child(
                        div()
                            .font_family(self.style.code_font.clone())
                            .child(SharedString::from(source.clone())),
                    )
                    .child(div().text_color(self.style.danger).child(why))
                    .into_any_element()
            }
        }
    }

    // Web pages

    /// Sets the address of an empty bookmark or web page.
    fn set_address(
        &mut self,
        id: BlockId,
        url: &Arc<str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut is_bookmark = false;
        self.edit(window, cx, |document, selection| {
            let block = document.index_of(id)?;
            is_bookmark = matches!(document.blocks()[block].kind, BlockKind::Bookmark(_));
            document.change_kind(block, selection, |kind| match kind {
                BlockKind::Bookmark(bookmark) => {
                    **bookmark = Bookmark {
                        url: url.clone(),
                        ..Bookmark::default()
                    };
                }
                BlockKind::Embed(embed) => {
                    embed.url = url.clone();
                    embed.title = None;
                }
                _ => {}
            })
        });
        self.web_pages.remove(&id);
        if is_bookmark {
            self.read_bookmark(id, url, window, cx);
        }
    }

    /// Asks the site for the name and picture of a bookmark.
    pub(super) fn read_bookmark(
        &mut self,
        id: BlockId,
        url: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        self.set_waiting(id, Some(Waiting::Loading), cx);
        let read = host.read_web_page(url, cx);
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            // An error here only means the editor is gone.
            this.update_in(cx, |this, window, cx| {
                this.set_waiting(id, None, cx);
                match read {
                    Ok(read) => this.edit(window, cx, |document, selection| {
                        document.change_kind(document.index_of(id)?, selection, |kind| {
                            if let BlockKind::Bookmark(bookmark) = kind {
                                **bookmark = read.clone();
                            }
                        })
                    }),
                    // The address alone still works as a bookmark.
                    Err(why) => tracing::warn!("could not read about a web page: {why}"),
                }
                this.reveal = false;
            })
            .ok();
        })
        .detach();
    }

    /// Puts the name of a web page in the text, in place of its address.
    pub(super) fn mention_web_page(
        &mut self,
        range: Range<Position>,
        url: &Arc<str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mention = Mention::Web {
            url: url.clone(),
            title: site(url).into(),
            icon: None,
        };
        self.insert_mention(range, mention, window, cx);
        let Some(host) = self.host.clone() else {
            return;
        };
        let read = host.read_web_page(url, cx);
        let url = url.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(read) = read.await else {
                return;
            };
            // An error here only means the editor is gone.
            this.update_in(cx, |this, window, cx| {
                this.name_web_mentions(&url, &read, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn name_web_mentions(
        &mut self,
        address: &Arc<str>,
        read: &Bookmark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(new) = read.title.clone() else {
            return;
        };
        let place = self
            .document
            .blocks()
            .iter()
            .enumerate()
            .find_map(|(block, content)| {
                content
                    .text()?
                    .runs()
                    .find_map(|(range, style)| match &style.mention {
                        Some(Mention::Web { url, title, .. })
                            if url == address && title.as_ref() == site(address) =>
                        {
                            let at = Position::new(block, range.start);
                            Some((at..Position::new(block, range.end), style.clone()))
                        }
                        _ => None,
                    })
            });
        let Some((range, style)) = place else {
            return;
        };
        let mention = Mention::Web {
            url: address.clone(),
            title: new,
            icon: read.icon.clone(),
        };
        let text = RichText::mention(mention, &style);
        // The user may be typing somewhere else, so the cursor stays there.
        self.edit(window, cx, |document, selection| {
            let mut edit = document.replace(&range, vec![text], selection, EditKind::Other)?;
            edit.selection = selection;
            Some(edit)
        });
        self.reveal = false;
    }

    fn web_buttons(&self, row: usize, url: &Arc<str>, cx: &Context<Self>) -> Option<Div> {
        let id = self.rows[row].id;
        let is_shown = self.hovered == Some(row) && !self.is_dragging();
        let open = url.clone();
        is_shown.then(|| {
            div()
                .flex()
                .child(
                    self.icon_button(
                        ("open-web", row),
                        "icons/external-link.svg",
                        "Open in the browser",
                        false,
                    )
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        if is_safe_link(&open) {
                            cx.open_url(&open);
                        }
                    })),
                )
                .when(self.can_edit(), |buttons| {
                    buttons.child(
                        self.icon_button(("web-more", row), "icons/ellipsis.svg", "More", false)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.focus(window, cx);
                                this.open_menu(MenuKind::Web(id), MenuPlace::Block(id), cx);
                            })),
                    )
                })
        })
    }

    fn empty_web(&self, icon: &'static str, label: &'static str) -> AnyElement {
        self.placeholder_box()
            .cursor_pointer()
            .child(self.icon(icon))
            .child(label)
            .into_any_element()
    }

    pub(super) fn render_bookmark(
        &self,
        row: usize,
        bookmark: &Bookmark,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = self.rows[row].id;
        if bookmark.url.is_empty() {
            return self.empty_web("icons/bookmark.svg", "Add a web bookmark");
        }
        let em = self.em();
        let is_loading = self.waiting.contains_key(&id);
        let title = bookmark
            .title
            .as_deref()
            .unwrap_or(&bookmark.url)
            .to_owned();
        let mut stored =
            |hash: &Option<tars_core::FileHash>| self.picture(hash.as_ref()?, window, cx)?.ok();
        let icon = stored(&bookmark.icon).map_or_else(
            || self.icon("icons/globe.svg").size(em).into_any_element(),
            |icon| img(icon).size(em).flex_none().into_any_element(),
        );
        let picture = stored(&bookmark.picture);
        let buttons = self.web_buttons(row, &bookmark.url, cx);
        div()
            .relative()
            .w_full()
            .h(em * 6.6)
            .flex()
            .overflow_hidden()
            .rounded(px(6.))
            .border_1()
            .border_color(self.style.border)
            .cursor_pointer()
            .hover(|card| card.bg(self.style.hover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .p(em * 0.75)
                    .flex()
                    .flex_col()
                    .gap(em * 0.2)
                    .text_size(em * 0.8)
                    .child(div().truncate().text_size(em * 0.92).child(title))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_hidden()
                            .text_color(self.style.muted)
                            .line_clamp(2)
                            .children(if is_loading {
                                Some(SharedString::from("Reading about this page…"))
                            } else {
                                bookmark.description.clone().map(SharedString::from)
                            }),
                    )
                    .child(
                        div().flex().items_center().gap(em * 0.4).child(icon).child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(SharedString::from(bookmark.url.clone())),
                        ),
                    ),
            )
            .children(picture.map(|picture| {
                img(picture)
                    .flex_none()
                    .w(gpui::relative(0.3))
                    .h_full()
                    .object_fit(ObjectFit::Cover)
            }))
            .children(buttons.map(|buttons| {
                buttons
                    .absolute()
                    .top(px(4.))
                    .right(px(4.))
                    .rounded(px(5.))
                    .bg(self.style.popover)
            }))
            .into_any_element()
    }

    pub(super) fn render_embed(
        &self,
        row: usize,
        embed: &Embed,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if embed.url.is_empty() {
            return self.empty_web("icons/globe.svg", "Add a web page");
        }
        let id = self.rows[row].id;
        let em = self.em();
        let page = self.web_pages.get(&id);
        let height = self.resized_embed(id).unwrap_or(embed.height);
        let scale = em / px(16.);
        let height = if matches!(page, Some(Ok(_))) {
            px(height as f32) * scale
        } else {
            em * 7.
        };
        let _ = window;
        let content = match page {
            Some(Ok(page)) => div()
                .size_full()
                .child(page.view.clone())
                .into_any_element(),
            Some(Err(why)) => div()
                .p(em * 0.75)
                .text_color(self.style.danger)
                .child(why.clone())
                .into_any_element(),
            None => {
                let url = embed.url.clone();
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(em * 0.4)
                    .bg(self.style.code_background)
                    .child(
                        div()
                            .max_w_full()
                            .px(em)
                            .truncate()
                            .child(site(&embed.url).to_owned()),
                    )
                    .child(
                        self.text_button(("load-web", row), "Load this page")
                            .border_1()
                            .border_color(self.style.border)
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.load_web_page(id, &url, window, cx);
                            })),
                    )
                    .into_any_element()
            }
        };
        let bar = (matches!(page, Some(Ok(_))) && self.can_edit()).then(|| {
            let area = div()
                .group("edge")
                .w_full()
                .h(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .child(edge_bar(self).h(px(4.)).w(px(48.)));
            let from = Resizing::Embed {
                height: embed.height,
                scale,
            };
            self.resizes(area, ("web-edge", row), id, from, cx)
        });
        div()
            .w_full()
            .text_size(em * 0.9)
            .child(
                div()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap(em * 0.4)
                    .child(self.icon("icons/globe.svg").size(em))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(self.style.muted)
                            .child(SharedString::from(
                                embed.title.as_ref().unwrap_or(&embed.url).clone(),
                            )),
                    )
                    .children(self.web_buttons(row, &embed.url, cx)),
            )
            .child(
                div()
                    .w_full()
                    .h(height)
                    .overflow_hidden()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(self.style.border)
                    .child(content),
            )
            .children(bar)
            .into_any_element()
    }

    fn load_web_page(
        &mut self,
        id: BlockId,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let page = host.show_web_page(url, window, cx);
        self.web_pages.insert(id, page);
        self.remeasure_block(id);
        cx.notify();
    }

    pub fn has_web_pages(&self) -> bool {
        !self.web_pages.is_empty()
    }

    /// Hides live web pages while something is drawn over the page. Windows
    /// always draws them on top.
    pub fn cover_web_pages(&mut self, covered: bool, cx: &mut Context<Self>) {
        if covered != self.is_covered {
            self.is_covered = covered;
            cx.notify();
        }
    }

    /// Call once a frame.
    pub(super) fn update_web_pages(&mut self, cx: &mut Context<Self>) {
        if self.web_pages.is_empty() {
            return;
        }
        let shown = !self.is_covered && self.menu.is_none() && !self.is_dragging();
        if self.web_shown == shown {
            return;
        }
        self.web_shown = shown;
        let pages: Vec<WebPage> = self
            .web_pages
            .values()
            .filter_map(|page| page.as_ref().ok().cloned())
            .collect();
        cx.defer(move |cx| {
            for page in pages {
                (page.show)(shown, cx);
            }
        });
    }

    pub(super) fn turn_web_into(
        &mut self,
        id: BlockId,
        embeds: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut address = None;
        self.edit(window, cx, |document, selection| {
            let block = document.index_of(id)?;
            address = match &document.blocks()[block].kind {
                BlockKind::Bookmark(bookmark) => Some(bookmark.url.clone()),
                BlockKind::Embed(embed) => Some(embed.url.clone()),
                _ => None,
            };
            let url = address.clone()?;
            document.change_kind(block, selection, |kind| {
                *kind = if embeds {
                    BlockKind::Embed(Box::new(Embed::new(url.clone())))
                } else {
                    BlockKind::Bookmark(Box::new(Bookmark {
                        url: url.clone(),
                        ..Bookmark::default()
                    }))
                };
            })
        });
        self.web_pages.remove(&id);
        if let Some(url) = address.filter(|url| !embeds && !url.is_empty()) {
            self.read_bookmark(id, &url, window, cx);
        }
    }

    /// What a click on a block without text does. Returns whether it did
    /// anything.
    pub(super) fn click_block(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let id = self.rows[row].id;
        match &self.block_of(row).kind {
            BlockKind::Media(_) => self.click_media(row, window, cx),
            BlockKind::Equation(source) => {
                let source = source.clone();
                self.ask(Ask::Equation(id), &source, id, cx);
            }
            BlockKind::Bookmark(bookmark) if bookmark.url.is_empty() => {
                self.ask(Ask::WebAddress(id), "", id, cx);
            }
            BlockKind::Bookmark(bookmark) => {
                if is_safe_link(&bookmark.url) {
                    cx.open_url(&bookmark.url);
                }
            }
            BlockKind::Embed(embed) if embed.url.is_empty() => {
                self.ask(Ask::WebAddress(id), "", id, cx);
            }
            _ => return false,
        }
        true
    }

    // Synced blocks

    /// Whether the border around synced blocks is shown: while the pointer or
    /// the cursor is in them.
    pub(super) fn shows_sync(&self, synced: usize) -> bool {
        let inside = |row: usize| {
            std::iter::successors(Some(row), |row| self.rows[*row].parent).any(|row| row == synced)
        };
        self.hovered
            .filter(|row| *row < self.rows.len())
            .is_some_and(inside)
            || self.focused_sync().is_some_and(|row| row == synced)
            || self.is_chosen(synced)
    }

    fn focused_sync(&self) -> Option<usize> {
        if !self.cursor_active {
            return None;
        }
        let block = self.document.synced_around(self.selection.head.block)?;
        self.row_of(block)
    }

    pub(super) fn render_synced(
        &self,
        row: usize,
        sync: SyncId,
        role: SyncRole,
        cx: &Context<Self>,
    ) -> AnyElement {
        if !self.shows_sync(row) || self.is_dragging() {
            return div().into_any_element();
        }
        let id = self.rows[row].id;
        let elsewhere = self
            .host
            .as_ref()
            .map_or(0, |host| host.synced_elsewhere(sync, cx));
        let here = self
            .document
            .synced()
            .filter(|(_, other, _)| *other == sync)
            .count()
            - 1;
        let label = match elsewhere + here {
            0 => "Synced block".to_owned(),
            1 => "Synced with 1 other place".to_owned(),
            count => format!("Synced with {count} other places"),
        };
        let bar = div()
            .absolute()
            .right_0()
            .bottom(px(0.))
            .h(px(26.))
            .px(px(4.))
            .flex()
            .items_center()
            .rounded(px(5.))
            .border_1()
            .border_color(self.style.synced)
            .bg(self.style.popover)
            .text_size(px(12.))
            .child(div().px(px(4.)).text_color(self.style.muted).child(label))
            .when(role == SyncRole::Original, |bar| {
                bar.child(
                    div()
                        .px(px(4.))
                        .text_size(px(10.))
                        .text_color(self.style.synced)
                        .child("ORIGINAL"),
                )
            })
            .child(
                self.icon_button(("sync-copy", row), "icons/copy.svg", "Copy and sync", false)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.copy_synced(id, window, cx);
                    })),
            )
            .when(self.can_edit(), |bar| {
                bar.child(
                    self.icon_button(("sync-more", row), "icons/ellipsis.svg", "More", false)
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.focus(window, cx);
                            this.open_menu(MenuKind::Synced(id), MenuPlace::Block(id), cx);
                        })),
                )
            });
        div().relative().h(px(0.)).child(bar).into_any_element()
    }

    /// Copies synced blocks, to show them in another place too.
    pub(crate) fn copy_synced(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(block) = self.document.index_of(id) {
            self.focus(window, cx);
            self.choose_blocks(&[block], cx);
            self.copy(&crate::actions::Copy, window, cx);
        }
    }

    pub(super) fn sync_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let blocks = self.targets();
        self.edit(window, cx, |document, selection| {
            document.make_synced(&blocks, SyncId::new(), selection)
        });
    }

    pub(crate) fn unsync(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let Some((block, (sync, role))) = self
            .document
            .index_of(id)
            .and_then(|block| Some((block, self.document.blocks()[block].synced()?)))
        else {
            return;
        };
        if role == SyncRole::Original && self.is_synced_elsewhere(block, cx) {
            cx.emit(EditorEvent::EndSync {
                block: id,
                sync,
                deletes: false,
            });
            return;
        }
        self.edit(window, cx, |document, selection| {
            document.unsync(block, selection)
        });
    }

    /// Whether other places show the synced blocks that start at `block`.
    pub(super) fn is_synced_elsewhere(&self, block: usize, cx: &App) -> bool {
        self.document.blocks()[block]
            .synced()
            .is_some_and(|(sync, _)| {
                let here = self
                    .document
                    .synced()
                    .filter(|(_, other, _)| *other == sync)
                    .count();
                let elsewhere = self
                    .host
                    .as_ref()
                    .map_or(0, |host| host.synced_elsewhere(sync, cx));
                here + elsewhere > 1
            })
    }

    /// Turns every place on this page that shows some synced blocks into
    /// ordinary blocks, or removes them. The owner does the same for other
    /// pages first.
    pub fn end_sync(
        &mut self,
        sync: SyncId,
        original: BlockId,
        deletes_original: bool,
        deletes_copies: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places: Vec<_> = self
            .document
            .synced()
            .filter(|(_, other, _)| *other == sync)
            .map(|(block, ..)| self.document.blocks()[block].id)
            .collect();
        for id in places {
            let deletes = if id == original {
                deletes_original
            } else {
                deletes_copies
            };
            self.edit(window, cx, |document, selection| {
                let block = document.index_of(id)?;
                if deletes {
                    document.delete_blocks(&[block], selection)
                } else {
                    document.unsync(block, selection)
                }
            });
        }
        self.chosen = None;
        cx.notify();
    }

    /// Puts a change of synced blocks from another page here too.
    pub fn update_synced(
        &mut self,
        sync: SyncId,
        content: &[tars_core::Block],
        cx: &mut Context<Self>,
    ) {
        let head = self.id_of(self.selection.head.block);
        if !self.document.update_synced(sync, content) {
            return;
        }
        self.update_rows();
        self.list.remeasure();
        self.forget_places();
        let block = head
            .and_then(|id| self.document.index_of(id))
            .unwrap_or(self.selection.head.block);
        let at = Position::new(block, self.selection.head.offset);
        self.selection = tars_core::Selection::cursor(self.document.nearest_text(at));
        self.marked = None;
        self.hovered = None;
        self.forget_missing_blocks();
        cx.notify();
    }

    fn id_of(&self, block: usize) -> Option<BlockId> {
        Some(self.document.blocks().get(block)?.id)
    }

    // Contents and breadcrumb

    /// The headings of the page, in order. Empty ones are left out.
    pub fn headings(&self) -> Vec<Heading> {
        self.document
            .blocks()
            .iter()
            .filter_map(|block| {
                let level = match block.text_kind()? {
                    TextKind::Heading(level) | TextKind::ToggleHeading { level, .. } => *level,
                    _ => return None,
                };
                let title = block.text()?.to_text();
                let title = title.trim();
                (!title.is_empty()).then(|| Heading {
                    id: block.id,
                    level,
                    title: title.replace('\n', " ").into(),
                })
            })
            .collect()
    }

    /// The heading of the text at the top of the window.
    pub fn heading_in_view(&self) -> Option<BlockId> {
        let top = self.list.logical_scroll_top().item_ix;
        self.rows
            .iter()
            .enumerate()
            .take_while(|(row, _)| self.item_of(*row) <= top)
            .filter(|(row, _)| {
                matches!(
                    self.kind_of(*row),
                    Some(TextKind::Heading(_) | TextKind::ToggleHeading { .. })
                )
            })
            .map(|(_, row)| row.id)
            .last()
    }

    /// Scrolls to a heading and puts the cursor there.
    pub fn go_to_heading(&mut self, id: BlockId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(block) = self.document.index_of(id) else {
            return;
        };
        self.open_around(block, cx);
        self.focus(window, cx);
        self.move_to((Position::new(block, 0), false), false, window, cx);
        if let Some(row) = self.row_of(block) {
            self.list.scroll_to(gpui::ListOffset {
                item_ix: self.item_of(row),
                offset_in_item: px(0.),
            });
        }
        self.reveal = false;
    }

    pub(super) fn render_contents(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let headings = self.headings();
        if headings.is_empty() {
            return self
                .placeholder_box()
                .child(self.icon("icons/list-tree.svg"))
                .child("Add headings to see a table of contents.")
                .into_any_element();
        }
        let em = self.em();
        let lines = headings.into_iter().enumerate().map(|(index, heading)| {
            let step = f32::from(heading.level.number() - 1);
            div()
                .id(("contents", row * 10_000 + index))
                .role(Role::Link)
                .aria_label(heading.title.clone())
                .pl(em * 1.5 * step + px(2.))
                .py(em * 0.15)
                .rounded(px(3.))
                .text_size(em * 0.92)
                .text_color(self.style.muted)
                .cursor_pointer()
                .hover(|line| line.bg(self.style.hover))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.go_to_heading(heading.id, window, cx);
                }))
                .child(
                    div()
                        .truncate()
                        .border_b_1()
                        .border_color(self.style.border)
                        .child(heading.title),
                )
        });
        div().w_full().children(lines).into_any_element()
    }

    pub(super) fn render_breadcrumb(&self, row: usize, cx: &Context<Self>) -> AnyElement {
        let em = self.em();
        let pages = self
            .host
            .as_ref()
            .map(|host| host.pages_around(cx))
            .unwrap_or_default();
        let count = pages.len();
        let parts = pages.into_iter().enumerate().map(|(index, page)| {
            let link = PageLink::page(page.page);
            let is_last = index + 1 == count;
            div()
                .flex()
                .items_center()
                .min_w_0()
                .child(
                    div()
                        .id(("breadcrumb", row * 1000 + index))
                        .role(Role::Link)
                        .aria_label(page.title.clone())
                        .flex()
                        .items_center()
                        .gap(em * 0.3)
                        .min_w_0()
                        .px(em * 0.25)
                        .rounded(px(3.))
                        .cursor_pointer()
                        .hover(|part| part.bg(self.style.hover))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |_, click: &ClickEvent, _, cx| {
                            Self::follow(link, click.modifiers(), cx);
                        }))
                        .child(self.render_page_icon(page.page, em, cx))
                        .child(div().truncate().child(SharedString::from(page.title))),
                )
                .when(!is_last, |part| {
                    part.child(div().text_color(self.style.muted).child("/"))
                })
        });
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .text_size(em * 0.92)
            .font_weight(FontWeight::NORMAL)
            .children(parts)
            .into_any_element()
    }

    pub(super) fn render_page_icon(&self, page: PageId, size: Pixels, cx: &App) -> AnyElement {
        let icon = self.host.as_ref().and_then(|host| host.icon(page, cx));
        let path = |hash: &_| self.host.as_ref()?.file_path(hash);
        render_page_icon(
            icon.as_ref(),
            size,
            self.style.muted,
            |color| self.style.text_tint(color),
            path,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_the_short_name_of_an_address() {
        assert_eq!(site("https://www.example.com/a/b?c"), "example.com");
        assert_eq!(site("http://localhost:3000"), "localhost:3000");
    }

    #[test]
    fn only_web_addresses_can_be_shown() {
        assert!(is_web_address("https://example.com"));
        assert!(!is_web_address("mailto:someone@example.com"));
        assert!(!is_web_address("file:///C:/secret"));
    }
}
