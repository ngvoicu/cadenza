//! What the person writes, with what goes along with it.

use std::cmp::Reverse;

use cadenza_core::text;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::Style;
use ratatui_textarea::TextArea;

use crate::attached::Attached;

pub struct Draft {
    pub area: TextArea<'static>,
    chosen: Vec<Attached>,
    /// The line and the column of the `@` after which a file is being named.
    naming: Option<(usize, usize)>,
}

/// A draft as it was at one time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    pub text: String,
    pub attached: Vec<Attached>,
}

impl Draft {
    pub fn new(typed: &str) -> Self {
        let mut area = TextArea::default();
        area.insert_str(typed);
        area.set_cursor_line_style(Style::new());
        Self { area, chosen: Vec::new(), naming: None }
    }

    pub fn is_empty(&self) -> bool {
        self.area.is_empty()
    }

    pub fn clear(&mut self) {
        self.put(Written::default());
    }

    pub fn written(&self) -> Written {
        Written { text: self.area.lines().join("\n"), attached: self.attached().into_iter().cloned().collect() }
    }

    pub fn put(&mut self, written: Written) {
        self.area.clear();
        self.area.insert_str(written.text);
        (self.chosen, self.naming) = (written.attached, None);
    }

    /// What goes along: all that was chosen and is still named in the text.
    pub fn attached(&self) -> Vec<&Attached> {
        let mut text = self.area.lines().join("\n");
        let mut named = self.by_length();
        // One whose name starts another's is not named by that.
        named.retain(|attached| {
            let is_named = text.contains(&attached.name);
            text = text.replace(&attached.name, "\n");
            is_named
        });
        self.chosen.iter().filter(|chosen| named.contains(chosen)).collect()
    }

    fn by_length(&self) -> Vec<&Attached> {
        let mut chosen: Vec<_> = self.chosen.iter().collect();
        chosen.sort_by_key(|attached| Reverse(attached.name.len()));
        chosen
    }

    /// Takes a key that writes or moves. What goes along is erased by its whole name.
    pub fn key(&mut self, key: KeyEvent) {
        let before = self.before();
        let attached = self.by_length().into_iter().find(|attached| before.ends_with(&attached.name));
        match attached.map(|attached| attached.name.chars().count()) {
            Some(length) if key.code == KeyCode::Backspace && key.modifiers.is_empty() => self.erase(length),
            _ => {
                self.area.input(key);
            }
        }
        if key.code == KeyCode::Char('@') && !key.modifiers.intersects(KeyModifiers::CONTROL) {
            // Within a word it is a part of it, as in an address.
            let is_first = |before: char| before.is_whitespace() || "([{\"'`".contains(before);
            if before.chars().next_back().is_none_or(is_first) {
                self.naming = Some((self.area.cursor().0, before.chars().count()));
            }
        }
    }

    /// Takes what is pasted, which names no file by itself.
    pub fn paste(&mut self, pasted: &str) {
        self.naming = None;
        self.area.insert_str(text::block(&pasted.replace("\r\n", "\n").replace('\r', "\n")));
    }

    /// What is written of the name of a file, while one is being named.
    pub fn named(&self) -> Option<String> {
        let (_, column) = self.naming.filter(|(line, _)| *line == self.area.cursor().0)?;
        let named = self.before().chars().skip(column).collect::<String>();
        named.strip_prefix('@').filter(|named| !named.starts_with(char::is_whitespace)).map(str::to_owned)
    }

    /// No file is being named any more.
    pub fn leave_name(&mut self) {
        self.naming = None;
    }

    /// Puts `attached` in the text, in place of what is written of its name when it is being named.
    pub fn attach(&mut self, attached: Attached) {
        if let Some(named) = self.named() {
            self.erase(named.chars().count() + 1);
        }
        self.leave_name();
        self.area.insert_str(format!("{} ", attached.name));
        self.chosen.retain(|chosen| chosen.name != attached.name);
        self.chosen.push(attached);
    }

    /// The number of the next image that has no other name.
    pub fn next_image(&self) -> usize {
        (1..).find(|number| self.chosen.iter().all(|it| it.name != format!("[image {number}]"))).unwrap_or(1)
    }

    fn erase(&mut self, count: usize) {
        for _ in 0..count {
            self.area.delete_char();
        }
    }

    /// What is before the cursor in its line.
    fn before(&self) -> String {
        let cursor = self.area.cursor();
        self.area.lines()[cursor.0].chars().take(cursor.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(draft: &mut Draft, text: &str) {
        for key in text.chars() {
            let code = if key == '⌫' { KeyCode::Backspace } else { KeyCode::Char(key) };
            draft.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }

    fn image(number: usize) -> Attached {
        Attached::image(number, vec![1])
    }

    fn names(draft: &Draft) -> Vec<&str> {
        draft.attached().into_iter().map(|attached| &*attached.name).collect()
    }

    #[test]
    fn a_file_is_named_after_an_at_that_starts_a_word() {
        let named = |typed: &str| {
            let mut draft = Draft::new("");
            write(&mut draft, typed);
            draft.named()
        };
        assert_eq!(named("see @"), Some(String::new()));
        assert_eq!(named("(@două cuv"), Some("două cuv".to_owned()));
        assert_eq!(named("@ab⌫⌫c"), Some("c".to_owned()));
        for typed in ["ana@example.com", "@ home", "@a⌫⌫", "@a⌫⌫b"] {
            assert_eq!(named(typed), None, "{typed}");
        }
        let mut draft = Draft::new("");
        draft.paste("@src\r\nana@example.com @src");
        write(&mut draft, "/");
        assert_eq!((draft.named(), draft.written().text), (None, "@src\nana@example.com @src/".to_owned()));
    }

    #[test]
    fn what_goes_along_is_what_the_text_names() {
        let mut draft = Draft::new("");
        write(&mut draft, "a @no");
        draft.attach(image(1));
        write(&mut draft, "and ");
        assert_eq!(draft.next_image(), 2);
        draft.attach(image(2));
        assert_eq!(draft.written().text, "a [image 1] and [image 2] ");
        assert_eq!(names(&draft), ["[image 1]", "[image 2]"]);
        // It is erased as one, and what was written of it by hand does not bring anything back.
        let written = draft.written();
        write(&mut draft, "⌫⌫");
        assert_eq!((draft.written().text, names(&draft)), ("a [image 1] and ".to_owned(), vec!["[image 1]"]));
        draft.clear();
        write(&mut draft, "[image 1]");
        assert_eq!(names(&draft), [""; 0]);
        draft.put(written.clone());
        assert_eq!(draft.written(), written);
    }

    #[test]
    fn a_name_that_starts_another_is_not_named_by_it() {
        let mut draft = Draft::new("");
        for name in ["@a.txt", "@a.txt.bak"] {
            let mut attached = image(1);
            attached.name = name.to_owned();
            draft.attach(attached);
        }
        assert_eq!(names(&draft), ["@a.txt", "@a.txt.bak"]);
        let written = draft.written();
        draft.put(Written { text: "@a.txt.bak".to_owned(), ..written });
        assert_eq!(names(&draft), ["@a.txt.bak"]);
    }
}
