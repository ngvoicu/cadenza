//! A list the person chooses from, by moving through it and by writing what they look for.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What is listed, and what choosing it does.
#[derive(Debug, Clone, PartialEq)]
pub struct Item<T> {
    pub name: String,
    /// What it is found by besides its name, without being shown.
    pub id: String,
    pub detail: String,
    pub is_current: bool,
    pub does: T,
}

#[derive(Debug)]
pub struct Menu<T> {
    items: Vec<Item<T>>,
    query: String,
    /// The one that is chosen, among those that are found.
    at: usize,
}

/// What came of a key.
#[derive(Debug, PartialEq)]
pub enum Pressed<T> {
    Chosen(T),
    /// The person wants none of it.
    Left,
    Nothing,
}

impl<T> Menu<T> {
    /// Of `items`, with the current one chosen as long as nothing is looked for.
    pub fn new(items: Vec<Item<T>>, query: &str) -> Self {
        let current = items.iter().position(|item| item.is_current).filter(|_| query.is_empty());
        Self { items, query: query.to_owned(), at: current.unwrap_or_default() }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn search(&mut self, query: String) {
        (self.query, self.at) = (query, 0);
    }

    /// Those that have every word that is looked for: first the one that is called so, then those
    /// that start with it.
    pub fn found(&self) -> Vec<&Item<T>> {
        let query = self.query.to_lowercase();
        let has_all = |item: &&Item<T>| {
            let text = format!("{} {}", item.name, item.id).to_lowercase();
            query.split_whitespace().all(|word| text.contains(word))
        };
        let mut found: Vec<_> = self.items.iter().filter(has_all).collect();
        found.sort_by_cached_key(|item| {
            let called = [&item.name, &item.id].map(|text| text.to_lowercase());
            (!called.contains(&query), !called.iter().any(|text| text.starts_with(&query)))
        });
        found
    }

    pub fn chosen(&self) -> Option<&Item<T>> {
        self.found().get(self.at).copied()
    }

    /// Takes a key of the person's. What is written looks for something.
    pub fn key(&mut self, key: KeyEvent) -> Pressed<T>
    where
        T: Clone,
    {
        let is_control = key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Up => self.up(),
            KeyCode::Down => self.down(),
            KeyCode::Esc => return Pressed::Left,
            KeyCode::Char('c') if is_control => return Pressed::Left,
            KeyCode::Enter if key.modifiers.is_empty() => {
                return self.chosen().map_or(Pressed::Nothing, |item| Pressed::Chosen(item.does.clone()));
            }
            KeyCode::Backspace => {
                let mut query = self.query.clone();
                query.pop();
                self.search(query);
            }
            KeyCode::Char(typed) if !is_control => self.search(format!("{}{typed}", self.query)),
            _ => {}
        }
        Pressed::Nothing
    }

    fn up(&mut self) {
        self.at = self.at.checked_sub(1).unwrap_or(self.found().len().saturating_sub(1));
    }

    fn down(&mut self) {
        self.at = (self.at + 1) % self.found().len().max(1);
    }

    /// Which one is chosen, and the first that is to be seen when `height` of them are.
    pub fn place(&self, height: usize) -> (usize, usize) {
        let last_first = self.found().len().saturating_sub(height);
        (self.at, self.at.saturating_sub(height / 2).min(last_first))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu(query: &str) -> Menu<usize> {
        let names = ["Claude Opus 5.6", "SWE-2 High", "SWE-2.1 Medium", "XHigh", "High Fast", "High"];
        let item = |(at, name): (usize, &str)| Item {
            name: name.to_owned(),
            id: format!("id-{at}"),
            detail: String::new(),
            is_current: at == 2,
            does: at,
        };
        Menu::new(names.into_iter().enumerate().map(item).collect(), query)
    }

    fn found(query: &str) -> Vec<usize> {
        menu(query).found().iter().map(|item| item.does).collect()
    }

    #[test]
    fn it_finds_by_every_word_and_starts_with_what_is_called_so() {
        assert_eq!(found("swe 2.1"), [2]);
        assert_eq!(found("HIGH"), [5, 4, 1, 3]);
        assert_eq!(found("id-0"), [0]);
        assert_eq!(found("none"), [0; 0]);
        assert!(menu("none").chosen().is_none());
    }

    #[test]
    fn it_starts_at_the_current_one_and_goes_around() {
        let mut menu = menu("");
        let chosen = |menu: &Menu<usize>| menu.chosen().map(|item| item.does);
        assert_eq!(chosen(&menu), Some(2));
        (0..4).for_each(|_| menu.down());
        assert_eq!(chosen(&menu), Some(0));
        menu.up();
        assert_eq!((chosen(&menu), menu.place(3)), (Some(5), (5, 3)));
        menu.search("swe".to_owned());
        assert_eq!((chosen(&menu), menu.place(3)), (Some(1), (0, 0)));
    }
}
