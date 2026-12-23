//! The Program Resume Protocol, OSC 7577 revision 0.6: the command by which a terminal that was
//! closed may start again what ran in it.
//!
//! <https://www.superlogical.com/rex/docs/build/program-resume>

use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest as _, Sha256};

/// Where a terminal that takes reports leaves the token they are signed with. Whoever has it can
/// say what the terminal is to start, so it is not for any other program that is started here.
pub const TOKEN: &str = "OSC7577_TOKEN";

/// What goes on with what the program was at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The program, by a name to look for or by its whole path, and its arguments.
    pub argv: Vec<String>,
    /// The folder it is to run in.
    pub cwd: String,
}

/// Keeps the terminal's record as what this program wants: writes it when it changes.
#[derive(Debug)]
pub struct Reporter {
    token: Option<String>,
    /// The command that the terminal has, as it was sent.
    held: Option<String>,
}

impl Command {
    /// None when the protocol has no place for it: one that is too long, or that has in it what a
    /// terminal does not take.
    fn encode(&self) -> Option<String> {
        const MAX_ARGS: usize = 64;
        /// A whole report may have 2048 bytes, and these are around the command.
        const MAX_BYTES: usize =
            2048 - MAC_BYTES - "\x1b]7577;pid=4294967295:time=18446744073709551615::mac=\x1b\\".len();

        let program = self.argv.first()?;
        let is_name = !program.is_empty() && !program.starts_with('-') && !program.contains(['/', '\\']);
        let is_known = is_name || Path::new(program).is_absolute();
        let is_plain = |text: &String| !text.contains(char::is_control);
        let is_taken = is_known
            && Path::new(&self.cwd).is_absolute()
            && self.argv.len() <= MAX_ARGS
            && self.argv.iter().chain([&self.cwd]).all(is_plain);
        let argv = self.argv.iter().map(|word| STANDARD.encode(word)).collect::<Vec<_>>().join(",");
        let pairs = format!("argv={argv}:cwd={}", STANDARD.encode(&self.cwd));
        (is_taken && pairs.len() <= MAX_BYTES).then_some(pairs)
    }
}

impl Reporter {
    /// With the token of the terminal. With none, or with what cannot be one, it writes nothing.
    pub fn new(token: Option<String>) -> Self {
        let is_token = |token: &String| {
            let is_in_it = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
            (22..=64).contains(&token.len()) && token.chars().all(is_in_it)
        };
        Self { token: token.filter(is_token), held: None }
    }

    /// Makes `wanted` what the terminal is to start again, or nothing. What it has stands for as
    /// long as nothing else is said, and past the end of a program that ends with its terminal.
    pub fn sync(&mut self, wanted: Option<&Command>, out: &mut impl Write) -> io::Result<()> {
        let Some(token) = &self.token else { return Ok(()) };
        let wanted = wanted.and_then(Command::encode);
        if wanted == self.held {
            return Ok(());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        out.write_all(report(std::process::id(), now, wanted.as_deref().unwrap_or("clear=1"), token).as_bytes())?;
        out.flush()?;
        self.held = wanted;
        Ok(())
    }
}

/// The hexadecimal digits of a hash.
const MAC_BYTES: usize = 64;

/// What the process `pid` says at `time`, in seconds, as the terminal reads it.
fn report(pid: u32, time: u64, pairs: &str, token: &str) -> String {
    let body = format!("pid={pid}:time={time}:{pairs}");
    let hash = Sha256::digest(format!("{body}:{token}"));
    let mac: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("\x1b]7577;{body}:mac={mac}\x1b\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "dummy-token-replace-me";

    fn command(argv: &[&str], cwd: &str) -> Command {
        Command { argv: argv.iter().map(|&word| word.to_owned()).collect(), cwd: cwd.to_owned() }
    }

    fn written(reporter: &mut Reporter, wanted: Option<&Command>) -> String {
        let mut out = Vec::new();
        reporter.sync(wanted, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn reports_read_as_the_specification_writes_them() {
        // The commands, the times and the hashes are the specification's own examples.
        let pairs = command(&["lazygit"], "/home/user/src/project").encode().unwrap();
        assert_eq!(
            report(74877, 1_795_543_200, &pairs, TOKEN),
            "\x1b]7577;pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:\
             mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1\x1b\\"
        );
        assert_eq!(
            report(74877, 1_795_543_200, "clear=1", TOKEN),
            "\x1b]7577;pid=74877:time=1795543200:clear=1:\
             mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93\x1b\\"
        );
    }

    #[test]
    fn only_what_changed_is_written() {
        let mut reporter = Reporter::new(Some(TOKEN.to_owned()));
        assert_eq!(written(&mut reporter, None), "", "there is nothing to take back");
        let first = written(&mut reporter, Some(&command(&["a", ""], "/")));
        assert!(first.contains(":argv=YQ==,:cwd=Lw==:mac="), "{first:?}");
        assert_eq!(written(&mut reporter, Some(&command(&["a", ""], "/"))), "");
        assert!(written(&mut reporter, Some(&command(&["a", "b"], "/"))).contains(":argv=YQ==,Yg==:"));
        assert!(written(&mut reporter, None).contains(":clear=1:mac="));
        assert_eq!(written(&mut reporter, None), "");
    }

    #[test]
    fn a_command_that_cannot_be_told_takes_back_the_one_before() {
        let long = "a".repeat(2000);
        let many = ["a"; 65];
        for (argv, cwd) in [
            (&["a", "b\nc"][..], "/"),
            (&["a", "\u{9b}"], "/"),
            (&["a"], "/a\u{7f}"),
            (&["a"], "work"),
            (&["./a"], "/"),
            (&["-a"], "/"),
            (&[""], "/"),
            (&[], "/"),
            (&["a", &long], "/"),
            (&many, "/"),
        ] {
            let mut reporter = Reporter::new(Some(TOKEN.to_owned()));
            written(&mut reporter, Some(&command(&["a"], "/")));
            assert!(written(&mut reporter, Some(&command(argv, cwd))).contains(":clear=1:"), "{argv:?} {cwd:?}");
        }
    }

    #[test]
    fn the_longest_report_is_within_the_limit() {
        let longest = (1..2048).rev().find_map(|bytes| command(&["a", &"b".repeat(bytes)], "/").encode()).unwrap();
        let bytes = report(u32::MAX, u64::MAX, &longest, TOKEN).len();
        assert!((2040..=2048).contains(&bytes), "{bytes}");
    }

    #[test]
    fn without_a_token_nothing_is_written() {
        for token in [None, Some(""), Some("too-short"), Some("dummy token replace me")] {
            let mut reporter = Reporter::new(token.map(str::to_owned));
            assert_eq!(written(&mut reporter, Some(&command(&["a"], "/"))), "", "{token:?}");
        }
    }
}
