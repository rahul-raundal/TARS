//! A form that asks questions and adds a row with the answers.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, SharedString, Subscription, Window, div,
    prelude::*, px, rems, rgb,
};
use gpui_component::{
    ActiveTheme as _, Selectable as _, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    menu::PopupMenuItem,
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{Color, OptionId, PropertyId, ViewId};
use tars_data::{
    Answers, Condition, Form, Property, PropertyType, Question, Schema, ShowOptions, Value, View,
};

use super::{
    DatabaseView, Place, act,
    cell::choice_tag,
    checkbox,
    menus::icon,
    panels::{colors, row, select, title},
    type_icon,
};
use crate::{
    dates,
    drag::DragLabel,
    icons::symbol,
    library::databases::NewRow,
    theme::{self, Headed as _},
    value_box::{ValueBox, ValueChanged},
};

/// In rems.
const WIDTH: f32 = 40.;
const MOST_CHOSEN: u32 = 10;

/// A text that the user can type somewhere in a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Title,
    Description,
    Button,
    Thanks,
    ThanksText,
    Question(PropertyId),
    About(PropertyId),
}

impl Field {
    /// Its text in a form, to read or change it.
    fn of(self, form: &Form) -> Arc<str> {
        let question = |id| form.questions.iter().find(|one| one.property == id);
        match self {
            Self::Title => form.title.clone(),
            Self::Description => form.description.clone(),
            Self::Button => form.button.clone(),
            Self::Thanks => form.thanks.clone(),
            Self::ThanksText => form.thanks_text.clone(),
            Self::Question(id) => question(id)
                .and_then(|one| one.text.clone())
                .unwrap_or_default(),
            Self::About(id) => question(id)
                .map(|one| one.description.clone())
                .unwrap_or_default(),
        }
    }

    fn set(self, form: &mut Form, text: Arc<str>) {
        let mut questions = form.questions.iter_mut();
        match self {
            Self::Title => form.title = text,
            Self::Description => form.description = text,
            Self::Button => form.button = text,
            Self::Thanks => form.thanks = text,
            Self::ThanksText => form.thanks_text = text,
            Self::Question(id) => {
                if let Some(one) = questions.find(|one| one.property == id) {
                    one.text = Some(text).filter(|text| !text.trim().is_empty());
                }
            }
            Self::About(id) => {
                if let Some(one) = questions.find(|one| one.property == id) {
                    one.description = text;
                }
            }
        }
    }
}

/// Where an answer is given.
enum AnswerField {
    Line(Entity<InputState>),
    Long(Entity<TextareaState>),
    Value(Entity<ValueBox>),
}

enum Stage {
    /// The questions themselves are changed.
    Editing,
    Asking,
    Sent,
}

pub(super) struct FormState {
    view: ViewId,
    stage: Stage,
    fields: HashMap<Field, (Entity<InputState>, Subscription)>,
    /// Fields that were typed in and are not saved yet.
    typed: HashSet<Field>,
    answers: Answers,
    answer_fields: HashMap<PropertyId, (AnswerField, Subscription)>,
    /// What is wrong with the answers, after a try to send them.
    problems: BTreeMap<PropertyId, SharedString>,
}

/// A question on its way to another place.
#[derive(Clone)]
struct DraggedQuestion(PropertyId);

fn is_typed(kind: PropertyType) -> bool {
    kind.is_text() || kind == PropertyType::Number
}

/// Whether more than one thing can be the answer.
fn has_many(property: &Property) -> bool {
    match property.kind.kind() {
        PropertyType::MultiSelect | PropertyType::Files => true,
        PropertyType::Relation => property.kind.relation().is_some_and(|one| !one.one),
        PropertyType::Title
        | PropertyType::Text
        | PropertyType::Number
        | PropertyType::Select
        | PropertyType::Status
        | PropertyType::Date
        | PropertyType::Checkbox
        | PropertyType::Url
        | PropertyType::Email
        | PropertyType::Phone
        | PropertyType::CreatedTime
        | PropertyType::EditedTime
        | PropertyType::UniqueId
        | PropertyType::Rollup
        | PropertyType::Formula
        | PropertyType::Button
        | PropertyType::Place => false,
    }
}

impl DatabaseView {
    pub(super) fn change_form(&self, cx: &mut Context<Self>, change: impl FnOnce(&mut Form)) {
        self.change_view(cx, |view| change(&mut view.form));
    }

    fn change_question(
        &self,
        id: PropertyId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Question),
    ) {
        self.change_form(cx, |form| {
            if let Some(one) = form.questions.iter_mut().find(|one| one.property == id) {
                change(one);
            }
        });
    }

    /// Saves the texts of the form that were typed.
    pub(super) fn save_form(&mut self, cx: &mut Context<Self>) {
        let Some(state) = &mut self.form else {
            return;
        };
        let typed = std::mem::take(&mut state.typed).into_iter();
        let texts: Vec<(Field, Arc<str>)> = typed
            .filter_map(|field| {
                let (input, _) = state.fields.get(&field)?;
                Some((field, input.read(cx).value().as_str().into()))
            })
            .collect();
        if !texts.is_empty() {
            self.change_form(cx, |form| {
                for (field, text) in texts {
                    field.set(form, text);
                }
            });
        }
    }

    fn set_stage(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.save_form(cx);
        if let Some(state) = &mut self.form {
            state.stage = stage;
            state.problems.clear();
        }
        cx.notify();
    }

    /// An input for one of the texts, with what is stored in it.
    fn field_input(
        &mut self,
        field: Field,
        placeholder: &str,
        form: &Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<InputState>> {
        let state = self.form.as_mut()?;
        let stored = field.of(form);
        if let Some((input, _)) = state.fields.get(&field) {
            // It may have been undone, or changed in another window.
            if !state.typed.contains(&field) && *input.read(cx).value() != *stored {
                input.update(cx, |input, cx| {
                    input.set_value(stored.to_string(), window, cx)
                });
            }
            return Some(input.clone());
        }
        let placeholder = SharedString::from(placeholder.to_owned());
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(stored.to_string())
        });
        let changes = cx.subscribe_in(&input, window, move |this, _, event, _, cx| match event {
            InputEvent::Change => {
                if let Some(state) = &mut this.form {
                    state.typed.insert(field);
                }
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => this.save_form(cx),
            InputEvent::Focus => {}
        });
        state.fields.insert(field, (input.clone(), changes));
        Some(input)
    }

    pub(super) fn form(
        &mut self,
        schema: &Arc<Schema>,
        view: &View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.form.as_ref().is_none_or(|form| form.view != view.id) {
            self.form = Some(FormState {
                view: view.id,
                stage: Stage::Asking,
                fields: HashMap::new(),
                typed: HashSet::new(),
                answers: Answers::new(),
                answer_fields: HashMap::new(),
                problems: BTreeMap::new(),
            });
        }
        let can_edit = self.access(cx).views;
        let is_editing = can_edit
            && self
                .form
                .as_ref()
                .is_some_and(|form| matches!(form.stage, Stage::Editing));
        let is_sent = self
            .form
            .as_ref()
            .is_some_and(|form| matches!(form.stage, Stage::Sent));
        let content = if is_editing {
            self.edit_form(schema, &view.form, window, cx)
        } else if is_sent {
            Self::thanks(&view.form, cx)
        } else {
            self.ask(schema, &view.form, window, cx)
        };
        let is_page = self.place == Place::Page;
        let stage = |id: &'static str, label: &'static str, edits: bool| {
            Button::new(id)
                .ghost()
                .xsmall()
                .selected(edits == is_editing)
                .label(label)
                .debug_selector(move || id.into())
                .on_click(cx.listener(move |this, _, _, cx| {
                    let stage = if edits { Stage::Editing } else { Stage::Asking };
                    this.set_stage(stage, cx);
                }))
        };
        let tabs = can_edit.then(|| {
            h_flex()
                .gap_1()
                .justify_end()
                .child(stage("fill-form", "Fill in", false))
                .child(stage("edit-form", "Edit form", true))
        });
        div()
            .id("form")
            .debug_selector(|| "form".into())
            .w_full()
            .px(rems(self.margin()))
            .pb_4()
            .when(is_page, |area| area.flex_1().min_h_0().overflow_y_scroll())
            .child(
                v_flex()
                    .w_full()
                    .max_w(rems(WIDTH))
                    .mx_auto()
                    .gap_3()
                    .pt_2()
                    .children(tabs)
                    .child(content),
            )
            .into_any_element()
    }

    fn form_title(&self, form: &Form, cx: &Context<Self>) -> SharedString {
        if !form.title.trim().is_empty() {
            return form.title.clone().into();
        }
        let library = self.library.read(cx);
        let name = library.note(library.source_of(self.page));
        name.map_or_else(String::new, |note| note.display_title().to_owned())
            .into()
    }

    // Answering

    fn ask(
        &mut self,
        schema: &Arc<Schema>,
        form: &Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(answers) = self.form.as_ref().map(|state| state.answers.clone()) else {
            return div();
        };
        let muted = cx.theme().muted_foreground;
        let asked = form.asked(schema, &answers);
        let mut questions = Vec::with_capacity(asked.len());
        for (question, property) in asked {
            questions.push(self.ask_one(question, property, &answers, window, cx));
        }
        let is_empty = questions.is_empty();
        let can_send = self.access(cx).rows && !is_empty;
        let button = SharedString::from(if form.button.trim().is_empty() {
            "Submit".into()
        } else {
            form.button.clone()
        });
        v_flex()
            .gap_4()
            .child(
                div()
                    .text_xl()
                    .in_heading_font(cx)
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(self.form_title(form, cx)),
            )
            .when(!form.description.trim().is_empty(), |area| {
                let text = SharedString::from(form.description.clone());
                area.child(div().text_color(muted).child(text))
            })
            .children(questions)
            .when(is_empty, |area| {
                area.child(
                    div()
                        .text_color(muted)
                        .child("This form has no questions yet."),
                )
            })
            .child(h_flex().child(
                Self::color_button("submit", button, form.color, can_send, cx).on_click(
                    cx.listener(move |this, _, window, cx| {
                        if can_send {
                            this.submit(window, cx);
                        }
                    }),
                ),
            ))
    }

    fn color_button(
        id: &'static str,
        label: SharedString,
        color: Color,
        is_on: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        // The colours for text on white are dark enough for white text on them.
        let color = theme::tint(color, cx);
        let is_light = color.l > 0.6;
        div()
            .id(id)
            .debug_selector(move || id.into())
            .px_4()
            .py_1p5()
            .rounded(cx.theme().radius)
            .bg(color)
            .text_color(if is_light {
                rgb(0x11_11_11)
            } else {
                rgb(0xff_ff_ff)
            })
            .font_weight(gpui::FontWeight::MEDIUM)
            .map(|button| {
                if is_on {
                    button.cursor_pointer().hover(|button| button.opacity(0.9))
                } else {
                    button.opacity(0.5)
                }
            })
            .child(label)
    }

    fn ask_one(
        &mut self,
        question: &Question,
        property: &Property,
        answers: &Answers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = property.id;
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let text = question
            .text
            .clone()
            .unwrap_or_else(|| property.name.clone());
        let problem = self
            .form
            .as_ref()
            .and_then(|form| form.problems.get(&id))
            .cloned();
        let has_list = !property.kind.choices().is_empty() && question.options == ShowOptions::List;
        let answer = if has_list {
            self.option_list(question, property, answers.get(&id), cx)
        } else {
            self.answer_field(question, property, window, cx)
        };
        let limit = question.most.filter(|_| has_many(property));
        v_flex()
            .debug_selector(|| format!("ask-{}", property.name))
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(SharedString::from(text))
                    .when(question.required, |line| {
                        line.child(div().text_color(danger).child("*"))
                    }),
            )
            .when(!question.description.trim().is_empty(), |area| {
                let text = SharedString::from(question.description.clone());
                area.child(div().text_color(muted).child(text))
            })
            .children(limit.map(|most| {
                let text = SharedString::from(format!("Choose up to {most}"));
                div().text_xs().text_color(muted).child(text)
            }))
            .child(answer)
            .children(problem.map(|problem| {
                div()
                    .debug_selector(|| format!("problem-{}", property.name))
                    .text_xs()
                    .text_color(danger)
                    .child(problem)
            }))
    }

    fn set_answer(&mut self, id: PropertyId, answer: Option<Value>, cx: &mut Context<Self>) {
        if let Some(state) = &mut self.form {
            state.problems.remove(&id);
            match answer {
                Some(answer) => _ = state.answers.insert(id, answer),
                None => _ = state.answers.remove(&id),
            }
        }
        cx.notify();
    }

    fn type_answer(&mut self, id: PropertyId, text: &str, cx: &mut Context<Self>) {
        let schema = self.schema(cx);
        let property = schema.as_ref().and_then(|schema| schema.property(id));
        let answer = property
            .filter(|_| !text.trim().is_empty())
            .and_then(|property| property.parse(text, dates::today()));
        self.set_answer(id, answer, cx);
    }

    /// The options below each other, to tick one or some of them.
    fn option_list(
        &self,
        question: &Question,
        property: &Property,
        answer: Option<&Value>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = property.id;
        let theme = cx.theme();
        let (border, hover) = (theme.border, theme.accent);
        let is_status = property.kind.kind() == PropertyType::Status;
        let is_many = has_many(property);
        let chosen: Vec<OptionId> = match answer {
            Some(Value::Choice(one)) => vec![*one],
            Some(Value::Choices(many)) => many.clone(),
            _ => Vec::new(),
        };
        let is_full = question
            .most
            .is_some_and(|most| chosen.len() >= most as usize);
        let lines = property.kind.choices().iter().map(|choice| {
            let option = choice.id;
            let is_chosen = chosen.contains(&option);
            let is_off = is_many && is_full && !is_chosen;
            let next = chosen.clone();
            h_flex()
                .id(SharedString::from(option.to_string()))
                .debug_selector(|| format!("answer-{}", choice.name))
                .px_2()
                .py_1()
                .gap_2()
                .rounded(cx.theme().radius)
                .border_1()
                .border_color(if is_chosen { theme::link(cx) } else { border })
                .when(is_off, |line| line.opacity(0.5))
                .when(!is_off, |line| {
                    line.cursor_pointer().hover(move |line| line.bg(hover))
                })
                .child(if is_many {
                    checkbox(is_chosen, cx)
                } else {
                    div()
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme::link(cx))
                        .when(is_chosen, |dot| dot.border_4())
                })
                .child(choice_tag(choice, is_status, cx))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if is_off {
                        return;
                    }
                    let answer = if is_many {
                        let mut next = next.clone();
                        if is_chosen {
                            next.retain(|one| *one != option);
                        } else {
                            next.push(option);
                        }
                        (!next.is_empty()).then_some(Value::Choices(next))
                    } else {
                        (!is_chosen).then_some(Value::Choice(option))
                    };
                    this.set_answer(id, answer, cx);
                }))
        });
        let lines: Vec<_> = lines.collect();
        v_flex().gap_1().children(lines).into_any_element()
    }

    /// The field for any other answer.
    fn answer_field(
        &mut self,
        question: &Question,
        property: &Property,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = property.id;
        let kind = property.kind.kind();
        let is_long = question.long && kind == PropertyType::Text;
        let library = self.library.clone();
        let page = self.page;
        let Some(state) = &mut self.form else {
            return div().into_any_element();
        };
        let fits = match state.answer_fields.get(&id) {
            Some((AnswerField::Line(_), _)) => is_typed(kind) && !is_long,
            Some((AnswerField::Long(_), _)) => is_long,
            Some((AnswerField::Value(_), _)) => !is_typed(kind),
            None => false,
        };
        if !fits {
            let text = match state.answers.get(&id) {
                Some(answer) if is_typed(kind) => property.text(answer, dates::today()),
                Some(_) | None => String::new(),
            };
            let field = if is_long {
                let input = cx.new(|cx| {
                    TextareaState::new(window, cx)
                        .auto_grow(3, 12)
                        .default_value(text)
                });
                let changes = cx.subscribe(&input, move |this, input, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = input.read(cx).value();
                        this.type_answer(id, &text, cx);
                    }
                });
                (AnswerField::Long(input), changes)
            } else if is_typed(kind) {
                let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
                let changes =
                    cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
                        match event {
                            InputEvent::Change => {
                                let text = input.read(cx).value();
                                this.type_answer(id, &text, cx);
                            }
                            InputEvent::PressEnter { .. } => window.focus_next(cx),
                            InputEvent::Focus | InputEvent::Blur => {}
                        }
                    });
                (AnswerField::Line(input), changes)
            } else {
                let answer = state.answers.get(&id).cloned();
                let field = cx.new(|_| ValueBox::new(library, page, id, answer));
                let changes = cx.subscribe(&field, move |this, _, ValueChanged(answer), cx| {
                    this.set_answer(id, answer.clone(), cx);
                });
                (AnswerField::Value(field), changes)
            };
            state.answer_fields.insert(id, field);
        }
        let field = state.answer_fields.get(&id).map(|(field, _)| match field {
            AnswerField::Line(input) => Input::new(input).into_any_element(),
            AnswerField::Long(input) => Textarea::new(input).into_any_element(),
            AnswerField::Value(field) => field.clone().into_any_element(),
        });
        let name = property.name.clone();
        div()
            .debug_selector(|| format!("field-{name}"))
            .w_full()
            .children(field)
            .into_any_element()
    }

    /// Text that was typed but is not an answer, such as a word for a number.
    fn unread(&self, form: &Form, schema: &Schema, cx: &Context<Self>) -> Vec<PropertyId> {
        let Some(state) = &self.form else {
            return Vec::new();
        };
        let asked = form.asked(schema, &state.answers).into_iter();
        asked
            .map(|(_, property)| property.id)
            .filter(|id| !state.answers.contains_key(id))
            .filter(|id| match state.answer_fields.get(id) {
                Some((AnswerField::Line(input), _)) => !input.read(cx).value().trim().is_empty(),
                Some((AnswerField::Long(_) | AnswerField::Value(_), _)) | None => false,
            })
            .collect()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(form) = schema.view(self.view).map(|view| &view.form) else {
            return;
        };
        let unread = self.unread(form, &schema, cx);
        let Some(state) = &mut self.form else {
            return;
        };
        let problems = form.problems(&schema, &state.answers).into_iter();
        state.problems = problems
            .map(|(id, problem)| (id, SharedString::from(problem.to_string())))
            .chain(
                unread
                    .into_iter()
                    .map(|id| (id, "This can't be read".into())),
            )
            .collect();
        if !state.problems.is_empty() {
            return cx.notify();
        }
        let (title, cells) = form.row(&schema, &state.answers);
        let new = NewRow {
            title: title.to_string(),
            cells,
            ..NewRow::default()
        };
        if self.add_row(new, cx).is_some() {
            if let Some(state) = &mut self.form {
                state.answers.clear();
                state.answer_fields.clear();
                state.stage = Stage::Sent;
            }
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn thanks(form: &Form, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().muted_foreground;
        v_flex()
            .debug_selector(|| "thanks".into())
            .py_8()
            .gap_3()
            .items_center()
            .child(symbol("circle-check", 2.4, theme::tint(form.color, cx)))
            .child(
                div()
                    .text_xl()
                    .in_heading_font(cx)
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(SharedString::from(form.thanks.clone())),
            )
            .child(
                div()
                    .text_color(muted)
                    .child(SharedString::from(form.thanks_text.clone())),
            )
            .child(
                Button::new("ask-again")
                    .small()
                    .label("Fill in again")
                    .debug_selector(|| "ask-again".into())
                    .on_click(cx.listener(|this, _, _, cx| this.set_stage(Stage::Asking, cx))),
            )
    }

    // Editing

    fn edit_form(
        &mut self,
        schema: &Arc<Schema>,
        form: &Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = self.form_title(&Form::default(), cx);
        let head = self.field_input(Field::Title, &name, form, window, cx);
        let about = self.field_input(Field::Description, "Description", form, window, cx);
        let mut questions = Vec::with_capacity(form.questions.len());
        for (index, question) in form.questions.iter().enumerate() {
            if let Some(property) = schema.property(question.property) {
                questions
                    .push(self.edit_question(index, question, property, schema, form, window, cx));
            }
        }
        let button = self.field_input(Field::Button, "Submit", form, window, cx);
        let thanks = self.field_input(Field::Thanks, "Title", form, window, cx);
        let thanks_text = self.field_input(Field::ThanksText, "Text", form, window, cx);
        let border = cx.theme().border;
        let end = v_flex()
            .p_2()
            .gap_1()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(border)
            .child(title("Button", cx))
            .child(
                h_flex()
                    .gap_2()
                    .children(button.map(|input| div().flex_1().child(Input::new(&input).small())))
                    .child(select(
                        "form-color",
                        &form.color,
                        colors(),
                        cx,
                        |this: &mut Self, color, _, cx| {
                            this.change_form(cx, |form| form.color = color);
                        },
                    )),
            )
            .child(title("After it was sent", cx))
            .children(thanks.map(|input| Input::new(&input).small()))
            .children(thanks_text.map(|input| Input::new(&input).small()));
        v_flex()
            .gap_3()
            .children(head.map(|input| {
                Input::new(&input)
                    .appearance(false)
                    .text_xl()
                    .in_heading_font(cx)
                    .font_weight(gpui::FontWeight::BOLD)
            }))
            .children(about.map(|input| Input::new(&input).small()))
            .children(questions)
            .child(
                h_flex().child(
                    Button::new("add-question")
                        .small()
                        .icon(IconName::Plus)
                        .label("Add question")
                        .debug_selector(|| "add-question".into())
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            this.question_menu(event.position(), window, cx);
                        })),
                ),
            )
            .child(end)
    }

    /// Properties without a question, and kinds for new ones.
    fn question_menu(
        &mut self,
        place: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(schema) = self.schema(cx) else {
            return;
        };
        let Some(form) = schema.view(self.view).map(|view| &view.form) else {
            return;
        };
        let is_asked = |id| form.questions.iter().any(|one| one.property == id);
        let left: Vec<_> = schema
            .live()
            .filter(|property| Question::can_ask(property) && !is_asked(property.id))
            .map(|property| {
                let name = SharedString::from(property.name.clone());
                (property.id, name, type_icon(property.kind.kind()))
            })
            .collect();
        let can_add = self.access(cx).properties;
        let view = cx.weak_entity();
        self.open_menu(place, window, cx, move |menu, _, _| {
            let menu = if left.is_empty() {
                menu
            } else {
                menu.label("About a property")
            };
            let menu = left.into_iter().fold(menu, |menu, (id, name, symbol)| {
                menu.item(PopupMenuItem::new(name).icon(icon(symbol)).on_click(act(
                    &view,
                    move |this, _, cx| {
                        this.change_form(cx, |form| form.questions.push(Question::new(id)));
                    },
                )))
            });
            if !can_add {
                return menu;
            }
            let kinds = PropertyType::NEW.into_iter();
            let kinds = kinds.filter(|kind| {
                // These need more than a name before they can be asked for.
                !kind.is_automatic() && *kind != PropertyType::Relation
            });
            kinds
                .fold(menu.label("A new property"), |menu, kind| {
                    let item = PopupMenuItem::new(kind.label()).icon(icon(type_icon(kind)));
                    menu.item(item.on_click(act(&view, move |this, _, cx| {
                        let view = this.view;
                        this.change_schema(cx, |schema| {
                            let id = schema.add_property(kind);
                            if let Some(view) = schema.view_mut(view) {
                                view.form.questions.push(Question::new(id));
                            }
                        });
                    })))
                })
                .scrollable(true)
        });
    }

    #[expect(clippy::too_many_arguments, reason = "all of it is about one question")]
    fn edit_question(
        &mut self,
        index: usize,
        question: &Question,
        property: &Property,
        schema: &Schema,
        form: &Form,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = property.id;
        let text = self.field_input(Field::Question(id), &property.name, form, window, cx);
        let about = self.field_input(Field::About(id), "Description", form, window, cx);
        let kind = property.kind.kind();
        let theme = cx.theme();
        let (muted, border, radius) = (theme.muted_foreground, theme.border, theme.radius);
        let name = SharedString::from(property.name.clone());
        let label = name.clone();
        let on = |key: &'static str,
                  text: &'static str,
                  is_on: bool,
                  change: fn(&mut Question, bool)| {
            let selector = format!("{key}-{name}");
            row().child(text).child(
                div().debug_selector(move || selector).child(
                    Switch::new(key)
                        .small()
                        .checked(is_on)
                        .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                            let is_on = *is_on;
                            this.change_question(id, cx, |one| change(one, is_on));
                        })),
                ),
            )
        };
        let mut settings = vec![on(
            "required",
            "Required",
            question.required,
            |one, is_on| {
                one.required = is_on;
            },
        )];
        if kind == PropertyType::Text {
            settings.push(on("long", "Long answer", question.long, |one, is_on| {
                one.long = is_on;
            }));
        }
        if !property.kind.choices().is_empty() {
            let options = vec![
                ("List".into(), ShowOptions::List),
                ("Dropdown".into(), ShowOptions::Dropdown),
            ];
            settings.push(row().child("Show options as").child(select(
                "options",
                &question.options,
                options,
                cx,
                move |this: &mut Self, options, _, cx| {
                    this.change_question(id, cx, |one| one.options = options);
                },
            )));
        }
        if has_many(property) {
            let mut limits = vec![(SharedString::from("No limit"), None)];
            limits.extend((1..=MOST_CHOSEN).map(|most| (most.to_string().into(), Some(most))));
            settings.push(row().child("Most answers").child(select(
                "most",
                &question.most,
                limits,
                cx,
                move |this: &mut Self, most, _, cx| {
                    this.change_question(id, cx, |one| one.most = most);
                },
            )));
        }
        settings.extend(self.condition(index, question, schema, form, cx));
        v_flex()
            .id(SharedString::from(format!("question-{id}")))
            .debug_selector(|| format!("question-{label}"))
            .p_2()
            .gap_1()
            .rounded(radius)
            .border_1()
            .border_color(border)
            .child(
                h_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .id("grip")
                            .cursor_grab()
                            .child(symbol("grip-vertical", 0.9, muted))
                            .on_drag(DraggedQuestion(id), {
                                let label = label.clone();
                                move |_, _, _, cx| DragLabel::new(label.clone(), cx)
                            }),
                    )
                    .child(symbol(type_icon(kind), 0.95, muted))
                    .children(text.map(|input| div().flex_1().child(Input::new(&input).small())))
                    .child(
                        Button::new("remove-question")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Trash)
                            .debug_selector(|| format!("remove-{label}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_form(cx, |form| {
                                    form.questions.retain(|one| one.property != id);
                                });
                            })),
                    ),
            )
            .children(about.map(|input| Input::new(&input).small()))
            .children(settings)
            .drag_over::<DraggedQuestion>(|style, _, _, cx| style.bg(cx.theme().drop_target))
            .on_drop(cx.listener(move |this, dragged: &DraggedQuestion, _, cx| {
                let dragged = dragged.0;
                this.change_form(cx, |form| form.move_question(dragged, id));
            }))
            .into_any_element()
    }

    /// When a question is asked, if that depends on an earlier one.
    fn condition(
        &self,
        index: usize,
        question: &Question,
        schema: &Schema,
        form: &Form,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let id = question.property;
        let earlier = form.questions.iter().take(index);
        let earlier: Vec<_> = earlier
            .filter_map(|one| {
                let property = schema.property(one.property)?;
                let name = one.text.clone().unwrap_or_else(|| property.name.clone());
                Condition::can_use(property.kind.kind()).then_some((name.into(), property.id))
            })
            .collect();
        if earlier.is_empty() && question.when.is_none() {
            return Vec::new();
        }
        let mut choices: Vec<(SharedString, Option<PropertyId>)> = vec![("Always".into(), None)];
        choices.extend(earlier.into_iter().map(|(name, id)| (name, Some(id))));
        let on = question.when.as_ref().map(|when| when.question);
        let mut out = vec![row().child("Ask this only for").child(select(
            "when",
            &on,
            choices,
            cx,
            move |this: &mut Self, on, _, cx| {
                this.change_question(id, cx, |one| {
                    one.when = on.map(|question| Condition {
                        question,
                        any_of: Vec::new(),
                    });
                });
            },
        ))];
        let property = on.and_then(|on| schema.property(on));
        if let (Some(property), Some(when)) = (property, &question.when) {
            if property.kind.kind() == PropertyType::Checkbox {
                out.push(row().child("Asked if it is ticked"));
                return out;
            }
            let is_status = property.kind.kind() == PropertyType::Status;
            let tags: Vec<_> = property
                .kind
                .choices()
                .iter()
                .map(|choice| {
                    let option = choice.id;
                    let is_on = when.any_of.contains(&option);
                    div()
                        .id(SharedString::from(option.to_string()))
                        .debug_selector(|| format!("when-{}", choice.name))
                        .cursor_pointer()
                        .when(!is_on, |tag| tag.opacity(0.4))
                        .child(choice_tag(choice, is_status, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change_question(id, cx, |one| {
                                if let Some(when) = &mut one.when {
                                    if is_on {
                                        when.any_of.retain(|other| *other != option);
                                    } else {
                                        when.any_of.push(option);
                                    }
                                }
                            });
                        }))
                })
                .collect();
            out.push(h_flex().px_1().gap_1().flex_wrap().children(tags));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_of_a_form_can_be_changed() {
        let id = PropertyId::new();
        let mut form = Form {
            questions: vec![Question::new(id)],
            ..Form::default()
        };
        let fields = [
            Field::Title,
            Field::Description,
            Field::Button,
            Field::Thanks,
            Field::ThanksText,
            Field::Question(id),
            Field::About(id),
        ];
        for field in fields {
            field.set(&mut form, "Hello".into());
            assert_eq!(&*field.of(&form), "Hello", "{field:?}");
        }
        // Without a text of its own, a question shows the property's name.
        Field::Question(id).set(&mut form, " ".into());
        assert_eq!(form.questions[0].text, None);
    }
}
