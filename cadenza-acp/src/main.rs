//! A terminal client for one agent of the Agent Client Protocol.

#[cfg(not(unix))]
compile_error!("cadenza-acp runs on macOS and Linux so far: on Windows its terminal is still to be written");

mod agent;
mod app;
mod choose;
mod code;
mod footer;
mod form;
mod launch;
mod layout;
mod link;
mod markdown;
mod menu;
mod servers;
mod session;
mod settings;
mod status;
mod text;
mod theme;
mod tool;
mod transcript;
mod ui;

use std::io::{self, IsTerminal as _};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};

use agent_client_protocol::v1::schema::{McpServer, SessionId};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;

use app::{App, SPIN};
use footer::Footer;
use launch::Launch;
use status::probe;
use status::reporter::{Records, Reporter};

/// What the program waits for.
enum Event {
    Terminal(event::Event),
    Agent(Box<agent::Event>),
    /// The terminal is gone, or the program is asked to end.
    End,
}

impl From<agent::Event> for Event {
    fn from(event: agent::Event) -> Self {
        Self::Agent(Box::new(event))
    }
}

fn main() -> ExitCode {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let agents = match Launch::all(std::env::args_os().skip(1), &path) {
        Ok(agents) => agents,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!("cadenza-acp runs in a terminal");
        return ExitCode::from(2);
    }
    let servers = match servers::file().map_or(Ok(Vec::new()), |file| servers::listed(&file, &path)) {
        Ok(servers) => servers,
        Err(why) => {
            eprintln!("{}", text::line(&why));
            return ExitCode::from(2);
        }
    };
    let mut terminal = ratatui::init();
    let ended = run(&mut terminal, agents, servers);
    ratatui::restore();
    let ended = match ended {
        Ok(ended) => ended,
        Err(error) => {
            eprintln!("cadenza-acp: {error}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(command) = ended.resume {
        eprintln!("To go on with this session: {}", text::line(&command));
    }
    match ended.failure {
        None => ExitCode::SUCCESS,
        Some(failure) => {
            eprintln!("{}", text::block(&failure));
            ExitCode::FAILURE
        }
    }
}

/// How it was left.
#[derive(Default)]
struct Ended {
    /// Why the agent failed, if it did.
    failure: Option<String>,
    /// The command that goes on with the session.
    resume: Option<String>,
}

/// Runs one of `agents` until the person leaves, the one they choose when there are more. It is
/// given `servers`.
fn run(terminal: &mut DefaultTerminal, mut agents: Vec<Launch>, servers: Vec<McpServer>) -> io::Result<Ended> {
    // Before the keys are read: the terminal's answer comes in with them.
    let mut answer = probe::ask()?;
    let mut reporter = Reporter::new(answer.support);

    let (sender, events) = mpsc::channel();
    watch_signals(sender.clone())?;
    let input = sender.clone();
    std::thread::spawn(move || read_terminal(&input));
    let cwd = std::env::current_dir()?;
    if agents.len() > 1 {
        let typed = std::mem::take(&mut answer.typed);
        let chosen = choose::agent(terminal, &events, agents, &Footer::new(cwd.clone()), &typed)?;
        agents = chosen.into_iter().collect();
    }
    let Some(launch) = agents.pop() else { return Ok(Ended::default()) };

    let title = cwd.file_name().map_or_else(|| cwd.display().to_string(), |name| name.to_string_lossy().into_owned());
    execute!(
        terminal.backend_mut(),
        EnableBracketedPaste,
        SetTitle(text::line(&format!("{} · {title}", launch.name)))
    )?;

    let (commands, agent) = agent::start(launch.config, cwd.clone(), sender);
    let session = launch.resume.as_deref().map(SessionId::new);
    let mut app = App::new(launch.name, cwd, servers, commands, session, &answer.typed);
    let ended = follow(terminal, &events, &mut app, &mut reporter);

    // A terminal that is gone takes neither, and there is nothing more to do about it.
    reporter.sync(Records::new(), terminal.backend_mut()).ok();
    execute!(terminal.backend_mut(), DisableBracketedPaste, SetTitle("")).ok();
    let failure = app.failure.take();
    let resume = app.resumable().map(|session| Launch::resuming(&launch.agent, &session.to_string()));
    // With the app goes the way to the agent, which ends its process.
    drop(app);
    agent.join().ok();
    ended.map(|()| Ended { failure, resume })
}

/// Acts on each event as it comes. The terminal is told after every one, so that it misses no
/// state in between; the screen is drawn once those that wait are done with.
fn follow(
    terminal: &mut DefaultTerminal,
    events: &Receiver<Event>,
    app: &mut App,
    reporter: &mut Reporter,
) -> io::Result<()> {
    const MAX_PER_FRAME: usize = 256;
    while !app.leaving {
        terminal.draw(|frame| ui::draw(frame, app))?;
        let next = match app.is_busy() {
            true => events.recv_timeout(SPIN),
            false => events.recv().map_err(RecvTimeoutError::from),
        };
        let first = match next {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        for event in std::iter::once(first).chain(events.try_iter()).take(MAX_PER_FRAME) {
            match event {
                Event::Terminal(event::Event::Key(key)) => app.key(key),
                Event::Terminal(event::Event::Paste(pasted)) => app.paste(&pasted),
                Event::Terminal(_) => {}
                Event::Agent(event) => app.agent(*event),
                Event::End => app.leaving = true,
            }
            if app.leaving {
                break;
            }
            reporter.sync(app.records(), terminal.backend_mut())?;
        }
    }
    Ok(())
}

fn read_terminal(events: &Sender<Event>) {
    loop {
        let event = event::read().map_or(Event::End, Event::Terminal);
        let is_last = matches!(event, Event::End);
        if events.send(event).is_err() || is_last {
            return;
        }
    }
}

/// Ends in good order when the terminal closes or the program is told to: the agent's process is
/// ended too, and not left behind.
fn watch_signals(events: Sender<Event>) -> io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGHUP, SIGINT, SIGTERM])?;
    std::thread::spawn(move || {
        for _ in signals.forever() {
            if events.send(Event::End).is_err() {
                return;
            }
        }
    });
    Ok(())
}
