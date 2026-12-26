//! Questions asked through `_x.ai/ask_user_question`, as Grok does instead of ACP elicitation.
//!
//! Each question has choices (one or several) and takes the person's own words too. The response gives the
//! answers by the text of the question, or says `cancelled` when it was declined or stopped.

use std::collections::{BTreeMap, HashSet};

use agent_client_protocol::v1::schema::SessionId;
use agent_client_protocol::{Error, JsonRpcMessage, JsonRpcRequest, JsonRpcResponse, Result, UntypedMessage};
use cadenza_core::form::{self, Field, Form, Holds, Input};
use serde::{Deserialize, Serialize};

pub const METHOD: &str = "_x.ai/ask_user_question";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub session_id: SessionId,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    questions: Vec<Question>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Question {
    question: String,
    options: Vec<Choice>,
    #[serde(default)]
    multi_select: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Choice {
    label: String,
    #[serde(default)]
    description: Option<String>,
}

/// The names of a question's two fields: its choices, and the person's own words. Claude's adapter has the same.
fn names(at: usize) -> [String; 2] {
    [format!("question_{at}"), format!("question_{at}_custom")]
}

impl Request {
    /// Whether each question can be answered, and it is certain which one an answer is for.
    fn is_clear(&self) -> bool {
        let are_distinct = |texts: Vec<&String>| {
            !texts.is_empty()
                && texts.iter().all(|text| !text.trim().is_empty())
                && texts.iter().collect::<HashSet<_>>().len() == texts.len()
        };
        are_distinct(self.questions.iter().map(|it| &it.question).collect())
            && self.questions.iter().all(|it| are_distinct(it.options.iter().map(|option| &option.label).collect()))
    }

    /// The message, the form, and the questions in the order they were asked.
    pub fn into_form(self) -> (String, Form, Vec<String>) {
        let questions: Vec<String> = self.questions.iter().map(|it| it.question.clone()).collect();
        let message = match questions.as_slice() {
            [only] => only.clone(),
            _ => "Please answer the following questions.".to_owned(),
        };
        let fields = self.questions.into_iter().enumerate().flat_map(|(at, asked)| {
            let choice = |it: Choice| {
                let detail = it.description.unwrap_or_default();
                form::Choice::new(&it.label, form::Value::Text(it.label.clone())).detailed(&detail)
            };
            let choices = asked.options.into_iter().map(choice).collect();
            let input =
                if asked.multi_select { Input::many(choices, &[], 0, usize::MAX) } else { Input::one(choices, None) };
            let own_words = Input::text(None, Holds::Text { least: 0, most: usize::MAX });
            let [picked, custom] = names(at);
            [Field::new(&picked, &asked.question, false, input), Field::new(&custom, "Other", false, own_words)]
        });
        (message, Form::new(fields.collect()), questions)
    }
}

impl JsonRpcMessage for Request {
    fn matches_method(method: &str) -> bool {
        method == METHOD
    }

    fn method(&self) -> &str {
        METHOD
    }

    fn to_untyped_message(&self) -> Result<UntypedMessage> {
        UntypedMessage::new(METHOD, self)
    }

    fn parse_message(method: &str, params: &serde_json::Value) -> Result<Self> {
        if method != METHOD {
            return Err(Error::method_not_found());
        }
        let request: Self =
            serde_json::from_value(params.clone()).map_err(|error| Error::invalid_params().data(error.to_string()))?;
        if request.is_clear() {
            Ok(request)
        } else {
            Err(Error::invalid_params().data("a question without distinct answers"))
        }
    }
}

impl JsonRpcRequest for Request {
    type Response = Response;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
pub enum Response {
    Accepted { answers: BTreeMap<String, Vec<String>> },
    Cancelled,
}

impl Response {
    /// What came back from the form for `questions`. Both declining (`Some(None)`) and dismissing (`None`) cancel.
    /// A question that was left empty is not in the answers.
    pub fn new(questions: Vec<String>, answer: Option<Option<form::Content>>) -> Self {
        let Some(Some(mut content)) = answer else { return Self::Cancelled };
        let answers = questions.into_iter().enumerate().filter_map(|(at, question)| {
            let said = names(at).into_iter().filter_map(|name| content.remove(&name));
            let said: Vec<String> = said
                .flat_map(|value| match value {
                    form::Value::Text(text) => vec![text],
                    form::Value::Many(texts) => texts,
                    _ => Vec::new(),
                })
                .collect();
            (!said.is_empty()).then_some((question, said))
        });
        Self::Accepted { answers: answers.collect() }
    }
}

impl JsonRpcResponse for Response {
    fn into_json(self, _method: &str) -> Result<serde_json::Value> {
        serde_json::to_value(self).map_err(|error| Error::internal_error().data(error.to_string()))
    }

    fn from_json(_method: &str, value: serde_json::Value) -> Result<Self> {
        serde_json::from_value(value).map_err(|error| Error::invalid_params().data(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::ErrorCode;
    use serde_json::{Value as Json, json};

    use super::*;

    fn parse(questions: Json) -> Result<Request> {
        let params = json!({"sessionId": "s", "toolCallId": "call_2", "questions": questions, "mode": "default"});
        Request::parse_message(METHOD, &params)
    }

    /// Two questions, as Grok sends them.
    fn two() -> Json {
        json!([
            {
                "id": "env",
                "question": "Which environment?",
                "options": [
                    {"id": "staging", "label": "Staging", "description": ""},
                    {"id": "prod", "label": "Production", "description": ""},
                ],
                "multiSelect": false,
            },
            {
                "id": "checks",
                "question": "Which checks?",
                "options": [
                    {"id": "fmt", "label": "Format", "description": ""},
                    {"id": "test", "label": "Tests", "description": ""},
                ],
                "multiSelect": true,
            },
        ])
    }

    #[test]
    fn choices_and_own_words_go_back_by_the_text_of_the_question() {
        let answered = |content: Json| {
            let (_, form, questions) = parse(two()).unwrap().into_form();
            let content = form.filled(content.as_object().unwrap()).unwrap();
            Response::new(questions, Some(Some(content))).into_json(METHOD).unwrap()
        };
        assert_eq!(
            answered(json!({"question_0": "Staging", "question_1": ["Format", "Tests"]})),
            json!({"outcome": "accepted", "answers": {
                "Which environment?": ["Staging"], "Which checks?": ["Format", "Tests"],
            }})
        );
        assert_eq!(
            answered(json!({"question_0_custom": "My laptop", "question_1": ["Tests"], "question_1_custom": "Lint"})),
            json!({"outcome": "accepted", "answers": {
                "Which environment?": ["My laptop"], "Which checks?": ["Tests", "Lint"],
            }})
        );
        assert_eq!(
            answered(json!({"question_1": ["Tests"]})),
            json!({"outcome": "accepted", "answers": {"Which checks?": ["Tests"]}}),
            "a question that was left empty"
        );
    }

    #[test]
    fn one_question_is_the_message_and_several_are_announced() {
        let mut questions = two();
        assert_eq!(parse(questions.clone()).unwrap().into_form().0, "Please answer the following questions.");
        questions.as_array_mut().unwrap().pop();
        let (message, form, _) = parse(questions).unwrap().into_form();
        assert_eq!(message, "Which environment?");
        let labels: Vec<_> = form.fields().iter().map(|field| field.label.as_str()).collect();
        assert_eq!(labels, ["Which environment?", "Other"]);
    }

    #[test]
    fn what_is_said_of_an_option_goes_with_its_choice_where_it_is_said() {
        let options = json!([
            {"label": "Staging", "description": "The test servers"},
            {"label": "Production", "description": null},
            {"label": "Local"},
        ]);
        let (_, form, _) = parse(json!([{"question": "Where?", "options": options}])).unwrap().into_form();
        let Input::One { choices, .. } = &form.fields()[0].input else { panic!("one of the choices") };
        let details: Vec<_> = choices.iter().map(|choice| choice.detail.as_str()).collect();
        assert_eq!(details, ["The test servers", "", ""]);
    }

    #[test]
    fn declining_and_dismissing_cancel() {
        for answer in [Some(None), None] {
            let reply = Response::new(vec!["Go on?".to_owned()], answer).into_json(METHOD).unwrap();
            assert_eq!(reply, json!({"outcome": "cancelled"}));
        }
    }

    #[test]
    fn a_question_that_is_not_clear_is_rejected_without_guessing() {
        let yes = json!([{"label": "Yes"}]);
        for questions in [
            json!(null),
            json!([]),
            json!([{"question": "Go on?"}]),
            json!([{"question": "Go on?", "options": []}]),
            json!([{"question": " ", "options": yes}]),
            json!([{"question": "Go on?", "options": [{"label": "Yes"}, {"label": "Yes"}]}]),
            json!([{"question": "Go on?", "options": yes}, {"question": "Go on?", "options": yes}]),
            json!([{"question": "Go on?", "options": yes, "multiSelect": "yes"}]),
        ] {
            let error = parse(questions.clone()).expect_err(&format!("should fail: {questions}"));
            assert_eq!(error.code, ErrorCode::INVALID_PARAMS, "{questions}");
        }
        let nowhere = json!({"questions": [{"question": "Go on?", "options": yes}]});
        assert!(Request::parse_message(METHOD, &nowhere).is_err(), "it names no session");
    }
}
