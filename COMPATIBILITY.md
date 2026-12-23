# Compatibility and comparison

Measured on 23 December 2026 with Cadenza built from commit `f36973f`, on macOS 27.0.1, Apple M4 Pro and
Node 26.15.1.

The first part says what a program can ask of each agent through the [Host API](crates/cadenza-host/README.md).
The second puts Cadenza next to Hydra and acpx in the same scenarios. Both can be [reproduced](#reproducing-this).

## What each agent supports

| Agent and version | Prompt appended | Prompt replaced | Only the host's tools | Without the user's settings | Without the project's | Settings announced |
|---|---|---|---|---|---|---|
| Claude, adapter 0.119.2, Claude Code 2.1.355 | `agent` | `agent` | `profile` | `profile` | `profile` | model, effort, mode |
| OpenCode 2.6.7 | no | `profile` | `profile` | `profile` | `profile` | model, effort, mode |
| Qwen 0.21.10 and 0.31.0 | no | `profile` | `profile` | `profile` | `profile` | model, mode; effort in 0.21.10 |
| Vibe 3.2.7 | `profile` | no | `profile` | no | no | model, effort, mode |
| Codex, adapter 2.17.0, Codex 0.179.0 | `agent` | `profile` | no | no | no | model, mode; effort with real models |
| Antigravity 1.6.3 | `profile` | no | no | no | no | model, effort, mode |
| Grok 2.0.25 | no | `profile` | no | no | no | model, mode |
| Kimi 2.10.2 | no | no | no | no | no | model, mode |
| Devin 3000.18.2 · Muse 1.5.4 | no | no | no | no | no | not measured here |

- **`agent` and `profile`** are the words of the [report](crates/cadenza-host/README.md#the-report). With
  `agent`, the agent announces that it supports the requirement. With `profile`, it is requested in the
  agent's own way, tested on the version in the table.
- **“No”** means `none`: no reliable way was found. If the requirement is mandatory, the start stops before any
  prompt. The same happens to a `profile` on a version that is not in the table.
- **With every agent**, Cadenza itself enforces the allowed `/` commands, leaving out the user's servers, and who
  answers requests. The host's servers and a resumed session are `given`.
- **A model, effort or mode** can be requested where the agent announces the setting. The agent confirms the value.
- **Some requirements only work together.** See the
  [conditions for each agent](crates/cadenza-host/README.md#what-each-agent-supports).

### Evidence

| Agent | Policy, with the real agent and a simulated model | With a real account or model |
|---|---|---|
| Claude | yes | strict policy, [one turn](EVALUATION.md#strict-policy-on-real-accounts) |
| Codex | yes | prompt replaced; model, effort and mode; [one turn](EVALUATION.md#strict-policy-on-real-accounts) |
| OpenCode | yes | no policy, [several turns](EVALUATION.md#opencode) |
| Antigravity | yes | no policy, [one turn](EVALUATION.md#turns-on-real-accounts) |
| Grok | yes | no policy, [a few turns](EVALUATION.md#turns-on-real-accounts), then the account's limit |
| Vibe | yes | no policy, [in the terminal](EVALUATION.md#resuming-after-an-effect) |
| Qwen, Kimi | yes | no, there was no account |
| Devin | no, it is a closed service | no policy, [turns, permission, cancel](EVALUATION.md#turns-on-real-accounts) |
| Muse | no, it refuses another provider: “Local models are disabled” | no policy, [turns, cancel, resume](EVALUATION.md#turns-on-real-accounts) |

For every row with “yes”, both the report and the request that reached the model were checked:

- **Without a policy**, as a control, the user's rules reached the model with all eight agents, and the project's
  with all but Grok and Vibe. The agent's own shell command, called by the model, ran with all eight.
- **The host's prompt** reached the model exactly where the report says `agent` or `profile`, also after resuming
  in a new process.
- **Where tools are `profile`**, the allowed tool ran. The unlisted one and the agent's own command did not.
- **Where the user's and the project's settings are `profile`**, their rules no longer reached the model.
- **Where tools are `none`** and were asked for with `"need": "preferred"`, Codex (which had full access in the test
  profile) and Grok still ran their own command. Do not read `none` as “almost”. Antigravity and Kimi do ask first,
  and Cadenza refused every request, so not even the allowed tool ran.
- **The files** in the user's profile and in the project did not change, except for a `$version` that Qwen adds,
  [with or without Cadenza](EVALUATION.md#configuration-files-are-left-alone).

## Cadenza, Hydra and acpx

The three have different goals:

| | [Cadenza](README.md) | [acpx 0.27.2](https://github.com/openclaw/acpx) | [Hydra 0.1.234](https://github.com/smagnuso/hydra-acp) |
|---|---|---|---|
| What it is | a terminal client that a program can also drive | a command and a library for automation | a daemon that keeps sessions, with a terminal interface |
| How a program drives it | JSON-RPC over stdin and stdout, or over a socket next to a terminal | commands with JSON output, or a Node library | by speaking ACP to it, as an editor does |

The scenarios were fixed before the runs. Two things were added along the way to keep the comparison fair: the
Claude Code rows, and separate results for acpx's `exec` and its kept sessions. The agent is the same simulated
program for all three and records everything it receives. In the Claude Code rows the agent is real and the model is
simulated. Everything ran isolated, without accounts or network.

| Scenario | Cadenza | acpx | Hydra |
|---|---|---|---|
| A program sends a prompt | yes, and learns how the turn ended | yes, with the ending and an exit code | yes, and learns how the turn ended |
| Automatic refusal; the agent offers “once” and “always” | “once” | “once” | “once”, with `cat` |
| Automatic refusal; the agent offers only “always” | cancels the request | chooses **“always”** | chooses **“always”**, with `cat` |
| The program decides on a permission | yes | yes, with the library | yes |
| A model that the agent does not have | stops before the prompt, with the list | the same | `cat --model` goes ahead with **another model** and says so only in its log; an editor gets an error |
| The agent reopens a session in another mode | sets the requested mode; if none was requested, reports the current one | restores the earlier mode | restores the earlier mode |
| An MCP server for this session only | yes | yes | yes, plus one of its own, `hydra-acp-schedule` |
| A prompt and tools that the agent has no support for | stops before the prompt and says what is missing | sends the prompt, **without saying so** | not offered |
| Own prompt and no tools, with Claude Code | the host's prompt and no tools | the host's prompt and **Claude's own tools**, including `Bash` and `Write` | not offered |
| The same session, without the user's and the project's rules | neither, on request | without the user's by default; the project's stay, and no option was found | not offered |
| The driving program disappears during a turn | the agent stops | `exec`: it stops. Kept session: it goes on | it goes on, by design |
| The client is killed during a turn | the agent stops | `exec`: it stops. Kept session: it goes on | it goes on |
| Files left after a turn | none | `exec`: none. Kept session: history, in `~/.acpx` | history, logs and state, in `~/.hydra-acp` |
| Time until it asks for a session | 33 ms | 201 ms | 635 ms, or 319 ms with the daemon already running |
| Memory during a turn, without the agent | 12 MiB | 126 MiB | 257 MiB, in two processes |

How to read this:

- **Choosing “always” is the documented rule** of the other two, not a bug. A real agent may, however, write that rule
  into the project's files, as [Claude and Qwen do](EVALUATION.md#configuration-files-are-left-alone).
- **The mode in Cadenza** was measured through the Host API, where the program decides. In the terminal, Cadenza
  restores the mode by itself.
- **Tools in acpx.** Its documentation says that `--allowed-tools ""` allows no tools, if the adapter supports the
  option. The model still received them with both adapters tried. `--deny-all` refuses what the agent asks about, so
  the mode matters. Adapter 0.100.0, the one acpx brings, starts in `default`: Claude asked, and the command did not
  run. Adapter 0.119.2 starts in `auto`: Claude did not ask, and the command ran. Switched to `default`, it did not
  run there either.
- **“Without saying so”.** acpx's documentation does warn that other agents ignore the option. The difference is that
  the program does not learn this at run time.
- **Cadenza does not start with adapter 0.100.0** under this policy, because its profile was tested only on 0.119.2.
  That is the price of the rule above.
- **The simulated agent stops** when its input closes. An agent that does not would outlive a forced stop of any of
  the three.
- **Time and memory** are medians of 10 alternating starts with the simulated agent. A real agent adds far more than
  the difference between the clients. The figures in the [evaluation](EVALUATION.md#cost) come from another simulated
  agent and another setup, so they are not comparable with these.

### When to choose one of the others

Cadenza does not have the following. They come from the documentation of the two projects and were not tried:

- **Hydra:** the same session seen at once from a terminal, an editor, a browser or Slack; sessions that go on after
  the terminal closes; connections to other machines; a prompt queue.
- **acpx:** a Node library, multi-step flows, one prompt sent to several agents, named sessions with a queue,
  permission rules in a file.

Cadenza fits when a program must know **before the first prompt** what the agent accepted, or when a person and a
program share one window. Nothing like the report of `start` was found in the other two.

## Reproducing this

The agent script uses the agents you have installed. It sends nothing to a real model:

```sh
cargo build --release
python3 probe/agents.py --cadenza target/release/cadenza-acp
```

For the comparison, install the other two separately:

```sh
npm install --prefix ../rivals --ignore-scripts acpx@0.27.2 @hydra-acp/cli@0.1.234
python3 probe/clients.py --cadenza target/release/cadenza-acp --packages ../rivals
```

On macOS the system keeps everything in an empty profile, without network and without access to your settings.
On other systems only the environment separates them, and the scripts have not been run there. The Claude Code rows
need `claude-agent-acp` on `PATH`.

## Not checked

- Policies on real accounts, except for one turn each with Claude and Codex. Refusing, cancelling and resuming under
  a policy were not tried on an account.
- Hydra and acpx with real accounts, and their shared sessions, extensions and flows.
- Linux and Windows.
