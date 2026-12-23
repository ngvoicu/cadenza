//! Finds what is looked for in rows that are laid out, wherever the width broke them.

use std::ops::Range;

use super::layout::Row;

/// Where one thing that was found stands: which rows, and which bytes of each.
type Place = Vec<(usize, Range<usize>)>;

/// What is looked for in a conversation, and where it is.
#[derive(Debug, Default)]
pub struct Search {
    query: String,
    found: Vec<Found>,
    /// Which of these the person is at.
    at: usize,
    /// The entry and its row from which it goes up.
    from: (usize, usize),
    /// Something else is looked for than what was found.
    is_new: bool,
    /// The person is to see where they are.
    has_moved: bool,
}

#[derive(Debug)]
struct Found {
    entry: usize,
    /// How many were found in the same entry before it.
    nth: usize,
    place: Place,
}

impl Search {
    /// One that starts at a row of an entry.
    pub fn from(from: (usize, usize)) -> Self {
        Self { from, ..Self::default() }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: String) {
        (self.query, self.is_new) = (query, true);
    }

    /// Goes to the one before, or after, and around at either end.
    pub fn go(&mut self, is_up: bool) {
        let count = self.found.len().max(1);
        self.at = (self.at + if is_up { count - 1 } else { 1 }) % count;
        self.has_moved = true;
    }

    /// Which one the person is at, from 1 on, and of how many.
    pub fn place(&self) -> Option<(usize, usize)> {
        (!self.found.is_empty()).then(|| (self.at + 1, self.found.len()))
    }

    /// Finds it anew in the rows of each entry, and stays where the person is. Gives the entry and
    /// its row to be shown when that is somewhere else.
    pub fn look<'a>(&mut self, laid: impl Iterator<Item = (usize, &'a [Row])>) -> Option<(usize, usize)> {
        let was_at = self.found.get(self.at).map(|found| (found.entry, found.nth));
        let found = laid.flat_map(|(entry, rows)| {
            let places = find(rows, &self.query).into_iter().enumerate();
            places.map(move |(nth, place)| Found { entry, nth, place })
        });
        self.found = found.collect();
        let is_new = std::mem::take(&mut self.is_new);
        let before = match was_at.filter(|_| !is_new) {
            Some(was_at) => self.found.partition_point(|found| (found.entry, found.nth) <= was_at),
            None => self.found.partition_point(|found| (found.entry, found.place[0].0) <= self.from),
        };
        self.at = before.saturating_sub(1);
        let found = self.found.get(self.at).filter(|_| std::mem::take(&mut self.has_moved) || is_new)?;
        Some((found.entry, found.place[0].0))
    }

    /// Each part of what was found: its entry, the row there, which bytes of it, and whether it is
    /// where the person is.
    pub fn found(&self) -> impl Iterator<Item = (usize, usize, &Range<usize>, bool)> {
        self.found.iter().enumerate().flat_map(move |(at, found)| {
            found.place.iter().map(move |(row, bytes)| (found.entry, *row, bytes, at == self.at))
        })
    }
}

struct Letter {
    letter: char,
    row: usize,
    at: Range<usize>,
    /// There is a space or a new line before it.
    starts_word: bool,
}

/// Every place of `sought` in `rows`, whatever the case of its letters.
fn find(rows: &[Row], sought: &str) -> Vec<Place> {
    let sought = letters(&[sought.to_owned().into()]);
    let written = letters(rows);
    let is_at = |start: usize| {
        sought.iter().zip(&written[start..]).enumerate().all(|(at, (sought, written))| {
            sought.letter == written.letter && (at == 0 || sought.starts_word == written.starts_word)
        })
    };
    let mut found = Vec::new();
    let mut start = 0;
    while !sought.is_empty() && start + sought.len() <= written.len() {
        if is_at(start) {
            found.push(place(&written[start..start + sought.len()]));
            start += sought.len();
        } else {
            start += 1;
        }
    }
    found
}

fn letters(rows: &[Row]) -> Vec<Letter> {
    let mut letters = Vec::new();
    for (row, laid) in rows.iter().enumerate() {
        let text = laid.text();
        // The bar of a quote stands on each of its rows, and is no part of what it says.
        let margin = text.len() - text.trim_start_matches([' ', '│']).len();
        let mut starts_word = !laid.is_within_word;
        for (at, c) in text[margin..].char_indices().map(|(at, c)| (margin + at, c)) {
            if c.is_whitespace() {
                starts_word = true;
                continue;
            }
            for letter in c.to_lowercase() {
                let starts_word = std::mem::take(&mut starts_word);
                letters.push(Letter { letter, row, at: at..at + c.len_utf8(), starts_word });
            }
        }
    }
    letters
}

fn place(letters: &[Letter]) -> Place {
    let mut place = Place::new();
    for Letter { row, at, .. } in letters {
        match place.last_mut() {
            Some((last, bytes)) if last == row => bytes.end = at.end,
            _ => place.push((*row, at.clone())),
        }
    }
    place
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::layout;

    /// What is found of `sought`, as it is written on each row.
    fn found(written: &str, width: usize, sought: &str) -> Vec<Vec<String>> {
        let rows: Vec<Row> = written.lines().flat_map(|line| layout::wrap(&line.to_owned().into(), width)).collect();
        let shown = |place: Place| place.into_iter().map(|(row, at)| rows[row].text()[at].to_owned()).collect();
        find(&rows, sought).into_iter().map(shown).collect()
    }

    #[test]
    fn it_is_found_wherever_the_width_broke_it() {
        let written = "Run the Migration first, then the well-known one";
        assert_eq!(found(written, 80, "migration FIRST"), [["Migration first"]]);
        assert_eq!(found(written, 17, "the migration first"), [["the Migration", "first"]]);
        assert_eq!(found(written, 42, "well-known"), [["well-", "known"]]);
        assert_eq!(found("abcdefghij", 4, "cdefghi"), [["cd", "efgh", "i"]]);
        assert_eq!(found("Ștergeți șirul", 80, "ȘTERG"), [["Șterg"]]);
        assert_eq!(found("the then the", 80, "the").len(), 3);
    }

    #[test]
    fn words_that_only_stand_near_are_not_one() {
        assert!(found("ab c", 80, "abc").is_empty());
        assert!(found("abc", 80, "ab c").is_empty());
        assert!(found("at\nhe", 80, "the").is_empty(), "a line that ends and one that starts");
        assert!(found("at he", 3, "the").is_empty(), "nor when the width broke them");
        assert!(found("abc", 80, " ").is_empty());
    }
}
