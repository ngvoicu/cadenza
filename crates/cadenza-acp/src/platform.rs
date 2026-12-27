//! What differs from one system to another, and what the surroundings of the program are.

#[cfg(unix)]
mod unix;

use std::path::PathBuf;

#[cfg(unix)]
pub use unix::{
    ask_terminal, check_socket_path, connect, make_closed_folder, make_private_folder, program, remove_private_folder,
    watch_for_end,
};

#[cfg(not(unix))]
compile_error!("cadenza-acp runs on macOS and Linux so far: on Windows its terminal is still to be written");

/// Where the person's own files for this program are.
pub fn config_folder() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let folder = set.or_else(|| Some(std::env::home_dir()?.join(".config")))?;
    Some(folder.join("cadenza"))
}

/// Whether the terminal is taken to follow links. All that Apple says of its own is that it opens
/// the addresses that are written out.
pub fn are_links_followed() -> bool {
    std::env::var_os("TERM_PROGRAM").is_none_or(|program| program != "Apple_Terminal")
}
