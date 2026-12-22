//! The menus: commands, those of the client and of the agent, and what the client's have to
//! choose from.

use agent_client_protocol::v1::schema::{
    AvailableCommand, AvailableCommandInput, SessionConfigId, SessionConfigOptionCategory as Category,
    SessionConfigOptionValue, SessionId, SessionInfo,
};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::App;
use crate::agent::Command;
use crate::menu::{Item, Menu, Pressed};
use crate::{settings, text};

/// A menu that is open.
pub struct Open {
    /// What is chosen in it. One without is of the commands, and is looked through by writing in
    /// the draft.
    pub title: Option<String>,
    pub menu: Menu<Action>,
}

/// What choosing something does.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Does the client's command of this name.
    Run(String),
    /// Sends the agent's command, once what it takes is written when it takes something.
    Write {
        command: String,
        takes_more: bool,
    },
    Set(SessionConfigId, SessionConfigOptionValue),
    Resume(SessionId),
}

const NEW: &str = "new";
const RESUME: &str = "resume";
const QUIT: &str = "quit";

impl App {
    /// Opens the menu of commands while the draft is the start of one.
    pub(super) fn look_up_commands(&mut self) {
        let written = match self.draft.lines() {
            [line] => line.strip_prefix('/').filter(|name| !name.contains(char::is_whitespace)),
            _ => None,
        };
        self.menu = written.and_then(|written| {
            // Only a command of the agent's that the client has too is written with two.
            let (query, start) = written.strip_prefix('/').map_or((written, "/"), |name| (name, "//"));
            let commands = self.commands().into_iter().filter(|command| command.name.starts_with(start));
            let menu = Menu::new(commands.collect(), query);
            (!menu.found().is_empty()).then_some(Open { title: None, menu })
        });
    }

    /// Whether the key was one for the menu that is open.
    pub(super) fn menu_key(&mut self, key: KeyEvent) -> bool {
        let Some(Open { title, menu }) = &mut self.menu else { return false };
        let is_choice = title.is_some();
        match key.code {
            KeyCode::PageUp | KeyCode::PageDown => return false,
            KeyCode::Tab if is_choice => return false,
            KeyCode::Tab => {
                if let Some(item) = menu.chosen() {
                    let name = format!("{} ", item.name);
                    self.write(&name);
                }
                return true;
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Esc => {}
            KeyCode::Enter if key.modifiers.is_empty() => {}
            // What a choice has no use for is not written in the draft, which is out of sight.
            _ if is_choice => {}
            _ => return false,
        }
        match menu.key(key) {
            Pressed::Chosen(action) => {
                self.menu = None;
                self.act(action);
            }
            Pressed::Left => self.menu = None,
            Pressed::Nothing => {}
        }
        true
    }

    fn write(&mut self, text: &str) {
        self.draft.clear();
        self.draft.insert_str(text);
        self.look_up_commands();
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Run(name) => {
                self.write("");
                self.run(&name, "");
            }
            Action::Write { command, takes_more } => {
                // One that is written out already may well be meant without anything more.
                let is_written = self.draft.lines().concat() == command;
                self.write(&if takes_more && !is_written { format!("{command} ") } else { command });
                self.menu = None;
                if !takes_more || is_written {
                    self.submit();
                }
            }
            Action::Set(setting, value) => self.set(setting, value),
            Action::Resume(session) => self.open(Some(session)),
        }
    }

    /// The client's own commands there are now, and what is said of each.
    fn own_commands(&self) -> Vec<(String, String)> {
        let settings = self.settings.iter().map(|setting| {
            let current = settings::current(setting).map(|current| format!(" · {current}")).unwrap_or_default();
            (settings::command(setting), format!("{}{current}", text::line(&setting.name)))
        });
        let mut commands: Vec<(String, String)> = settings.collect();
        commands.push((NEW.to_owned(), "Start a new session".to_owned()));
        if self.can.load {
            commands.push((RESUME.to_owned(), "Go on with an earlier session".to_owned()));
        }
        commands.push((QUIT.to_owned(), "Leave".to_owned()));
        commands
    }

    fn commands(&self) -> Vec<Item<Action>> {
        let own = self.own_commands();
        let is_own = |name: &str| own.iter().any(|(own, _)| own == name);
        let theirs = self.agent_commands.iter().map(|command| {
            let name = text::line(&command.name);
            let hint = match &command.input {
                Some(AvailableCommandInput::Unstructured(input)) => format!(" {}", text::line(&input.hint)),
                _ => String::new(),
            };
            let written = if is_own(&name) { format!("//{name}") } else { format!("/{name}") };
            Item {
                id: name,
                detail: format!("{}{hint}", text::line(&command.description)),
                is_current: false,
                does: Action::Write { command: written.clone(), takes_more: command.input.is_some() },
                name: written,
            }
        });
        let theirs: Vec<Item<Action>> = theirs.collect();
        let own = own.into_iter().map(|(name, detail)| Item {
            name: format!("/{name}"),
            id: name.clone(),
            detail: format!("{detail} · cadenza"),
            is_current: false,
            does: Action::Run(name),
        });
        own.chain(theirs).collect()
    }

    /// Does what `text` says when it is a command of the client's own. When not, gives what it
    /// says to the agent.
    pub(super) fn run_own(&mut self, text: &str) -> Option<String> {
        let Some(command) = text.strip_prefix('/') else { return Some(text.to_owned()) };
        let (name, rest) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
        if self.own_commands().iter().any(|(own, _)| own == name) {
            self.write("");
            self.run(name, rest.trim());
            return None;
        }
        let theirs = |command: &AvailableCommand| name.strip_prefix('/') == Some(&command.name);
        Some(if self.agent_commands.iter().any(theirs) { command } else { text }.to_owned())
    }

    fn run(&mut self, name: &str, rest: &str) {
        match name {
            QUIT => self.leaving = true,
            NEW => self.open(None),
            RESUME if !rest.is_empty() => self.open(Some(SessionId::new(rest))),
            RESUME if self.can.list => {
                self.send(Command::List);
                self.notice = Some("Looking for sessions…".to_owned());
            }
            RESUME => self.notice = Some(format!("{} does not list its sessions: /resume and an id.", self.name)),
            _ => {
                let Some(setting) = self.settings.named(name).cloned() else { return };
                let is_said = |said: &str| said.eq_ignore_ascii_case(rest);
                let mut choices = settings::choices(&setting);
                match choices.iter().position(|choice| is_said(&choice.name) || is_said(&choice.id)) {
                    Some(at) => self.set(setting.id, choices.swap_remove(at).value),
                    None => {
                        let items = choices.into_iter().map(|choice| Item {
                            name: choice.name,
                            id: choice.id,
                            detail: choice.detail,
                            is_current: choice.is_current,
                            does: Action::Set(setting.id.clone(), choice.value),
                        });
                        self.choose(text::line(&setting.name), items.collect(), rest);
                    }
                }
            }
        }
    }

    fn choose(&mut self, title: String, items: Vec<Item<Action>>, query: &str) {
        self.menu = Some(Open { title: Some(title), menu: Menu::new(items, query) });
    }

    pub(super) fn choose_session(&mut self, mut sessions: Vec<SessionInfo>) {
        // Some agents list the one that is open too, and there is nothing to go back to in it.
        sessions.retain(|session| !self.session.is_open() || self.session.id() != Some(&session.session_id));
        let time = |session: &SessionInfo| OffsetDateTime::parse(session.updated_at.as_deref()?, &Rfc3339).ok();
        sessions.sort_by_key(|session| std::cmp::Reverse(time(session)));
        let now = OffsetDateTime::now_utc();
        let items = sessions.into_iter().map(|session| {
            let id = text::line(&session.session_id.to_string());
            let title = session.title.as_deref().map(text::line).filter(|title| !title.is_empty());
            Item {
                name: title.unwrap_or_else(|| id.clone()),
                id,
                detail: time(&session).map(|time| age(now - time)).unwrap_or_default(),
                is_current: false,
                does: Action::Resume(session.session_id),
            }
        });
        let items: Vec<Item<Action>> = items.collect();
        match items.is_empty() {
            true => self.notice = Some("There are no other sessions in this folder.".to_owned()),
            false => self.choose("Resume".to_owned(), items, ""),
        }
    }

    /// Goes to the next level of effort, and from the last to the first.
    pub(super) fn next_effort(&mut self) {
        let effort = self.settings.iter().find(|setting| setting.category == Some(Category::ThoughtLevel));
        let Some(setting) = effort.cloned() else {
            self.notice = Some(format!("{} has no effort to choose here.", self.name));
            return;
        };
        let mut choices = settings::choices(&setting);
        let next = choices.iter().position(|choice| choice.is_current).map_or(0, |at| (at + 1) % choices.len());
        if next < choices.len() {
            self.set(setting.id, choices.swap_remove(next).value);
        }
    }

    /// What it comes to is what the agent answers.
    fn set(&mut self, setting: SessionConfigId, value: SessionConfigOptionValue) {
        let notice = match self.open_session() {
            Ok(session) => {
                let session = session.clone();
                self.send(match self.settings.older_mode(&setting, &value) {
                    Some(mode) => Command::SetMode(session, mode),
                    None => Command::Set(session, setting, value),
                });
                "Changing it…".to_owned()
            }
            Err(why) => why,
        };
        self.notice = Some(notice);
    }
}

fn age(age: time::Duration) -> String {
    match age.whole_minutes() {
        ..1 => "just now".to_owned(),
        minutes @ 1..60 => format!("{minutes} min ago"),
        minutes @ 60..1440 => format!("{} h ago", minutes / 60),
        minutes @ 1440..2880 => format!("{} day ago", minutes / 1440),
        minutes => format!("{} days ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_age_is_in_the_unit_it_is_read_best_in() {
        let ages = [0, 59, 60, 60 * 24, 60 * 24 * 40].map(|minutes| age(time::Duration::minutes(minutes)));
        assert_eq!(ages, ["just now", "59 min ago", "1 h ago", "1 day ago", "40 days ago"]);
    }
}
