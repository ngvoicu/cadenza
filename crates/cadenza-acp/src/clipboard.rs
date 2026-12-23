//! The clipboard of the system.

use std::path::PathBuf;

use arboard::ImageData;

pub trait Clipboard {
    /// Puts `text` in it, or says why it cannot.
    fn write(&mut self, text: &str) -> Result<(), String>;

    /// What is in it to be attached, or why there is nothing.
    fn read(&mut self) -> Result<Copied, String>;
}

pub enum Copied {
    Files(Vec<PathBuf>),
    /// An image as PNG.
    Image(Vec<u8>),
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

    fn read(&mut self) -> Result<Copied, String> {
        let clipboard = self.open().map_err(|error| error.to_string())?;
        // Files first: what is copied with one as an image is only its icon.
        if let Ok(files) = clipboard.get().file_list() {
            return Ok(Copied::Files(files));
        }
        match clipboard.get_image() {
            Ok(image) => png(&image).map(Copied::Image).map_err(|error| error.to_string()),
            Err(arboard::Error::ContentNotAvailable) => Err("there is no image or file in the clipboard".to_owned()),
            Err(error) => Err(error.to_string()),
        }
    }
}

fn png(image: &ImageData) -> Result<Vec<u8>, png::EncodingError> {
    let mut data = Vec::new();
    let size = |side: usize| u32::try_from(side).map_err(|_| png::EncodingError::LimitsExceeded);
    let mut encoder = png::Encoder::new(&mut data, size(image.width)?, size(image.height)?);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(&image.bytes)?;
    Ok(data)
}
