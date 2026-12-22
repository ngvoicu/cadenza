//! The colours, which are those of Pi's dark theme.
//!
//! What stands on no background of its own is in the terminal's own colour, or in one that reads
//! on a light terminal too.

use ratatui::style::Color;

/// Text on one of the backgrounds below.
pub const TEXT: Color = Color::Rgb(222, 224, 225);
pub const MUTED: Color = Color::Rgb(157, 165, 169);
pub const DIM: Color = Color::Rgb(126, 136, 142);
pub const ACCENT: Color = Color::Rgb(167, 152, 215);
pub const RULE: Color = Color::Rgb(151, 118, 229);
pub const SUCCESS: Color = Color::Rgb(104, 183, 141);
pub const WARNING: Color = Color::Rgb(205, 154, 34);
pub const LINK: Color = Color::Rgb(105, 173, 208);
pub const VARIABLE: Color = Color::Rgb(93, 179, 186);
pub const STRING: Color = Color::Rgb(222, 141, 90);
pub const ERROR: Color = Color::Rgb(234, 127, 129);

pub const PERSON_BG: Color = Color::Rgb(33, 59, 73);
pub const PENDING_BG: Color = Color::Rgb(52, 56, 58);
pub const SUCCESS_BG: Color = Color::Rgb(37, 65, 49);
pub const ERROR_BG: Color = Color::Rgb(91, 40, 42);
