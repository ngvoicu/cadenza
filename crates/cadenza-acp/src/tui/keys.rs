//! What the keys of a terminal mean to a list or a form.

use cadenza_core::key::Key;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// None for one that means nothing there.
pub fn meaning(key: KeyEvent) -> Option<Key> {
    let is_control = key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
    Some(match key.code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Enter if key.modifiers.is_empty() => Key::Confirm,
        KeyCode::Backspace => Key::Erase,
        KeyCode::Esc => Key::Leave,
        KeyCode::Char('c') if is_control => Key::Leave,
        KeyCode::Char(typed) if !is_control => Key::Typed(typed),
        _ => return None,
    })
}
