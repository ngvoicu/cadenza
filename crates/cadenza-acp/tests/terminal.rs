//! The client as a terminal sees it: the real program in a real terminal, with an agent that does
//! what it is told.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "a failure here is the test's answer")]

mod support;

use std::path::PathBuf;

use serde_json::json;
use support::{FULL_REPLY, Terminal, Wire, fake_agent};

const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";
const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";
const TAB: &str = "\t";
const SHIFT_TAB: &str = "\x1b[Z";
const CTRL_C: &str = "\x03";
const CTRL_D: &str = "\x04";
const CTRL_F: &str = "\x06";
const CTRL_L: &str = "\x0c";
const CTRL_N: &str = "\x0e";
const CTRL_P: &str = "\x10";
const CTRL_V: &str = "\x16";
const CTRL_T: &str = "\x14";
const CTRL_O: &str = "\x0f";
const PAGE_UP: &str = "\x1b[5~";
const ERASE: &str = "\x7f";
const ENTER: &str = "\r";
const ESC: &str = "\x1b";

/// Prompts with `prompt` once the session is open.
fn started(prompt: &str) -> Terminal {
    let mut terminal = Terminal::start(&[]);
    terminal.wait_root("idle");
    terminal.press(&format!("{prompt}{ENTER}"));
    terminal
}

/// The log's reports of the root record.
fn root(log: &[String]) -> Vec<&str> {
    log.iter().filter_map(|line| line.strip_prefix(": ")).collect()
}

#[test]
fn a_turn_is_told_from_its_start_to_its_end() {
    let mut terminal = started("work");
    terminal.wait_root("done Mended.");
    terminal.wait_screen("It was a typo.");
    let (code, log) = terminal.leave();
    assert_eq!(code, 0);
    let expected = ["idle", "working", "working 0% Read the code", "working 50% Mend it", "done Mended.", "clear"];
    assert_eq!(root(&log), expected);
}

#[test]
fn a_permission_blocks_until_it_is_given() {
    let mut terminal = started("permit");
    terminal.wait_root("blocked permission cargo publish");
    terminal.wait("the command, once", |held| {
        held.count("$ cargo publish --token \"$TOKEN\"") == 1 && held.count("cargo publish") == 2
    });
    // An Enter that was meant for something else is no yes.
    terminal.press(ENTER);
    terminal.wait_screen("Choose with");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Chose "yes""#);
    let (_, log) = terminal.leave();
    assert_eq!(root(&log)[1..4], ["working", "working cargo publish", "blocked permission cargo publish"]);
}

#[test]
fn all_of_a_long_command_can_be_read_before_it_is_allowed() {
    let mut terminal = started("permit a long one");
    terminal.wait_root("blocked permission Ran rm");
    terminal.wait_screen("all of it is above");
    terminal.wait_screen("… 20 more lines (ctrl+o to expand)");
    terminal.press(CTRL_O);
    terminal.wait_screen("rm part-40");
    terminal.press(&PAGE_UP.repeat(5));
    terminal.wait_screen("$ rm part-1");
    terminal.wait_screen("asks for permission");
}

#[test]
fn a_prompt_leaves_the_draft_as_it_is() {
    let mut terminal = started("permit");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(&format!("{TAB}half a thought{TAB}"));
    terminal.wait_screen("half a thought");
    terminal.press(&format!("{DOWN}{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Chose "no""#);
    terminal.wait_screen("half a thought");
}

#[test]
fn a_prompt_takes_no_key_from_a_search() {
    let wire = Wire::of("search");
    let mut terminal = wire.start(&[], "{}");
    terminal.wait_root("idle");
    terminal.press(&format!("permit late{ENTER}{CTRL_F}late"));
    terminal.wait_screen("Search · 1/1");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(&format!("{DOWN}{ENTER}{DOWN}{ENTER}!"));
    terminal.wait_screen("Search · nothing like it");
    assert_eq!(wire.answers(), []);
    terminal.press(ESC);
    terminal.wait_screen("tab to answer");
    terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Chose "yes""#);
    assert_eq!(wire.answers(), [(101, "yes".to_owned())]);
}

#[test]
fn a_draft_is_as_it_was_after_a_search_in_which_a_prompt_came() {
    let wire = Wire::of("search-draft");
    let mut terminal = wire.start(&[], "{}");
    terminal.wait_root("idle");
    terminal.press(&format!("permit late{ENTER}half a thought{}", LEFT.repeat(7)));
    // No key with Ctrl writes a letter in it, and Ctrl+C only leaves it, as it does a menu.
    terminal.press(&format!("{CTRL_F}la{CTRL_F}{CTRL_D}{CTRL_V}te"));
    terminal.wait_screen("Search · 1/1");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(&format!("{DOWN}{ENTER}{CTRL_C}"));
    terminal.wait("the draft", |held| held.shows("half a thought") && !held.shows("Search"));
    terminal.press("fine ");
    terminal.wait_screen("half a fine thought");
    assert_eq!(wire.answers(), []);
    terminal.wait_root("blocked permission cargo publish");
}

/// A folder with a text and an image in it, whose names have spaces and letters beyond ASCII.
fn folder(test: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("cadenza-{test}-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("două foi")).unwrap();
    let folder = folder.canonicalize().unwrap();
    std::fs::write(folder.join("două foi/notă de probă.txt"), "a\n").unwrap();
    std::fs::write(folder.join("semn verde.png"), PNG).unwrap();
    folder
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nand so on";
/// The same in Base64.
const PNG_DATA: &str = "iVBORw0KGgphbmQgc28gb24=";
const SEES: &str = r#"{"promptCapabilities": {"image": true}}"#;

#[test]
fn files_and_images_go_along_as_the_protocol_has_them() {
    let (folder, wire) = (folder("along"), Wire::of("along"));
    let mut terminal = wire.start_in(&folder, "fake-agent", SEES);
    terminal.wait_root("idle");
    terminal.press("mail ana@example.com @prob");
    terminal.wait_screen("→ notă de probă.txt  două foi/");
    terminal.press(&format!("{ENTER}and @semn"));
    terminal.wait_screen("→ semn verde.png");
    terminal.press(TAB);
    terminal.wait_screen("goes along: @două foi/notă de probă.txt (file), @semn verde.png (image)");
    assert!(wire.prompts().is_empty());
    terminal.press(ENTER);
    terminal.wait_root("done You said: mail ana@example.com @două foi/notă de probă.txt and @semn verde.png");
    // What was asked before comes back with what went along, and one of them is left out.
    terminal.press(CTRL_P);
    terminal.wait_screen("(file), @semn verde.png (image)");
    terminal.press(&format!("{ERASE}{ERASE}"));
    terminal.wait("one of them", |held| held.shows("probă.txt (file) ·") && !held.shows("(image)"));
    terminal.press(ENTER);
    terminal.wait_root("done You said: mail ana@example.com @două foi/notă de probă.txt and");

    let uri = |path: &str| format!("file://{}/{path}", folder.to_str().unwrap());
    let link = json!({"type": "resource_link", "name": "notă de probă.txt",
        "uri": uri("dou%C4%83%20foi/not%C4%83%20de%20prob%C4%83.txt")});
    let image = json!({"type": "image", "mimeType": "image/png", "data": PNG_DATA});
    let text = "mail ana@example.com @două foi/notă de probă.txt and";
    let first = json!([{"type": "text", "text": format!("{text} @semn verde.png")}, link, image]);
    assert_eq!(wire.prompts(), [first, json!([{"type": "text", "text": text}, link])]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_text_that_would_be_lost_as_a_link_is_seen_to_go_whole_before_it_is_sent() {
    let (folder, wire) = (folder("whole"), Wire::of("whole"));
    let path = folder.join("două foi/notă de probă.txt");
    std::fs::write(folder.join("lung.txt"), "a".repeat(64 * 1024 + 1)).unwrap();
    let takes = r#"{"promptCapabilities": {"embeddedContext": true}}"#;
    let mut terminal = wire.start_in(&folder, "qwen-code", takes);
    terminal.wait_root("idle");
    terminal.press("see @prob");
    terminal.wait_screen("→ notă de probă.txt");
    terminal.press(&format!("{ENTER}and @lung"));
    terminal.wait_screen("→ lung.txt");
    terminal.press(ENTER);
    terminal.wait_screen("goes along: @două foi/notă de probă.txt (its whole text), @lung.txt (link, may be dropped)");
    assert!(wire.prompts().is_empty());

    // What was said to go whole is not sent in another way.
    std::fs::write(&path, b"a\xff").unwrap();
    terminal.press(ENTER);
    terminal.wait_screen("Not sent: @două foi/notă de probă.txt cannot be read: it is not text in UTF-8");
    assert!(wire.prompts().is_empty());
    std::fs::write(&path, "Bună\n").unwrap();
    terminal.press(ENTER);
    terminal.wait_root("done You said: see @două foi/notă de probă.txt and @lung.txt");
    let uri = |path: &str| format!("file://{}/{path}", folder.to_str().unwrap());
    let sent = json!([
        {"type": "text", "text": "see @două foi/notă de probă.txt and @lung.txt"},
        {"type": "resource",
            "resource": {"uri": uri("dou%C4%83%20foi/not%C4%83%20de%20prob%C4%83.txt"), "text": "Bună\n"}},
        {"type": "resource_link", "name": "lung.txt", "uri": uri("lung.txt")},
    ]);
    assert_eq!(wire.prompts(), [sent]);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn nothing_is_sent_when_something_cannot_go_along() {
    let (folder, wire) = (folder("not-along"), Wire::of("not-along"));
    let mut terminal = wire.start_in(&folder, "fake-agent", "{}");
    terminal.wait_root("idle");
    terminal.press("see @semn");
    terminal.wait_screen("→ semn verde.png");
    terminal.press(&format!("{ENTER}and @not"));
    terminal.wait_screen("→ notă de probă.txt");
    terminal.press(&format!("{ENTER}{ENTER}"));
    terminal.wait_screen("Not sent: fake_agent takes no images. Erase @semn verde.png to send the rest.");
    let draft = "see @semn verde.png and @două foi/notă de probă.txt";
    terminal.wait_screen(draft);
    std::fs::remove_file(folder.join("două foi/notă de probă.txt")).unwrap();
    terminal.press(ENTER);
    terminal.wait_screen("Not sent: @două foi/notă de probă.txt is not there any more");
    terminal.wait_screen(draft);
    assert!(wire.prompts().is_empty());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_prompt_takes_no_key_from_a_file_being_chosen() {
    let (folder, wire) = (folder("chosen"), Wire::of("chosen"));
    let mut terminal = wire.start_in(&folder, "fake-agent", SEES);
    terminal.wait_root("idle");
    terminal.press(&format!("permit late{ENTER}@"));
    terminal.wait_screen("→ semn verde.png");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_screen("goes along: @două foi/notă de probă.txt (file)");
    assert_eq!(wire.answers(), []);
    terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Chose "yes""#);
    terminal.wait_screen("goes along: @două foi/notă de probă.txt (file)");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_search_goes_through_what_was_said_and_leaves_the_draft() {
    let mut terminal = started("markdown");
    terminal.wait_root("done What was wrong");
    terminal.press(&format!("half a thought{}", LEFT.repeat(7)));
    terminal.press(&format!("{CTRL_F}TAKE_word"));
    // The last is in the code, and the first out of sight until it is gone to.
    terminal.wait("the last", |held| held.shows("Search · 2/2") && held.shows("fn take_word"));
    terminal.press(ENTER);
    terminal.wait("the first", |held| held.shows("Search · 1/2") && held.shows("read past the end"));
    terminal.press(UP);
    terminal.wait_screen("Search · 2/2");
    terminal.press(DOWN);
    terminal.wait_screen("Search · 1/2");
    terminal.press(ESC);
    terminal.wait("the draft", |held| held.shows("half a thought") && !held.shows("Search"));
    terminal.press("fine ");
    terminal.wait_screen("half a fine thought");
}

#[test]
fn what_was_said_before_is_searched_too() {
    let mut terminal = Terminal::resume("calm-otter");
    terminal.wait_root("idle");
    terminal.press(&format!("{CTRL_F}any time"));
    terminal.wait_screen("Search · 1/1");
}

#[test]
fn prompts_of_the_same_words_are_two_waits() {
    let mut terminal = started("permit twice");
    terminal.wait_screen("(+1 more)");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait("the second one alone", |held| held.shows("asks for permission") && !held.shows("(+1 more)"));
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_root("done Both answered");
    let (_, log) = terminal.leave();
    let blocked = "blocked permission ls";
    assert_eq!(root(&log)[1..6], ["working", blocked, "working", blocked, "working"]);
}

#[test]
fn a_prompt_the_agent_withdraws_is_over() {
    let mut terminal = started("withdraw");
    terminal.wait_root("done Never mind");
    let (_, log) = terminal.leave();
    assert!(root(&log).contains(&"blocked permission ls"), "{log:?}");
}

#[test]
fn a_question_blocks_until_it_is_answered() {
    let mut terminal = started("question");
    terminal.wait_root("blocked question Which branch?");
    terminal.press(&format!("main{DOWN} {DOWN}{ENTER}"));
    terminal.wait_root(r#"done Answer: {"action":"accept","content":{"branch":"main","push":true}}"#);
}

#[test]
fn a_question_can_be_dismissed_and_the_turn_goes_on() {
    let mut terminal = started("question");
    terminal.wait_root("blocked question Which branch?");
    terminal.wait_screen("Branch*");
    terminal.press(ESC);
    terminal.wait_root(r#"done Answer: {"action":"cancel"}"#);
}

#[test]
fn a_question_in_a_method_of_the_agents_own_is_answered_declined_dismissed_and_stopped() {
    let asked = "blocked question Please answer the following questions.";
    let cancelled = r#"done Answer: {"outcome":"cancelled"}"#;
    // The first is answered in the person's own words, the second with a choice.
    let mut terminal = started("own question");
    terminal.wait_root(asked);
    terminal.wait_screen("Which environment?");
    terminal.press(&format!("{DOWN}My laptop{DOWN}{RIGHT} {DOWN}{DOWN}{ENTER}"));
    terminal.wait_root(
        r#"done Answer: {"outcome":"accepted","answers":{"Which checks?":["Tests"],"Which environment?":["My laptop"]}}"#,
    );

    let mut terminal = started("own question");
    terminal.wait_root(asked);
    terminal.press(&format!("{}{ENTER}", DOWN.repeat(5)));
    terminal.wait_root(cancelled);

    let mut terminal = started("own question");
    terminal.wait_root(asked);
    terminal.press(ESC);
    terminal.wait_root(cancelled);

    let mut terminal = started("own question cancel");
    terminal.wait_root(asked);
    terminal.press(CTRL_C);
    terminal.wait_root("idle");
    terminal.wait_screen(r#"Answer: {"outcome":"cancelled"}"#);
}

#[test]
fn an_mcp_form_and_resolved_interactions_work_in_the_terminal() {
    let asked = "blocked question Deploy settings";
    // Fields are sorted alphabetically by BTreeMap: confirm, env, replicas.
    let mut terminal = started("mcp elicit");
    terminal.wait_root(asked);
    terminal.wait_screen("Environment*");
    terminal.press(&format!("{DOWN}{RIGHT}{RIGHT}{DOWN}3{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Answer: {"outcome":"accept","content":{"confirm":false,"env":"prod","replicas":3}}"#);

    let mut terminal = started("mcp elicit");
    terminal.wait_root(asked);
    terminal.press(&format!("{}{ENTER}", DOWN.repeat(4)));
    terminal.wait_root(r#"done Answer: {"outcome":"decline"}"#);

    let mut terminal = started("mcp elicit");
    terminal.wait_root(asked);
    terminal.press(ESC);
    terminal.wait_root(r#"done Answer: {"outcome":"cancel"}"#);

    let mut terminal = started("mcp elicit cancel");
    terminal.wait_root(asked);
    terminal.press(CTRL_C);
    terminal.wait_root("idle");
    terminal.wait_screen(r#"Answer: {"outcome":"cancel"}"#);

    // An open question resolved by the agent closes cleanly without hanging.
    let mut terminal = started("own question resolve");
    terminal.wait_root("done Resolved: {\"code\":-32800,\"message\":\"Request cancelled\"}");
    let (_, log) = terminal.leave();
    assert!(root(&log).iter().any(|line| line.starts_with("blocked question")), "{log:?}");
}

#[test]
fn xai_subagents_have_status_records_and_keep_titles_on_resume() {
    let mut terminal = started("xai subagents");
    terminal.wait_root("done All helpers done");
    terminal.wait_screen("[Check drawings]");
    let (_, log) = terminal.leave();
    let of =
        |id: &str| -> Vec<&str> { log.iter().filter_map(|line| line.strip_prefix(id)?.strip_prefix(": ")).collect() };
    assert_eq!(
        of("agent-1"),
        [
            "working [Check drawings]",
            "working [Check drawings] host__draw",
            "working [Check drawings]",
            "done [Check drawings] Drawing ok.",
            "clear"
        ]
    );
    assert_eq!(of("agent-2"), ["working [Failing helper]", "error [Failing helper] API error", "clear"]);
    assert_eq!(of("agent-3"), ["working [Cancelled helper]", "clear"]);

    // On resume, replayed subagent entries show the subagent title without active OSC 7501 records.
    let mut resumed = Terminal::resume("xai-earlier");
    resumed.wait_root("idle");
    resumed.wait_screen("[Check drawings]");
    resumed.wait_screen("Looks right.");
    let (_, log) = resumed.leave();
    assert!(!log.iter().any(|record| record.contains("agent-")), "replayed subagents are not active: {log:?}");
}

#[test]
fn what_is_said_of_a_field_is_under_it_and_of_its_choices_while_it_is_filled_in() {
    let mut terminal = started("described question");
    terminal.wait_root("blocked question Please answer the following questions.");
    for seen in ["Which environment?", "Which checks?", "Staging: The test servers"] {
        terminal.wait_screen(seen);
    }
    terminal.wait("no choices of a field that is not being filled in", |held| !held.shows("Format: rustfmt"));
    terminal.press(&format!("{RIGHT}{DOWN}"));
    terminal.wait_screen("Format: rustfmt");
    terminal.wait("none left of the field before", |held| !held.shows("Staging: The test servers"));
    terminal.press(ESC);
    terminal.wait_root(r#"done Answer: {"action":"cancel"}"#);
}

#[test]
fn a_way_into_bypass_is_there_for_the_person() {
    let mut terminal = started("leave plan");
    terminal.wait_screen("Yes, implement plan and bypass permissions");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_screen(r#"Chose "plan_bypass""#);
}

#[test]
fn an_agent_that_tries_its_model_again_is_seen_to() {
    let mut terminal = started("retrying");
    terminal.wait_screen("Trying the model again: HTTP 429");
}

#[test]
fn signing_in_blocks_until_it_is_done() {
    let mut terminal = Terminal::start(&["--auth"]);
    terminal.wait_root("blocked auth Sign in to fake_agent");
    terminal.wait_screen("Sign in with a browser");
    // An Enter meant for something else signs no one in.
    terminal.press(ENTER);
    terminal.wait_screen("Choose with");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_root("idle");
}

#[test]
fn signing_in_by_a_command_has_the_terminal_until_it_ends() {
    let file = std::env::temp_dir().join(format!("cadenza-signed-in-{}", std::process::id()));
    let mut terminal = Terminal::start(&["--auth-in", file.to_str().unwrap()]);
    terminal.wait_root("blocked auth Sign in to fake_agent");
    let sign_in = |terminal: &mut Terminal, asked: &str, code: &str| {
        terminal.press(DOWN);
        terminal.wait_screen("--sign-in");
        terminal.wait_screen("sets: FAKE_SIGN_IN=•••");
        terminal.press(ENTER);
        terminal.wait_screen(asked);
        terminal.press(code);
    };
    sign_in(&mut terminal, "The code?", "wrong\r");
    terminal.wait_screen("did not finish: exit status: 1");
    // A Ctrl+C for the command may be heard of only after it has ended. It still does not end the client.
    std::process::Command::new("kill").args(["-INT", &terminal.pid().to_string()]).status().unwrap();
    // Each asks beneath what was there from the one before.
    sign_in(&mut terminal, "wrong\nThe code?", "\x03");
    terminal.wait_screen("did not finish: signal: 2");
    sign_in(&mut terminal, "^CThe code?", "right\r");
    terminal.wait_root("idle");
    terminal.press(&format!("Hello{ENTER}"));
    terminal.wait_root("done You said: Hello");
    std::fs::remove_file(file).unwrap();
}

#[test]
fn what_the_person_is_to_know_is_no_part_of_the_answer() {
    let mut terminal = started("warn");
    terminal.wait_root("done It is mended.");
    terminal.wait_screen("Nothing is known of this model.");
    terminal.wait_screen("The network is slow");
    terminal.wait_screen("It is mended.");
}

#[test]
fn the_version_is_written_without_a_terminal() {
    let expected = format!("{} {}\n", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let client =
            std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp")).arg(flag).env_clear().output().unwrap();
        assert_eq!(client.status.code(), Some(0), "{flag}");
        assert_eq!(String::from_utf8(client.stdout).unwrap(), expected, "{flag}");
        assert!(client.stderr.is_empty(), "{flag}");

        let extra = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .args([flag, "extra"])
            .env_clear()
            .env("XDG_CONFIG_HOME", "/nowhere")
            .output()
            .unwrap();
        assert_eq!(extra.status.code(), Some(2), "{flag}");
        assert!(extra.stdout.is_empty(), "{flag}");
    }
}

#[test]
fn usage_is_written_without_a_terminal_even_when_agents_json_is_broken() {
    struct TempFolder(PathBuf);
    impl Drop for TempFolder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    let unknown = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
        .arg("unknown")
        .env_clear()
        .env("XDG_CONFIG_HOME", "/nowhere")
        .output()
        .unwrap();
    let expected = String::from_utf8(unknown.stderr).unwrap();
    assert!(expected.starts_with("usage: cadenza-acp\n"), "{expected}");
    for expected_text in ["--help | -h", "--version | -V", "cadenza-acp --headless --host <socket>"] {
        assert!(expected.contains(expected_text), "{expected_text:?} missing from usage:\n{expected}");
    }

    for flag in ["--help", "-h"] {
        let client = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .arg(flag)
            .env_clear()
            .env("XDG_CONFIG_HOME", "/nowhere")
            .output()
            .unwrap();
        assert_eq!(client.status.code(), Some(0), "{flag}");
        assert_eq!(String::from_utf8(client.stdout).unwrap(), expected, "{flag}");
        assert!(client.stderr.is_empty(), "{flag}");

        let extra = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .args([flag, "extra"])
            .env_clear()
            .env("XDG_CONFIG_HOME", "/nowhere")
            .output()
            .unwrap();
        assert_eq!(extra.status.code(), Some(2), "{flag}");
        assert!(extra.stdout.is_empty(), "{flag}");
    }

    let folder = TempFolder(installed("help-config", &[]));
    std::fs::create_dir(folder.0.join("cadenza")).unwrap();
    std::fs::write(folder.0.join("cadenza/agents.json"), r#"{"agents": {"\u001b[2Jwork": {"command": "my-agent"}}}"#)
        .unwrap();
    let sanitized_err = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
        .arg("unknown")
        .env_clear()
        .env("XDG_CONFIG_HOME", &folder.0)
        .output()
        .unwrap();
    let sanitized = String::from_utf8(sanitized_err.stderr).unwrap();
    assert!(!sanitized.contains('\x1b') && sanitized.contains("work"), "{sanitized:?}");
    for flag in ["--help", "-h"] {
        let custom = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .arg(flag)
            .env_clear()
            .env("XDG_CONFIG_HOME", &folder.0)
            .output()
            .unwrap();
        let out = String::from_utf8(custom.stdout).unwrap();
        assert_eq!(custom.status.code(), Some(0), "{flag}");
        assert!(!out.contains('\x1b'), "control sequence leaked on {flag}: {out:?}");
        assert_eq!(out, sanitized, "{flag}");
        assert!(custom.stderr.is_empty(), "{flag}");
    }

    std::fs::write(folder.0.join("cadenza/agents.json"), "{broken").unwrap();
    for flag in ["--help", "-h"] {
        let broken = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .arg(flag)
            .env_clear()
            .env("XDG_CONFIG_HOME", &folder.0)
            .output()
            .unwrap();
        assert_eq!(broken.status.code(), Some(0), "{flag}");
        assert_eq!(String::from_utf8(broken.stdout).unwrap(), expected, "{flag}");
        assert!(broken.stderr.is_empty(), "{flag}");
    }
}

#[test]
fn what_is_missing_for_an_agent_is_told_before_it_starts() {
    let client = |agent: &str| {
        let client = std::process::Command::new(env!("CARGO_BIN_EXE_cadenza-acp"))
            .args([agent])
            .env_clear()
            .env("PATH", "/nowhere")
            .env("XDG_CONFIG_HOME", "/nowhere")
            .output()
            .unwrap();
        (client.status.code(), String::from_utf8(client.stderr).unwrap())
    };
    let (code, told) = client("claude");
    assert_eq!(code, Some(2));
    assert!(told.contains("\"claude-agent-acp\", which is not installed"), "{told}");
    assert!(told.contains("npm install -g @agentclientprotocol/claude-agent-acp"), "{told}");
    let (code, told) = client("kimi");
    assert_eq!((code, told.trim()), (Some(2), "kimi is started by \"kimi\", which is not installed"));
}

#[test]
fn a_session_that_expires_is_signed_in_to_again_and_the_prompt_is_kept() {
    let mut terminal = started("expire");
    terminal.wait_root("blocked auth Sign in to fake_agent");
    // It waits for the sign-in, whatever is sent from the draft.
    terminal.press(&format!("{TAB}{ENTER}"));
    terminal.wait_screen("Sign in first.");
    terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
    terminal.wait_root("idle");
    terminal.press(&format!(" again{ENTER}"));
    terminal.wait_root("done You said: expire again");
}

#[test]
fn a_subagent_has_a_record_beneath_its_parents() {
    let mut terminal = started("subagents");
    let tester = "agent-1/agent-2";
    terminal
        .wait("subagent that waits", |held| held.records.get(tester).is_some_and(|record| record.state == "blocked"));
    terminal.wait_screen("[Tester] from Reviewer");
    terminal.wait("root that works on", |held| held.root().as_deref() == Some("working"));
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait_root("done Reviewed");
    let (_, log) = terminal.leave();
    let of =
        |id: &str| -> Vec<&str> { log.iter().filter_map(|line| line.strip_prefix(id)?.strip_prefix(": ")).collect() };
    assert_eq!(of("agent-1"), ["working [Reviewer]", "error [Reviewer] Out of memory", "clear"]);
    assert_eq!(
        of(tester),
        ["working [Tester]", "blocked permission [Tester] npm test", "working [Tester]", "done [Tester]", "clear"]
    );
}

#[test]
fn a_turn_the_person_stops_is_idle_and_no_success() {
    let mut terminal = started("wait");
    terminal.wait_root("working sleep");
    terminal.press(ESC);
    terminal.wait_root("idle");
    terminal.wait("no word of stopping", |held| !held.shows("Stopping…"));
    let (_, log) = terminal.leave();
    assert_eq!(root(&log), ["idle", "working", "working sleep", "idle", "clear"]);
}

#[test]
fn stopping_while_the_agent_asks_cancels_what_it_asked() {
    let mut terminal = started("permit");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(ESC);
    terminal.wait_root("idle");
}

#[test]
fn a_turn_that_did_not_finish_is_an_error() {
    for (prompt, record) in [
        ("limit", "error Stopped at the token limit"),
        ("refuse", "error The agent refused to go on"),
        ("break", "error The model is overloaded"),
    ] {
        let mut terminal = started(prompt);
        terminal.wait_root(record);
        // It is over once the person has a hand in it again.
        terminal.press("x");
        terminal.wait_root("idle");
    }
}

#[test]
fn an_agent_that_dies_is_an_error_and_so_is_the_exit() {
    let mut terminal = started("crash");
    terminal.wait("error", |held| held.root().is_some_and(|root| root.starts_with("error fake_agent has stopped:")));
    terminal.wait_screen("out of luck");
    let (code, log) = terminal.leave();
    assert_eq!(code, 1);
    assert_eq!(root(&log).iter().filter(|record| record.starts_with("error")).count(), 1, "{log:?}");
}

#[test]
fn an_agent_that_cannot_be_started_is_an_error_that_says_so() {
    let mut terminal = Terminal::run_command(&["/nowhere/agent"], Some(FULL_REPLY), "");
    terminal.wait("error", |held| held.root().is_some_and(|root| root.starts_with("error agent did not start:")));
    assert_eq!(terminal.leave().0, 1);
}

#[test]
fn what_the_agent_writes_is_text_and_never_a_report() {
    let mut terminal = started("forge");
    terminal.wait("done", |held| held.root().is_some_and(|root| root.starts_with("done")));
    terminal.wait_screen("forged");
    terminal.wait_screen("cadenza · fake_agent");
    let (_, log) = terminal.leave();
    assert!(!log.iter().any(|line| line.contains(": error")), "{log:?}");
}

#[test]
fn what_the_agent_writes_is_laid_out_and_its_links_lead_there() {
    let mut terminal = started("markdown");
    terminal.wait_root("done What was wrong");
    terminal.wait_screen("│ last word │ failed │  2 ms │");
    terminal.press(PAGE_UP);
    terminal.wait("both links", |held| {
        let docs = "https://agentclientprotocol.com/protocol/v1/overview";
        held.links.contains(docs) && held.links.contains("https://github.com/openai/codex/issues/1")
    });
}

#[test]
fn an_address_is_written_out_where_the_terminal_follows_no_other_link() {
    let env = [("TERM_PROGRAM", "Apple_Terminal")];
    let mut terminal = Terminal::run_client(&["--", &fake_agent()], &env, Some(FULL_REPLY), "");
    terminal.wait_root("idle");
    terminal.press(&format!("markdown{ENTER}"));
    terminal.wait_root("done What was wrong");
    terminal.press(PAGE_UP);
    terminal.wait_screen("(https://agentclientprotocol.com/protocol/v1/overview)");
}

/// A folder with the fake agent in it as each of `names`.
fn installed(test: &str, names: &[&str]) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("cadenza-{test}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    names.iter().for_each(|name| std::os::unix::fs::symlink(fake_agent(), folder.join(name)).unwrap());
    folder
}

#[test]
fn the_agent_is_chosen_when_none_is_named() {
    let folder = installed("choice", &["muse", "vibe-acp"]);
    let env = [("PATH", folder.to_str().unwrap())];
    let mut terminal = Terminal::run_client(&[], &env, Some(FULL_REPLY), "");
    terminal.wait_screen("→ muse  muse acp");
    terminal.wait("no agent that is not there, and no report", |held| !held.shows("devin") && held.log.is_empty());
    terminal.press("vi");
    terminal.wait("only what is looked for", |held| held.shows("→ vibe  vibe-acp") && !held.shows("muse"));
    terminal.press(ENTER);
    terminal.wait_root("idle");
    terminal.wait_screen("cadenza · vibe");
    terminal.press(&format!("work{ENTER}"));
    terminal.wait_root("done Mended.");
    terminal.press(&format!("/quit{ENTER}"));
    terminal.wait_screen("cadenza-acp vibe --resume ");
    assert_eq!(terminal.ended().0, 0);

    let mut terminal = Terminal::run_client(&[], &env, Some(FULL_REPLY), "");
    terminal.wait_screen("Agent");
    terminal.press(ESC);
    assert_eq!(terminal.ended(), (0, Vec::new()));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_only_agent_there_is_starts_at_once() {
    let folder = installed("only", &["vibe-acp"]);
    let mut terminal = Terminal::run_client(&[], &[("PATH", folder.to_str().unwrap())], Some(FULL_REPLY), "");
    terminal.wait_root("idle");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_agent_that_is_listed_is_started_by_its_name() {
    let folder = installed("listed", &[]);
    std::fs::create_dir(folder.join("cadenza")).unwrap();
    let list = |list: &str| std::fs::write(folder.join("cadenza/agents.json"), list).unwrap();
    let start = |args: &[&str]| {
        let env = [("XDG_CONFIG_HOME", folder.to_str().unwrap()), ("PATH", "/nowhere")];
        Terminal::run_client(args, &env, Some(FULL_REPLY), "")
    };

    let agent = fake_agent();
    list(&format!(
        r#"{{"agents": {{"mine": {{"command": "/bin/sh", "args": ["-c", "exec \"$AGENT\""], "env": {{"AGENT": {agent:?}}}}}}}}}"#
    ));
    // It is the only one there is, and so nothing is to be chosen.
    for args in [&[][..], &["mine"]] {
        let mut terminal = start(args);
        terminal.wait_root("idle");
        terminal.wait_screen("cadenza · mine");
        terminal.press(&format!("Go{ENTER}"));
        terminal.wait_root("done You said: Go");
        terminal.press(&format!("/quit{ENTER}"));
        terminal.wait_screen("cadenza-acp mine --resume ");
        assert_eq!(terminal.ended().0, 0);
    }

    let mut terminal = start(&["other"]);
    terminal.wait_screen("agents: agy, claude, codex, devin, grok, kimi, mine, muse, opencode, qwen, vibe");
    assert_eq!(terminal.ended(), (2, Vec::new()));

    list(r#"{"agents": {"mine": {}}}"#);
    let mut terminal = start(&["devin"]);
    terminal.wait_screen("agents.json: missing field `command`");
    assert_eq!(terminal.ended(), (2, Vec::new()));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn antigravity_that_the_person_starts_is_told_not_to_update_itself() {
    let folder = installed("antigravity", &[]);
    std::fs::create_dir(folder.join("cadenza")).unwrap();
    let list = format!(r#"{{"agents": {{"agy": {{"command": {:?}}}}}}}"#, fake_agent());
    std::fs::write(folder.join("cadenza/agents.json"), list).unwrap();
    let env = [("XDG_CONFIG_HOME", folder.to_str().unwrap())];
    let mut terminal = Terminal::run_client(&["agy"], &env, Some(FULL_REPLY), "");
    terminal.wait_root("idle");
    terminal.press(&format!("environment{ENTER}"));
    terminal.wait_root(r#"done {"AGY_CLI_DISABLE_AUTO_UPDATE":"true","OSC7577_TOKEN":""}"#);
    terminal.press(&format!("/quit{ENTER}"));
    assert_eq!(terminal.ended().0, 0);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_agent_is_given_the_servers_that_are_listed() {
    let folder = installed("servers", &[]);
    std::fs::create_dir(folder.join("cadenza")).unwrap();
    let list = |list: &str| std::fs::write(folder.join("cadenza/mcp.json"), list).unwrap();
    let start = |args: &[&str]| {
        // Many systems have the same programs in /usr/bin too.
        let env = [("XDG_CONFIG_HOME", folder.to_str().unwrap()), ("PATH", "/bin")];
        Terminal::run_client(&[args, &["--", &fake_agent()]].concat(), &env, Some(FULL_REPLY), "")
    };

    let browser = r#""browser": {"command": "sh", "args": ["-c", "true"], "env": {"KEY": "x"}}"#;
    list(&format!(r#"{{"mcpServers": {{{browser}, "docs": {{"url": "https://a.ro/mcp"}}}}}}"#));
    let mut terminal = start(&[]);
    terminal.wait_root("idle");
    // This agent did not say that it can use one with an address.
    terminal.wait_screen("fake_agent cannot use docs.");
    terminal.press(&format!("/new{ENTER}"));
    terminal.wait("another session", |held| root(&held.log) == ["idle", "clear", "idle"]);
    terminal.press(&format!("servers{ENTER}"));
    terminal.wait_screen(r#"Given: "browser" "/bin/sh" ["-c","true"] [{"name":"KEY","value":"x"}]"#);
    terminal.wait("the servers it has, and no other", |held| held.count("mcp · browser") == 1 && !held.shows("docs"));

    // A session that is gone on with has those of the list as it is now.
    list(r#"{"mcpServers": {"search": {"command": "sh"}}}"#);
    let mut terminal = start(&["--resume", "calm-otter"]);
    terminal.wait_root("idle");
    terminal.press(&format!("servers{ENTER}"));
    terminal.wait_screen(r#"Given: "search" "/bin/sh" [] []"#);

    list("{}");
    let mut terminal = start(&[]);
    terminal.wait_screen("mcp.json: missing field `mcpServers`");
    assert_eq!(terminal.ended(), (2, Vec::new()));
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_commands_of_the_client_and_of_the_agent_are_in_one_menu() {
    let mut terminal = Terminal::start(&[]);
    terminal.wait_root("idle");
    terminal.press("/model");
    terminal.wait_screen("/model   Model · Fake 1 · cadenza");
    terminal.wait_screen("//model  The agent's own");
    // What the menu does with a key is not a turn, nor something the person is waited for with.
    terminal.press(&format!("{}comp", ERASE.repeat(5)));
    terminal.wait("one of them", |held| held.shows("→ /compact") && !held.shows("/plan"));
    terminal.press(ENTER);
    terminal.wait_root("done You said: /compact");
    // One that takes more is written in the draft first.
    terminal.press(&format!("/pl{ENTER}"));
    terminal.wait("its start in the draft", |held| held.shows("/plan ") && !held.shows("→ /plan"));
    terminal.press(&format!("the tests{ENTER}"));
    terminal.wait_root("done You said: /plan the tests");
    terminal.press(&format!("//model{ENTER}"));
    terminal.wait_root("done You said: /model");
    let (_, log) = terminal.leave();
    assert!(!log.iter().any(|record| record.contains("blocked")), "{log:?}");
}

#[test]
fn a_path_is_no_command() {
    let mut terminal = started("/usr/bin is a folder");
    terminal.wait_root("done You said: /usr/bin is a folder");
}

#[test]
fn the_model_and_the_effort_are_what_the_agent_says_they_are() {
    let mut terminal = Terminal::start(&[]);
    terminal.wait_screen("(fake_agent) Fake 1 • High");
    terminal.press(SHIFT_TAB);
    terminal.wait_screen("Fake 1 • Low");
    terminal.press(&format!("/effort high{ENTER}"));
    terminal.wait_screen("Fake 1 • High");
    terminal.press(&format!("/model{ENTER}"));
    terminal.wait_screen("→ Fake 1");
    terminal.press("mini");
    // Alt and a letter, which the draft would take: it is no part of what is looked for.
    terminal.press("\x1bq");
    terminal.wait_screen("→ Fake 2 Mini");
    terminal.press(ENTER);
    terminal.wait("no effort any more", |held| held.shows("(fake_agent) Fake 2 Mini") && !held.shows("High"));
    terminal.press(SHIFT_TAB);
    terminal.wait_screen("no effort to choose");
    terminal.press(&format!("/model fake 3{ENTER}"));
    terminal.wait_screen("Not in your plan");
    terminal.wait_screen("(fake_agent) Fake 2 Mini");
    terminal.press(CTRL_T);
    terminal.wait_screen("no mode to choose");
    // By its key too, and what is being written stays.
    terminal.press(&format!("a draft{CTRL_L}"));
    terminal.wait_screen("→ Fake 2 Mini");
    terminal.press(&format!("{UP}{ENTER}"));
    terminal.wait("the model, and the draft", |held| held.shows("(fake_agent) Fake 1") && held.shows("a draft"));
}

#[test]
fn a_mode_in_the_older_way_is_one_of_the_settings() {
    let mut terminal = Terminal::start(&["--modes"]);
    terminal.wait_screen("Fake 1 • High • Agent");
    terminal.press(&format!("/mode{ENTER}"));
    terminal.wait_screen("→ Agent");
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait("the mode, and nothing under way", |held| held.shows("High • Plan") && !held.shows("Changing it…"));
    // Its other settings tell nothing of the mode.
    terminal.press(&format!("/effort low{ENTER}"));
    terminal.wait_screen("Fake 1 • Low • Plan");
    terminal.press(&format!("/mode ask{ENTER}"));
    terminal.wait_screen("Not in your plan");
    terminal.wait_screen("Low • Plan");
    // It may change by itself.
    terminal.press(&format!("begin{ENTER}"));
    terminal.wait_screen("Low • Agent");
    terminal.press(CTRL_T);
    terminal.wait_screen("Low • Plan");
}

#[test]
fn a_session_that_is_told_of_before_it_is_open_is_not_ready() {
    let mut terminal = Terminal::run(&["--slow"], Some(FULL_REPLY), "");
    terminal.wait_screen("(fake_agent) Fake 1 • High");
    terminal.press(SHIFT_TAB);
    terminal.wait_screen("fake_agent is not ready yet.");
    terminal.wait_root("idle");
    terminal.press(SHIFT_TAB);
    terminal.wait_screen("Fake 1 • Low");
}

#[test]
fn a_menu_leaves_the_draft_and_a_permission_waits_beside_it() {
    let mut terminal = started("permit");
    terminal.wait_root("blocked permission cargo publish");
    terminal.press(&format!("{TAB}/mod"));
    terminal.wait_screen("→ /model");
    terminal.press(ESC);
    terminal.wait("no menu, and the same draft", |held| held.shows("/mod") && !held.shows("→ /model"));
    // The permission is still asked for.
    terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
    terminal.wait_root(r#"done Chose "yes""#);
}

#[test]
fn an_earlier_session_is_shown_and_gone_on_with() {
    let mut terminal = Terminal::start(&[]);
    terminal.wait_root("idle");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_root("done You said: hello");
    terminal.press(&format!("/resume{ENTER}"));
    terminal
        .wait("the last of the others", |held| held.shows("→ Mend the parser") && !held.shows("The one that is open"));
    terminal.press(ENTER);
    terminal.wait("what was in it", |held| {
        ["Mend the parser", "It is mended.", "Thanks", "Any time."].iter().all(|said| held.shows(said))
            && !held.shows("hello")
    });
    terminal.wait_root("idle");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_root("done You said after a while: hello");
    terminal.wait_screen("Any time.");
    let (_, log) = terminal.leave();
    assert!(!log.iter().any(|record| record.contains("agent-")), "nothing of before is so now: {log:?}");
}

#[test]
fn a_session_that_does_not_open_is_an_error_and_another_can_be_opened() {
    let mut terminal = Terminal::resume("lost-fox");
    terminal.wait_root("error No such session");
    terminal.wait_screen("/resume lost-fox tries again");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_screen("No session is open");
    terminal.wait_root("error No such session");
    terminal.press(&format!("{CTRL_C}/new{ENTER}"));
    terminal.wait_root("idle");
    assert_eq!(terminal.leave().0, 0);
}

#[test]
fn leaving_says_how_to_go_on() {
    let mut terminal = Terminal::resume("calm-otter");
    terminal.wait_root("idle");
    terminal.press(&format!(" /quit {ENTER}"));
    terminal.wait_screen("cadenza-acp --resume calm-otter -- ");
    assert_eq!(terminal.ended().0, 0);
}

/// Goes on with the session of before as `args` say, with an agent that puts every session it opens
/// in the mode "Agent".
fn gone_on_with(args: &[&str], wire: &Wire) -> Terminal {
    let agent = ["--", &fake_agent(), "--modes", "--log", wire.path()];
    Terminal::run_client(&[&["--resume", "calm-otter"], args, &agent].concat(), &[], Some(FULL_REPLY), "")
}

#[test]
fn a_session_goes_on_in_the_mode_it_was_left_in() {
    let wire = Wire::of("mode-known");
    let mut terminal = gone_on_with(&["--mode", "plan"], &wire);
    terminal.wait_root("idle");
    terminal.wait_screen("High • Plan");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_root("done You said after a while: hello");
    let sent: Vec<_> = wire.methods().into_iter().filter(|method| method.starts_with("session/")).collect();
    assert_eq!(sent, ["session/load", "session/set_mode", "session/prompt"]);
    terminal.press(&format!("/quit{ENTER}"));
    terminal.wait_screen("cadenza-acp --resume calm-otter --mode plan -- ");
}

#[test]
fn nothing_is_sent_in_a_mode_the_person_has_not_agreed_to() {
    let cases = [
        (&[][..], "The agent does not say in which one it was."),
        (&["--mode", "ask"], r#"It could not be set to "Ask": Not in your plan"#),
        (&["--mode", "gone"], r#"It was in "gone", which the agent does not have now."#),
    ];
    for (at, (args, why)) in cases.into_iter().enumerate() {
        let wire = Wire::of(&format!("mode-unknown-{at}"));
        let mut terminal = gone_on_with(args, &wire);
        terminal.wait_root("blocked question Choose the mode fake_agent goes on in");
        terminal.wait_screen(why);
        terminal.wait_screen("Agent · it is in this one now");
        terminal.press(ENTER);
        terminal.wait_screen("Choose with");
        terminal.press(&format!("{TAB}hello{ENTER}"));
        terminal.wait_screen("Not sent: it is not certain yet in which mode fake_agent goes on.");
        assert_eq!(wire.prompts().len(), 0, "{args:?}");
        // The first is the one it is in.
        terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
        terminal.wait_root("idle");
        terminal.press(ENTER);
        terminal.wait_root("done You said after a while: hello");
        assert_eq!(wire.prompts().len(), 1, "{args:?}");
    }
}

#[test]
fn a_session_that_is_come_back_to_here_is_in_its_mode_again() {
    let wire = Wire::of("mode-here");
    let mut terminal = gone_on_with(&["--mode", "plan"], &wire);
    terminal.wait_screen("High • Plan");
    terminal.press(&format!("/new{ENTER}"));
    terminal.wait_screen("High • Agent");
    terminal.press(&format!("/resume calm-otter{ENTER}"));
    terminal.wait_screen("High • Plan");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_root("done You said after a while: hello");
    let set = wire.sent("session/set_mode");
    assert_eq!(set.iter().map(|sent| &sent["modeId"]).collect::<Vec<_>>(), ["plan", "plan"]);
}

/// The arguments of the client in each command it told the terminal, up to those of the agent.
fn commands(terminal: &mut Terminal) -> Vec<Option<String>> {
    let resumes = terminal.wait("the commands", |held| Some(held.resumes.clone())).unwrap_or_default();
    let of = |(cwd, words): (String, Vec<String>)| {
        assert_eq!((&*cwd, &*words[0]), (env!("CARGO_MANIFEST_DIR"), env!("CARGO_BIN_EXE_cadenza-acp")));
        let end = words.iter().position(|word| word == "--").expect("the agent's");
        assert_eq!(words[end + 1], fake_agent());
        words[1..end].join(" ")
    };
    resumes.into_iter().map(|command| command.map(of)).collect()
}

#[test]
fn the_terminal_is_told_how_to_go_on_until_the_person_leaves() {
    let mut terminal = Terminal::start(&["--modes"]);
    terminal.wait_root("idle");
    terminal.wait_screen("High • Agent");
    assert_eq!(commands(&mut terminal), [], "there is nothing to go on with yet");
    terminal.press(&format!("environment{ENTER}"));
    terminal.wait_root(r#"done {"OSC7577_TOKEN":""}"#);
    terminal.press(&format!("/mode plan{ENTER}"));
    terminal.wait_screen("High • Plan");
    terminal.press(&format!("/new{ENTER}"));
    terminal
        .wait("a session with nothing in it", |held| held.resumes.len() == 3 && held.root().as_deref() == Some("idle"));
    terminal.press(&format!("/resume calm-otter{ENTER}"));
    terminal.wait_screen("in which mode?");
    let first = |mode: &str| Some(format!("--resume sess/root:1 --mode {mode}"));
    let expected = [first("default"), first("plan"), None, Some("--resume calm-otter".to_owned())];
    assert_eq!(commands(&mut terminal), expected);
    terminal.press(&format!("{DOWN}{ENTER}"));
    terminal.wait("the mode that was agreed to", |held| held.resumes.len() == 5);
    assert_eq!(commands(&mut terminal)[4].as_deref(), Some("--resume calm-otter --mode default"));
    terminal.press(&format!("/quit{ENTER}"));
    terminal.wait("the end", |held| held.resumes.len() == 6);
    assert_eq!(commands(&mut terminal)[5], None);
}

#[test]
fn a_session_the_person_did_not_leave_is_there_to_go_on_with() {
    let wire = Wire::of("resume-kept");
    let mut terminal = gone_on_with(&["--mode", "plan"], &wire);
    terminal.wait_screen("High • Plan");
    let killed = std::process::Command::new("kill").args(["-TERM", &terminal.pid().to_string()]).status().unwrap();
    assert!(killed.success());
    terminal.wait_screen("To go on with this session");
    assert_eq!(commands(&mut terminal), [Some("--resume calm-otter --mode plan".to_owned())]);

    let mut lost = Terminal::resume("lost-fox");
    lost.wait_root("error No such session");
    lost.wait("the end of it", |held| held.resumes.len() == 2);
    assert_eq!(commands(&mut lost), [Some("--resume lost-fox".to_owned()), None], "it is not tried again");
}

#[test]
fn earlier_prompts_come_back_and_the_arrows_go_through_the_conversation() {
    let mut terminal = started("work");
    terminal.wait_root("done Mended.");
    terminal.press(&format!("second{ENTER}"));
    terminal.wait_root("done You said: second");
    terminal.press(&UP.repeat(12));
    terminal.wait("the start of it", |held| !held.shows("You said: second"));
    terminal.press(&DOWN.repeat(12));
    terminal.wait_screen("You said: second");
    terminal.press(&format!("unsent{CTRL_P}{CTRL_P}!"));
    terminal.wait_screen("work!");
    terminal.press(&format!("{CTRL_N}{CTRL_N}"));
    terminal.wait_screen("unsent");
}

#[test]
fn a_terminal_that_does_not_know_the_protocol_is_sent_no_report() {
    let mut terminal = Terminal::run(&[], Some(""), "");
    terminal.wait_screen("(fake_agent) Fake 1 • High");
    terminal.press(&format!("hello{ENTER}"));
    terminal.wait_screen("You said: hello");
    let (code, log) = terminal.leave();
    assert_eq!((code, log), (0, Vec::new()));
}

#[test]
fn what_was_typed_before_the_client_was_ready_is_in_the_draft() {
    let mut terminal = Terminal::run(&[], Some(FULL_REPLY), "typed ahead");
    terminal.wait_screen("typed ahead");
    terminal.wait_root("idle");
    terminal.wait("a clean draft", |held| !held.shows("7501") && !held.shows("62;c"));
}

#[test]
fn a_terminal_that_answers_nothing_is_not_waited_for_long_and_loses_no_key() {
    let mut terminal = Terminal::run(&[], None, "typed ahead");
    terminal.wait_screen("typed ahead");
    terminal.wait_screen("(fake_agent) Fake 1 • High");
    assert!(terminal.leave().1.is_empty());
}

#[test]
fn what_the_tools_did_is_shown_and_all_of_it_when_asked_for() {
    let mut terminal = started("work");
    terminal.wait_root("done Mended.");
    terminal.wait_screen("cargo test parser");
    terminal.wait_screen("… 3 earlier lines");
    terminal.wait_screen("$0.076 9.7%/272k");
    terminal.press(CTRL_O);
    terminal.wait_screen("test parser::case_1 ... ok");
    terminal.press(PAGE_UP);
    terminal.wait_screen("+     let end = (start + len)");
    terminal.wait_screen("Read src/parser.rs:40-88");
}

#[test]
fn a_terminal_that_closes_ends_the_client_and_its_agent() {
    let mut terminal = started("wait");
    terminal.wait_root("working sleep");
    let agent = children_of(terminal.pid());
    assert_eq!(agent.len(), 1, "{agent:?}");
    terminal.close();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while terminal.is_running() || is_alive(agent[0]) {
        assert!(std::time::Instant::now() < until, "still there");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // It ends in order, whether it hears of it first or finds that it cannot draw.
    let exit = terminal.exit();
    assert!(exit.signal().is_none() && exit.exit_code() < 2, "{exit:?}");
}

fn children_of(pid: u32) -> Vec<u32> {
    let found = std::process::Command::new("pgrep").args(["-P", &pid.to_string()]).output().expect("pgrep");
    String::from_utf8_lossy(&found.stdout).lines().filter_map(|line| line.parse().ok()).collect()
}

fn is_alive(pid: u32) -> bool {
    std::process::Command::new("kill").args(["-0", &pid.to_string()]).output().is_ok_and(|out| out.status.success())
}

const ALL: &str = r#"{"loadSession": true, "sessionCapabilities": {"list": {}, "close": {}}}"#;

#[test]
fn a_subagent_that_was_cancelled_asks_for_nothing_any_more() {
    let wire = Wire::of("cancelled");
    let mut terminal = wire.start(&[], ALL);
    terminal.wait_root("idle");
    terminal.press(&format!("stop a subagent{ENTER}"));
    terminal.wait_root("done Stopped it");
    terminal.wait("only the session's record", |held| {
        held.log.iter().any(|told| told.starts_with("agent-1: blocked permission"))
            && held.records.keys().eq([""])
            && !held.shows("asks for permission")
    });
    // What would have allowed it.
    terminal.press(&format!("{DOWN}{ENTER}Hello{ENTER}"));
    terminal.wait_screen("You said: Hello");
    assert_eq!(wire.answers(), [(101, "cancelled".to_owned())]);
}

#[test]
fn a_subagent_that_goes_on_can_still_be_answered_once_the_turn_is_stopped() {
    let wire = Wire::of("goes-on");
    let mut terminal = wire.start(&[], ALL);
    terminal.wait_root("idle");
    terminal.press(&format!("ask beside a subagent{ENTER}"));
    terminal.wait_root("blocked permission cargo publish");
    terminal.wait_screen("Reviewer asks for permission (+1 more)");
    terminal.press(&format!("{TAB}{ESC}"));
    terminal.wait_root("idle");
    terminal.wait("the subagent's question alone", |held| {
        held.shows("Reviewer asks for permission") && !held.shows("more)") && held.records["agent-1"].state == "blocked"
    });
    assert_eq!(wire.answers(), [(102, "cancelled".to_owned())]);

    terminal.press(&format!("{TAB}{DOWN}{ENTER}"));
    terminal.wait("the subagent at work", |held| held.records["agent-1"].state == "working");
    terminal.press(&format!("Hello{ENTER}"));
    terminal.wait_screen("You said: Hello");
    assert_eq!(wire.answers(), [(102, "cancelled".to_owned()), (101, "yes".to_owned())]);
    assert_eq!(wire.methods().iter().filter(|method| *method == "session/cancel").count(), 1);
}

#[test]
fn a_session_that_was_left_has_no_part_in_the_next() {
    let wire = Wire::of("left");
    let mut terminal = wire.start(&[], r#"{"loadSession": true}"#);
    terminal.wait_root("idle");
    terminal.press(&format!("leave a subagent{ENTER}"));
    terminal.wait_root("done It goes on");
    terminal.press(&format!("/new{ENTER}"));
    terminal.wait("another session", |held| root(&held.log).ends_with(&["idle", "clear", "idle"]));
    terminal.press(&format!("Hello{ENTER}"));
    terminal.wait_root("done You said: Hello");
    terminal.wait("nothing of the one before", |held| {
        !held.shows("Late") && !held.shows("asks") && !held.log.iter().any(|told| told.contains("blocked"))
    });
    // Three sessions ask twice each, before the next is open and after.
    let answers = wire.answers();
    assert_eq!(answers.iter().map(|(id, _)| *id).collect::<Vec<_>>(), (101..=112).collect::<Vec<_>>());
    assert!(answers.iter().all(|(_, said)| said == "cancelled" || said == "cancel"), "{answers:?}");
    assert!(!wire.methods().contains(&"session/close".to_owned()));
}

#[test]
fn an_agent_that_cannot_load_a_session_is_not_asked_to() {
    for (at, capabilities) in ["{}", r#"{"loadSession": false}"#].into_iter().enumerate() {
        let wire = Wire::of(&format!("load-{at}"));
        let mut terminal = wire.start(&["--resume", "calm-otter"], capabilities);
        terminal.wait_root("error fake_agent cannot go on with earlier sessions.");
        terminal.wait_screen("/new starts another session.");
        terminal.wait("no way to try again", |held| !held.shows("tries again"));
        assert_eq!(wire.methods(), ["initialize"]);
        terminal.press(&format!("/new{ENTER}"));
        terminal.wait_root("idle");
        assert_eq!(wire.methods(), ["initialize", "session/new"]);
    }
    let wire = Wire::of("load");
    let mut terminal = wire.start(&["--resume", "calm-otter"], r#"{"loadSession": true}"#);
    terminal.wait_root("idle");
    terminal.wait_screen("Any time.");
    assert_eq!(wire.methods(), ["initialize", "session/load"]);
}

#[test]
fn a_command_there_is_no_use_for_is_not_said_to_the_agent() {
    let wire = Wire::of("no-use");
    let mut terminal = wire.start(&[], "{}");
    terminal.wait_screen("Fake 1 • High");
    terminal.press(&format!("/model fake 2 mini{ENTER}"));
    terminal.wait_screen("(fake_agent) Fake 2 Mini");
    terminal.press(&format!("/effort{ENTER}/resume{ENTER}hello{ENTER}"));
    terminal.wait_root("done You said: hello");
    assert_eq!(wire.methods(), ["initialize", "session/new", "session/set_config_option", "session/prompt"]);
}

#[test]
fn a_question_names_every_file_that_is_to_change() {
    let mut terminal = started("edit two");
    terminal.wait_screen("asks for permission");
    terminal.wait("both files", |held| held.shows("/work/a/mod.rs") && held.shows("/work/b/mod.rs"));

    let mut terminal = started("edit two at length");
    terminal.wait_screen("all of it is above");
    terminal.wait("both files", |held| held.shows("/work/a/mod.rs") && held.shows("/work/b/mod.rs"));
}
