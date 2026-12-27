//! macOS and Linux.

use std::ffi::OsStr;
use std::fs::Permissions;
use std::io::{self, Write as _};
use std::net::Shutdown;
use std::os::fd::AsFd as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cadenza_osc7501::{Answer, QUERY};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// Where the program of `command` is. It is looked for as a shell does that runs in `cwd`: in the
/// folders of `path` when it is only a name, and else where it says.
pub fn program(command: &str, path: &OsStr, cwd: &Path) -> Option<PathBuf> {
    let is_program = |program: &PathBuf| {
        let found = program.metadata();
        found.is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
    };
    if command.contains('/') {
        return Some(cwd.join(command)).filter(is_program);
    }
    std::env::split_paths(path).map(|folder| cwd.join(folder).join(command)).find(is_program)
}

/// Makes a folder that only this user can read.
pub fn make_private_folder(path: &Path) -> io::Result<()> {
    std::fs::DirBuilder::new().mode(0o700).create(path)
}

/// Makes a private folder that nobody can write to, with `files` in it by their names.
pub fn make_closed_folder(path: &Path, files: &[(&str, String)]) -> io::Result<()> {
    make_private_folder(path)?;
    for (name, text) in files {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path.join(name))?;
        file.write_all(text.as_bytes())?;
    }
    std::fs::set_permissions(path, Permissions::from_mode(0o500))
}

/// Removes a private folder, also where it or a folder in it is closed.
pub fn remove_private_folder(path: &Path) -> io::Result<()> {
    std::fs::remove_dir_all(path).or_else(|_| {
        open_folders(path)?;
        std::fs::remove_dir_all(path)
    })
}

/// Lets this user write to a folder and to all that are in it. A link is not followed.
fn open_folders(path: &Path) -> io::Result<()> {
    std::fs::set_permissions(path, Permissions::from_mode(0o700))?;
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            open_folders(&entry.path())?;
        }
    }
    Ok(())
}

/// What comes in by a socket, what goes out, and what closes it.
pub type Connected = (UnixStream, UnixStream, Box<dyn Fn() + Send + Sync>);

/// Connects to the socket at `path`.
pub fn connect(path: &Path) -> io::Result<Connected> {
    let socket = UnixStream::connect(path)?;
    let (input, closed) = (socket.try_clone()?, socket.try_clone()?);
    // One that the other side has closed is closed.
    Ok((input, socket, Box::new(move || drop(closed.shutdown(Shutdown::Both)))))
}

/// Checks that `path` can be the address of a Unix socket, without connecting to it.
pub fn check_socket_path(path: &Path) -> io::Result<()> {
    std::os::unix::net::SocketAddr::from_pathname(path).map(|_| ())
}

/// Calls `end` each time the terminal closes or the program is told to end, until it gives false. It
/// is told whether that came from the keys, as it does while the terminal is not in raw mode.
pub fn watch_for_end(end: impl Fn(bool) -> bool + Send + 'static) -> io::Result<()> {
    let mut signals = Signals::new([SIGHUP, SIGINT, SIGTERM])?;
    std::thread::spawn(move || signals.forever().all(|signal| end(signal == SIGINT)));
    Ok(())
}

/// Asks the terminal, in raw mode, whether it takes reports, and waits for the answer. One that
/// gives none in time takes none.
pub fn ask_terminal() -> io::Result<Answer> {
    const PATIENCE: Duration = Duration::from_secs(1);

    let mut out = io::stdout().lock();
    out.write_all(QUERY)?;
    out.flush()?;

    // Past the buffer of `Stdin`: what that read ahead, the event reader would never see.
    let stdin = io::stdin();
    let until = Instant::now() + PATIENCE;
    let mut input = Vec::new();
    loop {
        let answer = cadenza_osc7501::parse_answer(&input);
        if answer.is_whole {
            return Ok(answer);
        }
        let left = Timespec::try_from(until.saturating_duration_since(Instant::now())).unwrap_or_default();
        match poll(&mut [PollFd::new(&stdin.as_fd(), PollFlags::IN)], Some(&left)) {
            Ok(0) => return Ok(answer),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
        let mut piece = [0; 1024];
        match rustix::io::read(stdin.as_fd(), &mut piece)? {
            0 => return Ok(answer),
            read => input.extend_from_slice(&piece[..read]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_looked_for_as_a_shell_does() {
        let folder = std::env::temp_dir().join(format!("cadenza-program-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("bin/folder")).unwrap();
        std::fs::write(folder.join("bin/file"), "").unwrap();
        std::os::unix::fs::symlink("/bin/sh", folder.join("bin/mcp")).unwrap();
        let path = std::env::join_paths([Path::new("/nowhere"), &folder.join("bin")]).unwrap();
        let found = |command: &str, path: &OsStr| program(command, path, &folder);
        let mcp = Some(folder.join("bin/mcp"));
        let all = [
            (found("mcp", &path), mcp.clone(), "by name, in the path"),
            (found("mcp", OsStr::new("bin")), mcp.clone(), "the whole path of it, even from one that is not"),
            (found("./bin/mcp", &path), mcp.clone(), "from the folder it runs in"),
            (found("bin/mcp", &path), mcp, "the same without a dot"),
            (found("./mcp", &path), None, "one that says where it is is not looked for elsewhere"),
            (found("/bin/sh", OsStr::new("")), Some("/bin/sh".into()), "wherever it is run"),
            (found("folder", &path), None, "a folder is no program"),
            (found("file", &path), None, "neither is a file that cannot be run"),
        ];
        std::fs::remove_dir_all(&folder).unwrap();
        for (found, expected, what) in all {
            assert_eq!(found.map(|found| found.components().collect::<PathBuf>()), expected, "{what}");
        }
    }

    #[test]
    fn a_socket_path_beyond_the_address_limit_is_rejected() {
        assert!(check_socket_path(Path::new("/tmp/s")).is_ok());
        let long = PathBuf::from("/tmp").join("a".repeat(200));
        assert!(check_socket_path(&long).is_err());
    }
}
