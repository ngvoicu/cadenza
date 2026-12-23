//! What the program waits for.

use std::io;
use std::sync::mpsc::{self, Receiver, Sender};

use cadenza_core::agent;
use ratatui::crossterm::event;

use crate::files::File;
use crate::platform;

pub enum Event {
    Terminal(event::Event),
    Agent(Box<agent::Event>),
    /// The files there are, once they were looked for.
    Files(Vec<File>),
    /// The terminal is gone, or the program is asked to end. It then ends in good order: the agent's
    /// process is ended too, and not left behind.
    End,
}

/// Watches the terminal and what ends the program. What the agent says is sent in by the same way.
pub fn watch() -> io::Result<(Sender<Event>, Receiver<Event>)> {
    let (sender, events) = mpsc::channel();
    let ends = sender.clone();
    platform::watch_for_end(move || ends.send(Event::End).is_ok())?;
    let input = sender.clone();
    std::thread::spawn(move || {
        loop {
            let event = event::read().map_or(Event::End, Event::Terminal);
            let is_last = matches!(event, Event::End);
            if input.send(event).is_err() || is_last {
                return;
            }
        }
    });
    Ok((sender, events))
}
