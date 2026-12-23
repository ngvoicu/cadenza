//! The files of the folder the work is in.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cadenza_core::text;
use ignore::{DirEntry, WalkBuilder};
use unicode_normalization::UnicodeNormalization as _;

/// More than a person's project has. It is a home folder that has more, or a whole disk.
const MOST: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub path: PathBuf,
    /// Where it is from the folder on, as it is written and shown.
    pub shown: String,
    sought: String,
}

impl File {
    /// The one at `path`, as it is seen from `folder`.
    pub fn new(path: PathBuf, folder: &Path) -> Self {
        let shown = text::line(&composed(&path.strip_prefix(folder).unwrap_or(&path).to_string_lossy()));
        Self { path, sought: shown.to_lowercase(), shown }
    }

    /// Its folder, up to the last slash, and its name.
    pub fn split(&self) -> (&str, &str) {
        self.shown.split_at(self.shown.rfind('/').map_or(0, |at| at + 1))
    }
}

/// Those of a folder, as far as they are known.
pub struct Files {
    folder: PathBuf,
    known: Vec<File>,
    is_looking: bool,
    tell: Arc<dyn Fn(Vec<File>) + Send + Sync>,
}

impl Files {
    /// Those of `folder`, which `tell` is told of when they were looked for.
    pub fn new(folder: PathBuf, tell: impl Fn(Vec<File>) + Send + Sync + 'static) -> Self {
        Self { folder, known: Vec::new(), is_looking: false, tell: Arc::new(tell) }
    }

    /// Looks for all there are now, besides those that git leaves out.
    pub fn look(&mut self) {
        if !std::mem::replace(&mut self.is_looking, true) {
            let (folder, tell) = (self.folder.clone(), Arc::clone(&self.tell));
            std::thread::spawn(move || tell(find(&folder)));
        }
    }

    pub fn found(&mut self, files: Vec<File>) {
        (self.known, self.is_looking) = (files, false);
    }

    /// The one at `path`.
    pub fn at(&self, path: PathBuf) -> File {
        File::new(path, &self.folder)
    }

    /// The first `count` that have `query` in them: first those whose name starts with it, then
    /// those that have it in their name.
    pub fn like(&self, query: &str, count: usize) -> Vec<&File> {
        let query = composed(query).to_lowercase();
        let mut like: Vec<_> = self.known.iter().filter(|file| file.sought.contains(&query)).collect();
        like.sort_by_key(|file| {
            let name = file.sought.rsplit('/').next().unwrap_or_default();
            Reverse((name.starts_with(&query), name.contains(&query)))
        });
        like.truncate(count);
        like
    }
}

fn find(folder: &Path) -> Vec<File> {
    let is_wanted = |entry: &DirEntry| entry.file_name() != ".git";
    let walk = WalkBuilder::new(folder).hidden(false).require_git(false).filter_entry(is_wanted).build();
    let is_file = |entry: &DirEntry| {
        entry.file_type().is_some_and(|kind| kind.is_file() || kind.is_symlink() && entry.path().is_file())
    };
    let files = walk.flatten().filter(is_file).map(|entry| File::new(entry.into_path(), folder));
    let mut files: Vec<File> = files.take(MOST).collect();
    files.sort_by_cached_key(|file| (file.shown.matches('/').count(), file.sought.clone()));
    files
}

/// The same text with each letter in one piece, whichever way the file's name or the keyboard has it.
fn composed(text: &str) -> String {
    text.nfc().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_found_by_any_part_of_its_path_the_name_first() {
        let folder = std::env::temp_dir().join(format!("cadenza-files-{}", std::process::id()));
        // The second has its letters in two pieces, as macOS may keep them.
        let names =
            ["b.txt", "docs/nota\u{306} de proba\u{306}.txt", ".env", "docs/b/c.md", "out/b.o", ".git/b", "a b.txt"];
        for name in names {
            let path = folder.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        std::fs::write(folder.join(".gitignore"), "out\n").unwrap();
        let (sender, told) = std::sync::mpsc::channel();
        let mut files = Files::new(folder.clone(), move |files| sender.send(files).unwrap());
        files.look();
        files.found(told.recv().unwrap());
        std::fs::remove_dir_all(&folder).unwrap();

        let like = |query| files.like(query, 9).into_iter().map(|file| &*file.shown).collect::<Vec<_>>();
        assert_eq!(like(""), [".env", ".gitignore", "a b.txt", "b.txt", "docs/notă de probă.txt", "docs/b/c.md"]);
        assert_eq!(like("B"), ["b.txt", "a b.txt", "docs/notă de probă.txt", "docs/b/c.md"]);
        assert_eq!(like("notă de"), ["docs/notă de probă.txt"]);
        assert_eq!(like("nota\u{306} de"), like("notă de"));
        assert_eq!(like("docs/b"), ["docs/b/c.md"]);
        assert_eq!(files.known[0].split(), ("", ".env"));
        assert_eq!(files.known[5].split(), ("docs/b/", "c.md"));
    }
}
