//! A question of the agent's: a form the person fills in, looks over and sends.

use std::collections::{BTreeMap, BTreeSet};

use agent_client_protocol::v1::schema::{
    ElicitationContentValue, ElicitationPropertySchema, ElicitationSchema, MultiSelectItems,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::text;

#[derive(Debug)]
pub struct Form {
    fields: Vec<Field>,
    /// The field the keys go to; past the last one, the buttons.
    at: usize,
    problem: Option<String>,
}

#[derive(Debug)]
struct Field {
    name: String,
    label: String,
    required: bool,
    input: Input,
}

#[derive(Debug)]
enum Input {
    Text { value: String, holds: Holds },
    One { choices: Vec<Choice>, chosen: Option<usize> },
    Many { choices: Vec<Choice>, chosen: BTreeSet<usize>, at: usize, least: usize, most: usize },
}

#[derive(Debug)]
enum Holds {
    Text { least: usize, most: usize },
    Integer { least: i64, most: i64 },
    Number { least: f64, most: f64 },
}

#[derive(Debug)]
struct Choice {
    label: String,
    value: ElicitationContentValue,
}

pub type Content = BTreeMap<String, ElicitationContentValue>;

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
    /// None when it holds a field this client has no input for: it is not to be shown as another.
    pub fn new(schema: &ElicitationSchema) -> Option<Self> {
        let required = schema.required.as_deref().unwrap_or_default();
        let fields = schema.properties.iter().map(|(name, property)| {
            let (title, input) = Input::of(property)?;
            let label = text::line(title.unwrap_or(name));
            Some(Field { name: name.clone(), label, required: required.contains(name), input })
        });
        Some(Self { fields: fields.collect::<Option<_>>()?, at: 0, problem: None })
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn key(&mut self, key: KeyEvent) -> Outcome {
        let last = self.fields.len() + 1;
        match key.code {
            KeyCode::Up => self.at = self.at.saturating_sub(1),
            KeyCode::Down => self.at = (self.at + 1).min(last),
            KeyCode::Enter if self.at == last => return Outcome::Declined,
            KeyCode::Enter if self.at == self.fields.len() => match self.content() {
                Ok(content) => return Outcome::Sent(content),
                Err((at, problem)) => (self.at, self.problem) = (at, Some(problem)),
            },
            KeyCode::Enter => self.at += 1,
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
            let mark = if field.required { "*" } else { "" };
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
                None if field.required => return Err(wrong("needs an answer".to_owned())),
                None => {}
            }
        }
        Ok(content)
    }
}

impl Input {
    /// The input a property is filled in with, and its title. None when there is none for it.
    fn of(property: &ElicitationPropertySchema) -> Option<(Option<&str>, Self)> {
        let size = |size: Option<u32>, none: usize| size.map_or(none, |size| size as usize);
        Some(match property {
            ElicitationPropertySchema::String(schema) => {
                let titled = schema.one_of.iter().flatten().map(|option| Choice::text(&option.title, &option.value));
                let plain = schema.enum_values.iter().flatten().map(|value| Choice::text(value, value));
                let choices: Vec<Choice> = titled.chain(plain).collect();
                let input = if choices.is_empty() {
                    let holds =
                        Holds::Text { least: size(schema.min_length, 0), most: size(schema.max_length, usize::MAX) };
                    Self::Text { value: schema.default.clone().unwrap_or_default(), holds }
                } else {
                    let default = schema.default.clone().map(ElicitationContentValue::String);
                    Self::one(choices, default.as_ref())
                };
                (schema.title.as_deref(), input)
            }
            ElicitationPropertySchema::Integer(schema) => {
                let holds = Holds::Integer {
                    least: schema.minimum.unwrap_or(i64::MIN),
                    most: schema.maximum.unwrap_or(i64::MAX),
                };
                let value = schema.default.map(|value| value.to_string()).unwrap_or_default();
                (schema.title.as_deref(), Self::Text { value, holds })
            }
            ElicitationPropertySchema::Number(schema) => {
                let holds = Holds::Number {
                    least: schema.minimum.unwrap_or(f64::NEG_INFINITY),
                    most: schema.maximum.unwrap_or(f64::INFINITY),
                };
                let value = schema.default.map(|value| value.to_string()).unwrap_or_default();
                (schema.title.as_deref(), Self::Text { value, holds })
            }
            ElicitationPropertySchema::Boolean(schema) => {
                let choices = [("Yes", true), ("No", false)]
                    .map(|(label, value)| Choice { label: label.to_owned(), value: value.into() });
                let default = schema.default.map(ElicitationContentValue::Boolean);
                (schema.title.as_deref(), Self::one(choices.into(), default.as_ref()))
            }
            ElicitationPropertySchema::Array(schema) => {
                let choices: Vec<Choice> = match &schema.items {
                    MultiSelectItems::String(items) => {
                        items.values.iter().map(|value| Choice::text(value, value)).collect()
                    }
                    MultiSelectItems::Titled(items) => {
                        items.options.iter().map(|option| Choice::text(&option.title, &option.value)).collect()
                    }
                    _ => return None,
                };
                let default = schema.default.as_deref().unwrap_or_default();
                let chosen =
                    (0..choices.len()).filter(|at| default.iter().any(|value| choices[*at].is(value))).collect();
                let bound =
                    |bound: Option<u64>, none| bound.map_or(none, |bound| usize::try_from(bound).unwrap_or(none));
                let (least, most) = (bound(schema.min_items, 0), bound(schema.max_items, usize::MAX));
                (schema.title.as_deref(), Self::Many { choices, chosen, at: 0, least, most })
            }
            _ => return None,
        })
    }

    fn one(choices: Vec<Choice>, default: Option<&ElicitationContentValue>) -> Self {
        let chosen = choices.iter().position(|choice| Some(&choice.value) == default);
        Self::One { choices, chosen }
    }

    fn key(&mut self, key: KeyEvent) {
        match (self, key.code) {
            (Self::Text { value, .. }, KeyCode::Char(typed))
                if !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                value.push(typed);
            }
            (Self::Text { value, .. }, KeyCode::Backspace) => {
                value.pop();
            }
            (Self::One { choices, chosen }, KeyCode::Right | KeyCode::Char(' ')) => {
                *chosen = Some(chosen.map_or(0, |at| (at + 1) % choices.len()));
            }
            (Self::One { choices, chosen }, KeyCode::Left) => {
                *chosen = Some(chosen.map_or(choices.len(), |at| if at == 0 { choices.len() } else { at }) - 1);
            }
            (Self::One { chosen, .. }, KeyCode::Backspace) => *chosen = None,
            (Self::Many { choices, at, .. }, KeyCode::Right) => *at = (*at + 1).min(choices.len().saturating_sub(1)),
            (Self::Many { at, .. }, KeyCode::Left) => *at = at.saturating_sub(1),
            (Self::Many { choices, chosen, at, .. }, KeyCode::Char(' ')) if !choices.is_empty() => {
                if !chosen.remove(at) {
                    chosen.insert(*at);
                }
            }
            _ => {}
        }
    }

    /// What it holds, none when it was left empty.
    fn value(&self) -> Result<Option<ElicitationContentValue>, String> {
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
                    ElicitationContentValue::String(value) => Some(value.clone()),
                    _ => None,
                });
                Ok(Some(ElicitationContentValue::StringArray(values.collect())))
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
    fn read(&self, typed: &str) -> Result<ElicitationContentValue, String> {
        match self {
            Self::Text { least, most } => {
                within(typed.chars().count(), *least, *most, "characters")?;
                Ok(typed.into())
            }
            Self::Integer { least, most } => {
                let value: i64 = typed.trim().parse().map_err(|_| "needs a whole number".to_owned())?;
                within(value, *least, *most, "")?;
                Ok(value.into())
            }
            Self::Number { least, most } => {
                let value: Option<f64> = typed.trim().parse().ok().filter(|value: &f64| value.is_finite());
                let value = value.ok_or("needs a number")?;
                within(value, *least, *most, "")?;
                Ok(value.into())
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
    fn text(label: &str, value: &str) -> Self {
        Self { label: text::line(label), value: value.into() }
    }

    fn is(&self, value: &str) -> bool {
        matches!(&self.value, ElicitationContentValue::String(own) if own == value)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn form(properties: Value, required: Value) -> Option<Form> {
        let schema = json!({"type": "object", "properties": properties, "required": required});
        Form::new(&serde_json::from_value(schema).expect("a schema"))
    }

    fn press(form: &mut Form, keys: &[KeyCode]) -> Outcome {
        keys.iter().map(|key| form.key((*key).into())).last().expect("a key")
    }

    fn sent(outcome: Outcome) -> Value {
        match outcome {
            Outcome::Sent(content) => serde_json::to_value(content).unwrap(),
            other => panic!("{other:?}"),
        }
    }

    use KeyCode::{Backspace, Char, Down, Enter, Left, Right, Up};

    #[test]
    fn every_kind_of_field_is_filled_in_and_sent() {
        let mut form = form(
            json!({
                "a_text": {"type": "string", "title": "Name"},
                "b_one": {"type": "string", "enum": ["low", "high"]},
                "c_whole": {"type": "integer", "minimum": 1, "maximum": 9},
                "d_number": {"type": "number"},
                "e_bool": {"type": "boolean", "default": true},
                "f_many": {"type": "array", "items": {"type": "string", "enum": ["x", "y", "z"]}},
                "g_empty": {"type": "string"},
            }),
            json!(["a_text", "b_one"]),
        )
        .unwrap();
        press(&mut form, &[Char('I'), Char('o'), Char('x'), Backspace, Down]);
        press(&mut form, &[Right, Right, Down, Char('7'), Down, Char('.'), Char('5'), Down]);
        press(&mut form, &[Left, Left, Left, Down, Char(' '), Right, Right, Char(' '), Down, Down]);
        assert_eq!(form.rows()[0].text, "Name*: Io▏");
        assert_eq!(
            sent(press(&mut form, &[Enter])),
            json!({"a_text": "Io", "b_one": "high", "c_whole": 7, "d_number": 0.5, "e_bool": false, "f_many": ["x", "z"]})
        );
    }

    #[test]
    fn what_is_not_right_is_not_sent_and_can_be_mended() {
        let mut form = form(json!({"n": {"type": "integer", "maximum": 5}}), json!(["n"])).unwrap();
        for (keys, problem) in [
            (vec![], "n: needs an answer"),
            (vec![Char('x')], "n: needs a whole number"),
            (vec![Backspace, Char('8')], "n: needs at most 5"),
        ] {
            if !keys.is_empty() {
                press(&mut form, &keys);
            }
            assert_eq!(press(&mut form, &[Down, Enter]), Outcome::Editing);
            assert_eq!(form.problem(), Some(problem));
            assert!(form.rows()[0].is_current, "back at the field");
        }
        press(&mut form, &[Backspace, Char('3')]);
        assert_eq!(sent(press(&mut form, &[Down, Enter])), json!({"n": 3}));
    }

    #[test]
    fn it_can_be_declined() {
        let mut form = form(json!({"n": {"type": "string"}}), json!([])).unwrap();
        assert_eq!(press(&mut form, &[Down, Down, Down, Enter]), Outcome::Declined);
        press(&mut form, &[Up]);
        assert_eq!(sent(press(&mut form, &[Enter])), json!({}));
    }

    #[test]
    fn a_field_of_an_unknown_kind_is_not_shown_as_another() {
        assert!(form(json!({"n": {"type": "_colour"}}), json!([])).is_none());
    }
}
