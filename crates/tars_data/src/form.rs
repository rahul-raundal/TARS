//! Forms: questions whose answers become a new row.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};
use tars_core::{Color, OptionId, PropertyId};

use crate::{Property, PropertyType, Schema, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Form {
    /// The name of the database if it is empty.
    pub title: Arc<str>,
    pub description: Arc<str>,
    pub questions: Vec<Question>,
    pub button: Arc<str>,
    pub color: Color,
    /// What is shown after an answer was sent.
    pub thanks: Arc<str>,
    pub thanks_text: Arc<str>,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            title: "".into(),
            description: "".into(),
            questions: Vec::new(),
            button: "Submit".into(),
            color: Color::Blue,
            thanks: "Thank you!".into(),
            thanks_text: "Your answer was added.".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub property: PropertyId,
    /// The name of the property if there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<Arc<str>>,
    #[serde(default)]
    pub description: Arc<str>,
    #[serde(default)]
    pub required: bool,
    /// More than one line of text.
    #[serde(default)]
    pub long: bool,
    #[serde(default)]
    pub options: ShowOptions,
    /// The most options or pages that can be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    /// Only asked if an earlier answer fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowOptions {
    #[default]
    List,
    Dropdown,
}

/// An earlier question whose answer has to be one of some options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condition {
    pub question: PropertyId,
    /// For a checkbox, any means that it is ticked.
    pub any_of: Vec<OptionId>,
}

pub type Answers = BTreeMap<PropertyId, Value>;

/// Why an answer can't be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AnswerProblem {
    #[error("Please answer this question")]
    Missing,
    #[error("Choose at most {0}")]
    TooMany(u32),
}

impl Question {
    pub fn new(property: PropertyId) -> Self {
        Self {
            property,
            text: None,
            description: "".into(),
            required: false,
            long: false,
            options: ShowOptions::List,
            most: None,
            when: None,
        }
    }

    /// Whether a question can be about a property. Tars fills in some, and a
    /// relation is only asked for if it is set up.
    pub fn can_ask(property: &Property) -> bool {
        !property.kind.kind().is_automatic()
    }

    fn problem(&self, answer: Option<&Value>) -> Option<AnswerProblem> {
        let count = match answer {
            None => 0,
            Some(Value::Choices(ids)) => ids.len(),
            Some(Value::Pages(pages)) => pages.len(),
            Some(Value::Files(files)) => files.len(),
            Some(Value::Text(text)) => usize::from(!text.trim().is_empty()),
            Some(_) => 1,
        };
        if self.required && count == 0 {
            return Some(AnswerProblem::Missing);
        }
        let most = self.most.filter(|most| count > *most as usize)?;
        Some(AnswerProblem::TooMany(most))
    }
}

impl Condition {
    pub const fn can_use(kind: PropertyType) -> bool {
        matches!(
            kind,
            PropertyType::Select
                | PropertyType::MultiSelect
                | PropertyType::Status
                | PropertyType::Checkbox
        )
    }

    fn fits(&self, answers: &Answers) -> bool {
        match answers.get(&self.question) {
            Some(Value::Choice(id)) => self.any_of.contains(id),
            Some(Value::Choices(ids)) => ids.iter().any(|id| self.any_of.contains(id)),
            Some(Value::Checked) => true,
            _ => false,
        }
    }
}

impl Form {
    /// Puts a question where another one is, from whichever side.
    pub fn move_question(&mut self, id: PropertyId, target: PropertyId) {
        let place = |id| self.questions.iter().position(|one| one.property == id);
        if let (Some(from), Some(to)) = (place(id), place(target)) {
            let question = self.questions.remove(from);
            self.questions.insert(to, question);
        }
    }

    /// A question about every property that can be asked for.
    pub fn new(schema: &Schema) -> Self {
        let asked = schema.live().filter(|property| Question::can_ask(property));
        Self {
            questions: asked.map(|property| Question::new(property.id)).collect(),
            ..Self::default()
        }
    }

    /// The questions to ask after some answers. A question is not asked if the
    /// one it depends on is not, whatever was answered there before.
    pub fn asked<'a>(
        &'a self,
        schema: &'a Schema,
        answers: &Answers,
    ) -> Vec<(&'a Question, &'a Property)> {
        let mut asked: Vec<(&Question, &Property)> = Vec::new();
        for question in &self.questions {
            let Some(property) = schema.property(question.property) else {
                continue;
            };
            let is_wanted = question.when.as_ref().is_none_or(|when| {
                let is_asked = asked
                    .iter()
                    .any(|(other, _)| other.property == when.question);
                // A condition about a deleted question can't be met any more.
                let is_gone = !self
                    .questions
                    .iter()
                    .any(|other| other.property == when.question)
                    || schema.property(when.question).is_none();
                is_gone || (is_asked && when.fits(answers))
            });
            if is_wanted {
                asked.push((question, property));
            }
        }
        asked
    }

    /// The first question of each problem. Empty if the answers can be sent.
    pub fn problems(
        &self,
        schema: &Schema,
        answers: &Answers,
    ) -> BTreeMap<PropertyId, AnswerProblem> {
        self.asked(schema, answers)
            .into_iter()
            .filter_map(|(question, _)| {
                let answer = answers.get(&question.property);
                Some((question.property, question.problem(answer)?))
            })
            .collect()
    }

    /// The answers of questions that are asked. The title comes apart, as it
    /// belongs to the page.
    pub fn row(&self, schema: &Schema, answers: &Answers) -> (Arc<str>, Answers) {
        let mut title: Arc<str> = "".into();
        let mut cells = Answers::new();
        for (question, property) in self.asked(schema, answers) {
            let Some(answer) = answers.get(&question.property) else {
                continue;
            };
            match answer {
                Value::Text(text) if property.is_title() => title = text.trim().into(),
                answer => _ = cells.insert(property.id, answer.clone()),
            }
        }
        (title, cells)
    }
}
