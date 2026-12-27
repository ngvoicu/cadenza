# Evaluation

What was tried with Cadenza, on which versions, and what came out. The runs are from 20 to 27 December 2026, on
macOS and Apple silicon.

For the short answer, agent by agent, see the [agent capability matrix](COMPATIBILITY.md#agent-capability-matrix).

[README](README.md) · [Host API](crates/cadenza-host/README.md) · [Compatibility and comparison](COMPATIBILITY.md)

Each section says which of these it used:

- **Real account:** the agent, its model and the sign-in are real. OpenCode needed no account: it ran with a free model.
- **Simulated model:** the agent, its adapter, Cadenza and the MCP server are real. The model is played by a local
  server that asks for tools on cue. The agent runs isolated: empty profile, no external network, no accounts. This
  shows what the agent does, not how well a model answers.
- **Simulated agent:** the [one in this repository](crates/cadenza-acp/examples/fake_agent.rs), also used by the tests.

**Contents:** [Why a new client](#why-a-new-client) · [Cost](#cost) ·
[Turns on real accounts](#turns-on-real-accounts) · [The full flow](#the-full-flow-with-a-simulated-model) ·
[Resuming after an effect](#resuming-after-an-effect) · [The mode after resuming](#the-mode-after-resuming) ·
[OpenCode](#opencode) · [Devin and Muse](#devin-and-muse) · [Driven by another program](#driven-by-another-program) ·
[Checks for the matrix](#checks-for-the-capability-matrix) · [New versions](#new-versions-of-an-agent) · [Rex](#bringing-the-session-back-in-rex) ·
[Configuration files](#configuration-files-are-left-alone) · [Files and images](#files-and-images) ·
[Agent behaviour worth knowing](#agent-behaviour-worth-knowing) · [Not checked](#not-checked)

## Why a new client

Before Cadenza was written, three existing clients were tried with a simulated agent, on 20 December:

| Client | What it offers | What was missing in that version | Start to `session/new`, median of 3 | Client memory, median of 3 |
|---|---|---|---:|---:|
| [acp-tui 0.12.0](https://github.com/FasterPHP/acp-tui), Apache-2.0 | full interface, permissions, history, resume | reported no status over OSC 7501 during a turn; always sent an empty MCP server list | 453 ms | 118.3 MiB |
| [Toad 0.6.20](https://github.com/batrachianai/toad), AGPL-3.0 | interactive interface, several sessions, resume | no OSC 7501 observed; always sent an empty MCP server list | 961 ms | 107.6 MiB |
| [acpx 0.27.1](https://github.com/openclaw/acpx), MIT | automation, JSON output, permissions, shared sessions | an interactive terminal interface | 172 ms | 88.1 MiB |

The MCP list decided it: a server for the current run could not reach the agent without editing the user's settings.
In acp-tui 0.13.0 the list was still fixed to empty when creating, loading and resuming a session, and no extension
point was found in its documentation. A diverging fork of about 61,000 lines would have cost more than a small client.
OSC 7501 was not the reason, since it could have been added there.

The figures come from a different setup than the ones for Cadenza below, so they are not comparable. For a direct
comparison with acpx and Hydra, see [Compatibility](COMPATIBILITY.md#cadenza-hydra-and-acpx).

## Cost

Measured with release builds on an Apple M4 Pro with 24 GB and macOS 27.0.1, while the computer was in use for other
things. The program is 13.6 MiB on disk.

### With real agents

25 December. Each agent was started 12 times through Cadenza and 12 times alone over ACP, taking turns, after two
warm-up pairs. The figures are medians, with the 95th percentile in brackets.

| | Vibe 3.2.7, alone | with Cadenza | Devin 3000.18.13, alone | with Cadenza |
|---|---:|---:|---:|---:|
| Start to session ready | 4.50 s (4.86) | 4.42 s (4.57) | 1.28 s (1.34) | 1.32 s (1.50) |
| Agent memory, idle | 298.8 MiB (301.2) | 298.5 MiB (299.9) | 90.4 MiB (121.1) | 91.9 MiB (107.1) |
| Agent memory, highest in a turn | 304.7 MiB (307.1) | 304.2 MiB (305.9) | 92.2 MiB | 92.6 MiB |
| Cadenza's memory, idle | | 4.1 MiB (4.2) | | 5.4 MiB (5.6) |
| Cadenza's memory, highest in a turn | | 4.3 MiB (4.3) | | 5.5 MiB |
| Processes, idle and in a turn | 2, 2 | 3, 3 | 1, 2 | 2, 3 |

**Cadenza adds one process and 4 to 6 MiB.** The start takes as long as the agent does: the differences are smaller than
those from one start to the next. After each run no process was left.

- **Vibe** ran isolated, with a simulated model. It has a second process that goes on loading for about 2 s after the
  session is open, so idle memory was read after 3 s.
- **Devin** ran on a real account with SWE-2.1 Medium, in an empty folder, with three turns each way. The load average
  rose from 11 to 92 meanwhile, from other programs.
- **The turns were one short answer,** without tools, servers or subagents, which add their own cost. Cadenza takes about
  14 MiB more from the first block of code it shows, for the syntax highlighting tables.

Memory is the physical footprint that macOS gives for each process, summed over the agent and all it started. Summed RSS
counts shared pages more than once: 46 MiB too much for Vibe, and 60 MiB for Devin.

### With the simulated agent

22 December, 30 starts after 3 warm-up ones, load average 6–18. Memory is RSS.

| | Median | p95 |
|---|---:|---:|
| Start to session ready, client and agent | 6.8 ms | 7.9 ms |
| The agent alone, until the session | 3.2 ms | 3.7 ms |
| Client memory, idle | 6.5 MiB | 6.6 MiB |
| Client memory, working, peak | 20.0 MiB | 20.4 MiB |
| Agent memory, idle | 2.2 MiB | 2.3 MiB |
| Agent memory, working, peak | 2.4 MiB | 2.4 MiB |

To repeat it, build with `cargo build --release --bins --examples` and run
`cadenza-acp -- target/release/examples/fake_agent` in a 120 × 40 pseudoterminal that answers the OSC 7501 query. The
session is ready when `state=idle` arrives. Read the memory of both processes with `ps` after 0.5 s, then send
`markdown` and `work` and keep the highest value of each.

## Turns on real accounts

### Devin, Vibe, OpenCode, Grok · 22 December

- **Devin 3000.18.2** with SWE-2.1 ran complete turns, with permissions given once. After a restart, a new process
  loaded the session, showed the history, kept the model and went on with a new turn.
- **Devin, Vibe 3.2.7 and OpenCode 2.6.7** were given the browser server `@playwright/mcp` 0.0.88 from `mcp.json`. Each
  opened a local page, pressed the button and said the word that appeared. The page's server recorded the click each
  time.
- **Grok 2.0.25** ran the turns in [Resuming after an effect](#resuming-after-an-effect), along with the other three.

### Antigravity, Claude Code, Codex · 23 December

One turn each, with the existing sign-in and personal configuration. The model was asked to use a tool of the test MCP
server once and to answer only with the value it returned.

| Agent and model | Mode | Permission | Calls | `done` | Resumed in a new process |
|---|---|---|---:|---|---|
| Antigravity 1.6.3, Gemini Neon High | `Default` | asked, given once | 1 | only the value | value in the history, no new call |
| Claude Code 2.1.355, adapter 0.119.2, Haiku 5.5 | `Manual` | asked, given once | 1 | only the value | the same |
| Codex 0.179.0, adapter 2.17.0, 6.3 Astra Low | `Workspace access` | asked, given once | 1 | only the value | the same, but [in another mode](#the-mode-after-resuming) |

### Muse, Grok · 23 December

| Test, through `cadenza-acp --headless` | Muse Code 1.5.4, `muse-wonder-1.0` |
|---|---|
| Turn without tools · cancel | yes · yes |
| Tool of the test MCP server, ordinary folder | the server is not started |
| The same tool, with `muse acp --trust-workspace` | one call, correct value |
| Permission request, in “Ask before unmatched actions” | none: it created and deleted files without asking |
| The same deletion, in “Deny unmatched actions” | refused by Muse, the file stayed |
| Resumed in a new process | full history, the name from the first prompt, no command run again |

Muse's help explains the missing question: a model approves the calls (`--approval-judge`, on by default). `muse acp`
does not accept the option that turns it off, but it reads `MUSE_DISABLE_APPROVAL_JUDGE=1` from its environment.

**With that variable,** Muse 1.5.5, directly over ACP on the account, 25 December, in “Ask before unmatched actions”:

- It asked for a tool of the test MCP server and for a shell command. What was refused with `reject_once` did not run,
  and what was allowed with `allow_once` ran once.
- The tool call names a server's tool in ACP's `name`, as `mcp__probe__ping`. The request itself has only the call's ID.
- `muse acp -c reasoning_effort="low"` starts, but nothing over ACP or in Muse's export shows which effort was used. So
  Cadenza does not offer it.
- Muse's settings, sign-in and list of trusted folders were the same afterwards.

**Grok 2.0.25** with `grok-4.7` opened the session and started the test server, but the account had reached its usage
limit. One later turn went through: it ran `touch` without asking and created the file. The others ended with `failed`
and Grok's reason. Started directly, without Cadenza, it gave the same message.

## Devin and Muse

27 December 2026 on macOS. Devin 3000.18.13 used SWE-2.1 Medium. Muse 1.5.5 used `muse-ember-1.1` except for the
first row for Muse below, on `muse-spark-1.3`. The first tests used ACP directly and the Host API at `5b1d377`.
The [follow-up with Devin](#devin-through-the-host) used the development build of 0.1.1.

### When the host gets a say

Each agent was asked to call `docs/fetch`, run `touch` and write a new file in the project. “Decided” means
Muse asked its own model, which allowed the call. “Ran” means the tool ran without a question.

| Agent and mode | Server | Command | Write |
|---|---|---|---|
| Devin `accept-edits` | asked | asked | ran |
| Devin `smart` | ran | ran | ran |
| Muse `onRequest` | decided | ran | ran |
| Muse `promptUnmatched` | decided | decided | ran |
| Muse `onRequest`, judge off | asked | ran | ran |
| Muse `promptUnmatched`, judge off | asked | asked | ran |
| Muse `denyUnmatched`, judge off | asked, then refused | asked, then refused | ran |

Devin in `ask` disabled commands, writes and server tools that could make changes. In `plan` it could write plans
and asked to leave the mode. Devin offered `plan_bypass` as a one-time answer. The host received only
`plan_accept_edits` and `reject_once`. A refusal kept Devin in `plan`. No cloud setup form appeared.

Muse ran in a trusted folder. Turning the judge off meant starting it with `MUSE_DISABLE_APPROVAL_JUDGE=1`. In
`denyUnmatched`, even `allow_once` ended in a refusal. A separate [check on 25 December](#muse-grok--23-december)
showed that both answers took effect in `promptUnmatched`.

### Which server gets the call

- **Devin** gave `_meta["cognition.ai/inferenceToolName"]`, for example `exec` or `mcp__docs__fetch`. A server call
  also had `cognition.ai/eventType` set to `mcp_tool_call`. Hyphens survived. Given `a__b` and tool `c`, Devin
  tried `b__c` on `a` and failed. Nothing said where the server came from. A clash with the user's settings was
  not tried.
- **Muse** put `mcp__docs__fetch` in `name` and `dev.muse` in `_meta`. The request gave just the call ID.
  In a trusted project, the built-in `echo` provider showed what happens with two servers. For an exact name
  clash in `.mcp.json`, `session/new` failed with `session_mcp_name_conflict`. For `my.docs` in the project and
  `my_docs` in the session, both received `tools/list`. The project got `mcp__my_docs__fetch` and the session got
  a suffix. A hyphen or a space caused the same problem, as did punctuation in tool names. Case was preserved.
- **Muse's user settings** were tested separately, offline with `muse acp --provider echo` and a temporary home.
  `muse mcp list --user --json` confirmed the entry in `.config/muse/settings.json`. The same name in `session/new`
  gave the same error. A different name, a near match and no user entry all allowed the session to open. The
  folder was untrusted, so no server ran in this check.

### What came through

- **Settings.** Through the Host API, Devin confirmed `effort` as `thought_level` set to `low`. Muse reported
  `muse-ember-1.1` for the model requested by the host. Its export confirmed the model used.
- **Questions.** Devin through the host and Muse directly over ACP asked for a choice and used the selected answer.
  Devin gave the description of each choice in `_meta["cognition.ai/description"]`. Given the test server's
  `elicitation/create`, Devin declined immediately. Muse left the server waiting until the 120 second timeout.
  Neither passed that question to the client.
- **Subagents.** Both started a reader that found the fact in a file. Devin sent `cognition.ai/subagent_started`
  and `cognition.ai/subagent_completed`. Adding `cognition.ai/subagentSupport` to the client's `_meta` also
  brought the reader's thoughts, tool calls and text, marked with `cognition.ai/subagent_context`. A usage update
  with `parentAgentId` set to `root` belonged to the main session. Muse sent a
  title and changes to `dev.muse.subagent.controlStatus`, with no messages or tools from inside. Its call stayed
  `in_progress` even at `resultReady`.
- **History.** Cadenza was killed at the first request for permission to call `docs/fetch`. Both agents replayed
  the interrupted prompt through the host in a new process, without a new prompt. The server had listed its tools
  but had no call to `fetch`.
- **Files and browser.** Through the host, both agents returned the contents of a file sent with `embed` without
  calling tools. Muse read a file sent with `files`. With the judge off in `promptUnmatched`, Muse navigated to a
  local page, inspected it, clicked and inspected it again using Playwright MCP and headless Chrome. The host
  allowed each of the four requests once. The web server recorded `/clicked`.

### Devin through the host

27 December, Devin 3000.18.13, SWE-2.1 Medium in `accept-edits`. The host supplied a server with a fresh name,
required `approve` for `allow_tool` and set `requests.permissions` to `refuse`. Accepting just `servers` at `release`
gave `unmet`. Accepting `approve` too let the turn begin. Asked to use both tools and run `touch`, Devin got
`allow_once` for `allow_tool` and `reject_once` for `block_tool` and `exec`. The server recorded only the listing
and one call to `allow_tool`. No file was created.

The server saw no `tools/list` during the second the host waited before `release`. Devin first asked for the list
during the first turn. In a separate check, the host called `start` with a server and sent no prompt. The server
had the listing request within 0.1 seconds of the reply with Antigravity 1.6.4, Claude adapter 0.119.2, Codex
adapter 2.17.0, Grok 2.0.25, Kimi 2.10.2, OpenCode 2.6.7, Qwen 0.21.10 and Vibe 3.2.7 with a simulated model,
and Muse 1.5.5 with `echo` in a trusted folder.

Asked to send a reader to `fact.txt`, Devin showed the host a subagent starting and finishing. The reader's
thoughts, `read` call, usage and reply belonged to that subagent. The main reply and main usage stayed apart.

A second subagent tried `touch subcmd.txt`. Devin marked the tool call with the child's ID but asked permission
in the main session with only the call ID to connect the two. The host got the request there without the command
or tool name. That was fixed and tried again the same day, with Devin sending the same messages. The request came
under the subagent with `exec`, its title and the command. The host allowed it once and the file was there. Another
subagent called the tool named in `approve`, with every other request refused. It got `allow_once` by the policy and
the tool ran once.

The host also sent `cancel` while a subagent waited for its answer. Devin marked the call as failed and ended the
turn within 11 ms. The subagent went on in the background for 2.8 seconds and then withdrew the request, which the host
saw as closed by the agent. The command never ran, and the next prompt in the session was answered.

### Replaying the messages

With the examples built, `cargo test --test host -- devin muse` replays shortened messages. An ID alone could
identify a running call, including a simulated server call by a Devin subagent. A finished or replayed call could
not identify a new request. Muse 1.5.5 got `profile` for `docs/fetch` and `none` for names with punctuation.
Muse's automatic approvals were tested only by replay.

## The full flow, with a simulated model

22 December: Antigravity 1.6.2, Claude (adapter 0.119.2 with Claude Code 2.1.355), Codex (adapter 2.17.0 with Codex
0.179.0), Kimi 2.10.2 and Qwen 0.21.10. The results were the same for all five, except where noted. With Qwen 0.31.0
only permissions, cancelling and resuming were run.

| Test | Result |
|---|---|
| Permission request while a draft is being written | `blocked`; the draft stays |
| Permission given once, then refused | one call, then none |
| Esc during the answer | `idle`; the request to the provider is dropped, and the next turn works |
| Quit, new process, `--resume` | history shown, the tool's value sent to the model, no new call |
| Client closed while a permission was asked, then resumed | no call |
| Client closed after the effect but before the answer, then resumed | one call |
| Resumed without the server in the list, then the model asks for its tool | no call |
| Agent killed during a turn | `error`, with the reason |
| Mode changed | the new value, confirmed by the agent |
| The provider says that the credit has run out | `error`, with the reason. Antigravity reports `done`; Codex says only “Codex turn failed”. |
| `/new`, then `/resume` of the first session | each has its own history, also in what the model receives |
| Two processes at once in the same folder | no mixing |
| Quit before the first turn | no session ID offered |
| Exit | no process left |

- **Model and effort** changed in Antigravity, Claude and Codex. Qwen 0.21.10 changed only the effort, because the
  profile had one model. Kimi offered no effort for the simulated model.
- **Subagents** had a status record of their own, with title and `done`, in Claude and Codex. They were not tried in the
  other three.
- **Signing in through a command** gave the terminal to Antigravity and Kimi, and Ctrl+C or a failure brought the panel
  back. A successful sign-in was checked only with the simulated agent.

## Resuming after an effect

22 December, real accounts for Devin 3000.18.2, Vibe 3.2.7 and Grok 2.0.25, and a free model for OpenCode 2.6.7. A test
MCP server returned a random word and logged every call. The results come from that log, not from what the agent said.

| Test | Devin, Vibe, OpenCode | Grok |
|---|---|---|
| Quit after the turn, new process, `--resume` | word shown, one call in all | the same |
| Resumed without the server, then asked for the tool | no call; the agent says it does not have it | the same |
| Resumed with the server, then asked for the tool | a second call, a new word | the same |
| Permission refused | no call | not checked: it did not ask |
| Client closed while a permission was asked, then `/resume` | no call | not checked: it did not ask |
| Client closed after the effect but before the answer, then `/resume` | one call | the same |
| Esc after the effect, then a new turn | one call, the session goes on | the same |
| `--resume` with an unknown ID | error with the reason, no session in its place | the same |

Each time the client closed, so did the agent and, if it had started, the server. The client was interrupted with
`SIGHUP`, which is what a terminal sends when it closes. `/mode` also changed the mode and back without a prompt: `Plan`
in Devin, Grok and OpenCode, `Ask` in Vibe.

**An agent's word is not proof.** After the interruption that followed the effect, Devin said that the call had been
cancelled before it finished. The effect had already happened.

## The mode after resuming

23 December, simulated model, through `cadenza-acp --headless`. The session was put in each of the agent's other modes,
had one turn, and was resumed in a new process: once without asking for a mode, once with the mode in the policy.

| Agent | Not asked for: comes back in | Asked for |
|---|---|---|
| Claude, adapter 0.119.2 · Qwen 0.31.0 · Vibe 3.2.7 · Grok 2.0.25 | the mode it was left in | the same |
| Antigravity 1.6.3 | `default`, from both `plan` and `accept-edits` | the requested one |
| Codex, adapter 2.17.0 | the mode it was left in | the same |
| Codex, with `approval_policy` and `sandbox_mode` in the personal configuration | the one in the configuration, `agent-full-access` | the requested one |

None of them says that the mode is different. On a real account, Codex came back in `Full access` although the session
had been moved to `Workspace access`.

For the last row, the terminal client was run too, on a session left in `agent` (shown as “Auto review”; “Workspace
access” is `workspace-write`):

| Start | Result |
|---|---|
| `--resume ID --mode agent`, the command printed on exit | the mode is restored before the first request, which reached the model with `workspace-write` |
| `--resume ID` | a panel shows the current mode, `Full access`. A prompt sent then did not leave: no request to the model. After another mode was chosen, it left with `workspace-write`. |

## OpenCode

22 December, OpenCode 2.6.7 from the installed desktop app, separate profiles, no account. The model was DeepSeek V4.1
Flash 1214 Free; the displayed cost stayed at 0.

| Test | Result |
|---|---|
| Two conversations in one folder, A in `Plan` and B in `Build` | different IDs; each knows only its own marker |
| A → B → A → B in one process | the history and mode of each, nothing from the other |
| A and B resumed at the same time, in two processes | the history and mode of each; both go on without mixing |
| Permission refused, then given once | no call, then one call |
| Editing a file, with permission | the request shows the full path and the change; the file changed after approval |
| Tool used by a subagent, with permission | the request came after the end of the turn; one call after approval |
| Local page, through the browser | one click, the right word; status alternated between `working` and `blocked`, then `done` |
| Another model and back, in one session | model and effort levels are the confirmed ones; the conversation goes on |
| Exit when idle, during a tool, and with the browser open | every process stopped, 11 in the browser case |

**To be asked before MCP tools**, add a rule for each server to `opencode.json`. For a server named `vault`:

```json
{ "permission": { "vault_*": "ask" } }
```

By default OpenCode does not ask. The permission results above use such rules, and `"edit": "ask"` for editing.

- **MCP servers are shared by all sessions of a process.** A session created with an empty list used the server given to
  another one in the same folder. Cadenza gives the same list to every session of a process. A new process without the
  server no longer had it.
- **Subagents** report their own start, tools, thoughts, text, nested children, permissions and end through
  `opencode/session/child_update` once the client announces `clientCapabilities._meta["opencode/child-session-updates"]`
  (see [Subagents](#subagents)). A subagent's permission request now stays open under the subagent's session after the
  main turn ends.

## Driven by another program

23 December, a Python program using the [Host API](crates/cadenza-host/README.md).

### Without a policy

| Agent | Account or model | Turn | Permission asked and given once | Cancel |
|---|---|---|---|---|
| Antigravity 1.6.3, Claude (adapter 0.119.2), Codex (adapter 2.17.0), Kimi 2.10.2, Qwen 0.21.10 and 0.31.0 | simulated | yes | yes, for a tool of the host | yes |
| Vibe 3.2.7 | simulated | yes | yes, for `bash` | yes |
| OpenCode 2.6.7 | simulated | yes | yes, with the `ask` rule in the policy | yes |
| Grok 2.0.25 | simulated | yes | yes, for a tool of the host | yes |
| Devin 3000.18.2, SWE-2.1 | real | yes | yes, for a tool of the host | yes |
| Muse 1.5.4 | real | yes | no, Muse [approves by itself](#muse-grok--23-december) | yes |
| Grok 2.0.25 | real | one; the rest hit the account's limit | no, it ran `touch` without asking | no |

Each was also asked for something it cannot do. The start stopped with the exact reason, before any prompt.

Real turns with Devin, Grok, OpenCode and Vibe were also stopped with Esc in the terminal, on 22 December: see
[Resuming after an effect](#resuming-after-an-effect).

### What the agent may ask for

The agent is told at the start whether it may ask for forms, and whether it may offer to sign in by a command in the
terminal. The first is left out when the policy refuses forms, the second when sign-in does not go to a terminal. Eleven
installed versions were greeted both ways, in an empty profile and without an account:

| Agent | Without sign-in by a command |
|---|---|
| Antigravity 1.6.3 · Devin 3000.18.2 | its other ways stay |
| Claude, adapter 0.119.2 | no way is left |
| Qwen 0.31.0 | an API key in its place |
| OpenCode 2.6.7 | the same way, no longer marked as a command, though nothing happens when it is chosen |
| Kimi 2.10.2 | offers its command anyway; Cadenza refuses it |
| Codex, adapter 2.17.0 · Grok 2.0.25 · Muse 1.5.4 · Qwen 0.21.10 · Vibe 3.2.7 | offer none, so nothing changes |

Forms refused were compared with forms sent to the host, with a simulated model and all but Devin and Muse:

- **Permissions** for a tool of the host were asked for in the same way, and the tool ran after approval.
- **Claude** no longer offers `AskUserQuestion` to the model. The other tools stayed the same, as they did with every
  agent. According to the adapter's code, it also stops offering to retry on another model when the first one declines.
- **A form asked for by an MCP server** reaches the host with Claude, Codex and Grok (25 December, through
  `_x.ai/mcp/elicit`). With Grok, the server receives `accept` with the filled content, `decline` when declined or when
  `timeout` runs out, `cancel` or `decline` when the turn is cancelled (depending on whether `session/cancel` reaches
  Grok first), and `cancel` with `"forms": "refuse"` without asking anyone. With forms refused, Claude declines it and
  Codex cancels it, without the host. Antigravity cancels it either way, and Kimi, Qwen 0.21.10 and Vibe do not support
  it.
- **OpenCode** tells the server that it takes forms, but does not pass them on. The turn waits until it is cancelled.
- **Devin and Muse** were only greeted here. What they do with [a form](#what-came-through) was seen later.

### Whose a tool is, and approving it

23 December, simulated model. The host gave two servers, `docs` with `fetch` and `draw`, and `other` with a `fetch` of its
own. It asked for [`docs/fetch` to be approved](crates/cadenza-host/README.md#approving-chosen-tools) and for every other
request to be refused. The model called `docs/fetch`, `docs/draw`, `other/fetch` and the agent's own command.

ACP has a field for a tool's name, but none for whose it is. Each agent says it in its own way:

| Agent | Where it says it | `docs/fetch` | `docs/draw`, `other/fetch` | Its own command |
|---|---|---|---|---|
| Antigravity 1.6.3 | the input of `call_mcp_tool`: `ServerName`, `ToolName` | approved, ran | refused | refused |
| Claude, adapter 0.119.2 | `_meta.claudeCode.toolName` | approved, ran | refused | ran without asking; refused in `default` |
| Codex, adapter 2.17.0, in `workspace-write` and `read-only` | `_meta.is_mcp_tool_call`, with `server` and `tool` in the input | approved, ran | refused | failed: its sandbox does not start inside the one of the test |
| Grok 2.0.25 | `_meta["x.ai/tool"]`, with `tool_name` in the input | approved, ran | refused, and the turn ended | ran without asking |
| Qwen 0.21.10 and 0.31.0, in `default` | `_meta.toolName` | approved, ran | refused | refused |
| Vibe 3.2.7 | `_meta.tool_name` | approved, ran | refused | refused |
| Kimi 2.10.2 | only the title | refused | refused | refused |
| OpenCode 2.6.7 | the request is for `execute`, with the code | ran without asking | ran without asking | ran without asking |

- **The report** said `profile`, and `given` with Codex and `none` with Kimi and OpenCode.
- **The user's and the project's rules** reached the model as they do without `approve`.
- **Codex in `agent`,** the mode it begins in, had a model of its own judge each call. The host was not asked, and saw
  the judgement as a tool named “Guardian Review”.
- **Qwen in `auto`** asked, because its own model could not judge, with two ways to say yes once. Cadenza approved
  nothing.
- **A subagent's calls** were approved and refused in the same way with Claude, Codex, Grok and Vibe. With Qwen no
  subagent called a tool in this test.
- **The same server name in the user's settings.** Antigravity, Claude, Grok, Qwen and Vibe called the host's server, and
  Codex the user's. Nothing in Codex's requests tells them apart, but it [says at the start](#mcp-server-startup-failures)
  that the host's did not start.
- **Almost the same name:** `my_docs` from the host, and `my docs` or `my.docs` in the user's settings. Claude writes all
  of them as `my_docs` in the tool's name, and sometimes called the user's server. It does say which one it is when it
  asks, in `_meta.claudeCode.mcpServer`. At first Cadenza did not read that and approved the wrong one; a review of the
  code found it, and now only a server that the session was given is approved. Antigravity, Codex, Grok and Qwen give the
  exact name. Vibe does not start with two such names.
- **A rule of the user's in Claude:** with `deny` the tool was not there, with `allow` there was no question, and with
  `ask` nothing in the question showed that it came from a rule.

- **Codex with `approve` required, and the user's server of the same name.** `release` failed with `unmet` until the host
  accepted `approve`, and the prompt with `held`. The host's server was never asked for its tools, and the user's was. So
  the host could see it, did not accept, and the model was asked nothing. Without the user's server, the host's was
  asked for its tools before the first prompt; after `release` the tool was approved and ran. This was on 23 December.
  Now the clash is [reported](#mcp-server-startup-failures), and `release` fails whatever the host accepts.

With the simulated agent, tests also go through a name without a server, a name only in the title, a call that becomes
another tool's by the time it is asked for, a question with only permanent answers, a session that is still held, a new
session, and the host going away.
Nine faults put into the code on purpose were all noticed. [`verify.py`](COMPATIBILITY.md#checking-a-new-version)
checks `approve` on new versions too: a Claude made to leave out whose a tool is, and one made to name another server, both
failed it.

### A request that nobody answers

23 December, simulated model, no terminal. The model called a tool of the host's server, and the host answered nothing,
with a [`timeout`](crates/cadenza-host/README.md#a-request-that-nobody-answers) of 4 seconds. Agents in the mode that
[asks](COMPATIBILITY.md#what-runs-without-a-question).

| Agent | `request_closed` | The tool | The turn |
|---|---|---|---|
| Antigravity 1.6.3, Claude 0.119.2, Codex 2.17.0, Kimi 2.10.2, Qwen 0.21.10 and 0.31.0, Vibe 3.2.7 | `timeout`, `refused` | did not run | went on and `finished` |
| Grok 2.0.25 | `timeout`, `refused` | did not run | ended, `cancelled` |
| OpenCode 2.6.7 | none: it did not ask | ran | `finished` |

With the simulated agent, tests also go through a permission without `reject_once`, a form, a sign-in before `start` is
answered, and answers sent 6 milliseconds before the time is up to 2 after. Each request was closed once, and an answer
that came too late got `closed`.

Four agents were also started without any sign-in, network or account. Codex, Kimi and Qwen in both versions asked for
one before the session began: it was closed as `declined` in time, and `start` failed with “Authentication required”.
Claude opened a session, and asked after the first prompt. No form of a real agent was left to run out of time.

### A host that goes away

23 December, simulated model, a socket and no terminal. The host sent a prompt with a
[`key`](crates/cadenza-host/README.md#sending-a-prompt-only-once) and closed the channel without reading the response.
It listened on the socket again 3 seconds later. The eight agents above, Qwen in both versions:

- **The session was the same,** and the turn had gone on. The request for the tool was waiting in `reconnected`. With
  OpenCode, which does not ask, the tool had run and the turn had ended.
- **`find` and the repeated prompt** gave the same turn. The agent received one `session/prompt`, and the tool ran once.
- **A new prompt** was `held` until `release`.

Then Cadenza was killed while a tool waited for its answer, and a new one resumed the session. `find` said `unknown` for
that prompt and for one that had finished, and nothing was sent. With each of them the history had both prompts, also
the one that was cut off. Devin and Muse [kept a prompt that was cut off](#what-came-through) too.

With the simulated agent, tests also go through a running turn, `busy`, the same text under two keys, another call under
the same key, a file that has changed since, tools to approve while the host is away, and a host that does not come back:
the session then ends and leaves no process.

An independent review found three bugs, since fixed: a `release` sent just before the host went away could still let
tools be approved without it; the time to come back did not run out while something only listened on the socket; and
with a relative path Cadenza could look for the socket in the wrong place. To check the tests, nineteen faults were put
into the code on purpose, one at a time. Each made a test fail.

### Strict policy

Simulated model. The host asked for its own prompt, one tool that runs without asking (`draw`), one that asks (`erase`),
and nothing inherited. Its server also had a tool it did not list (`hidden`). The profile and the project contained
rules, skills, MCP servers and, where possible, a permission for `erase` to always run.

| Agent | Host's prompt | `draw` · `erase` · `hidden` | The user's and the project's settings |
|---|---|---|---|
| Claude, adapter 0.119.2 | replaces | runs · asks · refused | none in the requests |
| Qwen 0.21.10 and 0.31.0 | replaces | runs · asks · refused | none in the requests |
| Vibe 3.2.7 | appended | runs · asks · does not exist | the user's rules stay |

Vibe could still start another agent under this policy, through its tool that runs code. That was found and closed on 23
December: subagents are now off whenever a list of tools is asked for.

Results were the same after `/compact` and after resuming in a new process. The agents' own tools were requested too,
and with Claude and Qwen the user's servers as well: none ran. With these two, an unlisted tool that declares itself
read-only did not run either.

What the [report](crates/cadenza-host/README.md#the-report) says for each requirement, on the versions in the matrix:

| Requirement | `agent` | `profile` | `none` |
|---|---|---|---|
| Prompt added | Claude, Codex | Antigravity, Grok, OpenCode, Vibe | the others |
| Prompt replaced | Claude | Codex, Grok, OpenCode, Qwen | the others |
| Only the host's tools | – | Claude, OpenCode, Qwen, Vibe | the others |
| Without the user's settings, without the project's | – | Claude, OpenCode, Qwen | the others |

The report was compared with the requests that reached the model, for all but Devin and Muse:

- **Without a policy**, as a control, the user's rules reached the model with every agent, and the project's with all
  but Grok and Vibe. The agent's own shell command, called by the model, ran with every one.
- **The host's prompt** reached the model exactly where the report says `agent` or `profile`, also after resuming in a
  new process. With Grok 2.0.25 (25 December), an added prompt goes in `_meta.rules` (appended inside `<human_rules>`),
  keeping Grok's own instructions, the user's rules and, when the folder is trusted, the project's rules, without
  writing files; secondary requests for the session title and dashboard summary go without it.
- **Where tools are `none`** and were asked for with `"need": "preferred"`, Codex (which had full access in the test
  profile) and Grok still ran their own command. Antigravity and Kimi do ask first, and Cadenza refused every request,
  so not even the allowed tool ran.
- **The files** in the user's profile and in the project did not change, except for a `$version` that Qwen adds,
  [with or without Cadenza](#configuration-files-are-left-alone).

**OpenCode 2.6.7** was asked for its prompt replaced, a single tool and nothing inherited:

| Test | Result |
|---|---|
| Every request to the model, also at `/compact` and after resuming | the host's prompt and only its tool |
| Prompt before `release` | `held`, no request to the model |
| Tool in `ask`, approved, then refused | one call per approval, none after the refusal |
| A host's server that does not start | `given`; prompts wait for the host to accept |
| Rules of the user and the project, skills from three places, a file given through `OPENCODE_CONFIG` | none in the requests. In the control run, without a policy, all of them appeared. |
| A synthetic key saved with `opencode auth login` | reached the provider, so sign-in is kept |

**OpenCode 2.6.7 with `append`** (25 December, simulated model): Cadenza writes the prompt to a private temporary file
and passes its path in `OPENCODE_CONFIG_CONTENT.instructions`.

- Alone, OpenCode's own prompt, the host's prompt, the user's and project's rules, and the user's existing
  `OPENCODE_CONFIG_CONTENT` (including its own `instructions` entries) all reached the model, with no files written in
  the project or settings. The separate `title` request went without the host's prompt, so the report notes it.
- Together with `inherit: {}` and `tools`, personal and project rules and the user's `OPENCODE_CONFIG_CONTENT` were
  left out, `title` was disabled, and OpenCode's own prompt and the host's prompt reached the model once.
- `probe/verify.py` passed all seven OpenCode checks, including `append` alone and resumed.

Why some limits exist:

- **OpenCode:** skills in `~/.agents/skills` were found even with an empty configuration folder, so the profile turns
  the `skill` tool off entirely.
- **Claude:** with the project kept, it also found `.claude/CLAUDE.md` in the folder above. With the project elsewhere,
  the user's rules did not appear.
- **Antigravity:** it can start without its own tools and the user's servers, but whatever the user allowed in
  `settings.json` still runs without asking.
- **Codex:** it sends the user's and the project's rules even when it only asks for a title, and has no option to turn
  off all of the user's servers.
- **Kimi** ignores its agent file when started over ACP. **Muse** could not be connected to the simulated model, and
  **Devin** is a closed service. No way was found for these three.

### Strict policy on real accounts

One turn on a Claude account and one on a Codex account, in a test folder with its own `CLAUDE.md` and `AGENTS.md`. Each
got the strictest policy it can meet. The host's prompt gave one word, the project's rules another, and the host's tool,
`draw`, a random value. The model had to say all three.

| | Claude, adapter 0.119.2, Haiku 5.5 | Codex, adapter 2.17.0, GPT-6.3 Astra, effort `low` |
|---|---|---|
| Policy | prompt replaced, `draw` asks, nothing inherited, model locked | prompt replaced, `read-only`, model and effort locked, no `/` commands |
| Prompt before `release` | `held` | `held` |
| Permission for `draw` | to the host, with `allow_once` and `reject_once` | the same |
| Calls | one, with the value in the answer | the same |
| Word from the host's prompt | yes | yes |
| Word from the project's rules | no, as requested | yes: Codex cannot leave them out |
| Configuration files, before and after | the same | the same |

The versions that come with the adapters were used, Claude Code 2.1.355 and Codex 0.179.0, because the profiles are
tested on those.

**Not possible.** For these the start stopped before any prompt:

- **Codex:** `tools`, `inherit` without `settings`, and `inherit` without `project`.
- **Claude:** keeping the project without the user's settings, and another mode together with `tools`.

**Found and fixed:** the Claude account also brought the claude.ai connectors, with their instructions and tools,
although the host had asked for nothing inherited. The model called none of them. The profile now turns them off with
`ENABLE_CLAUDEAI_MCP_SERVERS=false`, only for the process it starts. This was checked on the same account without a
request to the model: the session connected only to the host's server. With a simulated model the connectors do not
appear.

### Moving a session to another policy

Simulated model. Each session had one turn under one policy and was resumed under another: from none to strict, from one
strict to another, and from strict to none. If the host passes the fingerprint and asks for nothing else, the start
stops with `session: none`. With `"need": "preferred"`:

| Agent | Prompt at the model, after moving to another prompt | After moving to no policy |
|---|---|---|
| OpenCode 2.6.7 · Antigravity 1.6.3 · Qwen 0.21.10 and 0.31.0 · Vibe 3.2.7 | the new one | the agent's own |
| Codex, adapter 2.17.0, with `override` · Grok 2.0.25, with `override` | the new one | still the host's old one |
| Claude, adapter 0.119.2, both ways · Codex with `append` · Grok 2.0.25, with `append` | still the old one, reported as `none` | still the old one |

- **Grok with `append` (25 December):** moving from no policy or from `override` to `append` also keeps the session's
  original prompt, reported as `none`; moving from `append` to `override` replaces it, reported as `profile`.

- **Tools** were those of the new policy with Claude, OpenCode and Qwen. With Vibe that holds only if the first policy
  was strict too; otherwise its report says `none`.
- **From no policy to a strict one,** the user's and the project's rules stayed in the history with Claude and OpenCode.
- **OpenCode 2.6.7 with `append`** (`OPENCODE_CONFIG_CONTENT.instructions`, 25 December): OpenCode keeps the first
  turn's instructions in the initial system message for prompt-cache stability. Moving to another `append` prompt, to
  `override`, or to no policy adds a `<system-update>` message withdrawing the earlier instructions file and, for
  `append`, introducing the new one; the earlier text stays in the first system message. Moving from `override` to
  `append` replaces the base prompt with OpenCode's own and delivers the new instructions in `<system-update>`.
- Kimi has nothing to change, since it takes neither a prompt nor a list of tools. Devin and Muse were not tried.

## Checks for the capability matrix

What the [agent capability matrix](COMPATIBILITY.md#agent-capability-matrix) says and the other sections do not cover.
23 December, through `cadenza-acp --headless`, with a simulated model and an empty profile unless stated otherwise.
Devin and Muse cannot be connected to a simulated model, so their results come from real accounts. Only Muse's mode and
its resuming were also checked with the `echo` provider that it has built in, which answers without a model.

### Model, effort and mode

Each setting that an agent announced was changed, and the agent confirmed the new value:

| Agent | Settings | Remarks |
|---|---|---|
| Antigravity 1.6.3 | model, effort, mode | |
| Claude Code, adapter 0.119.2 | model, effort, mode, `ultracode` | on the account, the model was [asked for by a policy](#strict-policy-on-real-accounts) |
| Codex, adapter 2.17.0 | model, mode, `collaboration_mode` | effort was there only with real models, and was confirmed on the account |
| Devin 3000.18.2 | model, effort, mode, `speed` | on a real account, 22 December: the model and the mode in the terminal, effort and `speed` directly over ACP |
| Grok 2.0.25 | mode | a single model, also on the account; no effort |
| Kimi 2.10.2 · Qwen 0.31.0 | mode | a single model in the profile; no effort with it |
| Muse 1.5.4 | mode | on the account, also a model setting, which was not changed |
| OpenCode 2.6.7 | model, effort, mode | effort exists only for some models, and can disappear when the model changes |
| Qwen 0.21.10 | mode, effort | a single model in the profile |
| Vibe 3.2.7 | model, effort, mode | |

Where the agent has the setting, asking for it as `locked` was accepted with every simulated agent. A locked setting
that the agent changes by itself was checked with the agent of the tests: the host gets `drift` and the turn stops.

**27 December, two models to choose from.** These profiles also cover [web tools](#web-browser-and-screen) and
[Grok's images](#files-and-images). Run with each version on `PATH`, or add `--path` with its folder before the agent
names. Qwen's local HTTPS service uses `openssl` to make a temporary certificate trusted only in its test profile.

```sh
cargo build --release
python3 -B probe/agents.py --matrix --cadenza target/release/cadenza-acp codex grok kimi qwen
```

In each case the agent confirmed the second model and the higher effort over ACP. The next request to the simulated
provider had both new values.

| Agent | Where the choices came from | Model | Effort |
|---|---|---|---|
| Grok 2.0.25 | `reasoning_efforts` in `/v1/models` | `grok-4.7` to `grok-4.8` | low to high |
| Kimi 2.10.2 and 2.11.0 | `capabilities = ["thinking"]` and `support_efforts` on each model | `sim/one` to `sim/two` | medium to high |
| Qwen 0.21.10, 0.31.0, 0.31.1 and 0.32.0 | `modelProviders.openai` with reasoning enabled | `one` to `two` | default to high |

### MCP server startup failures

27 December 2026, real adapters and a simulated model. Each case had a fresh home and project. The server was named
`host`. In the name-clash test the host and the user's configuration named different working servers, each of which
recorded its own `tools/list` and `draw` calls.

| Server sent over ACP | Codex 2.17.0 and 2.18.0 | Claude 0.119.2 and 0.120.1 |
|---|---|---|
| Command does not exist | Failed startup call after the response to `session/new`, before the first prompt | Warning notice in the first turn |
| Command exits immediately (`/usr/bin/false`) | Same call, with an MCP handshake error | Same warning |
| Working server, immediately or after a two-second delay | Host's tools listed, no failure | Host's tools listed, no failure |
| Working server with the same name in the user's configuration | Failed startup call for the session's server. Only the user's server was listed and called. | Only the host's server was listed and called. No warning. |

Codex sent `sessionUpdate: "tool_call"`, `status: "failed"` and IDs such as
`mcp_startup.host.6bb5d4f4-1f19-474d-bf2f-6d894f39de19`. The text gave the reason, including
`No such file or directory (os error 2)` for the missing command. For the name clash it said
`the Codex config already defines an MCP server with this name`. The failure is visible **before** a permission request;
the request itself still does not identify which configuration supplied the server. With delays of 2, 12 and 20
seconds, both Codex adapters listed the working server and called its tool without sending a startup failure.

Claude sent `{"sessionUpdate":"notice","severity":"warning","title":"MCP server \"host\" failed to start","description":"Its tools are unavailable in this session. Run /mcp for the error."}`.
With `session.notices` omitted, both adapters sent an `agent_message_chunk` with
`_meta.claudeCode = {"kind":"mcpServerStatus","server":"host","status":"failed"}` instead.
That client loses the missing-subagent-history warning on resume and gets model fallbacks, hook messages and other
advisories as transcript text. Cadenza keeps native notices.

Through the host API, a missing executable failed validation before launch. The immediate exit and the Codex name
clash both produced a `server` notification and `unmet` at release, even with `servers` accepted. Claude's first-turn
warning reached the host as a `notice`. A simulated agent also tested a failure before `start` returned and one after
release, including the terminal, the next permission request and the report on reconnect. A simulated failure of
an inherited server or a failure reported by a subagent stopped approvals of that name for the whole session.
Neither changed the main session's report on the host's servers.

To repeat the wire check from the repository root, put the chosen adapter's bin folder first on `PATH` and set
`AGENT` to `codex` or `claude`. This opens a session with an immediately exiting server and prints its raw updates.

```sh
PYTHONDONTWRITEBYTECODE=1 PYTHONPATH=probe python3 - <<'PY'
import os, shutil
from pathlib import Path
from agents import bound, plant
from box import Box, Rpc
from provider import Provider

name = os.environ["AGENT"]
bins = Path(shutil.which({"codex": "codex-acp", "claude": "claude-agent-acp"}[name])).parent
with Box(bins) as box, Provider() as model:
    agent = bound(name, model.url, box, shutil.which)
    plant(box, name, agent)
    box.env.update(agent.env)
    wire = Rpc(box.start(*agent.command))
    caps = {"session": {"notices": {}}}
    print(wire.call("initialize", protocolVersion=1, clientCapabilities=caps)["agentInfo"])
    server = {"name": "host", "command": "/usr/bin/false", "args": [], "env": []}
    session = wire.call("session/new", cwd=str(box.work), mcpServers=[server])["sessionId"]
    wire.call("session/prompt", sessionId=session, prompt=[{"type": "text", "text": "PLAIN"}])
    for message in wire.told:
        update = message.get("params", {}).get("update", {})
        if update.get("sessionUpdate") in ("tool_call", "notice") or "claudeCode" in update.get("_meta", {}):
            print(update)
    model.shutdown()
PY
```

### MCP servers

**Given by address.** A server over HTTP was given by the host to Antigravity, Claude, Codex, Grok, Kimi, OpenCode, both
versions of Qwen, and Vibe. Its tool was called with each.

**In the agent's own settings.** The same nine were given a server in their own configuration. All started it when the
host asked for nothing. With `inherit` without `settings`, it no longer started with Claude, OpenCode and Qwen. With
Antigravity, Codex, Grok, Kimi and Vibe it still did, and the report says `none`.

**A browser.** `@playwright/mcp` 0.0.88 with Chrome was given by address to all nine. The simulated model opened a local
page and pressed its button. The page's server counted the clicks.

| Agent | Result |
|---|---|
| Claude, Codex, Grok, Kimi, OpenCode, Qwen 0.21.10 and 0.31.0 | the button was pressed |
| Antigravity 1.6.3 | by address, the call that opens the page never returned. Given as a command, the button was pressed. |
| Vibe 3.2.7 | by address, the page opened, but the next call found an empty browser. Given as a command, the button was pressed, and it [had worked on a real account](#devin-vibe-opencode-grok--22-december) too. |

As a command, the server ran with the headless Chromium that comes with Playwright.

**Why by address it fails.** A small server that counts its calls, and asks for the client's `roots` during one, was given
both ways:

| | By address | As a command |
|---|---|---|
| Vibe 3.2.7 | a new MCP session for each call, so the count is 1 every time | one process, the count goes on |
| Antigravity 1.6.3 | the count goes on. The question is answered when it comes in the reply to the call, and never when it comes on the separate stream. | the count goes on, the question is answered |

What passed between Antigravity and the browser server was written down. Antigravity opens that separate stream (`GET`)
without its session ID, the server refuses it with 400, and the question about `roots` never goes out. Claude, in the
same test, sends the ID, gets the question there and answers. That the call waits for exactly this is an inference, though
the small server behaves the same way. The other agents keep one session and pressed the button by address.

**Permission for a tool of Qwen.** Qwen asks with only the tool's input as the title, and Qwen 0.31.0 calls the tools of
servers through another tool, `ToolCall`. The host was therefore asked to allow “ToolCall”, or “beam (host MCP Server)”
in 0.21.10. It now gets the tool's own name, `mcp__host__beam`, with both.

### Web, browser and screen

**By themselves.** These are the tools each agent offered the model in an empty profile. Being offered does not mean
that they work: a search or a page fetch may need an account or a setting.

| Agent | Web search | Reads a page | Browser | Screen |
|---|---|---|---|---|
| Antigravity 1.6.3 | `search_web` | – | – | – |
| Claude Code 2.1.355 | `WebSearch` | `WebFetch` | – | – |
| Codex 0.179.0 | `web_search`, run by the provider | through the same tool, seen on 27 December | – | – |
| Grok 2.0.25 | `WebSearch` | `WebFetch` with a proxy, seen on 27 December | – | – |
| Kimi 2.10.2 | – | `FetchURL` | – | – |
| OpenCode 2.6.7 | `websearch` | `webfetch` | – | – |
| Qwen 0.21.10 | – | `web_fetch` | `computer_use__page` | 35 `computer_use__*` tools |
| Qwen 0.31.0 | – | `web_fetch` | – | – |
| Vibe 3.2.7 | `web_search` | `web_fetch` | – | – |

On real accounts, on 22 December, web search was seen in use with Devin 3000.18.2, Vibe 3.2.7, Grok 2.0.25 and Muse Code
1.5.1. Asked about its own tools, each said that it does not control a browser, and only Devin said that it controls the
screen. Devin, Grok and Muse said that they read pages.

Qwen offers `web_search` only once a model is set up for it. With one set up, both versions offered it.

**27 December, with the [simulated services](#model-effort-and-mode).**

- Codex adapters 2.17.0 and 2.18.0 offered the provider `web_search`. The provider sent an `open_page` action
  for `https://example.test/page`. The host saw “Open page” with that address and the completed call. With
  `turn_off.web_search`, alone or together with `turn_off.web_fetch`, neither the tool nor the action was there.
  The provider did no external browsing.
- Kimi 2.10.2 and 2.11.0 called `FetchURL`. The local `moonshot_fetch` service got that address and the model got
  the words from the page.
- Qwen 0.31.0, 0.31.1 and 0.32.0 each sent one query to the local HTTPS service and gave its answer to the model.
  With `turn_off.web_search` each sent none. Qwen 0.21.10 sent none in either case.

### Turning off one function

A policy can [turn off](crates/cadenza-host/README.md#policy) web search, page reading, the browser, the screen or
subagents. Each was turned off alone where possible, and then all together. Each result was compared with the same
agent without a policy.

- a call to a tool of that function fails, and the tool is gone from the offer except for Grok's search;
- all of the agent's other tools are still there;
- an MCP server with tools of the same names, `web_search` and `web_fetch`, is still there;
- what the user has forbidden in the agent's settings stays forbidden.

| Agent | What Cadenza passes | Seen |
|---|---|---|
| Claude Code, adapter 0.119.2 | `disallowedTools` with the session | search, pages and subagents, each alone |
| Codex, adapters 2.17.0 and 2.18.0 | `CODEX_CONFIG` with `web_search`, `agents.enabled` and both of its `features` for subagents | search and subagents. Pages go with search and cannot be turned off alone. |
| Grok 2.0.25 | `--deny web_search`, `GROK_WEB_FETCH=0`, `--no-subagents` and `GROK_WORKFLOWS=0` | search, pages and subagents, each alone |
| OpenCode 2.6.7 | rules in `OPENCODE_CONFIG_CONTENT` | search, pages and subagents, each alone |
| Qwen 0.21.10 | `--exclude-tools` | search, pages, `computer_use__page`, the 34 tools for the screen, and subagents, each alone |
| Qwen 0.31.0, 0.31.1 and 0.32.0 | the same | search, pages and subagents. It offered no browser and no screen. |
| Vibe 3.2.7 | `VIBE_DISABLED_TOOLS`, `VIBE_ENABLE_SUBAGENTS` | search, pages and subagents, each alone |

Leaving a tool out of the list was not always enough, because some agents also have a tool that runs code:

- **Grok** still started agents through a workflow, until its tool for code was turned off too.
- **OpenCode** still started a session, or scheduled one, from code. The rules now cover those calls. A page read from
  code is refused as well.
- **Vibe** starts agents only from code, so no list of tools stops them. A setting of its own does.

**Grok** with `--disable-web-search` lost `WebFetch` too. On 27 December the [same probe](#model-effort-and-mode)
started Grok with `GROK_WEB_FETCH=1`, a local proxy and the user's rules allowing search and `Shell` and denying `Read`.
It asked for a search directly, from a `Task` and through the `deep-research` workflow in `Execute`.

| `turn_off` | Search requests reaching the provider, in that order | Result of calling `WebFetch` |
|---|---|---|
| nothing | 1, 1, 2 | refused the local address |
| `web_search` | 0, 0, 0 | refused the local address |
| `web_fetch` | 1, 1, 2 | tool missing |
| both | 0, 0, 0 | tool missing |

With search off the model still saw the tool, got the refusal from the rule and went on to finish the turn.
In all four cases `Shell` ran without asking and `Read` was refused. With the user's `GROK_WEB_FETCH=0`, the tool
stayed absent in all four cases. Grok would not fetch from localhost, so no page content was seen.

**Codex** on both adapters reported `profile` for search and pages when asked for both. The
[host test](crates/cadenza-acp/tests/host.rs) also tried a simulated newer adapter. It got `expected` for both.
Neither case needed `accept` at release. For pages alone the report said `none` when preferred and the start
stopped with `unmet` when required.

Codex starts agents in one of two ways, and the model decides which. `gpt-6.3-astra` takes the newer one, and still
started an agent with both `features` off. `agents.enabled` stops that, but not where the user has turned on
`multi_agent_v2`. Only all three together held in every case tried, on adapters 2.17.0 and 2.18.0.

**OpenCode** has one limit: an agent defined by the user or the project can be allowed a tool by name, and that counts
for more than a general rule. OpenCode's own agents are covered. Without the user's and the project's settings no other
is left, and the report says `profile`; otherwise it says `given`.

No way was found with Antigravity, Devin, Kimi and Muse.

### Questions and forms

The simulated model called the tool with which each agent asks the user something. The host got a form, filled it in,
and the answer was looked for in the next request to the model.

| Agent | Result |
|---|---|
| Antigravity, Claude, Kimi, OpenCode, Qwen 0.31.0, Vibe | the answer reached the model |
| Codex | the same, with `collaboration_mode` set to `plan`; in the default mode Codex refuses the tool |
| Qwen 0.21.10 | a permission request, “Ask user 1 question”. Once allowed, the model reads “No valid answers were provided”. |
| Grok 2.0.25, 25 December | the answer reached the model: a choice, several, the user's own words, or both. After a refusal the turn goes on. |

Grok asks in a method of its own, `_x.ai/ask_user_question`. Cadenza makes a form of it, with the same field names as
Claude's: `question_0` for the choices and `question_0_custom` for the user's own words. The terminal, a host and
`timeout` treat it like any other form. With `"forms": "refuse"` the model is still offered the tool, and reads that it
failed.

Grok waits 30 minutes for the answer, unless its own settings say otherwise (`toolset.ask_user_question.timeout_secs`),
and then goes on as if it was declined. It sends `interaction_resolved` with `tool_call_id` in
`_x.ai/session_notification` (twice on timeout); Cadenza closes the open form once as cancelled by the agent, and any
answer sent after gets `closed`.

A form asked for by an MCP server is [another matter](#what-the-agent-may-ask-for). Qwen 0.31.0, not listed there,
answers the server with “Method not found”.

**What is said besides a label.** A field or a choice of a form may have a `description`. 25 December, Claude adapter
0.119.2, two questions from the simulated model: each question's text is only in the description of its field, and the
notes on the options are in theirs. Both texts and all the notes reached the host as `detail`, and were on the screen:
the text of each question under its field, the notes of the choices under the field being filled in. The tool call above
the form also listed the two texts, apart from the fields. Grok's `description` of an option goes the same way (tried
with a unit test, not with Grok).

### Devin's bypass option and cloud forms

What Devin sends was taken from the code of T3 Code (e4be48b9) and Orca (0255b727), and from the strings in Devin
3000.18.13, and tried with the agent of the tests. The first was later [seen with Devin](#when-the-host-gets-a-say):

- **`plan_bypass`**, one of the `allow_once` answers to leaving plan mode. The host got only the other answers, and
  could not choose it; with no answer in time, or with permissions refused, the answer was `reject_once`. The user can
  choose it in the terminal.
- **A form with `_meta` keys `cognition.ai/cloudSetup…`**, which asks for secrets, got a protocol error. Neither the host
  nor the user was asked. Orca also refuses every other Devin form that is not one of its `ask_user_question`; Cadenza
  shows those.

### Subagents

| Agent | What the host sees |
|---|---|
| Claude, Codex | the subagent with its title and state, and its text apart |
| OpenCode 2.6.7 | its title, state, tools, thoughts, text, nested subagents and permission requests under its own session |
| Qwen 0.21.10 and 0.31.0 | its title and its text apart. No state; its tools and permission requests are under the main session. |
| Grok | its title, state (started, completed, failed, cancelled), tools and text apart, from `_x.ai/session_notification` during a turn and `_x.ai/session/update` on resume (25 December). Its permission requests are under the main session, marked as `subagent`. |
| Antigravity | a tool that runs, and the subagent's tool calls and permission requests [under the subagent](#antigravity-164-subagents-questions-and-process). Its text is not sent. |
| Kimi | a tool that runs, and its result is the tool's |
| Vibe | a tool that runs, “Starting helper”, without the subagent's result. Its model starts one from code. |

Qwen sends a subagent's text under the main session, with a mark in `_meta`. Cadenza reads that mark so it is not mixed
with the agent's answer, `done` included, and a test covers it.

**OpenCode 2.6.7** (25 December, simulated model, through `cadenza-acp --headless` and directly over ACP): when the
client announces `clientCapabilities._meta["opencode/child-session-updates"] = true`, OpenCode sends
`opencode/session/child_update` notifications with `parentSessionId`, `childSessionId`, `title`, status changes
(`created`, `running`, `completed`, `interrupted`, `failed` with `error.message`) and inner updates (`tool_call`,
`tool_call_update`, `agent_thought_chunk`, `agent_message_chunk`). Permission requests still arrive under the root
`sessionId` with `toolCall._meta["opencode/child-session"]`, which Cadenza attributes to the child session.

- Checked on OpenCode 2.6.7: a subagent's permission request survived the end of the main turn and completed after
  `allow_once`; `reject_once` ended the subagent as `cancelled` (`interrupted`); a simulated 400 error ended it as
  `failed` with its message; a depth-2 nested subagent reported under `agent-1/agent-2`; and a new subagent started
  after `session/load` reported the same way.
- On `session/load`, OpenCode 2.6.7 replayed only the main session's updates (no `opencode/session/child_update`), and
  reusing a pre-load child by `sessionID` in a new process emitted no `opencode/session/child_update` (in the same
  process, a follow-up round did). Replay of `opencode/session/child_update` during `session/load`, including an
  unfinished `running` child and a live follow-up on the same child ID, was checked with the simulated agent: IDs and
  titles match, nothing is duplicated, and nothing stays active after load.
- Sending `clientCapabilities._meta["opencode/child-session-updates"] = true` was checked with Antigravity, Claude,
  Codex, Grok, Kimi, Qwen and Vibe with no error or change in behaviour (Devin and Muse were not tried).

### A model call that is tried again

25 December, Vibe 3.2.7, simulated model that answered 429 or 500 once. Vibe sends `_session/retrying` with `sessionId`,
`category` (`rate_limited`, `server_error`) and `detail` (`HTTP 429`, `HTTP 500`), and asks the model again by itself.
Through Cadenza, with the 429, the host got a `notice` and the terminal showed “Trying the model again: HTTP 429”. The
prompt was in each later request to the model once. The other agents were not tried.

## New versions of an agent

23 and 25 December. How Cadenza [chooses between ACP, a `_meta` announcement and an agent's own
option](COMPATIBILITY.md#when-an-agent-is-updated).

**With the simulated agent,** under the name of the Codex adapter unless stated otherwise:

| Version, and what it announces | Prompt required | Prompt preferred |
|---|---|---|
| tested, no replacement over ACP | its own option, `profile` | the same |
| tested or new, replacement over ACP | ACP only, `agent` | the same |
| any version, recognised `_meta` extension (Antigravity `systemPrompt.append`) | `_meta` only, `agent` | the same |
| newer or unparseable, no announcement | its own option, `expected` (passes `start` and `release` without `accept`) | the same |
| older than the oldest tried, or another program name | stops before a session, `unmet` | its own option, `given` |
| newer, checked `met` on this computer | its own option, `profile` | the same |
| any version, checked `failed` on this computer (also over `_meta`) | stops before a session, `unmet` | its own option, `none` |
| announces ACP, then refuses the prompt | the start fails | begins without the prompt, `none` |

The same choice was tested with the names of Antigravity, Claude, Grok, OpenCode, Qwen and Vibe, including both ACP and
`_meta` announced together at start, on resume and after a refusal, a removed CLI option (the agent exits and `start`
fails with its stderr reason before any prompt), and unknown new tools on a newer version (never approved under
`approve`, refused under `tools`). The prompt was looked for in the command line, the environment, the files given to
the agent and every message, and was never sent in two ways.

**With the real Antigravity 1.6.4** and a simulated model, 25 December, when Cadenza knew only 1.6.3 as tried:

- 1.6.4 announces in `_meta` that it takes an added prompt. The report said `agent`, and the prompt reached the model
  once, also after resuming.
- `approve` was `expected` and needed no `accept`. The approved tool ran once, and the other one was refused.
- `verify.py` saw both work. With what it wrote down, `approve` became `profile`.
- With the prompt written down as `failed`, a required one stopped the start, although 1.6.4 announces it. No request
  reached the model.

**With two versions that came out later,** the Codex adapter 2.18.0 and Qwen 0.31.1, 25 December: `verify.py` started them
with a Cadenza that knows neither, and saw every option work. As with 0.31.0, nothing can be said of the browser and the
screen with Qwen 0.31.1, because it has neither.

These three were checked again on 26 December, with the same result. Cadenza now takes them as tried: the options that
were `expected` are `profile`.

**27 December.** Cadenza now also takes Claude's adapter 0.120.1, Vibe 3.2.9 and Qwen 0.32.0 as tried.
The [version check](COMPATIBILITY.md#checking-a-new-version) confirmed 7 options for Claude, 6 for Vibe and 8 for
Qwen. As in 0.31.0 and 0.31.1, Qwen offered neither browser nor screen tools, so those two results remain uncertain.
Kimi 2.11.0 has no such options to check. Its [model and effort](#model-effort-and-mode) and
[page reading](#web-browser-and-screen) were tried separately.

**With the real Codex 2.17.0 and OpenCode 2.6.7,** behind a relay that announced the replacement: the first process ended,
the second had no trace of the prompt in what it was started with, and the prompt came with the session. Other options,
such as turning off web search, stayed. A session made with the agent's own option, then resumed behind the relay, kept
that option and its prompt. Without the relay's help, the Codex adapter refuses to replace its prompt over
ACP, and Cadenza then did as in the last row.

**The check itself** confirmed 40 options across the eight agents on 27 December and exited with 0. For Codex
it looks for the completed `open_page` action. Offering `web_search` alone is insufficient. Neither search nor
pages could be checked on `gpt-6.3-astra`, which offered no search. The model `one` confirmed both on each adapter.

```sh
python3 -B probe/verify.py --cadenza target/release/cadenza-acp agy claude codex grok kimi opencode qwen vibe
```

The check was also run on real agents that were made to misbehave, from the check to the next `start`:

| What was wrong | The check | `start`, required | `start`, preferred |
|---|---|---|---|
| Codex 2.17.0 with `web_search` removed from `CODEX_CONFIG` | search and pages failed, exit 1 | stops with both `unmet` | both `none` |
| Codex 2.17.0 ignores its web and subagent settings | both failed | stops, with what was seen | both `none` |
| Grok 2.0.25 ignores its workflow switch | subagents failed | stops | subagents `none`, web search `profile` |
| Qwen 0.21.10 ignores the name `web_fetch` | page reading failed | stops | page reading `none`, the other four `profile` |
| Vibe 3.2.7 ignores its subagent switch | subagents and the list of tools failed | stops | subagents `none`, the other two `profile` |

Codex was also made to ignore its web setting only the first time, which came out as not certain, and to ignore it and
then no longer start: the failure was written down, and nothing about what had not been looked at. With unchanged Codex,
Qwen and Vibe, turns that were cut short came out as not certain, never as a failure.

All of these versions are in the table. Where a start stopped, no request reached the model. With the simulated agent, a
test goes through a row of checks of one version: a partial one, one that fails and breaks off, one that cannot tell, one
that does not get to what had failed, and one that passes. After each it looks at what `start` says.

Starting an agent twice adds between 0.05 s (Grok) and 0.25 s (Claude, Codex, OpenCode), and up to 1.3 s with Vibe. It
happens only when the agent has its own option on the command line and turns out to take the prompt over ACP. No agent in
the matrix does so today.

## Bringing the session back in Rex

23 December, a separate Rex 1.0.1 server with its own folder, socket and configuration, without the graphical app.
Cadenza ran with the simulated agent, and with the Codex adapter 2.17.0 and a simulated model. The trust rules are those
in the [README](README.md#bringing-the-session-back-osc-7577).

| Test | Result |
|---|---|
| Server stopped normally, then started | Cadenza starts again, same session, same mode |
| Server killed (`SIGKILL`), then started | the same |
| Mode changed after the start | the new one comes back, not the one in the starting command |
| Codex in `workspace-write`, with one tool approved and run once | history and mode come back. No request to the model and no new call until the next prompt, which also leaves with `workspace-write`. |
| Codex, command without the mode (dropped by a rule that uses `flags`) | the panel for choosing the mode, no request to the model |
| `/quit`, then restart | Cadenza no longer starts |
| No rule in the Rex configuration | the command is received (`no_rule`) but not run |
| Cadenza started by its path, or with a command after `--` | `no_rule` with those rules; accepted once the rule has the path |

The examples in the specification give the same signatures.

## Configuration files are left alone

23 December, simulated model. A test profile and project were filled with rules, skills, permissions, MCP servers and
hooks. Every file was compared before and after, including its modification time. The same agent started without Cadenza
was the control.

Each agent went through: a session without a policy, with a refused permission and a resume; the strictest policy it can
meet, and a resume; changes of model, effort and mode, where they exist; a failed start; a host that disappears during a
turn; `kill -9`.

| Agent | What it writes by itself, also without Cadenza | Changed in addition through Cadenza |
|---|---|---|
| OpenCode 2.6.7, Codex (adapter 2.17.0), Grok 2.0.25, Kimi 2.10.2 | history and state | nothing |
| Claude, adapter 0.119.2 | its state in `.claude.json` | nothing |
| Antigravity 1.6.3 | empties the MCP server list in `.gemini/antigravity-cli`, rewrites the one in `.gemini/config`, creates `config.json` | nothing |
| Qwen 0.21.10 and 0.31.0 | `$version` in `settings.json`, the user's and the project's | nothing |
| Vibe 3.2.7 | an empty `trusted_folders.toml` | nothing |

“Nothing” means no configuration, rule or permission. Only other history, log, cache and lock files appeared. The
contents of the agents' databases were not compared.

**Found and fixed:** the host could choose “always allow”, and the agent then saved the rule. Claude put it in the
project's `.claude/settings.local.json` and added a line to `~/.config/git/ignore`, Qwen put it in the project's
`.qwen/settings.json`, and Grok in the session's folder. The host now gets only one-time answers, and automatic refusal
no longer picks a permanent one either.

## Files and images

22 December. A text file and a PNG image, both synthetic and with different markers, were attached in the client. Their
names have spaces and diacritics. The image's marker exists only in its pixels. “Received” means written by the client
to the agent's input; “understood” means that the model answered with the right marker.

| Agent and model | File received | File understood | Image received | Image understood |
|---|---|---|---|---|
| Devin 3000.18.2, SWE-2.1 Medium | `resource_link` | yes, after reading it with a tool | `image`, complete PNG | yes |
| OpenCode 2.6.7, DeepSeek V4.1 Flash 1214 Free | `resource_link` | yes; it gave the marker even before reading the file | `image`, complete PNG | yes |

- **On resume,** both sent the attachments back too, and the conversation shows them after the text.

On 23 December the same was done through the Host API, with a simulated model and a PNG and a text file in the working
folder. What was looked for is what reached the model:

| Agent | File | Image |
|---|---|---|
| Antigravity, Claude, Codex | its path or a reference | complete |
| Kimi, Vibe | its path or a reference | complete, with a model declared to take images |
| OpenCode | its content | complete |
| Grok | its content | missing from this request |
| Qwen 0.21.10 and 0.31.0 | its content, but not of every file | complete, with a model declared to take images |

**Grok 2.0.25, 27 December.** In the [two-model profile](#model-effort-and-mode) a 64×64 PNG reached the model intact,
as did 8×64 and 64×8. Grok left out 7×80, 8×63 and 8×8. It sent the model an `image_dropped_notice` and gave the
host no warning. The limits were 8 pixels on each side and 512 pixels in all.

**Qwen loses files without a word.** Given a link, as the other agents are, both versions read the file themselves and add
its content to the prompt. They left it out, and said nothing, when:

- the path had a space, a letter outside ASCII, `%`, `#` or `?`, even if only in the name of a folder: Qwen takes the
  encoded address for the path itself;
- the file was outside the working folder;
- `.gitignore` or `.qwenignore` named it.

The ignore files count as they were when Qwen started.

A program can therefore send the text itself, with [`embed`](crates/cadenza-host/README.md#files-in-a-prompt), and the
terminal does so with Qwen, and says it before you send. Four files were tried in both ways: one with a plain name, one
with spaces, diacritics, `#` and `%`, one that is ignored and one outside the folder.

| Agent | As a link (`files`) | Whole (`embed`) |
|---|---|---|
| Qwen 0.21.10 and 0.31.0 | the text of the first one only | the text of all four |
| Grok, OpenCode | the text of all four, read by the agent | the text of all four |
| Antigravity, Claude, Codex, Kimi, Vibe | no text, for the model to open | the text of all four |

- **Nothing else was sent.** With a simulated agent under Qwen's name, every link and every text was compared with what
  the agent received. No text left with `files`, and a file in the folder that was not named never appeared.
- **What cannot go whole is refused.** A file of 64 KiB and one byte, a PDF and a file with a zero byte each made the call
  fail, and no prompt reached the agent. So did `embed` with an agent that takes only links.
- **In the terminal, with the real Qwen,** the line below the draft said `its whole text` for a file with spaces and
  diacritics, and `link, may be dropped` for one that is too long. The text of the first reached the model. Of the
  second, which had a plain name, Qwen read some by itself.
- **A resumed session** does not show such text as something the user wrote.

- **An agent that takes no images** was checked only with the simulated one: nothing is sent, and the draft stays whole.
- **The clipboard** was checked on macOS. A pasted image reached the simulated agent at the same size, a copied block of
  code was identical to the original, and a file copied with its icon, as Finder does, was sent as a file.
- **The file list** took 0.2 s in a project with 41,127 files. It stops at 100,000.

## Antigravity 1.6.4: subagents, questions and process

25 and 26 December, with a simulated model that made the main session start a subagent. Seen over ACP, and then
through `cadenza-acp --headless`.

- **A subagent's calls and permission requests** arrive under the main session. Their id is `<session of the
  subagent>:<id of the call>`. The calls of the main session have no such front: they are a UUID alone, or the id the
  model gave. Cadenza shows them under the subagent, and `approve` still approves a tool of the host's server there.
  The text of the subagent is not sent, and a subagent of a subagent has only its own id in front.
- **After `session/load`** nothing of the subagent is sent again: only the main session's history, with the
  `invoke_subagent` call. `session/list` names the main session alone.
- **Cancelling while a subagent's permission was asked:** Antigravity marked the call `failed` and ended the turn as
  `cancelled`, but never withdrew the request. Cadenza closes it then: the person and the host are told once, and a
  later answer gets `closed`.
- **`interaction_` requests:** none came up, with its `ask_question` tool (which uses a form, or plain words when
  forms are not offered) nor in plan mode. That Cadenza never approves one was checked with the simulated agent only.
- **The provider fails** (errors 500 and 429): the turn ends with `end_turn` and the error is the text of the answer,
  so the host is told `finished`. With 429 this took 149 seconds, after 12 requests.
- **The temporary folder** was the one in `TMPDIR` for the commands of the main session and of subagents. Antigravity
  itself talks to its worker over a port on this computer, and worked with a `TMPDIR` of 250 bytes. Cadenza's own is
  short all the same, so that sockets that commands make in it fit in the 104 bytes of macOS.
- **What is left behind.** After `close`, a closed input, `SIGINT`, `SIGTERM`, `SIGHUP` or `SIGKILL` of Cadenza, no
  process of Antigravity or of its commands was left, and the folder was gone, except after `SIGKILL`. When `agy`
  itself was killed, the command it was running went on: Antigravity gives each its own process group, and Cadenza
  cannot tell which were its own.

## Agent behaviour worth knowing

These belong to the agents, not to Cadenza:

- **The starting mode decides whether you are asked.** Claude and Qwen started in `Auto`, Codex in `Auto review`, where
  the agent decides by itself when to ask. The permission tests ran in `Manual`, `Default` and `Workspace access`.
- **Grok** can take over the automatic mode from Claude Code's `defaultMode` in `~/.claude/settings.json`. A classifier
  of its own then approves the calls, and the client is not asked. `--permission-mode default` did not change that, and
  rules in a folder that Grok does not trust are not read.
- **Antigravity** ends a turn in which the provider failed with `end_turn`, and gives the error as the answer. The
  terminal sees `done`, not `error`. With Kimi the same failure gave `error`.
- **Claude and Kimi** still offer the model the tool of a server removed from the list, taken from the session's
  history. The agent refused the call.
- **Devin** did not try a tool again after one resume without its server, even with the server back in the list. In
  version 3000.17.20, a session without any turn was gone after a restart; this was not repeated on a newer version.
- **Kimi** sends “Compacting conversation context…” as ordinary text, so it ends up in `done`. Codex sends its warnings
  apart, as a `notice`, so only the answer does.
- **Qwen** asks for permission with the tool's input as the title. Cadenza [shows the tool's name](#mcp-servers)
  instead, and the input below it.
- **Qwen 0.21.10** opens the session before it connects to the servers. A prompt sent at once left without their tools;
  a second later they were there.
- **Vibe** offers the tools of MCP servers to the model through `run_typescript`, not directly.
- **The adapters** do not reject an agent older than they ask for: Claude Code 2.1.326 and Codex 0.165.0 each ran a
  turn. An agent that does not accept the adapter's options gives `error`, with its message.

## Not checked

- **Kimi and Qwen on real accounts.** Without an account and with an expired sign-in, both correctly ended in `blocked`
  with `kind=auth`.
- **On real accounts, for Antigravity, Claude and Codex:** refusing, cancelling and the rest of the full flow. Under a
  policy: refusing, cancelling and resuming, a Claude turn after the connectors were turned off, and what the account
  brings with other agents.
- **Grok's added and replaced prompt** on a real account.
- **Muse and Devin** in the configuration comparison, since they could not be connected to a simulated model.
- **Images** with Muse, and attachments with a real model for all but Devin, Muse and OpenCode.
- **The browser** with a real model for all but Devin, Muse, OpenCode and Vibe.
- **Controlling the screen**, by an agent itself or through an MCP server.
- **`approve` with Muse** on a real account, and Devin with a server of the same name in the user's settings.
- **Devin's cloud forms,** and what Devin does after one is refused.
- **A page read by Grok,** which refuses the local addresses of the tests.
- **Other paths:** a sign-in carried through to the end with a real agent, an expired one with OpenCode, and a model or
  effort value refused by a real agent.
- **Terminals:** the graphical Rex app, another terminal with OSC 7577, and bringing a session back on a real account.
- **Linux** with real agents. The project's tests, with a simulated agent, pass there. Windows is not supported.
