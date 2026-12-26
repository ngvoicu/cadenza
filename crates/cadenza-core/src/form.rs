//! A question of the agent's: a form the person fills in, looks over and sends.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as Json;

use crate::key::Key;
use crate::text;

#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    fields: Vec<Field>,
    /// The field the keys go to; past the last one, the buttons.
    at: usize,
    problem: Option<String>,
}

/// Something that is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub label: String,
    /// What is said of it besides its label; empty when nothing is.
    pub detail: String,
    pub is_required: bool,
    pub input: Input,
}

/// What a field is filled in with.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Text { value: String, holds: Holds },
    One { choices: Vec<Choice>, chosen: Option<usize> },
    Many { choices: Vec<Choice>, chosen: BTreeSet<usize>, at: usize, least: usize, most: usize },
}

/// What a text has to be.
#[derive(Debug, Clone, PartialEq)]
pub enum Holds {
    Text { least: usize, most: usize },
    Integer { least: i64, most: i64 },
    Number { least: f64, most: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub label: String,
    /// What is said of it besides its label; empty when nothing is.
    pub detail: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i64),
    Number(f64),
    Boolean(bool),
    Many(Vec<String>),
}

impl Value {
    fn is(&self, answer: &Json) -> bool {
        match self {
            Self::Text(text) => answer.as_str() == Some(text),
            Self::Boolean(is_so) => answer.as_bool() == Some(*is_so),
            Self::Integer(number) => answer.as_i64() == Some(*number),
            Self::Number(number) => answer.as_f64() == Some(*number),
            Self::Many(_) => false,
        }
    }
}

/// What is filled in, by the names of the fields.
pub type Content = BTreeMap<String, Value>;

/// What a key came to.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Editing,
    Sent(Content),
    Declined,
}

/// One line of the form as it is shown.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub is_current: bool,
    /// What is said of it, each to be shown on a line of its own under it.
    pub details: Vec<String>,
}

const SEND: &str = "Send";
const DECLINE: &str = "Decline";

impl Form {
    pub fn new(fields: Vec<Field>) -> Self {
        Self { fields, at: 0, problem: None }
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// What `answers` come to when they are given all at once, by the names of the fields. A field
    /// that has none is left empty.
    pub fn filled(&self, answers: &serde_json::Map<String, Json>) -> Result<Content, String> {
        if let Some(name) = answers.keys().find(|name| self.fields.iter().all(|field| field.name != **name)) {
            return Err(format!("{name}: there is no such field"));
        }
        let mut form = self.clone();
        for field in &mut form.fields {
            field.input.put(answers.get(&field.name)).map_err(|problem| format!("{}: {problem}", field.name))?;
        }
        form.content().map_err(|(_, problem)| problem)
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn key(&mut self, key: Key) -> Outcome {
        let last = self.fields.len() + 1;
        match key {
            Key::Up => self.at = self.at.saturating_sub(1),
            Key::Down => self.at = (self.at + 1).min(last),
            Key::Confirm if self.at == last => return Outcome::Declined,
            Key::Confirm if self.at == self.fields.len() => match self.content() {
                Ok(content) => return Outcome::Sent(content),
                Err((at, problem)) => (self.at, self.problem) = (at, Some(problem)),
            },
            Key::Confirm => self.at += 1,
            _ => {
                if let Some(field) = self.fields.get_mut(self.at) {
                    self.problem = None;
                    field.input.key(key);
                }
            }
        }
        Outcome::Editing
    }

    pub fn paste(&mut self, pasted: &str) {
        if let Some(Field { input: Input::Text { value, .. }, .. }) = self.fields.get_mut(self.at) {
            value.push_str(&text::line(pasted));
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        let fields = self.fields.iter().enumerate().map(|(at, field)| {
            let mark = if field.is_required { "*" } else { "" };
            let mut details = Vec::new();
            details.extend((!field.detail.is_empty()).then(|| field.detail.clone()));
            // Those of the choices are needed to choose, and would fill the screen if every field had them.
            if at == self.at {
                details.extend(field.input.details_of_choices());
            }
            (format!("{}{mark}: {}", field.label, field.input.shown()), details)
        });
        let buttons = [SEND, DECLINE].map(|button| (format!("[ {button} ]"), Vec::new()));
        let rows = fields.chain(buttons).enumerate();
        rows.map(|(at, (text, details))| Row { text, is_current: at == self.at, details }).collect()
    }

    /// What is filled in, or the field that is not right and why.
    fn content(&self) -> Result<Content, (usize, String)> {
        let mut content = Content::new();
        for (at, field) in self.fields.iter().enumerate() {
            let wrong = |problem: String| (at, format!("{}: {problem}", field.label));
            match field.input.value().map_err(wrong)? {
                Some(value) => {
                    content.insert(field.name.clone(), value);
                }
                None if field.is_required => return Err(wrong("needs an answer".to_owned())),
                None => {}
            }
        }
        Ok(content)
    }
}

impl Field {
    pub fn new(name: &str, label: &str, is_required: bool, input: Input) -> Self {
        Self { name: name.to_owned(), label: text::line(label), detail: String::new(), is_required, input }
    }

    /// It with `detail` said of it besides its label.
    pub fn detailed(mut self, detail: &str) -> Self {
        self.detail = text::line(detail);
        self
    }
}

impl Input {
    pub fn text(default: Option<String>, holds: Holds) -> Self {
        Self::Text { value: default.unwrap_or_default(), holds }
    }

    pub fn one(choices: Vec<Choice>, default: Option<&Value>) -> Self {
        let chosen = choices.iter().position(|choice| Some(&choice.value) == default);
        Self::One { choices, chosen }
    }

    pub fn yes_or_no(default: Option<bool>) -> Self {
        let choices = [("Yes", true), ("No", false)].map(|(label, value)| Choice::new(label, Value::Boolean(value)));
        Self::one(choices.into(), default.map(Value::Boolean).as_ref())
    }

    /// Between `least` and `most` of `choices`.
    pub fn many(choices: Vec<Choice>, default: &[String], least: usize, most: usize) -> Self {
        let is_default = |choice: &Choice| matches!(&choice.value, Value::Text(value) if default.contains(value));
        let chosen = (0..choices.len()).filter(|at| is_default(&choices[*at])).collect();
        Self::Many { choices, chosen, at: 0, least, most }
    }

    fn key(&mut self, key: Key) {
        match (self, key) {
            (Self::Text { value, .. }, Key::Typed(typed)) => value.push(typed),
            (Self::Text { value, .. }, Key::Erase) => {
                value.pop();
            }
            (Self::One { choices, chosen }, Key::Right | Key::Typed(' ')) => {
                *chosen = Some(chosen.map_or(0, |at| (at + 1) % choices.len()));
            }
            (Self::One { choices, chosen }, Key::Left) => {
                *chosen = Some(chosen.map_or(choices.len(), |at| if at == 0 { choices.len() } else { at }) - 1);
            }
            (Self::One { chosen, .. }, Key::Erase) => *chosen = None,
            (Self::Many { choices, at, .. }, Key::Right) => *at = (*at + 1).min(choices.len().saturating_sub(1)),
            (Self::Many { at, .. }, Key::Left) => *at = at.saturating_sub(1),
            (Self::Many { choices, chosen, at, .. }, Key::Typed(' ')) if !choices.is_empty() => {
                if !chosen.remove(at) {
                    chosen.insert(*at);
                }
            }
            _ => {}
        }
    }

    /// Has it hold `answer` and nothing else.
    fn put(&mut self, answer: Option<&Json>) -> Result<(), &'static str> {
        const NOT_ONE: &str = "that is none of the choices";
        let place = |choices: &[Choice], answer: &Json| choices.iter().position(|choice| choice.value.is(answer));
        match self {
            Self::Text { value, .. } => {
                *value = match answer {
                    None => String::new(),
                    Some(Json::String(text)) => text.clone(),
                    Some(Json::Number(number)) => number.to_string(),
                    Some(_) => return Err("needs a text or a number"),
                }
            }
            Self::One { choices, chosen } => {
                *chosen = answer.map(|answer| place(choices, answer).ok_or(NOT_ONE)).transpose()?;
            }
            Self::Many { choices, chosen, .. } => {
                let answers = answer.map_or(Some(&[][..]), |answer| answer.as_array().map(Vec::as_slice));
                let answers = answers.ok_or("needs a list")?.iter();
                *chosen = answers.map(|answer| place(choices, answer).ok_or(NOT_ONE)).collect::<Result<_, _>>()?;
            }
        }
        Ok(())
    }

    /// What it holds, none when it was left empty.
    fn value(&self) -> Result<Option<Value>, String> {
        match self {
            Self::Text { value, .. } if value.is_empty() => Ok(None),
            Self::Text { value, holds } => holds.read(value).map(Some),
            Self::One { choices, chosen } => Ok(chosen.map(|at| choices[at].value.clone())),
            Self::Many { choices, chosen, least, most, .. } => {
                let count = chosen.len();
                if count == 0 && *least == 0 {
                    return Ok(None);
                }
                within(count, *least, *most, "choices")?;
                let values = chosen.iter().filter_map(|at| match &choices[*at].value {
                    Value::Text(value) => Some(value.clone()),
                    _ => None,
                });
                Ok(Some(Value::Many(values.collect())))
            }
        }
    }

    /// What is said of each choice that something is said of.
    fn details_of_choices(&self) -> Vec<String> {
        let (Self::One { choices, .. } | Self::Many { choices, .. }) = self else { return Vec::new() };
        let told = choices.iter().filter(|choice| !choice.detail.is_empty());
        told.map(|choice| format!("{}: {}", choice.label, choice.detail)).collect()
    }

    fn shown(&self) -> String {
        match self {
            Self::Text { value, .. } => format!("{value}▏"),
            Self::One { choices, chosen } => {
                let mark = |at: usize| if Some(at) == *chosen { "●" } else { "○" };
                shown(choices.iter().enumerate().map(|(at, choice)| format!("{} {}", mark(at), choice.label)))
            }
            Self::Many { choices, chosen, at: cursor, .. } => {
                let mark = |at: usize| if chosen.contains(&at) { "■" } else { "□" };
                let here = |at: usize| if at == *cursor { "›" } else { "" };
                shown(
                    choices.iter().enumerate().map(|(at, choice)| format!("{}{} {}", here(at), mark(at), choice.label)),
                )
            }
        }
    }
}

fn shown(choices: impl Iterator<Item = String>) -> String {
    choices.collect::<Vec<_>>().join("  ")
}

impl Holds {
    fn read(&self, typed: &str) -> Result<Value, String> {
        match self {
            Self::Text { least, most } => {
                within(typed.chars().count(), *least, *most, "characters")?;
                Ok(Value::Text(typed.to_owned()))
            }
            Self::Integer { least, most } => {
                let value: i64 = typed.trim().parse().map_err(|_| "needs a whole number".to_owned())?;
                within(value, *least, *most, "")?;
                Ok(Value::Integer(value))
            }
            Self::Number { least, most } => {
                let value: Option<f64> = typed.trim().parse().ok().filter(|value: &f64| value.is_finite());
                let value = value.ok_or("needs a number")?;
                within(value, *least, *most, "")?;
                Ok(Value::Number(value))
            }
        }
    }
}

fn within<T: PartialOrd + std::fmt::Display>(value: T, least: T, most: T, of: &str) -> Result<(), String> {
    if value < least {
        Err(format!("needs at least {least} {of}").trim_end().to_owned())
    } else if value > most {
        Err(format!("needs at most {most} {of}").trim_end().to_owned())
    } else {
        Ok(())
    }
}

impl Choice {
    pub fn new(label: &str, value: Value) -> Self {
        Self { label: text::line(label), detail: String::new(), value }
    }

    /// It with `detail` said of it besides its label.
    pub fn detailed(mut self, detail: &str) -> Self {
        self.detail = text::line(detail);
        self
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn whole(least: i64, most: i64) -> Input {
        Input::text(None, Holds::Integer { least, most })
    }

    fn press(form: &mut Form, keys: &[Key]) -> Outcome {
        keys.iter().map(|key| form.key(*key)).last().expect("a key")
    }

    use Key::{Confirm, Down, Erase, Typed, Up};

    #[test]
    fn what_is_not_right_is_not_sent_and_can_be_mended() {
        let mut form = Form::new(vec![Field::new("n", "How many\n", true, whole(i64::MIN, 5))]);
        for (keys, problem) in [
            (vec![], "How many: needs an answer"),
            (vec![Typed('x')], "How many: needs a whole number"),
            (vec![Erase, Typed('8')], "How many: needs at most 5"),
        ] {
            if !keys.is_empty() {
                press(&mut form, &keys);
            }
            assert_eq!(press(&mut form, &[Down, Confirm]), Outcome::Editing);
            assert_eq!(form.problem(), Some(problem));
            assert!(form.rows()[0].is_current, "back at the field");
        }
        press(&mut form, &[Erase, Typed('3')]);
        let sent = Outcome::Sent([("n".to_owned(), Value::Integer(3))].into());
        assert_eq!(press(&mut form, &[Down, Confirm]), sent);
    }

    #[test]
    fn it_is_filled_in_all_at_once_by_the_same_rules() {
        let choice = |name: &str| Choice::new(name, Value::Text(name.to_owned()));
        let form = Form::new(vec![
            Field::new("n", "How many", true, whole(1, 5)),
            Field::new("push", "Push", false, Input::yes_or_no(Some(true))),
            Field::new("to", "To", false, Input::many(vec![choice("a"), choice("b")], &[], 0, 1)),
        ]);
        let filled = |answers: Json| form.filled(answers.as_object().expect("an object"));
        let expected = [
            ("n".to_owned(), Value::Integer(3)),
            ("push".to_owned(), Value::Boolean(false)),
            ("to".to_owned(), Value::Many(vec!["b".to_owned()])),
        ];
        assert_eq!(filled(json!({"n": 3, "push": false, "to": ["b"]})), Ok(expected.into()));
        assert_eq!(filled(json!({"n": "3"})), Ok([("n".to_owned(), Value::Integer(3))].into()), "no default is taken");
        for (answers, problem) in [
            (json!({}), "How many: needs an answer"),
            (json!({"n": 8}), "How many: needs at most 5"),
            (json!({"n": true}), "n: needs a text or a number"),
            (json!({"n": 1, "push": "yes"}), "push: that is none of the choices"),
            (json!({"n": 1, "to": ["a", "b"]}), "To: needs at most 1 choices"),
            (json!({"n": 1, "to": "a"}), "to: needs a list"),
            (json!({"n": 1, "x": 1}), "x: there is no such field"),
        ] {
            assert_eq!(filled(answers), Err(problem.to_owned()));
        }
    }

    #[test]
    fn it_can_be_declined() {
        let mut form = Form::new(vec![Field::new("n", "n", false, whole(0, 1))]);
        assert_eq!(press(&mut form, &[Down, Down, Down, Confirm]), Outcome::Declined);
        press(&mut form, &[Up]);
        assert_eq!(press(&mut form, &[Confirm]), Outcome::Sent(Content::new()));
    }
}
