//! The choice of the agent to start, when the command line names none.

use std::io;
use std::sync::mpsc::Receiver;

use cadenza_core::menu::{Item, Menu, Pressed};
use cadenza_core::text;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::Event as Input;

use super::events::Event;
use super::footer::Footer;
use super::{keys, ui};
use crate::launch::Launch;

/// The one of `agents` that the person chooses, none when they leave. `typed` is looked for from
/// the start.
pub fn agent(
    terminal: &mut DefaultTerminal,
    events: &Receiver<Event>,
    agents: Vec<Launch>,
    footer: &Footer,
    typed: &str,
) -> io::Result<Option<Launch>> {
    let item = |launch: Launch| Item {
        name: launch.agent.name.clone(),
        id: String::new(),
        detail: launch.command_line(),
        is_current: false,
        does: launch,
    };
    let mut menu = Menu::new(agents.into_iter().map(item).collect(), &text::line(typed));
    loop {
        terminal.draw(|frame| ui::choose(frame, "Agent", &menu, footer.place()))?;
        match events.recv() {
            Ok(Event::Terminal(Input::Key(key))) => match keys::meaning(key).map(|key| menu.key(key)) {
                Some(Pressed::Chosen(launch)) => return Ok(Some(launch)),
                Some(Pressed::Left) => return Ok(None),
                Some(Pressed::Nothing) | None => {}
            },
            Ok(Event::Terminal(_) | Event::Agent(_) | Event::Files(_)) => {}
            Ok(Event::End) | Err(_) => return Ok(None),
        }
    }
}
