# Cadenza

**One terminal for any ACP agent.**

Cadenza is a terminal client for coding agents that speak the
[Agent Client Protocol](https://agentclientprotocol.com/protocol/v1/initialization) (ACP v1): Claude
Code, Codex, Antigravity, Devin, Grok, Kimi, Muse, OpenCode, Qwen, Vibe, or any other ACP command. The
keys, the MCP servers and the permission prompts are the same with all of them.

- **It leaves your setup alone.** Cadenza never edits an agent's or a project's configuration.
- **Sessions come back as you left them,** including the mode, which some agents silently change.
- **Another program can drive it,** with or without a terminal, and learns what the agent accepted before
  the first prompt is sent.
- **It speaks two terminal protocols.** Over [OSC 7501](#status-osc-7501) the terminal knows whether the agent is
  working, blocked, done or failed. Over [OSC 7577](#bringing-the-session-back-osc-7577) it can bring the session
  back after it was closed or crashed.

**[Agent capability matrix](COMPATIBILITY.md#agent-capability-matrix)**: what each agent can do through Cadenza, and what a
program can control.

More: [Host API](crates/cadenza-host/README.md) ·
[Comparison with Hydra and acpx](COMPATIBILITY.md#cadenza-hydra-and-acpx) · [Evaluation](EVALUATION.md)

## Install

You need at least one [agent](#agents).

Download the [latest release](https://github.com/ngvoicu/cadenza/releases/latest) for your computer, unpack it and put
`cadenza-acp` in a folder of your `PATH`. There is one for macOS on Apple silicon, one for macOS on Intel, one for
Linux on x86_64 (glibc 2.34 or newer) and one for Linux on ARM64 (glibc 2.39 or newer). Those for macOS are not signed
with an Apple certificate: if macOS refuses to start the program, run `xattr -d com.apple.quarantine cadenza-acp`.

Or build it, with Rust 1.95 or later:

```sh
cargo install --git https://github.com/ngvoicu/cadenza cadenza-acp --locked
```

Cadenza is developed on macOS and tried there with real agents. On Linux the project's tests pass, with a simulated
agent. Windows is not supported.

## Use

```sh
cadenza-acp                       # choose from the agents you have installed
cadenza-acp claude                # start one by name
cadenza-acp -- my-agent acp       # any other ACP command
cadenza-acp claude --resume ID    # go on with a session; the full command is printed when you quit
cadenza-acp --help                # show usage (also -h)
cadenza-acp --version             # show the name and version (also -V)
```

| Key | Effect |
|---|---|
| Enter · Ctrl+J | send · new line |
| `/` | open the command menu; Tab completes, Esc closes |
| `@` · Ctrl+V | [attach](#files-and-images) a file from the project · the image or files on the clipboard |
| Ctrl+F | [search](#search-and-copy) the conversation |
| Shift+Tab · Ctrl+T | next effort level · next mode |
| Ctrl+L | list the models |
| Tab | move the keys between your draft and the agent's request |
| Ctrl+O | show everything the tools wrote and changed, or only the essentials |
| ↑ ↓ · Enter | choose · confirm. In permission prompts nothing is preselected. |
| ↑ ↓ · wheel · PgUp PgDn | scroll. In a draft of several lines, ↑ ↓ move the cursor first. |
| Ctrl+P · Ctrl+N | previous · next prompt |
| Esc | stop the turn, or dismiss the question |
| Ctrl+C | stop the turn, then clear the draft, then quit |
| Ctrl+D | quit, if the draft is empty |

A request from the agent takes the keys only when your draft is empty and no menu or search is open. A
permission prompt shows the whole command, or every change under the full path of the file.

### Commands

| Command | Effect |
|---|---|
| `/model` · `/effort` · `/mode` | choose the model, the effort level, the working mode |
| `/copy` | copy an answer, or the code in it |
| `/new` · `/resume` · `/quit` | new session · an earlier one from this folder · leave |

`/model swe 2.1` opens the list filtered, and `/effort high` applies the value directly. Every other
setting that the agent announces has a command of its own. The menu lists only what the agent can do,
and shows only values that it has confirmed.

The agent's own commands are in the same menu. If one has the name of a Cadenza command, type two
slashes: `//model` reaches the agent as `/model`.

### Resuming a session

`/resume` and `--resume` use the agent's own history. If the session cannot be opened, Cadenza says why
and does not create another in its place. Once you leave a session, nothing it still sends is shown in the
new one, and its late requests are cancelled.

Some agents reopen a session in a different mode, sometimes a more permissive one, without saying so. The
command printed when you quit therefore includes the mode: `cadenza-acp codex --resume ID --mode agent`.
Cadenza restores it and checks the agent's answer before the first prompt goes out. If it does not know the
earlier mode, or cannot restore it, it shows the current one and sends nothing until you accept it or
choose another.

### Files and images

`@` at the start of a word lists the files of the current folder, without those ignored by git. Any part
of the path matches. Ctrl+V attaches the image on the clipboard, or files copied in Finder.

| Attachment | What the agent gets |
|---|---|
| A file | a link (`resource_link`). The agent reads it with its own tools and permissions. |
| A text file of up to 64 KiB, with Qwen | its whole text, because Qwen [drops some linked files without a word](EVALUATION.md#files-and-images) |
| A PNG, JPEG, GIF or WebP image | the image itself, if the agent accepts images |

The line below the draft says what will be sent: `file` for a link, `image` or, with Qwen, `its whole text`.
With Qwen, a longer file, or one that is not text, says `link, may be dropped`. The text goes whole even if
the file is outside the folder or in an ignore file; erase its name if it should not.

An attachment lasts as long as its name in the text: Backspace right after the name removes both. Ctrl+P
brings back a prompt with its attachments. If a file is gone or cannot go as shown, or the agent takes no
images, nothing is sent and the draft is kept. Images are sent at full size.

On macOS use Ctrl+V: Cmd+V pastes only text, because that is all the terminal passes on.

### Search and copy

Ctrl+F searches what is shown, upwards from where you are and ignoring case, including the history of a
resumed session. Enter or ↑ goes to the previous match and ↓ to the next. To search the full output of
the tools, show it first with Ctrl+O.

`/copy` lists the agent's answers and each block of code in them; `/copy rust` lists only the Rust code.
You get the original text, without colours or line breaks added by the screen. On Linux with X11, copied
text is lost when Cadenza exits unless a clipboard manager is running.

## Agents

| Name | What it runs |
|---|---|
| `agy` | Google Antigravity: `agy acp --process-per-session` |
| `claude` | Claude Code, through the `claude-agent-acp` adapter |
| `codex` | Codex, through the `codex-acp` adapter |
| `devin` | `devin acp --process-model in-process` |
| `grok` | `grok --no-auto-update agent stdio` |
| `kimi` | Kimi Code: `kimi acp` |
| `muse` | `muse acp` |
| `opencode` | `opencode acp` |
| `qwen` | Qwen Code: `qwen --acp` |
| `vibe` | `vibe-acp` |

They do not all support the same things: see the
[Agent capability matrix](COMPATIBILITY.md#agent-capability-matrix).

Cadenza installs nothing. If an agent's program is missing, it says which one. Claude Code and Codex need
an adapter, which requires Node.js:

```sh
npm install -g @agentclientprotocol/claude-agent-acp
npm install -g @agentclientprotocol/codex-acp
```

Each adapter comes with its own copy of the agent. To use the one you installed, set
`CLAUDE_CODE_EXECUTABLE` or `CODEX_PATH`. Adapters 0.119.2 and 2.17.0 ask for at least Claude Code 2.1.327
and Codex 0.166.0.

**Signing in** stays with the agent. When it asks, you choose the method. If that is a command of the
agent, it gets the terminal until it finishes, and then your conversation and draft come back. The panel shows
that command before you confirm it, with the arguments and the names of the variables it adds. The values of
variables, and arguments that look like keys, tokens or passwords, are replaced by `•••`. A short secret with
nothing that names it as one is not recognised.

### Adding your own

List them in `~/.config/cadenza/agents.json`, or in `cadenza/agents.json` under `XDG_CONFIG_HOME` if that is
set:

```json
{
  "agents": {
    "work": { "command": "my-agent", "args": ["acp"], "env": { "MY_AGENT_PROFILE": "work" } }
  }
}
```

`cadenza-acp work` now starts it. An entry with a known name, such as `devin`, replaces the built-in one.
`args` and `env` are optional. A mistake in the file stops the start, with the exact reason.

### Your configuration stays yours

Cadenza does not create, edit, replace or delete the configuration of an agent or a project: `AGENTS.md`,
`CLAUDE.md`, `settings.json`, `config.toml` and the like, not even temporarily. It installs no hooks, skills
or extensions there. It works only through ACP, through the arguments and environment of the process it
starts, through MCP servers given to the session and, where needed, a temporary folder of its own.
Anything that would need more is reported as unavailable.

The agent still writes its own history, sign-in and state, as it does when you start it directly. If you
choose a permanent answer in the terminal, such as “always allow”, some agents save it in the project's
settings. [What was compared, for each agent](EVALUATION.md#configuration-files-are-left-alone)

## MCP servers

The servers in `~/.config/cadenza/mcp.json` (or `cadenza/mcp.json` under `XDG_CONFIG_HOME`) are given to
every agent you start, in addition to its own:

```json
{
  "mcpServers": {
    "browser": { "command": "npx", "args": ["-y", "@playwright/mcp@0.0.88", "--headless", "--isolated", "--output-dir", "/tmp/cadenza-browser"] },
    "docs": { "url": "https://example.com/mcp", "headers": { "Authorization": "Bearer …" } }
  }
}
```

Without `--headless`, that browser has a window. A program can also have `env`. A relative path, such as `./bin/server`, starts from the current folder.
Values are passed on exactly as written; variables are not expanded. The file is read at startup, and the
conversation begins with the names of the servers given to the agent.

With **Antigravity** and **Vibe**, give a server that keeps something between calls, such as a browser, as a
`command` and not by `url`. By address, Vibe opens a new session for each call, and Antigravity can wait for
good. [What was tried](EVALUATION.md#mcp-servers)

The agent decides when to ask for permission, and some rarely do:

- **OpenCode** does not ask before MCP tools by default. Add a
  [rule to its configuration](EVALUATION.md#opencode) to make it ask.
- **Grok** takes over the automatic mode of Claude Code if `defaultMode` is `auto` in
  `~/.claude/settings.json`.
- **Muse** has a model that approves tools by itself. To be asked instead, [add an agent](#adding-your-own) with
  `"env": {"MUSE_DISABLE_APPROVAL_JUDGE": "1"}`. [What it then asks](COMPATIBILITY.md#what-runs-without-a-question)
  depends on its mode. It also starts the servers it is given only in folders it trusts. To trust every folder, the
  agent's `args` are `["acp", "--trust-workspace"]`; Muse then also reads the project's rules and skills.

## Driving it from another program

An application can start `cadenza-acp`, send prompts, follow what happens and answer the agent's
requests. It can also set the system prompt, the tools and what is inherited from the user, as far as the
agent allows, or only name the tools that may run without anyone watching. A report says what was applied before
any prompt is sent.

| Command | How it works |
|---|---|
| `cadenza-acp --headless` | without a terminal, over stdin and stdout |
| `cadenza-acp --host SOCKET` | next to a terminal: the user sees the conversation and can type too, while the application listens on the socket |
| `cadenza-acp --headless --host SOCKET` | without a terminal, over the socket |

With a socket, the application can restart and [come back](crates/cadenza-host/README.md#when-the-host-goes-away) to the
same session.

In the conversation, the application's prompts are marked `[host]`. A request that the application answers is
shown in the terminal, but cannot be approved there.

[The contract](crates/cadenza-host/README.md), and the same session in
[TypeScript](crates/cadenza-acp/examples/host.ts), [Go](crates/cadenza-acp/examples/host.go),
[Rust](crates/cadenza-acp/examples/host.rs) and [Python](crates/cadenza-acp/examples/host.py).

## What the terminal is told

### Status: OSC 7501

Cadenza implements revision 0.4 of the
[Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status). It asks the terminal
once at startup. If there is no answer, it reports nothing.

| What happens | Status of the session |
|---|---|
| The session is not open yet | none |
| The agent is waiting for you | `idle` |
| A turn is running | `working`, with the current step or tool, and `progress` if there is a plan |
| It needs a permission, an answer or a sign-in | `blocked`, with `permission`, `question` or `auth` |
| The turn ended normally | `done`, with the first line of the agent's last message |
| A limit, a refusal, an error, or the agent stopped | `error`, with the reason |
| The turn was cancelled | `idle` |
| You press a key after `done` or `error` | `idle`; it stays `error` if the agent has stopped |
| Cadenza exits | `clear` |

Each subagent announced through
[`subagent_update`](https://agentclientprotocol.com/protocol/v1/subagents) has a record of its own, such as
`agent-1` or `agent-1/agent-2`. If one waits for a permission, that one is `blocked` and the session stays
`working`. Esc stops the turn, but a subagent's request stays until you answer it or the agent says that the
subagent has stopped.

If the agent goes on by itself after the turn has ended, the status stays `done`: ACP v1 does not say when
such work finishes.

### Bringing the session back: OSC 7577

A terminal that knows the
[Program Resume Protocol](https://www.superlogical.com/rex/docs/build/program-resume), revision 0.6, can
start Cadenza again after it was closed or crashed. Cadenza reports the full command, with the agent, the
session and the mode, and updates it when they change. The session returns with its history, without
sending a prompt. When you quit, the command is withdrawn.

A session in which nothing has been said yet is not reported, and neither is one started by another
program. The command includes any agent arguments you wrote after `--`, and the terminal may save it, so
keep secrets out of them. Environment variables are not part of it. The token that signs the reports stays
with Cadenza; the agent never gets it.

Rex runs only commands it has a rule for. In `~/.config/rex/init.lua`:

```lua
local word = rex.match.name
rex.set("resume.trust.cadenza", { command = { "cadenza-acp", word, "--resume", word } })
rex.set("resume.trust.cadenza-mode", {
  command = { "cadenza-acp", word, "--resume", word, "--mode", word },
})
```

These rules match `cadenza-acp <agent>` found through `PATH`. If you start Cadenza by its path, the rule must
have that path. A command after `--` needs a rule of its own. Keep the mode in `command`: with it in `flags`,
Rex 1.0.1 took the mode from the command Cadenza was first started with, not from the one it reported.

### Links

Links in answers open from the terminal through OSC 8, usually with Cmd+click. If the text of a link shows a
different address from the real one, the real one is written next to it. Links to files stay plain text. In
Apple's Terminal the address is written after each link, to be opened with
[Cmd+double-click](https://support.apple.com/guide/terminal/trmlshtcts/mac); this has not been tried there yet.

## How it is built

```text
you ── terminal ── Cadenza ── ACP v1 / stdio ── agent ── model and tools
         ▲          │   ▲                         └── MCP servers from your list
         └── OSC ───┘   └── JSON-RPC ── another program, if it started the session
             7501: status · 7577: resume
```

The agent keeps the sign-in, runs the tools and stores the history. Cadenza runs no tools and saves
nothing. It starts one agent process and, on exit, stops only what it started. The agent's command and the
MCP servers come only from you, or from the program that started the session, never from the open project.

| Crate | Role | Uses |
|---|---|---|
| [`cadenza-osc7501`](crates/cadenza-osc7501/src/lib.rs) | status protocol: report, query, what changed | |
| [`cadenza-osc7577`](crates/cadenza-osc7577/src/lib.rs) | resume protocol: the signed command | |
| [`cadenza-core`](crates/cadenza-core/src/lib.rs) | session, conversation, requests, settings and policy, without a screen and without ACP | `cadenza-osc7501` |
| [`cadenza-acp-v1`](crates/cadenza-acp-v1/src/lib.rs) | the agent process, and translation from ACP v1 | `cadenza-core` |
| [`cadenza-host`](crates/cadenza-host/README.md) | translation between JSON-RPC and the session | `cadenza-core` |
| [`cadenza-acp`](crates/cadenza-acp/src/main.rs) | the program: command line, keys, screen, channel to another program | all five |

The layout and colours are those of Pi's `dark` theme. The footer shows the folder, branch, cost, context,
model, effort and mode, as far as the agent reports them.

### Development

```sh
cargo run -- claude
cargo test --workspace
cargo clippy --workspace --all-targets
```

The tests start the real client in a terminal that follows the specification strictly, with a
[simulated agent](crates/cadenza-acp/examples/fake_agent.rs). They also run the host examples, so they need
`python3`, `node` 22.18 or later, and `go`.

The scripts in `probe/` try real agents and other clients, isolated and without accounts. They are not part
of the tests: [how to run them](COMPATIBILITY.md#reproducing-this). One of them
[checks a new version of an agent](COMPATIBILITY.md#checking-a-new-version).

## License

[MIT](LICENSE)
