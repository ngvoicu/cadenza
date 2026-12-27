//! Signing in to the agent by a command of its own, which has the terminal for as long as it runs.

use std::io;
use std::process::Command;

use cadenza_core::agent::{Event, SignInCommand};
use cadenza_core::config::AgentProfile;
use cadenza_osc7501::text;
use cadenza_osc7577::TOKEN;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;

/// Stands for what is not to be seen on a screen.
const HIDDEN: &str = "•••";

/// What `run` would run, a line for the command and one for the variables that it sets, if any.
pub fn preview(agent: &AgentProfile, with: &SignInCommand) -> Vec<String> {
    let command = std::iter::once(quoted(&agent.command)).chain(masked(agent.args.iter().chain(&with.args)));
    let mut lines = vec![format!("runs: {}", command.collect::<Vec<_>>().join(" "))];
    let mut names: Vec<_> = agent.env.keys().chain(with.env.keys()).map(|name| text::line(name)).collect();
    names.sort_unstable();
    names.dedup();
    if !names.is_empty() {
        let set: Vec<_> = names.iter().map(|name| format!("{name}={HIDDEN}")).collect();
        lines.push(format!("sets: {}", set.join(" ")));
    }
    lines
}

/// `args` with what may be a secret in them hidden: by its name, before it or in it, or by its looks.
fn masked<'a>(args: impl Iterator<Item = &'a String>) -> impl Iterator<Item = String> {
    const NAMES: [&str; 8] = ["key", "token", "secret", "passw", "passphrase", "credential", "bearer", "authorization"];
    let is_random = |value: &str| {
        let has = |of: fn(&char) -> bool| value.chars().any(|c| of(&c));
        value.len() >= 20 && !value.contains('/') && has(char::is_ascii_digit) && has(char::is_ascii_alphabetic)
    };
    let mut is_named = false;
    args.map(move |arg| {
        let is_flag = arg.starts_with('-');
        if std::mem::take(&mut is_named) && !is_flag {
            return HIDDEN.to_owned();
        }
        let has_name = NAMES.iter().any(|name| arg.to_lowercase().contains(name));
        let (name, value) = arg.split_once(['=', ':']).unwrap_or(("", arg));
        let has_login = value.contains('@') && arg.contains("://");
        if !(has_name || has_login || is_random(value)) {
            return quoted(arg);
        }
        if is_flag && name.is_empty() && has_name {
            is_named = true;
            return quoted(arg);
        }
        let kept = &arg[..name.len() + usize::from(!name.is_empty())];
        format!("{}{HIDDEN}", text::line(kept))
    })
}

/// `arg` as one word, for a person to read.
fn quoted(arg: &str) -> String {
    let shown = text::line(arg);
    if shown.is_empty() || shown.contains(' ') { format!("'{shown}'") } else { shown }
}

/// Runs the command that starts `agent` with what `with` adds to it. It is to be called for an Enter, before
/// the next event is asked for, so that no key is read meanwhile. Gives how it ended, as the agent would have
/// told of it.
pub fn run(terminal: &mut DefaultTerminal, agent: &AgentProfile, with: SignInCommand) -> io::Result<Event> {
    execute!(terminal.backend_mut(), DisableBracketedPaste)?;
    terminal.show_cursor()?;
    ratatui::try_restore()?;

    let mut command = Command::new(&agent.command);
    command.args(&agent.args).args(with.args).envs(&agent.env).envs(with.env).env_remove(TOKEN);
    let ended = command.status();

    // A new one, that takes nothing to be on the screen.
    *terminal = ratatui::try_init()?;
    execute!(terminal.backend_mut(), EnableBracketedPaste)?;
    Ok(match ended {
        Ok(status) if status.success() => Event::SignedIn,
        Ok(status) => Event::SignInNeeded(format!("The sign-in did not finish: {status}")),
        Err(error) => Event::SignInNeeded(format!("The sign-in did not start: {error}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_shown_with_what_is_added_to_it_and_none_of_its_secrets() {
        let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect::<Vec<_>>();
        let set = |name: &str| (name.to_owned(), "never shown".to_owned());
        let agent = AgentProfile {
            name: "own".to_owned(),
            command: "/my agents/own".to_owned(),
            args: words(&["acp", "--api-key", "abc", "--token=abc", "--proxy=http://me:abc@host"]),
            env: [set("OWN_KEY")].into(),
            adapter: None,
        };
        let added = &["--login", "--auth-type=openai", "sk-ant-0123456789abcdef", "Bearer abc", "a\u{1b}[2J b"];
        let with = SignInCommand { args: words(added), env: [set("OWN_KEY"), set("LANG")].into() };
        let expected = [
            "runs: '/my agents/own' acp --api-key ••• --token=••• --proxy=••• --login --auth-type=openai ••• ••• 'a[2J b'",
            "sets: LANG=••• OWN_KEY=•••",
        ];
        assert_eq!(preview(&agent, &with), expected);
        let plain = AgentProfile { args: Vec::new(), env: [].into(), ..agent };
        assert_eq!(preview(&plain, &SignInCommand { args: Vec::new(), env: [].into() }), ["runs: '/my agents/own'"]);
    }
}
