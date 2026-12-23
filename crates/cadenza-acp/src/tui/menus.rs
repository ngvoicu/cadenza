//! The menus: commands, those of the client and of the agent, and what the client's have to
//! choose from.

use std::cmp::Reverse;
use std::time::{Duration, SystemTime};

use cadenza_core::agent::{AgentCommand, Earlier, SessionId, Speaker};
use cadenza_core::engine::By;
use cadenza_core::menu::{Item, Menu, Pressed};
use cadenza_core::settings::{self, About, Setting, SettingId, Value};
use cadenza_core::text;
use cadenza_core::transcript::Kind;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::app::App;
use super::draft::Written;
use super::{keys, markdown};
use crate::attached::Attached;
use crate::files::File;

/// A menu that is open.
pub struct Open {
    /// What is chosen in it. One without is of the commands or the files, and is looked through by
    /// writing in the draft.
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
    Set(SettingId, Value),
    Resume(SessionId),
    Copy(String),
    Attach(File),
}

/// How many files are listed at most. Writing more of a name finds the others.
const MOST_FILES: usize = 100;

const NEW: &str = "new";
const RESUME: &str = "resume";
const COPY: &str = "copy";
const QUIT: &str = "quit";
const MODEL: &str = "model";
const EFFORT: &str = "effort";
const MODE: &str = "mode";

impl App {
    /// Opens the menu of what is being named in the draft: a command, or a file to go along.
    pub(super) fn look_up(&mut self) {
        let menu = self.commands_named().or_else(|| self.files_named());
        self.menu = menu.filter(|menu| !menu.found().is_empty()).map(|menu| Open { title: None, menu });
    }

    /// The commands, while the draft is the start of one.
    fn commands_named(&self) -> Option<Menu<Action>> {
        let [line] = self.draft.area.lines() else { return None };
        let written = line.strip_prefix('/').filter(|name| !name.contains(char::is_whitespace))?;
        // Only a command of the agent's that the client has too is written with two.
        let (query, start) = written.strip_prefix('/').map_or((written, "/"), |name| (name, "//"));
        let commands = self.commands().into_iter().filter(|command| command.name.starts_with(start));
        Some(Menu::new(commands.collect(), query))
    }

    fn files_named(&self) -> Option<Menu<Action>> {
        let named = self.draft.named()?;
        let items = self.files.like(&named, MOST_FILES).into_iter().map(|file| {
            let (folder, name) = file.split();
            Item {
                name: name.to_owned(),
                id: String::new(),
                detail: folder.to_owned(),
                is_current: false,
                does: Action::Attach(file.clone()),
            }
        });
        Some(Menu::new(items.collect(), ""))
    }

    /// Whether the key was one for the menu that is open.
    pub(super) fn menu_key(&mut self, key: KeyEvent) -> bool {
        let Some(Open { title, menu }) = &mut self.menu else { return false };
        let is_choice = title.is_some();
        match key.code {
            KeyCode::PageUp | KeyCode::PageDown => return false,
            KeyCode::Tab if is_choice => return false,
            KeyCode::Tab => {
                let chosen = menu.chosen().map(|item| (format!("{} ", item.name), item.does.clone()));
                match chosen {
                    Some((_, file @ Action::Attach(_))) => self.act(file),
                    Some((command, _)) => self.write(&command),
                    None => {}
                }
                return true;
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Esc => {}
            KeyCode::Enter if key.modifiers.is_empty() => {}
            // What a choice has no use for is not written in the draft, which is out of sight.
            _ if is_choice => {}
            _ => return false,
        }
        match keys::meaning(key).map(|key| menu.key(key)) {
            Some(Pressed::Chosen(action)) => {
                self.menu = None;
                self.act(action);
            }
            Some(Pressed::Left) => {
                self.menu = None;
                self.draft.leave_name();
            }
            Some(Pressed::Nothing) | None => {}
        }
        true
    }

    fn write(&mut self, text: &str) {
        self.draft.put(Written { text: text.to_owned(), attached: Vec::new() });
        self.look_up();
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Run(name) => {
                self.write("");
                self.run(&name, "");
            }
            Action::Write { command, takes_more } => {
                // One that is written out already may well be meant without anything more.
                let is_written = self.draft.area.lines().concat() == command;
                self.write(&if takes_more && !is_written { format!("{command} ") } else { command });
                self.menu = None;
                if !takes_more || is_written {
                    self.submit();
                }
            }
            Action::Set(setting, value) => self.set(setting, value),
            Action::Resume(session) => self.open(Some(session)),
            Action::Copy(text) => self.copy(&text),
            Action::Attach(file) => {
                self.menu = None;
                self.draft.attach(Attached::file(file));
            }
        }
    }

    /// The client's own commands there are now, and what is said of each.
    fn own_commands(&self) -> Vec<(String, String)> {
        let settings = self.engine.settings().iter().map(|setting| {
            let current = setting.current().map(|current| format!(" · {current}")).unwrap_or_default();
            (setting.command(), format!("{}{current}", text::line(&setting.name)))
        });
        let mut commands: Vec<(String, String)> = settings.collect();
        commands.push((NEW.to_owned(), "Start a new session".to_owned()));
        if self.engine.can().load {
            commands.push((RESUME.to_owned(), "Go on with an earlier session".to_owned()));
        }
        commands.push((COPY.to_owned(), "Copy an answer, or the code in one".to_owned()));
        commands.push((QUIT.to_owned(), "Leave".to_owned()));
        commands
    }

    fn commands(&self) -> Vec<Item<Action>> {
        let own = self.own_commands();
        let is_own = |name: &str| own.iter().any(|(own, _)| own == name);
        let theirs = self.engine.commands().iter().map(|command| {
            let name = text::line(&command.name);
            let hint = command.takes.as_ref().map(|hint| format!(" {}", text::line(hint))).unwrap_or_default();
            let written = if is_own(&name) { format!("//{name}") } else { format!("/{name}") };
            Item {
                id: name,
                detail: format!("{}{hint}", text::line(&command.about)),
                is_current: false,
                does: Action::Write { command: written.clone(), takes_more: command.takes.is_some() },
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
        // Some are the client's even where there is no use for them, unless the agent has one like it.
        let is_known = [MODEL, EFFORT, MODE, RESUME].contains(&name)
            && !self.engine.commands().iter().any(|command| command.name == name);
        if is_known || self.own_commands().iter().any(|(own, _)| own == name) {
            self.write("");
            self.run(name, rest.trim());
            return None;
        }
        let theirs = |command: &AgentCommand| name.strip_prefix('/') == Some(&command.name);
        Some(if self.engine.commands().iter().any(theirs) { command } else { text }.to_owned())
    }

    fn run(&mut self, name: &str, rest: &str) {
        match name {
            QUIT => self.leaving = true,
            COPY => self.choose_copy(rest),
            NEW => self.open(None),
            // Where none can be gone on with, this says so.
            RESUME if !rest.is_empty() || !self.engine.can().load => self.open(Some(rest.into())),
            RESUME if self.engine.can().list => self.engine.look_up_sessions(),
            RESUME => {
                let notice = format!("{} does not list its sessions: /resume and an id.", self.engine.name());
                self.engine.notify(notice);
            }
            _ => match settings::named(self.engine.settings(), name).cloned() {
                Some(setting) => self.change(setting, rest),
                None => self.nothing_to_choose(name),
            },
        }
    }

    fn set(&mut self, setting: SettingId, value: Value) {
        let set = self.engine.set(By::Person, setting, value);
        self.took(set);
    }

    /// Changes `setting` to the choice called `to`, or lets the person choose among those like it.
    fn change(&mut self, setting: Setting, to: &str) {
        let is_said = |said: &str| text::line(said).eq_ignore_ascii_case(to);
        let is_it = |choice: &&settings::Choice| is_said(&choice.name) || is_said(&choice.value.to_string());
        if let Some(choice) = setting.choices.iter().find(is_it) {
            self.set(setting.id, choice.value.clone());
            return;
        }
        let items = setting.choices.into_iter().map(|choice| Item {
            name: text::line(&choice.name),
            id: text::line(&choice.value.to_string()),
            detail: text::line(&choice.detail),
            is_current: choice.is_current,
            does: Action::Set(setting.id.clone(), choice.value),
        });
        self.choose(text::line(&setting.name), items.collect(), to);
    }

    fn choose(&mut self, title: String, items: Vec<Item<Action>>, query: &str) {
        self.menu = Some(Open { title: Some(title), menu: Menu::new(items, query) });
    }

    pub(super) fn choose_session(&mut self, mut sessions: Vec<Earlier>) {
        sessions.sort_by_key(|session| Reverse(session.updated));
        let now = SystemTime::now();
        let items = sessions.into_iter().map(|session| {
            let id = text::line(&session.id.to_string());
            let title = session.title.as_deref().map(text::line).filter(|title| !title.is_empty());
            Item {
                name: title.unwrap_or_else(|| id.clone()),
                id,
                detail: session.updated.map(|at| age(now.duration_since(at).unwrap_or_default())).unwrap_or_default(),
                is_current: false,
                does: Action::Resume(session.id),
            }
        });
        let items: Vec<Item<Action>> = items.collect();
        match items.is_empty() {
            true => self.engine.notify("There are no other sessions in this folder."),
            false => self.choose("Resume".to_owned(), items, ""),
        }
    }

    /// Lets the person choose what to copy of what the agent said, the last of it first.
    fn choose_copy(&mut self, query: &str) {
        let said = self.engine.transcript().entries().iter().rev();
        let answers = said.filter(|entry| matches!(entry.kind, Kind::Said(Speaker::Agent, _)));
        let items = answers.flat_map(|answer| {
            let code = markdown::code_blocks(&answer.text).into_iter();
            let code = code.map(|(language, code)| (format!("code {language}"), code));
            std::iter::once(("answer".to_owned(), answer.text.clone())).chain(code).map(|(name, text)| {
                let text = text.trim_matches('\n');
                let lines = text.lines().count();
                let first =
                    text::cut(&text::line(text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default()), 200);
                Item {
                    name,
                    detail: format!("{lines} line{} · {first}", if lines == 1 { "" } else { "s" }),
                    id: first,
                    is_current: false,
                    does: Action::Copy(text.to_owned()),
                }
            })
        });
        let items: Vec<Item<Action>> = items.collect();
        match items.is_empty() {
            true => self.engine.notify("There is no answer to copy yet."),
            false => self.choose("Copy".to_owned(), items, query),
        }
    }

    fn copy(&mut self, text: &str) {
        let notice = match self.clipboard.write(text) {
            Ok(()) => "Copied.".to_owned(),
            Err(why) => format!("Not copied: {}", text::line(&why)),
        };
        self.engine.notify(notice);
    }

    /// Lets the person choose the model.
    pub(super) fn choose_model(&mut self) {
        if let Some(setting) = self.setting(About::Model, MODEL) {
            self.change(setting, "");
        }
    }

    /// Goes to the next level of effort, and from the last to the first.
    pub(super) fn next_effort(&mut self) {
        let setting = self.setting(About::Effort, EFFORT);
        self.next(setting);
    }

    /// Goes to the next mode, and from the last to the first.
    pub(super) fn next_mode(&mut self) {
        let setting = self.setting(About::Mode, MODE);
        self.next(setting);
    }

    fn next(&mut self, setting: Option<Setting>) {
        let Some(Setting { id, mut choices, .. }) = setting else { return };
        let next = choices.iter().position(|choice| choice.is_current).map_or(0, |at| (at + 1) % choices.len());
        if next < choices.len() {
            self.set(id, choices.swap_remove(next).value);
        }
    }

    /// The setting that is `about` something, which the person is told when there is none.
    fn setting(&mut self, about: About, called: &str) -> Option<Setting> {
        let setting = settings::of(self.engine.settings(), about).cloned();
        if setting.is_none() {
            self.nothing_to_choose(called);
        }
        setting
    }

    fn nothing_to_choose(&mut self, called: &str) {
        self.engine.notify(format!("{} has no {called} to choose here.", self.engine.name()));
    }
}

fn age(age: Duration) -> String {
    match age.as_secs() / 60 {
        0 => "just now".to_owned(),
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
        let ages = [0, 59, 60, 60 * 24, 60 * 24 * 40].map(|minutes| age(Duration::from_secs(minutes * 60)));
        assert_eq!(ages, ["just now", "59 min ago", "1 h ago", "1 day ago", "40 days ago"]);
    }
}
