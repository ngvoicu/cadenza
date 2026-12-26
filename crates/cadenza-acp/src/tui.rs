//! The client in a terminal: what is on the screen, and what the keys do.

mod app;
mod choose;
mod code;
mod conversation;
mod draft;
mod events;
mod footer;
mod keys;
mod layout;
mod link;
mod markdown;
mod menus;
mod reports;
mod search;
mod sign_in;
mod theme;
mod tool;
mod ui;

use std::io;
use std::sync::mpsc::RecvTimeoutError;

use cadenza_core::config::{AgentProfile, McpServer};
use cadenza_core::text;
use cadenza_osc7501::State;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event as Input};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;

use crate::clipboard::System;
use crate::files::Files;
use crate::host::{Hosted, Link};
use crate::launch::{Launch, Setup};
use crate::platform;
use app::{App, SPIN};
use events::{Event, Events};
use footer::Footer;
use reports::Reports;
use ui::Screen;

/// How it was left.
#[derive(Default)]
pub struct Ended {
    /// Why the agent failed, if it did.
    pub failure: Option<String>,
    /// The command that goes on with the session.
    pub resume: Option<String>,
}

/// Which session it is to be.
pub enum Session {
    /// One of the person's own, with one of `agents`: the one they choose when there are more.
    Own { agents: Vec<Launch>, servers: Vec<McpServer> },
    /// One that another program drives, and the person takes part in.
    Hosted(Box<Hosted>),
}

/// Runs `session` until the person leaves, or the program that drives it ends it.
pub fn run(session: Session) -> io::Result<Ended> {
    let mut terminal = ratatui::init();
    let ended = run_in(&mut terminal, session);
    if ratatui::try_restore().is_err() {
        // It is gone, and at its end `terminal` would panic for want of a place to say so.
        std::mem::forget(terminal);
    }
    ended
}

fn run_in(terminal: &mut DefaultTerminal, session: Session) -> io::Result<Ended> {
    // Before the keys are read: the terminal's answer comes in with them.
    let mut answer = platform::ask_terminal()?;

    let (sender, events) = events::watch()?;
    let cwd = std::env::current_dir()?;
    let footer = Footer::new(cwd.clone());
    let mut launch = None;
    let mut link = None;
    let setup = match session {
        Session::Own { mut agents, servers } => {
            if agents.len() > 1 {
                let typed = std::mem::take(&mut answer.typed);
                agents = choose::agent(terminal, &events, agents, &footer, &typed)?.into_iter().collect();
            }
            let Some(chosen) = agents.pop() else { return Ok(Ended::default()) };
            let chosen = launch.insert(chosen);
            let mut setup = Setup {
                agent: chosen.agent.clone(),
                servers,
                resume: chosen.resume.clone(),
                drive: None,
                folders: Vec::new(),
            };
            setup.contain()?;
            setup
        }
        Session::Hosted(hosted) => {
            let hears = sender.clone();
            let (setup, to_host) = hosted.begin(move |heard| hears.send(Event::Host(heard)).is_ok());
            link = Some(to_host);
            setup
        }
    };

    let agent = setup.agent.clone();
    let name = &agent.name;
    let title = cwd.file_name().map_or_else(|| cwd.display().to_string(), |name| name.to_string_lossy().into_owned());
    execute!(terminal.backend_mut(), EnableBracketedPaste, SetTitle(text::line(&format!("{name} · {title}"))))?;

    // Once nothing listens the program is on its way out, and there is no one to tell.
    let files = sender.clone();
    let files = Files::new(cwd.clone(), move |found| drop(files.send(Event::Files(found))));
    let tell = move |event| drop(sender.send(Event::Agent(Box::new(event))));
    let mut reports = Reports::new(answer.support, launch, &cwd);
    let (engine, process) = setup.begin(cwd, tell);
    let mut app = App::new(engine, footer, files, System::default(), &answer.typed);
    let ended = follow(terminal, &events, &agent, &mut app, &mut link, &mut reports);

    // A terminal that is gone takes neither, and there is nothing more to do about it.
    reports.end(ended.as_ref().is_ok_and(|has_left| *has_left), terminal.backend_mut()).ok();
    execute!(terminal.backend_mut(), DisableBracketedPaste, SetTitle("")).ok();
    let failure = link.as_ref().and_then(Link::failure).or(app.engine.failure()).map(str::to_owned);
    let resume = reports.command(&app.engine);
    // With the app goes the way to the agent, which ends its process.
    drop(app);
    process.wait();
    if let Some(link) = link {
        link.end(failure.as_deref());
    }
    ended.map(|_| Ended { failure, resume })
}

/// Acts on each event as it comes. The terminal is told after every one, so that it misses no
/// state in between; the screen is drawn once those that wait are done with. Gives whether it was
/// left, and not ended by what it runs in.
fn follow(
    terminal: &mut DefaultTerminal,
    events: &Events,
    agent: &AgentProfile,
    app: &mut App,
    link: &mut Option<Link>,
    reports: &mut Reports,
) -> io::Result<bool> {
    const MAX_PER_FRAME: usize = 256;
    let mut records = app.engine.records();
    while !app.leaving {
        terminal.draw(|frame| Screen::of(app, agent, frame.area()).draw(app, &records, frame))?;
        // Something is under way that the person watches.
        let is_busy = records.get(&None).is_none_or(|root| matches!(root.report.state, State::Working { .. }));
        let patience = is_busy.then_some(SPIN).into_iter().chain(link.as_ref().and_then(Link::patience)).min();
        let first = match events.next(patience) {
            Ok(event) => Some(event),
            // A request may have waited for the host long enough.
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(false),
        };
        let more = std::iter::from_fn(|| events.ready().map(Some));
        for event in std::iter::once(first).chain(more).take(MAX_PER_FRAME) {
            match event {
                None => {}
                Some(Event::Terminal(Input::Key(key))) => {
                    app.key(key);
                    if let Some(with) = app.engine.sign_in() {
                        app.agent(sign_in::run(terminal, events, agent, with)?);
                    }
                }
                Some(Event::Terminal(Input::Paste(pasted))) => app.paste(&pasted),
                Some(Event::Terminal(_)) => {}
                Some(Event::Agent(event)) => app.agent(*event),
                Some(Event::Files(files)) => app.files(files),
                Some(Event::Host(heard)) => {
                    app.leaving = link.as_mut().is_some_and(|link| !link.hear(&mut app.engine, heard));
                    app.settle();
                }
                Some(Event::End) => return Ok(false),
            }
            if let Some(link) = link {
                app.leaving |= !link.tell(&mut app.engine);
            }
            if app.leaving {
                break;
            }
            records = app.engine.records();
            reports.sync(&app.engine, &records, terminal.backend_mut())?;
        }
    }
    Ok(true)
}
