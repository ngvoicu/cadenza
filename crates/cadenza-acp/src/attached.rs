//! What goes along with what the person writes.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cadenza_core::agent::{Attachment, Can};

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
    File {
        path: PathBuf,
        /// It was as [`text_of`] wants it when it was chosen, which is what the person is shown.
        is_short_text: bool,
    },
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
        let what = match is_image {
            true => What::Image(file.path),
            false => What::File { is_short_text: text_of(&file.path).is_ok(), path: file.path },
        };
        Self { name: format!("@{}", file.shown), what }
    }

    /// The image `png`, called by its number.
    pub fn image(number: usize, png: Vec<u8>) -> Self {
        Self { name: format!("[image {number}]"), what: What::Pasted(png.into()) }
    }

    /// What of it is sent to an agent that `can` this much, in a word or two.
    pub fn kind(&self, can: Can) -> &'static str {
        match self.what {
            What::Image(_) | What::Pasted(_) => "image",
            What::File { .. } if self.is_sent_whole(can) => "its whole text",
            What::File { .. } if can.loses_links => "link, may be dropped",
            What::File { .. } => "file",
        }
    }

    /// Whether it is a text that would be lost as a link.
    fn is_sent_whole(&self, can: Can) -> bool {
        can.loses_links && can.embed && matches!(self.what, What::File { is_short_text: true, .. })
    }

    /// As it is to be sent now to an agent that `can` this much, or why it cannot be.
    pub fn read(&self, can: Can) -> Result<Attachment, String> {
        let image = |media_type, data| Attachment::Image { name: self.name.clone(), media_type, data };
        let read = match &self.what {
            What::File { path, .. } if self.is_sent_whole(can) => return whole(path, &self.name),
            What::File { path, .. } => open(path).map(|_| Attachment::File(path.clone())),
            What::Pasted(png) => Ok(image("image/png", png.to_vec())),
            What::Image(path) => {
                let mut data = Vec::new();
                open(path).and_then(|mut file| file.read_to_end(&mut data)).and_then(|_| {
                    let media_type = media_type(&data).ok_or_else(|| io::Error::other("it is no longer an image"))?;
                    Ok(image(media_type, data))
                })
            }
        };
        read.map_err(|error| unread(&self.name, &error))
    }
}

/// The whole text of the file at `path`, that is called `name`, or why it cannot be sent.
pub fn whole(path: &Path, name: &str) -> Result<Attachment, String> {
    let text = text_of(path).map_err(|error| unread(name, &error))?;
    Ok(Attachment::Text { path: path.to_owned(), text })
}

fn unread(name: &str, error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => format!("{name} is not there any more"),
        _ => format!("{name} cannot be read: {error}"),
    }
}

/// What is in a file, if it is text that is short enough to be sent whole.
fn text_of(path: &Path) -> io::Result<String> {
    const MOST: u64 = 64 * 1024;
    let mut data = Vec::new();
    open(path)?.take(MOST + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MOST {
        return Err(io::Error::other("it is longer than 64 KiB"));
    }
    let text = String::from_utf8(data).ok().filter(|text| !text.contains('\0'));
    text.ok_or_else(|| io::Error::other("it is not text in UTF-8"))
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
