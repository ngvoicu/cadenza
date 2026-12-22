//! The choice of the agent to start, when the command line names none.

use std::io;
use std::sync::mpsc::Receiver;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::Event as Input;

use crate::footer::Footer;
use crate::launch::Launch;
use crate::menu::{Item, Menu, Pressed};
use crate::{Event, text, ui};

/// The one of `agents` that the person chooses, none when they leave. `typed` is looked for from
/// the start.
pub fn agent(
    terminal: &mut DefaultTerminal,
    events: &Receiver<Event>,
    agents: Vec<Launch>,
    footer: &Footer,
    typed: &str,
) -> io::Result<Option<Launch>> {
    let item = |agent: Launch| Item {
        name: agent.name.clone(),
        id: String::new(),
        detail: agent.command_line(),
        is_current: false,
        does: agent,
    };
    let mut menu = Menu::new(agents.into_iter().map(item).collect(), &text::line(typed));
    loop {
        terminal.draw(|frame| ui::choose(frame, "Agent", &menu, footer.place()))?;
        match events.recv() {
            Ok(Event::Terminal(Input::Key(key))) => match menu.key(key) {
                Pressed::Chosen(agent) => return Ok(Some(agent)),
                Pressed::Left => return Ok(None),
                Pressed::Nothing => {}
            },
            Ok(Event::Terminal(_) | Event::Agent(_)) => {}
            Ok(Event::End) | Err(_) => return Ok(None),
        }
    }
}
