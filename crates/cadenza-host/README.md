# Cadenza Host API, version 1

Your application (the *host*) starts `cadenza-acp` and drives a session with any ACP agent: it sends
prompts, receives what happens and answers the agent's requests. It can also say what the session is
allowed to do, and learns what was applied before the first prompt is sent.

The messages are the same with or without a terminal.

**Contents:** [Quick start](#quick-start) · [Starting](#starting) · [Calls](#calls) ·
[Policy](#policy) · [Notifications](#notifications) · [Agent requests](#agent-requests) ·
[When the host goes away](#when-the-host-goes-away) · [Errors](#errors) · [What is not guaranteed](#what-is-not-guaranteed)

## Quick start

The same complete session is written in four languages: start, report, release, prompts, events,
approval or refusal, cancel and close. There is no SDK to install. The examples use only the
standard library, plus `serde_json` in Rust.

```sh
cd crates/cadenza-acp/examples
node host.ts claude "What does this project do?"
go run host.go claude "What does this project do?"
cargo run --example host -- claude "What does this project do?"
python3 host.py claude "What does this project do?"
python3 host.py --beside claude "What does this project do?"   # next to a terminal
```

[`host.ts`](../cadenza-acp/examples/host.ts) · [`host.go`](../cadenza-acp/examples/host.go) ·
[`host.rs`](../cadenza-acp/examples/host.rs) · [`host.py`](../cadenza-acp/examples/host.py)

They expect `cadenza-acp` on `PATH`; `--cadenza PATH` names another one. The Python example also runs
next to a terminal and fills in forms.

On the wire (`→` is the host; the result of `start` is shortened):

```text
→ {"jsonrpc":"2.0","id":1,"method":"start","params":{"protocol":1,"agent":{"name":"claude"},"cwd":"/project"}}
← {"jsonrpc":"2.0","id":1,"result":{"session":"…","applied":[],"fingerprint":"…","settings":[…]}}
→ {"jsonrpc":"2.0","id":2,"method":"release"}
← {"jsonrpc":"2.0","id":2,"result":{}}
→ {"jsonrpc":"2.0","id":3,"method":"prompt","params":{"text":"Fix the test"}}
← {"jsonrpc":"2.0","id":3,"result":{"turn":1,"state":"began"}}
← {"jsonrpc":"2.0","method":"turn","params":{"turn":1,"state":"began","by":"host","text":"Fix the test"}}
← {"jsonrpc":"2.0","method":"request","params":{"request":"2","kind":"permission","to":"host","options":[…]}}
→ {"jsonrpc":"2.0","id":4,"method":"answer","params":{"request":"2","option":"allow"}}
← {"jsonrpc":"2.0","method":"message","params":{"turn":1,"by":"agent","text":"Done."}}
← {"jsonrpc":"2.0","method":"turn","params":{"turn":1,"state":"ended","ending":"finished"}}
→ {"jsonrpc":"2.0","id":5,"method":"close"}
```

`start` opens the session and reports what was applied. **No prompt reaches the agent before
`release`, not even one typed by the user.**

## Starting

| Command | Channel |
|---|---|
| `cadenza-acp --headless` | stdin and stdout. stderr carries only messages for people. |
| `cadenza-acp --host SOCKET` | A Unix socket that the host listens on and Cadenza connects to. The terminal stays with the user. Put the socket in a folder that only you can access. |
| `cadenza-acp --headless --host SOCKET` | The same socket, without a terminal. The session can outlive the host: see [when the host goes away](#when-the-host-goes-away). |

The channel is [JSON-RPC 2.0](https://www.jsonrpc.org/specification) in UTF-8, one message per line.
The host sends only calls with an `id`. Cadenza sends responses and notifications. An unknown field
in a call is an error; it is never ignored.

One process holds one session. Exit codes:

| Code | Meaning |
|---|---|
| 0 | `close`, the user quit, or the host went away and did not come back |
| 1 | the session could not begin, or the agent stopped |
| 2 | `start` was malformed, or for another version of the contract |

## Calls

| Method | Parameters | Effect |
|---|---|---|
| `start` | [below](#start) | Starts the agent and opens the session. |
| `release` | `accept`: list of requirements | Lets prompts through. `accept` names the [`given`](#the-report) requirements that you have checked yourself. |
| `prompt` | `text`, [`files`, `embed`](#files-in-a-prompt), [`key`](#sending-a-prompt-only-once) | Begins a turn. Returns its number, `turn`, and `state`. |
| `find` | `key` | Says what became of [the prompt with this key](#sending-a-prompt-only-once). Never sends anything. |
| `cancel` | | Stops the turn. |
| `answer` | `request`, and at most one of `option`, `content`, `way` | [Answers a request](#agent-requests). |
| `set` | `setting`, `value` | Changes a setting, named by its `id` or by `model`, `effort` or `mode`. Responds once the agent confirms. |
| `close` | | Ends the session and stops the agent. |

There is no prompt queue: `prompt` fails with `busy` while a turn is running.

### `start`

| Field | Content |
|---|---|
| `protocol` | `1` |
| `agent` | `{"name": "claude"}`, with a name from the [list](../../README.md#agents), or `{"command", "args", "env"}` for any other ACP command |
| `cwd` | the working folder, as an absolute path |
| `servers` | the host's MCP servers by name, in the form used by [`mcp.json`](../../README.md#mcp-servers) |
| `policy` | [what the session is allowed to do](#policy) |
| `session` | `{"id", "fingerprint", "need"}`, to [resume an earlier session](#resuming) |

The result has `session`, `agent`, `takes_images`, `takes_embeds`, `loses_links`, `applied`, `fingerprint` and
`settings`. `agent` has the
`name` and `version` that the agent gives, if any, and `way`, a mark of how this Cadenza passes it what ACP
has no word for. What was [checked](../../COMPATIBILITY.md#checking-a-new-version) counts for that way only.

If the agent needs signing in, the request arrives *before* the response to `start`. Keep reading
notifications while you wait.

### Files in a prompt

`files` and `embed` are lists of paths, relative to `cwd`.

| Field | What Cadenza sends |
|---|---|
| `files` | a link to each file (`resource_link`), and nothing of its text. A PNG, JPEG, GIF or WebP goes as the image, if the agent `takes_images`. |
| `embed` | the whole text of each file, with its address (an ACP embedded resource) |

- **This is the same for every agent.** Text leaves only for a file that you name in `embed`. Cadenza does not
  check whether that file is outside `cwd`, or in `.gitignore` or an ignore file of the agent.
- **`embed` takes UTF-8 text of up to 64 KiB (65,536 bytes) per file,** and an agent that `takes_embeds`. For
  anything else the call fails, with `invalid` or `no_embeds`. Nothing is sent, not even as a link.
- **What an agent does with a link is up to it.** Some give the model only the path. Grok, OpenCode and Qwen read
  the file at once and add its text to the prompt.
- **`loses_links` means that the agent is known to leave out some linked files without saying so.** This is Qwen,
  if the path has a space, a letter outside ASCII, `%`, `#` or `?`, or if the file is outside `cwd` or ignored.
  Use `embed` for text. For any other file, write its path in `text`, so that the model can open it.

A Cadenza that has no `embed` yet has no `takes_embeds` in the result of `start` either.

### Sending a prompt only once

The `id` of a call only pairs it with its response. To be able to repeat a prompt safely, give it a `key`: any
string that you use for no other prompt of the session.

| You call | Cadenza answers |
|---|---|
| `prompt` with a new `key` | `{"turn": 3, "state": "began"}`: Cadenza has taken it. It does not say that the agent or the model has done anything yet. |
| the same `prompt` again | the same turn as it is now, such as `{"turn": 3, "state": "ended", "ending": "finished"}`. Nothing is sent. |
| another `prompt` with that `key` | the error `conflict` |
| `find` with the `key` | the same as for a repeated prompt, or `{"state": "unknown"}` |

- **A key is used up once the turn has begun,** however it ends. A prompt that is refused, for example with `busy` or
  `held`, leaves it free.
- **The same text under two keys is two prompts.** So it is with no key at all.
- **The whole call is compared:** `text`, `files` and `embed`, with the paths as you wrote them. What is in the files is
  not, because the agent may have changed them since. To send a file again after it has changed, use a new key.
- **Cadenza knows the keys for as long as its process runs,** and writes them nowhere. After a restart `find` says
  `unknown`, and a `prompt` with an old key is a new prompt. So ask `find` first, and never repeat a prompt that is
  `unknown` without checking. When you [resume](#resuming) the session, its history comes as `message` notifications by
  `person`. If your text is there, the agent received it. If it is not, that proves nothing, because ACP has no name for
  a prompt. [The eight agents that were tried kept even one that was cut off](../../EVALUATION.md#a-host-that-goes-away).

## Policy

Without a `policy`, the agent behaves as usual. Everything you ask for is required unless you add
`"need": "preferred"`. A required item that cannot be met stops the start, with the reason, before any
prompt is sent.

Cadenza never meets a requirement by changing the agent's or the project's configuration. If there is
no other way, the requirement is reported as `none`.

```json
{
  "system_prompt": {"mode": "override", "text": "…"},
  "model": {"value": "provider/model", "locked": true},
  "effort": {"value": "high", "need": "preferred"},
  "commands": {"allow": ["compact"]},
  "tools": {"allow": {"host": ["read"]}, "ask": {"host": ["write"]}},
  "inherit": {},
  "turn_off": {"web_search": "required", "subagents": "preferred"},
  "requests": {"permissions": "host", "forms": "refuse", "sign_in": "terminal", "timeout": 120},
  "on_disconnect": "end"
}
```

| Field | Meaning |
|---|---|
| `system_prompt` | `append` adds to the agent's instructions, `override` replaces them. |
| `model`, `effort`, `mode` | The value, as the agent writes it. With `locked` the user cannot change it; the host still can, with `set`. |
| `commands` | The only `/` commands of the agent that are let through. |
| `tools` | The only tools of the session, by server. Those in `allow` run without asking; those in `ask` ask every time. If `ask` is empty, every permission request is refused. |
| `approve` | Tools of the session's MCP servers that Cadenza [says yes to](#approving-chosen-tools), once each time the agent asks. Everything else stays as it is without it. Not together with `tools`. |
| `inherit` | What to keep of the user's: `settings`, `project`, `servers`. Without `inherit` everything is kept; with `{}` nothing is. Sign-in is always kept. |
| `turn_off` | What the agent is not to do with its own tools: `web_search`, `web_fetch` (reading a page), `browser`, `screen`, `subagents`. Each is `required` or `preferred`, and has its own line in the report, such as `turn_off.web_search`. Some tools [go together](#what-each-agent-supports). An MCP server that does the same stays. |
| `requests` | Who answers permissions, forms and sign-in: `terminal`, `host` or `refuse`. The default is the terminal, or the host when there is none. [What each choice means](#who-answers). `timeout` is how many seconds a request [waits for the host](#a-request-that-nobody-answers). |
| `on_disconnect` | What happens [when the host goes away](#when-the-host-goes-away): `end`, `refuse` or `{"wait": seconds}`. |

### Approving chosen tools

For work without anyone watching, name the tools that may run. The agent keeps its own tools, its settings and the
project's rules:

```json
{
  "approve": {"tools": {"docs": ["read", "search"]}},
  "requests": {"permissions": "refuse"}
}
```

- **Cadenza answers each matching request with `allow_once`.** It never gives a permanent answer or sends the list to
  the agent. The host still sees every `request`, with `"to": "approve"`, and its `request_closed` by `policy`.
- **Only a tool that is certain to be the one is approved.** The agent has to say its name and its server in a field
  meant for programs. The same name on another server, one of the agent's own tools, a tool known only by its title,
  or a request with two different ways to say yes once, goes where `requests.permissions` says. So does everything
  while the session is [held](#drift). A request with just a call ID can use the name and server of a call still
  under way in the open session. Calls replayed from history do not count.
- **It ends with the session,** and stops while the host is [away](#when-the-host-goes-away). A resumed session has only
  what its own `start` asks for; `approve` is not part of the `fingerprint`.
- **Names** have only letters, digits, `-` and `_`. A server's name has no `__` and does not end in `_`, and a tool's
  does not begin with it: agents write the two in one, with `__` between them.
- **An agent can still run tools without asking.** What the user has forbidden in the agent's settings stays
  forbidden. If the user's settings say to ask for a tool, `approve` answers that question too. Agents do not say
  why they ask.
- **The agent's own tools are not in it,** because a name such as `Bash` would approve every command. With
  `"permissions": "host"` you get the name and the input of each, and answer one by one.

Whether an agent asks depends on its [mode](../../COMPATIBILITY.md#what-runs-without-a-question). **Muse** normally
asks a model of its own. If you set `approve` or `requests.permissions`, Cadenza starts Muse with
`MUSE_DISABLE_APPROVAL_JUDGE=1` so questions can reach you. A value in the environment or in `agents.json` stays.
Muse needs a trusted folder to start servers. Cadenza never adds `--trust-workspace`.

#### Checking whose server it is

With **Codex, Devin and Muse**, give the server a name nobody else would use, for example by adding random letters
and digits for each session. Codex and Devin name the server without saying where it came from. Both report
`approve` as `given`, so if you require it you must accept it along with `servers` at `release`.

- **Devin** first asks for the list of tools during the first turn. Before `release` you have only the name you
  chose. Check that your own server receives `tools/list` in that turn. What Devin does on a name clash has
  not been seen. Every version needs the host's judgment.
- **Codex and Muse** ask for the list before the first prompt. Wait for `tools/list` at your server before
  `release`. If it never comes, keep the prompts held and `close` the session.

Codex used the user's server in place of the host's on a name clash. It never contacted the host's. Adapters 2.17.0
and 2.18.0 reported the clash as a startup failure before the first prompt. As soon as Cadenza receives the failure,
it sends a `server` notification and stops approving tools of that name. Their requests follow `requests.permissions`.

**Muse needs ASCII letters and digits only**, in both the server name and every tool name in `approve`. Otherwise
`approve` is `none`. Muse 1.5.5 refused an exact name clash with a user's or project's server at session start. But
it gave the project's `my.docs` the name of the host's `my_docs` even though **both** received `tools/list`.
The [name check](../../EVALUATION.md#devin-and-muse) rules out that ambiguity.

### The report

Each item in `applied` has `requirement`, `need`, `source` and, where there is something to add,
`detail`.

| `source` | Who vouches for it | Enough for a required item |
|---|---|---|
| `cadenza` | Cadenza enforces it itself | yes |
| `agent` | the agent confirmed the value, or announces that it supports the requirement | yes |
| `profile` | it was requested in the agent's own way, on a version where its effect was checked | yes |
| `expected` | nobody yet: it was requested in the same way, on a version that was not tried | yes |
| `given` | nobody: it was passed on, and something is left for you to look at | only if you name it in `release` |
| `none` | it is not met | no: `start` fails with `unmet` |

**`expected` is not proof.** What ACP has no word for, an agent may drop in a new version without saying so. If your program
relies on it, for example to keep tools away from the model, look at `source` before you call `release`, or
[check that version first](../../COMPATIBILITY.md#checking-a-new-version). `detail` names the versions that were tried
and the one that runs.

Two options still need the host's judgment on a tried version. They are [`approve` with Codex and Devin](#checking-whose-server-it-is)
and [`turn_off` with OpenCode](#what-each-agent-supports) when the user's or the project's settings are inherited.
Both are `given`.

A startup failure reported by Codex blocks approval of that name throughout the session, even when the server
came from `mcp.json` or a subagent reported the failure. Only a failure of a host server in the main session
changes `servers` from `given` to `none`. Its `detail` names the server and gives the reason. If the
session has yet to begin, `start` fails with `unmet`. If it is held, `release` fails with `unmet` even with `servers`
in `accept`. After release, the turn continues and `reconnected` carries the updated report.

Claude adapters 0.119.2 and 0.120.1 give a first-turn `notice` for people. Its text does not change `servers` or
`approve`. Confirm that your own server received `tools/list`. With [Devin](#checking-whose-server-it-is), check
during the first turn. With the other agents tried, you can wait for it before `release`.

If a server is given by address to Antigravity or Vibe, `detail` also says what does not work that way.
With both, a server such as a browser's has to be given as a command:
[what was tried](../../EVALUATION.md#mcp-servers).

### What each agent supports

`commands`, `inherit.servers` and `requests` work with every agent. `model`, `effort` and `mode` work
where the agent announces the setting. The rest depends on the agent and its version: see the
[Agent capability matrix](../../COMPATIBILITY.md#agent-capability-matrix), which links to the evidence.

Cadenza prefers ACP. If the agent announces that it takes the system prompt in the `mode` you ask for,
the prompt goes that way on any version. What ACP has no word for is passed in the agent's own way. A newer
version of the agent does not stop the start by itself. A required item does stop it on a version older than
those tried, or on one that failed a check on this computer: [how `source` is chosen](../../COMPATIBILITY.md#when-an-agent-is-updated).
If the item is only preferred, it is passed on even so: as `given` in the first case, and as `none` in the
second, where it was seen not to work.

- **`turn_off`** works with Claude, Codex, Grok, OpenCode, Qwen and Vibe. Codex opens pages through `web_search`,
  so turning it off takes page reading with it. For `web_fetch` alone the report says `none`. Ask for both and
  they follow the same version rules. Grok can turn off each separately. With `subagents` it loses its tool for running
  code too. With OpenCode, `turn_off` is `given` unless you add `"inherit": {}`. An agent that the user or the
  project has defined could otherwise be allowed the tool by name.
- **`tools` with Claude and Qwen** also needs `inherit` without `settings` and without `project`.
  Otherwise whatever the user or the project has allowed would run too.
- **`approve`** works with Antigravity, Claude, Grok, Qwen and Vibe. With Codex, Devin and Muse,
  [check your server](#checking-whose-server-it-is). Use only ASCII letters and digits in names with Muse, and
  leave out `-` with Vibe. Kimi and OpenCode do not say for certain whose a tool is, so `approve` is `none`.
- **The mode, with `tools`.** Claude and Qwen are kept in `default` and Vibe in `ask`, the only modes
  in which they ask before every tool that is not allowed. Another `mode` is refused with `invalid`.
- **Unlisted tools can still be visible to the model.** Claude and Qwen still show the other tools of the host's
  servers, and Vibe its own tools. Calls to them are refused. With Grok, `turn_off.web_search`
  leaves `WebSearch` visible too: a call to it is refused, and the turn goes on.
- **Qwen** leaves out the user's and the project's settings together or not at all. Without them, its
  own tools are limited to files, commands and goals.
- **Claude** cannot leave out `settings` while keeping `project`: it also looks for rules in the
  folders above the project, which usually include the user's. Without `settings`, an API key kept in
  `settings.json` and the connectors of the claude.ai account are lost too. Account sign-in stays.
- **OpenCode** without `settings` has no skills at all, because the user's cannot be left out
  separately. Its way to sign in does nothing when a host chooses it: use `opencode auth login`.
- **Codex** keeps its notes on skills and permissions next to the prompt that replaces its own.
- **Grok** received the host's prompt when signed in with an API key. This was not checked with an
  account.
- **Antigravity, Codex, Grok and Vibe** read the user's settings whatever they are told. For Vibe that
  includes the commands in `hooks.toml`.

### Resuming

A session keeps the instructions it was created with. That is why you pass back the `fingerprint` from
the first `start`: it covers `system_prompt`, `tools`, `inherit` and `turn_off`. If it matches, the `session`
requirement is `given`; otherwise it is `none`. Cadenza stores nothing, so the fingerprint is the host's
word, not proof.

To move a session to another policy, set `"need": "preferred"` in `session`. The report then says what
was applied of the new one. What the agent and the model received earlier stays in the history,
including the user's rules. A prompt passed over ACP (Claude, and Codex with `append`), or added with Grok,
can no longer be changed: the agent keeps the first one, and `system_prompt` is reported as `none`.

Some agents reopen a session in a different mode from the one it was left in. `settings` shows the
current mode before `release`. If the mode matters to you, ask for it with `mode` when you resume too:
Cadenza sets it and checks it, and if it cannot, the session does not begin.

A session started by a host is never reported to the terminal over OSC 7577, not even with `--host`.
Only the host resumes it, under its own policy.

### Drift

If the agent changes a `locked` setting by itself, the host receives `drift`. For a required item the
turn is stopped and prompts wait for another `release`, which is possible only once the setting is back
at the requested value.

## Notifications

| Method | Content |
|---|---|
| `turn` | `turn`, `state` (`began` or `ended`); `by` (`host` or `person`) and `text` when it begins; `ending` and `why` when it ends |
| `message` | `by` (`agent`, `thought` or `person`), `text` in chunks, and `id` if the agent sends one |
| `notice` | `level` (`info`, `warning`, `error`) and `text`: something for people that is not part of the answer |
| `server` | `server` (the name), `state` (`failed`) and `why` when the agent reports a startup failure |
| `tool` | `id`, [`name`, `origin`, `server`, `subagent`](#whose-a-tool-is), `title`, `status` (`running`, `completed`, `failed`), `only_reads`, `input`, `content`, `places`. A later one with the same `id` carries only what changed. |
| `plan` | `steps`, each with `text` and `status` (`pending`, `running`, `completed`) |
| `commands` | `commands`, each with `name`, `about` and `takes` |
| `usage` | `used` and `size` of the context, in tokens, and `cost` (`amount`, `currency`) |
| `settings` | `settings`, each with `id`, `name`, `about` (`model`, `effort`, `mode`), `value` and `choices` |
| `subagent` | `subagent`, `title`, and `doing` (`working`, `waiting` or an `ending`) with `why`, where the agent tells them |
| `between` | a message between agents: `id`, `from`, `to`, `text`; what follows comes as `more` |
| `request` · `request_closed` | [a request from the agent](#agent-requests) · [`by` and `outcome`](#how-a-request-ends): who closed it, and with what |
| `reconnected` | how things stand, for a host that has [come back](#when-the-host-goes-away) |
| `drift` | `requirement`, `wanted`, `found`, and `held` if prompts now wait |
| `state` | `records`: the states that a terminal receives over OSC 7501 |
| `ended` | the last message, with `failure` if there was an error |

- `ending` is `finished`, `cancelled`, `token_limit`, `request_limit`, `refused`, `failed` or `unknown`.
- `plan`, `commands`, `usage` and `settings` carry the whole state each time.
- What comes from the agent also has `session` and `turn`. The history of a resumed session has
  `"history": true`.
- A field with nothing in it is left out.
- `person` on the wire is the user at the terminal.

### Whose a tool is

These fields are in `tool` notifications and in the `tool` of a permission request. Only what the agent says in a field
meant for programs goes in them. Cadenza never guesses from the title.

| Field | Content |
|---|---|
| `name` | the tool's name, without the server's where the two can be told apart. Left out if the agent does not give it. |
| `origin` | `server`: of an MCP server. `other_server`: of one that the agent has from elsewhere, such as the user's settings; only Claude says so. `agent`: the agent's own. `unknown`: the agent does not say. |
| `server` | the name of that server |
| `subagent` | the subagent that calls it, where the agent only marks the call (Grok's requests, Qwen). With Antigravity, Claude, Codex, Devin, OpenCode and Grok's other calls, the `session` is the subagent's own. Kimi and Vibe do not say. |

- **`origin` and `server` come together:** a later `tool` with an `origin` and no `server` is of no server.
- **The reason** for a request, where the agent gives one, is in the `content` of its `tool`.
- **A tool ran without a question** if its `id` never came in a `request`.
- **Devin** marks a subagent's tools, thoughts and text. It asks for permission in the main session without that
  mark. Cadenza uses the call ID to show the request under the subagent while the call is still open.
- **Muse** sends only a subagent's title, start and end. For an ambiguous `mcp__` name, the host gets the full name
  and `origin` is `unknown`. [Check whose server it is](#checking-whose-server-it-is) before approving tools.

### Agent requests

| `kind` | Content | Answer with |
|---|---|---|
| `permission` | `tool`, and `options`, each with `id`, `name` and `effect` | `option`: the `id` of one |
| `form` | `message`, and `fields`, each with `name`, `label`, `detail`, `required`, `takes` (`text`, `integer`, `number`, `one`, `many`), `choices`, `least`, `most` and `default`. Each of the `choices` has `value`, `name` and `detail`. `detail` is there only when the agent says more than the label: with Claude's questions, it can be the question itself | `content`: the values by name |
| `sign_in` | `message`, and `ways`, each with `id`, `name` and `needs_terminal` | `way`: the `id` of one |

- **The host gets only one-time answers:** `allow_once` and `reject_once`. Some agents write permanent
  ones (`allow_always`, `reject_always`) into the project's settings, so only the user can give them, in
  the terminal. To allow something every time, answer every request, or [name the tool](#approving-chosen-tools).
  Devin calls its `plan_bypass` (leave the plan and bypass all permissions) a one-time answer, but it counts
  as a permanent one here.
- **When Cadenza refuses**, by policy or because the host is gone, it chooses `reject_once`. If the agent
  does not offer that, it cancels the request.
- **An `answer` with none of the three means no.** The permission is cancelled, the form is declined,
  and without sign-in the session does not begin.

#### Who answers

`to` says whose a request is. The host hears of each one, but can answer only its own. The first valid
answer closes a request.

| `to` | What the host sees | If it answers |
|---|---|---|
| `host` | `request`, then `request_closed` by `host` | its answer counts |
| `terminal` | `request`, then `request_closed` by `person` | `not_yours` |
| `refuse` | `request`, and at once `request_closed` by `policy` | `closed` |
| `approve` | the same, for a [tool to approve](#approving-chosen-tools) | `closed` |

Devin's forms to set up its cloud machines ask for secrets, and are rejected with a protocol error: neither the
host nor the user sees them.

Two kinds of request are settled earlier, because the agent is told at the start what it may ask for:

- **Forms with `refuse`** are not asked at all, so the host sees nothing. The agent is told that there are
  no forms, and can leave out what depends on them: Claude, for one, no longer offers its question tool to
  the model. An agent that asks anyway gets a protocol error. To see each form and decline it, choose
  `host` and answer with none of the three.
- **Signing in by a command of the agent** needs a person at a terminal, so the agent may offer it only when
  `sign_in` goes to `terminal`. Otherwise the host gets the other ways, and `ways` can be empty, as with
  Claude. The user then has to sign in once in the ordinary `cadenza-acp`, or with the agent itself. Kimi
  offers its command anyway, with `needs_terminal`; a host that chooses it gets `invalid`.

#### How a request ends

Each request has exactly one `request_closed`, with `by` and `outcome`. If the session ends first, there is only `ended`.

| `by` | Who closed it |
|---|---|
| `host`, `person` | whoever answered |
| `policy` | Cadenza, as the policy says or because the host is gone |
| `timeout` | Cadenza, because the host did not answer in time |
| `agent` | the agent took it back, the turn ended, or the sign-in came to its end |

| `outcome` | Meaning |
|---|---|
| `allowed`, `refused` | the tool may run, or may not |
| `answered`, `declined` | the form is filled in, or is not. `declined` also means that nobody signed in, and `answered` that the user chose an option whose effect the agent does not say. |
| `signed_in`, `failed` | the sign-in worked, or did not. After `failed` comes a new `request`. |
| `cancelled` | the agent got no answer: the request was taken back, or the agent offers no `reject_once` |

#### A request that nobody answers

Without `timeout` a request waits for as long as the session runs. With it, Cadenza closes a request `to` the host
after that many seconds, `by` `timeout`:

- **a permission** gets `reject_once`, or is cancelled if the agent does not offer that;
- **a form** is declined;
- **a sign-in** counts as not done. Before the session has begun, `start` then fails with `failed`. The time includes the
  sign-in itself, so leave enough of it for a browser.

The first to come decides. An answer that arrives after that gets `closed`, and changes nothing. A request `to` the
terminal has no limit.

### When the host goes away

The host is gone when the channel closes. `on_disconnect` says what then happens:

| Value | Effect |
|---|---|
| `end` | The session ends. This is the default. |
| `refuse` | Only next to a terminal: the user carries on, and whatever was for the host is refused. |
| `{"wait": 60}` | Only with a socket: the host has that many seconds to come back. Then the session ends. The whole path of the socket has to fit in an address, which is about 100 bytes. |

While Cadenza waits:

- the turn that is running goes on, and requests stay open for the host, up to their `timeout`;
- nothing is [approved](#approving-chosen-tools), and no new prompt goes out, not even the user's.

Listen on the same socket again, from the same program or a new one. Cadenza connects, and first sends `reconnected`,
with everything that `start` returned, and besides:

- `turn`: the number of the turn that is running, if one is;
- `requests`: those that wait for you, each as in its `request` notification.

Then call `find` for a prompt whose response you missed. Here `unknown` is certain: Cadenza never took it, so you can
send it. Call `release` once you have looked at the report. Until then new prompts wait, and so does what Cadenza
[approves by itself](#approving-chosen-tools). Your own `answer` to an open request counts at once.

- **You are back once you have called something.** A connection alone does not stop the time: something may listen on
  the socket with nobody behind it.
- **What was told while you were away is not told again.** The text of an answer that you missed is in the agent's
  history, which you get when you resume the session.
- **If nothing connects in the time you gave, the session is over.** It also ends at once if the agent stops, or if it
  had not begun when the host went away.

## Errors

`message` is for people. Programs should read `data.reason`:

| `reason` | When |
|---|---|
| `parse`, `request`, `method`, `invalid` | the message is malformed |
| `protocol` | it is for another version of this contract |
| `not_started`, `not_ready`, `started` | it came too early, or `start` was sent twice |
| `unmet` | a requirement is not met. `data.unmet` says which ones, and why. |
| `failed` | the agent did not start, or did not open the session, for example because it cannot resume one |
| `refused` | the agent did not accept the value |
| `held` | `release` has not been sent, or drift has stopped the work |
| `busy` | a turn is running |
| `sign_in`, `gone`, `no_session` | sign-in is missing, the agent has stopped, there is no session |
| `no_images`, `no_embeds` | the agent takes no images, or only links to files |
| `command` | the policy does not allow the command |
| `conflict` | another prompt was sent with this `key` |
| `closed`, `not_yours` | the request is already closed, or it is the user's to answer |

## What is not guaranteed

- **That a turn goes on after a refusal.** Grok and OpenCode end it, as `cancelled`. Antigravity,
  Claude, Codex, Kimi, Qwen and Vibe go on.
- **That the model obeys.** The report says what the agent was given, not what the model will do.
- **The agent's side requests.** Antigravity, Claude, Codex, Grok, Qwen and Vibe send requests of their
  own without the host's prompt, usually to title the session. Codex also asks a model this way whether
  a tool may run.
- **Isolation.** A tool that runs commands can reach whatever the user can. If you need isolation, run
  `cadenza-acp` in a sandbox.
- **Configuration managed by an organisation**, which takes precedence in OpenCode.
- **Cleanup after a forced stop.** Some agents read the host's prompt from a temporary file that only the
  user can read. It is removed on exit, but not after `kill -9`.
- **The effect of a tool that is already running** when the turn is stopped.
- **That a prompt ran exactly once.** Cadenza sends it to the agent once for each [key](#sending-a-prompt-only-once), as
  long as its own process runs, and never by itself again. What the agent and the model did with it, it cannot know.
- **That `finished` means the model answered.** When its provider fails, Antigravity can end the turn
  as `finished` with the error as its message text.

A host that stops reading is treated as gone once 64 MiB are waiting for it. Windows is not supported.
