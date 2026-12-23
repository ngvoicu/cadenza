//! A terminal client for one agent of the Agent Client Protocol.

mod clipboard;
mod files;
mod git;
mod launch;
mod platform;
mod tui;

use std::io::{self, IsTerminal as _};
use std::process::ExitCode;

use cadenza_core::{config, text};

use launch::Launch;

fn main() -> ExitCode {
    let (agents, servers) = match set_up() {
        Ok(set_up) => set_up,
        Err(why) => {
            eprintln!("{}", text::block(&why));
            return ExitCode::from(2);
        }
    };
    let ended = match tui::run(agents, servers) {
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

/// The agents there are to start one of, and the servers it is given. When it cannot run, why.
fn set_up() -> Result<(Vec<Launch>, Vec<config::McpServer>), String> {
    let cwd = std::env::current_dir().map_err(|error| format!("cadenza-acp: {error}"))?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let program = |command: &str| platform::program(command, &path, &cwd);
    let folder = platform::config_folder();
    let file = |name: &str| folder.as_ref().map(|folder| folder.join(name));

    let agents = config::agents(file("agents.json").as_deref())?;
    let agents = Launch::all(std::env::args_os().skip(1), &agents, |command| program(command).is_some())?;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("cadenza-acp runs in a terminal".to_owned());
    }
    let servers = config::servers(file("mcp.json").as_deref(), program)?;
    Ok((agents, servers))
}
