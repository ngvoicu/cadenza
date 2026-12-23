//! The clipboard of the system.

pub trait Clipboard {
    /// Puts `text` in it, or says why it cannot.
    fn write(&mut self, text: &str) -> Result<(), String>;
}

/// The one the person's other programs use. On X11 what is copied is there as long as this is.
#[derive(Default)]
pub struct System(Option<arboard::Clipboard>);

impl System {
    fn open(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        Ok(match &mut self.0 {
            Some(open) => open,
            closed => closed.insert(arboard::Clipboard::new()?),
        })
    }
}

impl Clipboard for System {
    fn write(&mut self, text: &str) -> Result<(), String> {
        self.open().and_then(|clipboard| clipboard.set_text(text)).map_err(|error| error.to_string())
    }
}
