//! What the terminal is told besides what is on the screen: how the session stands, and the command
//! that goes on with it.

use std::io::{self, Write};
use std::path::Path;

use cadenza_core::engine::Engine;
use cadenza_osc7501::{AppName, Records, Support};
use cadenza_osc7577::{Command, TOKEN};

use crate::launch::{Launch, Resume};

/// What this program is to a terminal that groups or filters by program.
const APP: AppName = AppName::new("cadenza-acp");

pub struct Reports {
    status: cadenza_osc7501::Reporter,
    resume: cadenza_osc7577::Reporter,
    /// What started the session, where the person did. One of another program is for that to go on
    /// with.
    launch: Option<Launch>,
    /// This program, for the terminal to start again.
    program: String,
    cwd: String,
}

impl Reports {
    pub fn new(support: Option<Support>, launch: Option<Launch>, cwd: &Path) -> Self {
        Self {
            status: cadenza_osc7501::Reporter::new(APP, support),
            resume: cadenza_osc7577::Reporter::new(std::env::var(TOKEN).ok()),
            launch,
            program: program(),
            // The protocol has text alone, and takes no command where this is none.
            cwd: cwd.to_str().unwrap_or_default().to_owned(),
        }
    }

    /// Tells what changed since the last time.
    pub fn sync(&mut self, engine: &Engine, records: &Records, out: &mut impl Write) -> io::Result<()> {
        self.status.sync(records, out)?;
        let command = self.launch.as_ref().zip(resume(engine)).map(|(launch, resume)| {
            let argv = std::iter::once(self.program.clone()).chain(launch.arguments(&resume)).collect();
            Command { argv, cwd: self.cwd.clone() }
        });
        self.resume.sync(command.as_ref(), out)
    }

    /// Takes back what no longer is once the program ends. The command stays unless the person has
    /// left: they did not end the session where the terminal did.
    pub fn end(&mut self, has_left: bool, out: &mut impl Write) -> io::Result<()> {
        self.status.sync(&Records::new(), out)?;
        match has_left {
            true => self.resume.sync(None, out),
            false => Ok(()),
        }
    }

    /// The command that goes on with the session, for the person.
    pub fn command(&self, engine: &Engine) -> Option<String> {
        Some(self.launch.as_ref()?.resuming(&resume(engine)?))
    }
}

/// The session there is to go on with, as it is now.
fn resume(engine: &Engine) -> Option<Resume> {
    Some(Resume { session: engine.resumable()?.to_string(), mode: engine.mode() })
}

/// By its name, when it was found by that, as the next version of it will be. Else by its file.
fn program() -> String {
    let name = std::env::args_os().next().and_then(|name| name.into_string().ok());
    let name = name.filter(|name| !name.contains(std::path::is_separator));
    let file = || Some(std::env::current_exe().ok()?.to_str()?.to_owned());
    name.or_else(file).unwrap_or_default()
}
