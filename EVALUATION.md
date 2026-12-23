# Evaluation

What was tried with Cadenza, on which versions, and what came out. The runs are from 20 to 23 December 2026, on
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
[OpenCode](#opencode) · [Driven by another program](#driven-by-another-program) ·
[Checks for the matrix](#checks-for-the-capability-matrix) · [Rex](#bringing-the-session-back-in-rex) ·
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

Measured on 22 December with the release build and the simulated agent: 30 starts after 3 warm-up ones, on an Apple M4
Pro with 24 GB and macOS 27.0.1. The computer was in use for other things (load average 6–18).

| | Median | p95 |
|---|---:|---:|
| Start to session ready, client and agent | 6.8 ms | 7.9 ms |
| The agent alone, until the session | 3.2 ms | 3.7 ms |
| Client memory, idle | 6.5 MiB | 6.6 MiB |
| Client memory, working, peak | 20.0 MiB | 20.4 MiB |
| Agent memory, idle | 2.2 MiB | 2.3 MiB |
| Agent memory, working, peak | 2.4 MiB | 2.4 MiB |

There are two processes: the client and the agent. A real agent adds its own time, memory and processes, which were not
measured. The program was 10.7 MiB on disk then; built from `f36973f`, it is 13.3 MiB.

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
does not accept the option that turns it off.

**Grok 2.0.25** with `grok-4.7` opened the session and started the test server, but the account had reached its usage
limit. One later turn went through: it ran `touch` without asking and created the file. The others ended with `failed`
and Grok's reason. Started directly, without Cadenza, it gave the same message.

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
- **Subagents** share the main session's ID. Cadenza [tells their text apart](#subagents), but their tools and requests
  are shown as the main agent's. According to the code, Esc and the end of the turn also cancel a subagent's open
  request; this was not reproduced with OpenCode.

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
- **A form asked for by an MCP server** reaches the host only with Claude and Codex. With forms refused, Claude declines
  it and Codex cancels it, without the host. Antigravity and Grok cancel it either way, and Kimi, Qwen 0.21.10 and Vibe
  do not support it.
- **OpenCode** tells the server that it takes forms, but does not pass them on. The turn waits until it is cancelled.
- **Devin and Muse** were only greeted. What they do without forms during a turn was not tried.

### Strict policy

Simulated model. The host asked for its own prompt, one tool that runs without asking (`draw`), one that asks (`erase`),
and nothing inherited. Its server also had a tool it did not list (`hidden`). The profile and the project contained
rules, skills, MCP servers and, where possible, a permission for `erase` to always run.

| Agent | Host's prompt | `draw` · `erase` · `hidden` | The user's and the project's settings |
|---|---|---|---|
| Claude, adapter 0.119.2 | replaces | runs · asks · refused | none in the requests |
| Qwen 0.21.10 and 0.31.0 | replaces | runs · asks · refused | none in the requests |
| Vibe 3.2.7 | appended | runs · asks · does not exist | the user's rules stay |

Results were the same after `/compact` and after resuming in a new process. The agents' own tools were requested too,
and with Claude and Qwen the user's servers as well: none ran. With these two, an unlisted tool that declares itself
read-only did not run either.

What the [report](crates/cadenza-host/README.md#the-report) says for each requirement, on the versions in the matrix:

| Requirement | `agent` | `profile` | `none` |
|---|---|---|---|
| Prompt added | Claude, Codex | Antigravity, Vibe | the others |
| Prompt replaced | Claude | Codex, Grok, OpenCode, Qwen | the others |
| Only the host's tools | – | Claude, OpenCode, Qwen, Vibe | the others |
| Without the user's settings, without the project's | – | Claude, OpenCode, Qwen | the others |

The report was compared with the requests that reached the model, for all but Devin and Muse:

- **Without a policy**, as a control, the user's rules reached the model with every agent, and the project's with all
  but Grok and Vibe. The agent's own shell command, called by the model, ran with every one.
- **The host's prompt** reached the model exactly where the report says `agent` or `profile`, also after resuming in a
  new process.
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
| Codex, adapter 2.17.0, with `override` · Grok 2.0.25 | the new one | still the host's old one |
| Claude, adapter 0.119.2, both ways · Codex with `append` | still the old one, reported as `none` | still the old one |

- **Tools** were those of the new policy with Claude, OpenCode and Qwen. With Vibe that holds only if the first policy
  was strict too; otherwise its report says `none`.
- **From no policy to a strict one,** the user's and the project's rules stayed in the history with Claude and OpenCode.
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
| Antigravity 1.6.3 | the call that opens the page never returned. Through a relay that did not tell the server about `roots`, the button was pressed. |
| Vibe 3.2.7 | the page opened, but the next call found an empty browser. With the server given as a command, on a real account, it [had worked](#devin-vibe-opencode-grok--22-december). |

Vibe opens a new MCP session for each call to a server given by address, so nothing is remembered between calls. A server
given as a command stays the same process. The other eight keep one session.

Antigravity announces `roots`, and this browser server asks for them in the middle of the call. That Antigravity does not
answer over HTTP is the likely cause, not a proven one.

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
| Codex 0.179.0 | `web_search`, run by the provider | not known | – | – |
| Grok 2.0.25 | `WebSearch` | says yes | – | – |
| Kimi 2.10.2 | – | `FetchURL` | – | – |
| OpenCode 2.6.7 | `websearch` | `webfetch` | – | – |
| Qwen 0.21.10 | – | `web_fetch` | `computer_use__page` | 35 `computer_use__*` tools |
| Qwen 0.31.0 | – | `web_fetch` | – | – |
| Vibe 3.2.7 | `web_search` | `web_fetch` | – | – |

On real accounts, on 22 December, web search was seen in use with Devin 3000.18.2, Vibe 3.2.7, Grok 2.0.25 and Muse Code
1.5.1. Asked about its own tools, each said that it does not control a browser, and only Devin said that it controls the
screen. Devin, Grok and Muse said that they read pages.

**Turning off only some of them.** The policy has no word for this: `tools` turns off all of the agent's own functions.
The agents have options of their own, though. With each of these, the named tools disappeared from what the model was
offered and the others stayed:

| Agent | Option |
|---|---|
| Codex | environment `CODEX_CONFIG={"web_search":"disabled"}`; for subagents, `{"features":{"multi_agent":false}}` |
| Grok | `--disable-web-search` and `--no-subagents`, before `agent` in the command |
| OpenCode | environment `OPENCODE_CONFIG_CONTENT={"permission":{"websearch":"deny","webfetch":"deny"}}` |
| Qwen | `--exclude-tools` with each name, such as `web_fetch`, `computer_use__page` (the browser) or `computer_use__click`; no wildcards |
| Vibe | environment `VIBE_DISABLED_TOOLS=["web_search","web_fetch"]` |
| Claude Code | `disallowedTools`, in the `_meta` of the ACP session; Cadenza cannot be told to send it |

All but the last can be used today with an [agent of your own](README.md#adding-your-own) in `agents.json`. Cadenza
passes them on and does not report them. No such option was found for Antigravity, Devin and Kimi. Muse has options for
its shell, for writing and for its questions, but none was found for the web.

### Questions and forms

The simulated model called the tool with which each agent asks the user something. The host got a form, filled it in,
and the answer was looked for in the next request to the model.

| Agent | Result |
|---|---|
| Antigravity, Claude, Kimi, OpenCode, Qwen 0.31.0, Vibe | the answer reached the model |
| Codex | the same, with `collaboration_mode` set to `plan`; in the default mode Codex refuses the tool |
| Qwen 0.21.10 | a permission request, “Ask user 1 question”. Once allowed, the model reads “No valid answers were provided”. |
| Grok 2.0.25 | asks through a method of its own, `cursor/ask_question`, which Cadenza does not have |

A form asked for by an MCP server is [another matter](#what-the-agent-may-ask-for). Qwen 0.31.0, not listed there,
answers the server with “Method not found”.

### Subagents

| Agent | What the host sees |
|---|---|
| Claude, Codex | the subagent with its title and state, and its text apart |
| OpenCode, Qwen 0.21.10 and 0.31.0 | its title and its text apart. No state; its tools and permission requests are under the main session. |
| Grok | its text apart, without title or state, which Grok sends in notifications of its own |
| Antigravity, Kimi | a tool that runs; with Kimi, its result is the tool's |
| Vibe | nothing: the test profile offered the model no tool for subagents |

OpenCode and Qwen send a subagent's text under the main session, with a mark in `_meta`. Cadenza did not read the mark
and mixed this text with the agent's answer, `done` included. It does now, and a test covers it.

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
| Grok | its content | not in the request; whether that depends on the model is not known |
| Qwen 0.21.10 and 0.31.0 | its content, but only if the path has no spaces or letters outside ASCII | complete, with a model declared to take images |

Cadenza sends Qwen a correct address (`file:///…/two%20words.txt`). Qwen looks for a file with `%20` in its name, does
not find it, and leaves it out without a word. In the terminal, the model still sees the name in the text. A host that
attaches a file should also name it in the prompt.

- **An agent that takes no images** was checked only with the simulated one: nothing is sent, and the draft stays whole.
- **The clipboard** was checked on macOS. A pasted image reached the simulated agent at the same size, a copied block of
  code was identical to the original, and a file copied with its icon, as Finder does, was sent as a file.
- **The file list** took 0.2 s in a project with 41,127 files. It stops at 100,000.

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
- **Grok's replaced prompt** on a real account.
- **Muse and Devin** in the configuration comparison, since they could not be connected to a simulated model.
- **Attachments** with Muse, and with a real model for all but Devin and OpenCode.
- **The browser** with Muse, and with a real model for all but Devin, OpenCode and Vibe.
- **Controlling the screen**, by an agent itself or through an MCP server.
- **Questions, forms and subagents** with Devin and Muse.
- **Other paths:** a sign-in carried through to the end with a real agent, an expired one with OpenCode, and a model or
  effort value refused by a real agent.
- **Terminals:** the graphical Rex app, another terminal with OSC 7577, and bringing a session back on a real account.
- **Linux**, beyond compiling, and Windows.
