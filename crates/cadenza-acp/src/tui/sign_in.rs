//! Signing in to the agent by a command of its own, which has the terminal for as long as it runs.

use std::io;
use std::process::Command;

use cadenza_core::agent::{Event, SignInCommand};
use cadenza_core::config::AgentProfile;
use cadenza_osc7577::TOKEN;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;

use super::events::Events;

/// Runs the command that starts `agent` with what `with` adds to it. Gives how it ended, as the
/// agent would have told of it.
pub fn run(
    terminal: &mut DefaultTerminal,
    events: &Events,
    agent: &AgentProfile,
    with: SignInCommand,
) -> io::Result<Event> {
    execute!(terminal.backend_mut(), DisableBracketedPaste)?;
    terminal.show_cursor()?;
    ratatui::try_restore()?;

    let mut command = Command::new(&agent.command);
    command.args(&agent.args).args(with.args).envs(&agent.env).envs(with.env).env_remove(TOKEN);
    let ended = events.lend(|| command.status());

    // A new one, that takes nothing to be on the screen.
    *terminal = ratatui::try_init()?;
    execute!(terminal.backend_mut(), EnableBracketedPaste)?;
    Ok(match ended {
        Ok(status) if status.success() => Event::SignedIn,
        Ok(status) => Event::SignInNeeded(format!("The sign-in did not finish: {status}")),
        Err(error) => Event::SignInNeeded(format!("The sign-in did not start: {error}")),
    })
}
