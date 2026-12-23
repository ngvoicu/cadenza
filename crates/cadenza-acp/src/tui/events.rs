//! What the program waits for.

use std::cell::Cell;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use cadenza_core::agent;
use ratatui::crossterm::event::{self, KeyCode, KeyEvent};

use crate::files::File;
use crate::host::Heard;
use crate::platform;

pub enum Event {
    Terminal(event::Event),
    Agent(Box<agent::Event>),
    /// The files there are, once they were looked for.
    Files(Vec<File>),
    Host(Heard),
    /// The terminal is gone, or the program is asked to end. It then ends in good order: the agent's
    /// process is ended too, and not left behind.
    End,
}

/// What comes in, in order.
///
/// After an Enter no key is read before the next event is asked for: what it began may be a command
/// that has the terminal for itself.
pub struct Events {
    events: Receiver<Event>,
    go_on: Sender<()>,
    is_held: Cell<bool>,
    /// The terminal is another command's now.
    is_lent: Arc<AtomicBool>,
}

impl Events {
    /// The next one, or with `patience` none when it takes longer.
    pub fn next(&self, patience: Option<Duration>) -> Result<Event, RecvTimeoutError> {
        self.release();
        let event = match patience {
            Some(patience) => self.events.recv_timeout(patience)?,
            None => self.events.recv()?,
        };
        Ok(self.hold(event))
    }

    /// The next one if it is there already.
    pub fn ready(&self) -> Option<Event> {
        self.release();
        self.events.try_recv().ok().map(|event| self.hold(event))
    }

    /// Runs `command` with the terminal to itself. It is to be called for an Enter, before the next
    /// event is asked for. A Ctrl+C is then for the command alone.
    pub fn lend<T>(&self, command: impl FnOnce() -> T) -> T {
        self.is_lent.store(true, Ordering::Relaxed);
        let ended = command();
        self.is_lent.store(false, Ordering::Relaxed);
        ended
    }

    fn hold(&self, event: Event) -> Event {
        self.is_held.set(is_enter(&event));
        event
    }

    fn release(&self) {
        if self.is_held.take() {
            self.go_on.send(()).ok();
        }
    }
}

fn is_enter(event: &Event) -> bool {
    matches!(event, Event::Terminal(event::Event::Key(KeyEvent { code: KeyCode::Enter, .. })))
}

/// Watches the terminal and what ends the program. What the agent says is sent in by the same way.
pub fn watch() -> io::Result<(Sender<Event>, Events)> {
    let (sender, events) = mpsc::channel();
    let (go_on, may_go_on) = mpsc::channel();
    let is_lent = Arc::new(AtomicBool::new(false));
    let (ends, is_others) = (sender.clone(), Arc::clone(&is_lent));
    platform::watch_for_end(move |is_from_keys| {
        is_from_keys && is_others.load(Ordering::Relaxed) || ends.send(Event::End).is_ok()
    })?;
    let input = sender.clone();
    std::thread::spawn(move || {
        loop {
            let event = event::read().map_or(Event::End, Event::Terminal);
            let (is_last, is_enter) = (matches!(event, Event::End), is_enter(&event));
            if input.send(event).is_err() || is_last || is_enter && may_go_on.recv().is_err() {
                return;
            }
        }
    });
    Ok((sender, Events { events, go_on, is_held: Cell::new(false), is_lent }))
}
