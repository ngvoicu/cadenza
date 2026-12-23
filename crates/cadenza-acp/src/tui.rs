//! The client in a terminal: what is on the screen, and what the keys do.

mod app;
mod attached;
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
mod search;
mod sign_in;
mod theme;
mod tool;
mod ui;

use std::io;
use std::sync::mpsc::RecvTimeoutError;

use cadenza_core::agent::SessionId;
use cadenza_core::config::{AgentProfile, McpServer};
use cadenza_core::engine::Engine;
use cadenza_core::text;
use cadenza_osc7501::{AppName, Records, Reporter, State};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event as Input};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;

use crate::clipboard::System;
use crate::files::Files;
use crate::launch::Launch;
use crate::platform;
use app::{App, SPIN};
use events::{Event, Events};
use footer::Footer;
use ui::Screen;

/// What this program is to a terminal that groups or filters by program.
const APP: AppName = AppName::new("cadenza-acp");

/// How it was left.
#[derive(Default)]
pub struct Ended {
    /// Why the agent failed, if it did.
    pub failure: Option<String>,
    /// The command that goes on with the session.
    pub resume: Option<String>,
}

/// Runs one of `agents` until the person leaves, the one they choose when there are more. It is
/// given `servers`.
pub fn run(agents: Vec<Launch>, servers: Vec<McpServer>) -> io::Result<Ended> {
    let mut terminal = ratatui::init();
    let ended = run_in(&mut terminal, agents, servers);
    ratatui::restore();
    ended
}

fn run_in(terminal: &mut DefaultTerminal, mut agents: Vec<Launch>, servers: Vec<McpServer>) -> io::Result<Ended> {
    // Before the keys are read: the terminal's answer comes in with them.
    let mut answer = platform::ask_terminal()?;
    let mut reporter = Reporter::new(APP, answer.support);

    let (sender, events) = events::watch()?;
    let cwd = std::env::current_dir()?;
    let footer = Footer::new(cwd.clone());
    if agents.len() > 1 {
        let typed = std::mem::take(&mut answer.typed);
        agents = choose::agent(terminal, &events, agents, &footer, &typed)?.into_iter().collect();
    }
    let Some(launch) = agents.pop() else { return Ok(Ended::default()) };

    let name = &launch.agent.name;
    let title = cwd.file_name().map_or_else(|| cwd.display().to_string(), |name| name.to_string_lossy().into_owned());
    execute!(terminal.backend_mut(), EnableBracketedPaste, SetTitle(text::line(&format!("{name} · {title}"))))?;

    // Once nothing listens the program is on its way out, and there is no one to tell.
    let files = sender.clone();
    let files = Files::new(cwd.clone(), move |found| drop(files.send(Event::Files(found))));
    let tell = move |event| drop(sender.send(Event::Agent(Box::new(event))));
    let (agent, thread) = cadenza_acp_v1::start(launch.agent.clone(), cwd, tell);
    let session = launch.resume.as_deref().map(SessionId::from);
    let engine = Engine::new(name.clone(), servers, session, agent);
    let mut app = App::new(engine, footer, files, System::default(), &answer.typed);
    let ended = follow(terminal, &events, &launch.agent, &mut app, &mut reporter);

    // A terminal that is gone takes neither, and there is nothing more to do about it.
    reporter.sync(&Records::new(), terminal.backend_mut()).ok();
    execute!(terminal.backend_mut(), DisableBracketedPaste, SetTitle("")).ok();
    let failure = app.engine.failure().map(str::to_owned);
    let resume = app.engine.resumable().map(|session| launch.resuming(&session.to_string()));
    // With the app goes the way to the agent, which ends its process.
    drop(app);
    thread.join().ok();
    ended.map(|()| Ended { failure, resume })
}

/// Acts on each event as it comes. The terminal is told after every one, so that it misses no
/// state in between; the screen is drawn once those that wait are done with.
fn follow(
    terminal: &mut DefaultTerminal,
    events: &Events,
    agent: &AgentProfile,
    app: &mut App,
    reporter: &mut Reporter,
) -> io::Result<()> {
    const MAX_PER_FRAME: usize = 256;
    let mut records = app.engine.records();
    while !app.leaving {
        terminal.draw(|frame| Screen::of(app, frame.area()).draw(app, &records, frame))?;
        // Something is under way that the person watches.
        let is_busy = records.get(&None).is_none_or(|root| matches!(root.report.state, State::Working { .. }));
        let first = match events.next(is_busy.then_some(SPIN)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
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
                Event::End => app.leaving = true,
            }
            if app.leaving {
                break;
            }
            records = app.engine.records();
            reporter.sync(&records, terminal.backend_mut())?;
        }
    }
    Ok(())
}
