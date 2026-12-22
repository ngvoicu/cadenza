//! A question of the agent's: a form the person fills in, looks over and sends.

use std::collections::{BTreeMap, BTreeSet};

use crate::key::Key;
use crate::text;

#[derive(Debug)]
pub struct Form {
    fields: Vec<Field>,
    /// The field the keys go to; past the last one, the buttons.
    at: usize,
    problem: Option<String>,
}

/// Something that is asked for.
#[derive(Debug)]
pub struct Field {
    name: String,
    label: String,
    is_required: bool,
    input: Input,
}

/// What a field is filled in with.
#[derive(Debug)]
pub enum Input {
    Text { value: String, holds: Holds },
    One { choices: Vec<Choice>, chosen: Option<usize> },
    Many { choices: Vec<Choice>, chosen: BTreeSet<usize>, at: usize, least: usize, most: usize },
}

/// What a text has to be.
#[derive(Debug)]
pub enum Holds {
    Text { least: usize, most: usize },
    Integer { least: i64, most: i64 },
    Number { least: f64, most: f64 },
}

#[derive(Debug)]
pub struct Choice {
    label: String,
    value: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Integer(i64),
    Number(f64),
    Boolean(bool),
    Many(Vec<String>),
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
}

const SEND: &str = "Send";
const DECLINE: &str = "Decline";

impl Form {
    pub fn new(fields: Vec<Field>) -> Self {
        Self { fields, at: 0, problem: None }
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
        let fields = self.fields.iter().map(|field| {
            let mark = if field.is_required { "*" } else { "" };
            format!("{}{mark}: {}", field.label, field.input.shown())
        });
        let rows = fields.chain([SEND, DECLINE].map(|button| format!("[ {button} ]")));
        rows.enumerate().map(|(at, text)| Row { text, is_current: at == self.at }).collect()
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
        Self { name: name.to_owned(), label: text::line(label), is_required, input }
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
        Self { label: text::line(label), value }
    }
}

#[cfg(test)]
mod tests {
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
    fn it_can_be_declined() {
        let mut form = Form::new(vec![Field::new("n", "n", false, whole(0, 1))]);
        assert_eq!(press(&mut form, &[Down, Down, Down, Confirm]), Outcome::Declined);
        press(&mut form, &[Up]);
        assert_eq!(press(&mut form, &[Confirm]), Outcome::Sent(Content::new()));
    }
}
