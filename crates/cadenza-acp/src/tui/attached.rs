//! What goes along with what the person writes.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cadenza_core::agent::Attachment;

use crate::files::File;

/// Something that goes along as long as it is named in the draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    /// What it is called in the draft.
    pub name: String,
    what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    File(PathBuf),
    /// A file that is sent as what is in it.
    Image(PathBuf),
    /// An image there is no file of, as PNG.
    Pasted(Arc<[u8]>),
}

impl Attached {
    pub fn file(file: File) -> Self {
        let mut start = Vec::new();
        let is_read = open(&file.path).and_then(|file| file.take(12).read_to_end(&mut start));
        let is_image = is_read.is_ok() && media_type(&start).is_some();
        let what = if is_image { What::Image(file.path) } else { What::File(file.path) };
        Self { name: format!("@{}", file.shown), what }
    }

    /// The image `png`, called by its number.
    pub fn image(number: usize, png: Vec<u8>) -> Self {
        Self { name: format!("[image {number}]"), what: What::Pasted(png.into()) }
    }

    /// What of it is sent, in a word.
    pub fn kind(&self) -> &'static str {
        match self.what {
            What::File(_) => "file",
            What::Image(_) | What::Pasted(_) => "image",
        }
    }

    /// As it is to be sent now, or why it cannot be.
    pub fn read(&self) -> Result<Attachment, String> {
        let image = |media_type, data| Attachment::Image { name: self.name.clone(), media_type, data };
        let read = match &self.what {
            What::File(path) => open(path).map(|_| Attachment::File(path.clone())),
            What::Pasted(png) => Ok(image("image/png", png.to_vec())),
            What::Image(path) => {
                let mut data = Vec::new();
                open(path).and_then(|mut file| file.read_to_end(&mut data)).and_then(|_| {
                    let media_type = media_type(&data).ok_or_else(|| io::Error::other("it is no longer an image"))?;
                    Ok(image(media_type, data))
                })
            }
        };
        read.map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => format!("{} is not there any more", self.name),
            _ => format!("{} cannot be read: {error}", self.name),
        })
    }
}

/// Opens a file, and nothing that only looks like one and may never end.
fn open(path: &Path) -> io::Result<std::fs::File> {
    match path.metadata()?.is_file() {
        true => std::fs::File::open(path),
        false => Err(io::Error::other("it is not a file")),
    }
}

/// Of an image that models take, by how it starts.
fn media_type(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}
