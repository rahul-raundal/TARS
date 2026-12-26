//! A list of pages to choose from, with a search field.

use gpui::{
    Context, Entity, EventEmitter, SharedString, Subscription, Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::PageId;

use crate::{
    icons::{page_icon, symbol},
    library::{Library, databases::NewRow},
};

const MOST_SHOWN: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickFrom {
    /// The rows of a database. New ones can be made here.
    Rows(PageId),
    Pages,
}

pub(crate) enum PickEvent {
    Changed(Vec<PageId>),
    /// Enter was pressed without anything to choose.
    Done,
    Open(PageId),
}

pub(crate) struct PagePicker {
    library: Entity<Library>,
    from: PickFrom,
    /// A row can't lead to itself.
    without: Option<PageId>,
    chosen: Vec<PageId>,
    only_one: bool,
    can_create: bool,
    search: Entity<InputState>,
    found: Vec<PageId>,
    highlighted: usize,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PickEvent> for PagePicker {}

impl PagePicker {
    pub(crate) fn new(
        library: Entity<Library>,
        from: PickFrom,
        chosen: Vec<PageId>,
        only_one: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search for a page"));
        if let PickFrom::Rows(database) = from {
            library.update(cx, |library, cx| library.load_rows(database, cx));
        }
        let subscriptions = vec![
            cx.subscribe(&search, |this, _, event, cx| match event {
                InputEvent::Change => {
                    this.highlighted = 0;
                    this.find(cx);
                }
                InputEvent::PressEnter { .. } => this.pick_highlighted(cx),
                InputEvent::Focus | InputEvent::Blur => {}
            }),
            cx.observe(&library, |this, _, cx| this.find(cx)),
        ];
        let mut this = Self {
            library,
            from,
            without: None,
            chosen,
            only_one,
            can_create: matches!(from, PickFrom::Rows(_)),
            search,
            found: Vec::new(),
            highlighted: 0,
            _subscriptions: subscriptions,
        };
        this.find(cx);
        this
    }

    pub(crate) fn without(mut self, page: PageId, cx: &mut Context<Self>) -> Self {
        self.without = Some(page);
        self.find(cx);
        self
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.focus(window, cx));
    }

    fn typed(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let library = self.library.read(cx);
        let is_free =
            |page: &PageId| !self.chosen.contains(page) && self.without.as_ref() != Some(page);
        self.found = match self.from {
            PickFrom::Rows(database) => {
                let lower = typed.to_lowercase();
                let mut rows = library.rows(database);
                rows.retain(|row| is_free(&row.page) && row.title.to_lowercase().contains(&lower));
                rows.sort_by(|a, b| a.values.position.total_cmp(&b.values.position));
                rows.iter().take(MOST_SHOWN).map(|row| row.page).collect()
            }
            PickFrom::Pages => library
                .pages_titled(&typed, self.without, MOST_SHOWN)
                .into_iter()
                .map(|note| note.id)
                .filter(is_free)
                .collect(),
        };
        cx.notify();
    }

    /// Whether what was typed can become a new row.
    fn can_add(&self, cx: &Context<Self>) -> Option<(PageId, String)> {
        let PickFrom::Rows(database) = self.from else {
            return None;
        };
        let typed = self.typed(cx);
        (self.can_create && !typed.is_empty()).then_some((database, typed))
    }

    pub(crate) fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = self.found.len() + usize::from(self.can_add(cx).is_some());
        if count > 0 {
            self.highlighted = (self.highlighted + count).saturating_add_signed(by) % count;
            cx.notify();
        }
    }

    fn pick_highlighted(&mut self, cx: &mut Context<Self>) {
        if self.typed(cx).is_empty() && self.highlighted == 0 && !self.chosen.is_empty() {
            return cx.emit(PickEvent::Done);
        }
        match self.found.get(self.highlighted) {
            Some(page) => self.pick(*page, cx),
            None if self.can_add(cx).is_some() => self.create(cx),
            None => cx.emit(PickEvent::Done),
        }
    }

    fn pick(&mut self, page: PageId, cx: &mut Context<Self>) {
        if self.only_one {
            self.chosen.clear();
        }
        self.chosen.push(page);
        self.changed(cx);
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let Some((database, title)) = self.can_add(cx) else {
            return;
        };
        let row = self.library.update(cx, |library, cx| {
            let view = library.schema(database)?.views.first()?.id;
            let new = NewRow {
                title,
                ..NewRow::default()
            };
            library.add_row(database, view, new, cx)
        });
        if let Some(row) = row {
            self.pick(row, cx);
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.highlighted = 0;
        self.find(cx);
        cx.emit(PickEvent::Changed(self.chosen.clone()));
    }

    fn name(&self, page: PageId, cx: &Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let library = self.library.read(cx);
        let note = library.note(page);
        let title = note.map_or("Deleted page", |note| note.display_title());
        let title = SharedString::from(title.to_owned());
        let icon = note.and_then(|note| note.icon.as_ref());
        h_flex()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .child(page_icon(icon, 0.95, muted, library, cx))
            .child(div().min_w_0().truncate().child(title))
    }
}

impl Render for PagePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (hover, muted, radius) = (theme.accent, theme.muted_foreground, theme.radius);
        let line = move |id: SharedString, is_on: bool| {
            h_flex()
                .id(id)
                .px_1p5()
                .py_1()
                .gap_2()
                .rounded(radius)
                .cursor_pointer()
                .when(is_on, |line| line.bg(hover))
                .hover(move |line| line.bg(hover))
        };
        let can_open = matches!(self.from, PickFrom::Rows(_));
        let chosen: Vec<_> = self
            .chosen
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let page = *page;
                line(format!("chosen-{page}").into(), false)
                    .child(self.name(page, cx))
                    .child(
                        Button::new(("unlink", index))
                            .ghost()
                            .xsmall()
                            .icon(IconName::Minus)
                            .tooltip("Remove")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.chosen.retain(|one| *one != page);
                                this.changed(cx);
                            })),
                    )
                    .when(can_open, |line| {
                        line.on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(PickEvent::Open(page));
                        }))
                    })
            })
            .collect();
        let found: Vec<_> = self
            .found
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let page = *page;
                let title = self.library.read(cx).note(page);
                let title = title.map(|note| note.title.clone()).unwrap_or_default();
                line(format!("found-{page}").into(), index == self.highlighted)
                    .debug_selector(|| format!("pick-{title}"))
                    .child(self.name(page, cx))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick(page, cx)))
            })
            .collect();
        let is_empty = found.is_empty();
        let new = self.can_add(cx).map(|(_, title)| {
            line("create".into(), self.highlighted == self.found.len())
                .child(symbol("plus", 0.85, muted))
                .child(div().text_color(muted).child("Create"))
                .child(div().min_w_0().truncate().child(SharedString::from(title)))
                .on_click(cx.listener(|this, _, _, cx| this.create(cx)))
        });
        let hint = match (is_empty && new.is_none(), self.only_one, self.chosen.len()) {
            (true, _, 0) => "There is nothing to choose from",
            (true, _, _) => "There is nothing else to choose from",
            (false, true, 0) => "Choose a page",
            (false, true, _) => "Choose another page instead",
            (false, false, _) => "Choose one or more pages",
        };
        v_flex()
            .w_full()
            .gap_1()
            .children(chosen)
            .child(Input::new(&self.search).small())
            .child(
                div()
                    .px_1p5()
                    .pt_1()
                    .text_xs()
                    .text_color(muted)
                    .child(hint),
            )
            .child(
                v_flex()
                    .id("found")
                    .max_h(rems(16.))
                    .overflow_y_scroll()
                    .children(found)
                    .children(new),
            )
    }
}
