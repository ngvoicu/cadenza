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
use cadenza_host::Host;
use cadenza_osc7501::State;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event as Input};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;

use crate::clipboard::System;
use crate::files::Files;
use crate::host::{Heard, Hosted};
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
    let mut host = None;
    let setup = match session {
        Session::Own { mut agents, servers } => {
            if agents.len() > 1 {
                let typed = std::mem::take(&mut answer.typed);
                agents = choose::agent(terminal, &events, agents, &footer, &typed)?.into_iter().collect();
            }
            let Some(chosen) = agents.pop() else { return Ok(Ended::default()) };
            let chosen = launch.insert(chosen);
            Setup {
                agent: chosen.agent.clone(),
                servers,
                resume: chosen.resume.clone(),
                drive: None,
                folders: Vec::new(),
            }
        }
        Session::Hosted(hosted) => {
            let hears = sender.clone();
            let (setup, driving) = hosted.begin(move |heard| hears.send(Event::Host(heard)).is_ok());
            host = Some(driving);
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
    let ended = follow(terminal, &events, &agent, &mut app, &mut host, &mut reports);

    // A terminal that is gone takes neither, and there is nothing more to do about it.
    reports.end(ended.as_ref().is_ok_and(|has_left| *has_left), terminal.backend_mut()).ok();
    execute!(terminal.backend_mut(), DisableBracketedPaste, SetTitle("")).ok();
    let failure = host.as_ref().and_then(Host::failure).or(app.engine.failure()).map(str::to_owned);
    let resume = reports.command(&app.engine);
    // With the app goes the way to the agent, which ends its process.
    drop(app);
    process.wait();
    if let Some(host) = host {
        host.end(failure.as_deref());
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
    host: &mut Option<Host>,
    reports: &mut Reports,
) -> io::Result<bool> {
    const MAX_PER_FRAME: usize = 256;
    let mut records = app.engine.records();
    while !app.leaving {
        terminal.draw(|frame| Screen::of(app, agent, frame.area()).draw(app, &records, frame))?;
        // Something is under way that the person watches.
        let is_busy = records.get(&None).is_none_or(|root| matches!(root.report.state, State::Working { .. }));
        let first = match events.next(is_busy.then_some(SPIN)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(false),
        };
        for event in std::iter::once(first).chain(std::iter::from_fn(|| events.ready())).take(MAX_PER_FRAME) {
            match event {
                Event::Terminal(Input::Key(key)) => {
                    app.key(key);
                    if let Some(with) = app.engine.sign_in() {
                        app.agent(sign_in::run(terminal, events, agent, with)?);
                    }
                }
                Event::Terminal(Input::Paste(pasted)) => app.paste(&pasted),
                Event::Terminal(_) => {}
                Event::Agent(event) => app.agent(*event),
                Event::Files(files) => app.files(files),
                Event::Host(Heard::Line(line)) => {
                    if let Some(host) = host {
                        host.hear(&mut app.engine, &line);
                    }
                    app.settle();
                }
                Event::Host(Heard::Gone) => {
                    *host = None;
                    app.leaving = !app.engine.host_left();
                    app.settle();
                }
                Event::End => return Ok(false),
            }
            if let Some(host) = host {
                host.tell(&mut app.engine);
                app.leaving |= host.is_over();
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
