//! The window where formulas are written.

use std::{rc::Rc, sync::Arc, time::Duration};

use gpui::{
    App, ClickEvent, Context, Entity, SharedString, Subscription, Task, Window, div, prelude::*,
    px, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    v_flex,
};
use tars_core::PageId;
use tars_data::{Function, FunctionGroup, Kind, PropertyType};

use super::cell::type_icon;
use crate::{icons::symbol, library::Library};

/// Checking waits until the user stops typing for this long.
const PAUSE: Duration = Duration::from_millis(150);

/// Gets the formula as it is stored.
pub(crate) type FormulaDone = Rc<dyn Fn(Arc<str>, &mut Window, &mut App)>;

/// What a formula can use.
pub(crate) struct FormulaPlace {
    pub library: Entity<Library>,
    /// Whose rows it is about, if any.
    pub database: Option<PageId>,
    /// Variables of a button, with what they are.
    pub names: Vec<(Arc<str>, Kind)>,
}

enum Checked {
    Waiting,
    Good {
        stored: Arc<str>,
        kind: &'static str,
        /// For one of the rows.
        example: Option<String>,
    },
    Wrong(SharedString),
}

/// Something that can be put into the formula.
#[derive(Clone)]
enum Entry {
    Property(Arc<str>, PropertyType),
    Name(Arc<str>, &'static str),
    Function(Function),
}

impl Entry {
    fn name(&self) -> &str {
        match self {
            Self::Property(name, _) | Self::Name(name, _) => name,
            Self::Function(function) => function.name(),
        }
    }
}

struct FormulaEditor {
    place: FormulaPlace,
    source: Entity<TextareaState>,
    search: Entity<InputState>,
    checked: Checked,
    shown: Option<Entry>,
    check: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// Shows the window. `source` is a formula as it is stored.
pub(crate) fn open_formula(
    place: FormulaPlace,
    source: &str,
    done: FormulaDone,
    window: &mut Window,
    cx: &mut App,
) {
    let source = place.library.read(cx).shown_formula(source);
    let editor = cx.new(|cx| FormulaEditor::new(place, source, window, cx));
    let text = editor.read(cx).source.clone();
    window.open_dialog(cx, move |dialog, _, cx| {
        let stored = match &editor.read(cx).checked {
            Checked::Good { stored, .. } => Some(stored.clone()),
            Checked::Waiting | Checked::Wrong(_) => None,
        };
        let is_ready = stored.is_some();
        let done = done.clone();
        // Gives whether it could be saved.
        let save = Rc::new(move |window: &mut Window, cx: &mut App| {
            if let Some(stored) = &stored {
                done(stored.clone(), window, cx);
            }
            stored.is_some()
        });
        dialog
            .title("Formula")
            .w(px(720.))
            .on_ok({
                let save = save.clone();
                move |_, window, cx| save(window, cx)
            })
            .child(editor.clone())
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-formula")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save-formula")
                            .primary()
                            .label("Done")
                            .disabled(!is_ready)
                            .on_click(move |_, window, cx| {
                                if save(window, cx) {
                                    window.close_dialog(cx);
                                }
                            }),
                    ),
            )
    });
    text.update(cx, |text, cx| text.focus(window, cx));
}

impl FormulaEditor {
    fn new(
        place: FormulaPlace,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(database) = place.database {
            place
                .library
                .update(cx, |library, cx| library.load_rows(database, cx));
        }
        let source = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 10)
                .placeholder("Write a formula, such as 1 + 2")
                .default_value(source)
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = vec![
            cx.subscribe(&source, |this, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    this.check(cx);
                }
            }),
            cx.subscribe(&search, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut this = Self {
            place,
            source,
            search,
            checked: Checked::Waiting,
            shown: None,
            check: None,
            _subscriptions: subscriptions,
        };
        this.check(cx);
        this
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        self.checked = Checked::Waiting;
        cx.notify();
        self.check = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            // An error here means the window was closed.
            let Ok((source, names, database, tables)) = this.read_with(cx, |this, cx| {
                let library = this.place.library.read(cx);
                let database = this.place.database;
                (
                    this.source.read(cx).value(),
                    this.place.names.clone(),
                    // Formulas of a page can still use dates and text.
                    database.map(|page| library.source_of(page)),
                    library.tables_for(database),
                )
            }) else {
                return;
            };
            let checked = cx
                .background_spawn(async move {
                    let page = database.unwrap_or_else(PageId::new);
                    let world = tables.world();
                    let program = match world.read(&source, page, &names) {
                        Ok(program) => program,
                        Err(mistake) => return Checked::Wrong(mistake.message.into()),
                    };
                    let row = world
                        .first_row(page)
                        .filter(|_| names.is_empty() && database.is_some());
                    let can_try = row.is_some() || (database.is_none() && names.is_empty());
                    let example = can_try.then(|| match world.run(&program, row, Vec::new()) {
                        Ok(data) if data.is_empty() => "empty".into(),
                        Ok(data) => world.describe(&data),
                        Err(problem) => problem.to_string(),
                    });
                    Checked::Good {
                        stored: program.stored_source(&source),
                        kind: program.kind().label(),
                        example,
                    }
                })
                .await;
            // An error here means the window was closed.
            this.update(cx, |this, cx| {
                this.checked = checked;
                cx.notify();
            })
            .ok();
        }));
    }

    fn insert(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let (text, back) = match entry {
            Entry::Property(name, _) => {
                let name = name.replace('\\', "\\\\").replace('"', "\\\"");
                (format!("prop(\"{name}\")"), 0)
            }
            Entry::Name(name, _) => (name.to_string(), 0),
            // The cursor goes between the brackets.
            Entry::Function(function) => (format!("{}()", function.name()), 1),
        };
        self.shown = Some(entry.clone());
        self.source.update(cx, |source, cx| {
            source.insert(text, window, cx);
            if back > 0
                && let Some(cursor) = source.cursor().checked_sub(back)
            {
                source.set_selections(vec![(cursor..cursor, false)], cx);
            }
            source.focus(window, cx);
        });
        cx.notify();
    }

    fn entries(&self, cx: &Context<Self>) -> Vec<(&'static str, Vec<Entry>)> {
        let typed = self.search.read(cx).value().trim().to_lowercase();
        let library = self.place.library.read(cx);
        let schema = self
            .place
            .database
            .and_then(|database| library.schema(database));
        let properties = schema.into_iter().flat_map(|schema| schema.live());
        let properties = properties
            .filter(|property| property.kind.kind() != PropertyType::Button)
            .map(|property| Entry::Property(property.name.clone(), property.kind.kind()));
        let names = self.place.names.iter();
        let names = names.map(|(name, kind)| Entry::Name(name.clone(), kind.label()));
        let mut groups = vec![
            ("Properties", properties.collect::<Vec<_>>()),
            ("Variables", names.collect()),
        ];
        groups.extend(FunctionGroup::ALL.into_iter().map(|group| {
            let functions = Function::ALL.iter().copied();
            let functions = functions.filter(|function| function.group() == group);
            (group.label(), functions.map(Entry::Function).collect())
        }));
        for (_, entries) in &mut groups {
            entries.retain(|entry| entry.name().to_lowercase().contains(&typed));
        }
        groups.retain(|(_, entries)| !entries.is_empty());
        groups
    }

    fn about(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let area = v_flex().flex_1().min_w_0().p_3().gap_2();
        match &self.shown {
            None => area.child(div().text_color(muted).child(
                "Point at a name to see what it is for. Click it to put it into the formula.",
            )),
            Some(Entry::Property(name, kind)) => area
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(SharedString::from(name.clone())),
                )
                .child(format!("A property of this database: {}.", kind.label())),
            Some(Entry::Name(name, kind)) => area
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(SharedString::from(name.clone())),
                )
                .child(format!("A variable of this button: {kind}.")),
            Some(Entry::Function(function)) => {
                area.child(
                    div()
                        .font_family(mono.clone())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(function.signature()),
                )
                .child(function.about())
                .child(v_flex().gap_1().pt_1().children(
                    function.examples().iter().map(|(source, result)| {
                        div()
                            .px_2()
                            .py_1()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().muted)
                            .font_family(mono.clone())
                            .text_xs()
                            .child(format!("{source} = {result}"))
                    }),
                ))
            }
        }
    }
}

impl Render for FormulaEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, hover, border, danger) = (
            theme.muted_foreground,
            theme.accent,
            theme.border,
            theme.danger,
        );
        let mono = theme.mono_font_family.clone();
        let state = match &self.checked {
            Checked::Waiting => div().text_color(muted).child("…"),
            Checked::Good { kind, example, .. } => {
                let text = match example {
                    Some(example) => format!("= {example}"),
                    None => format!("This gives {kind}."),
                };
                div().text_color(muted).truncate().child(text)
            }
            Checked::Wrong(message) => div().text_color(danger).child(message.clone()),
        };
        let groups = self.entries(cx);
        let mut lines = Vec::new();
        for (label, entries) in groups {
            lines.push(
                div()
                    .px_2()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .text_color(muted)
                    .child(label)
                    .into_any_element(),
            );
            for entry in entries {
                let icon = match &entry {
                    Entry::Property(_, kind) => type_icon(*kind),
                    Entry::Name(..) => "variable",
                    Entry::Function(_) => "sigma",
                };
                let name = SharedString::from(entry.name().to_owned());
                let shown = entry.clone();
                lines.push(
                    h_flex()
                        .id(SharedString::from(format!("{label}-{name}")))
                        .debug_selector(|| format!("formula-{name}"))
                        .px_2()
                        .py_1()
                        .gap_1p5()
                        .rounded(cx.theme().radius)
                        .cursor_pointer()
                        .hover(move |line| line.bg(hover))
                        .child(symbol(icon, 0.85, muted))
                        .child(div().min_w_0().truncate().child(name))
                        .on_hover(cx.listener(move |this, is_over: &bool, _, cx| {
                            if *is_over {
                                this.shown = Some(shown.clone());
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.insert(&entry, window, cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        v_flex()
            .debug_selector(|| "formula".into())
            .gap_2()
            .text_sm()
            .child(
                div()
                    .font_family(mono)
                    .child(Textarea::new(&self.source).small()),
            )
            .child(div().px_1().min_h(rems(1.3)).child(state))
            .child(
                h_flex()
                    .items_start()
                    .h(rems(18.))
                    .border_t_1()
                    .border_color(border)
                    .child(
                        v_flex()
                            .flex_none()
                            .w(rems(15.))
                            .h_full()
                            .pt_2()
                            .border_r_1()
                            .border_color(border)
                            .child(div().pr_2().child(Input::new(&self.search).small()))
                            .child(
                                v_flex()
                                    .id("formula-names")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .children(lines),
                            ),
                    )
                    .child(
                        div()
                            .id("formula-about")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scroll()
                            .child(self.about(cx)),
                    ),
            )
    }
}
