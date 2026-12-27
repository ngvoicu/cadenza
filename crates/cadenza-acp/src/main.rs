//! A terminal client for one agent of the Agent Client Protocol.

mod attached;
mod clipboard;
mod files;
mod git;
mod host;
mod launch;
mod platform;
mod tui;

use std::ffi::OsString;
use std::io::{self, IsTerminal as _, Write as _};
use std::process::ExitCode;

use cadenza_core::{config, text};

use host::Channel;
use launch::Launch;
use tui::{Ended, Session};

const NO_TERMINAL: &str = "cadenza-acp runs in a terminal";

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [arg] if arg == "--version" || arg == "-V") {
        writeln!(io::stdout(), "{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")).ok();
        return ExitCode::SUCCESS;
    }
    if matches!(args.as_slice(), [arg] if arg == "--help" || arg == "-h") {
        let file = platform::config_folder().map(|folder| folder.join("agents.json"));
        let agents = config::agents(file.as_deref()).or_else(|_| config::agents(None)).unwrap_or_default();
        writeln!(io::stdout(), "{}", text::block(&launch::usage(&agents))).ok();
        return ExitCode::SUCCESS;
    }
    let ended = match run(&args) {
        Ok(Ok(ended)) => ended,
        Ok(Err(error)) => {
            say(&format!("cadenza-acp: {error}"));
            return ExitCode::FAILURE;
        }
        Err(why) => {
            say(&text::block(&why));
            return ExitCode::from(2);
        }
    };
    if let Some(command) = ended.resume {
        say(&format!("To go on with this session: {}", text::line(&command)));
    }
    match ended.failure {
        None => ExitCode::SUCCESS,
        Some(failure) => {
            say(&text::block(&failure));
            ExitCode::FAILURE
        }
    }
}

/// The last thing said, for whoever still reads it: the terminal may be what ended.
fn say(what: &str) {
    writeln!(io::stderr(), "{what}").ok();
}

/// Runs what the arguments ask for. When it cannot be begun, why.
fn run(args: &[OsString]) -> Result<io::Result<Ended>, String> {
    let is_in_terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    let session = match Channel::from_args(args, is_in_terminal)? {
        Some(channel) => {
            let has_terminal = channel.has_terminal();
            let hosted = channel.start()?;
            if !has_terminal {
                return Ok(hosted.run().map(|failure| Ended { failure, resume: None }));
            }
            Session::Hosted(Box::new(hosted))
        }
        None => {
            let (agents, servers) = set_up(args, is_in_terminal)?;
            Session::Own { agents, servers }
        }
    };
    Ok(tui::run(session))
}

/// The agents there are to start one of, and the servers it is given. When it cannot run, why.
fn set_up(args: &[OsString], is_in_terminal: bool) -> Result<(Vec<Launch>, Vec<config::McpServer>), String> {
    let cwd = std::env::current_dir().map_err(|error| format!("cadenza-acp: {error}"))?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let program = |command: &str| platform::program(command, &path, &cwd);
    let folder = platform::config_folder();
    let file = |name: &str| folder.as_ref().map(|folder| folder.join(name));

    let agents = config::agents(file("agents.json").as_deref())?;
    let agents = Launch::all(args.iter().cloned(), &agents, |command| program(command).is_some())?;
    if !is_in_terminal {
        return Err(NO_TERMINAL.to_owned());
    }
    let servers = config::servers(file("mcp.json").as_deref(), program)?;
    Ok((agents, servers))
}
