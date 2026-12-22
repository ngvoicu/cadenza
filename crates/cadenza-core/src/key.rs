//! What a person does to a list or a form, whichever keys that takes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Erase,
    Typed(char),
    Leave,
}
