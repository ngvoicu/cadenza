# Cadenza Host API, version 1

Your application (the *host*) starts `cadenza-acp` and drives a session with any ACP agent: it sends
prompts, receives what happens and answers the agent's requests. It can also say what the session is
allowed to do, and learns what was applied before the first prompt is sent.

The messages are the same with or without a terminal.

**Contents:** [Quick start](#quick-start) · [Starting](#starting) · [Calls](#calls) ·
[Policy](#policy) · [Notifications](#notifications) · [Agent requests](#agent-requests) ·
[Errors](#errors) · [What is not guaranteed](#what-is-not-guaranteed)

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
← {"jsonrpc":"2.0","id":3,"result":{"turn":1}}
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

The channel is [JSON-RPC 2.0](https://www.jsonrpc.org/specification) in UTF-8, one message per line.
The host sends only calls with an `id`. Cadenza sends responses and notifications. An unknown field
in a call is an error; it is never ignored.

One process holds one session. Exit codes:

| Code | Meaning |
|---|---|
| 0 | `close`, the user quit, or the host went away |
| 1 | the session could not begin, or the agent stopped |
| 2 | `start` was malformed, or for another version of the contract |

## Calls

| Method | Parameters | Effect |
|---|---|---|
| `start` | [below](#start) | Starts the agent and opens the session. |
| `release` | `accept`: list of requirements | Lets prompts through. `accept` names the [`given`](#the-report) requirements that you have checked yourself. |
| `prompt` | `text`, [`files`, `embed`](#files-in-a-prompt) | Begins a turn and returns its number. |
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
  "requests": {"permissions": "host", "forms": "refuse", "sign_in": "terminal"},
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
| `turn_off` | What the agent is not to do with its own tools: `web_search`, `web_fetch` (reading a page), `browser`, `screen`, `subagents`. Each is `required` or `preferred`, and has its own line in the report, such as `turn_off.web_search`. The rest of its tools stay, and so does an MCP server that does the same. |
| `requests` | Who answers permissions, forms and sign-in: `terminal`, `host` or `refuse`. The default is the terminal, or the host when there is none. [What each choice means](#who-answers) |
| `on_disconnect` | `end` closes the session when the host goes away. `refuse`, only next to a terminal, lets the user carry on; whatever was for the host is refused. |

### Approving chosen tools

For work without anyone watching, name the tools that may run. The agent keeps its own tools, its settings and the
project's rules:

```json
{
  "approve": {"tools": {"docs": ["read", "search"]}},
  "requests": {"permissions": "refuse"}
}
```

- **Cadenza answers each request with `allow_once`.** It never gives a permanent answer and passes nothing to the
  agent. The host still sees every `request`, with `"to": "approve"`, and its `request_closed` by `policy`.
- **Only a tool that is certain to be the one is approved.** The agent has to say its name and its server in a field
  meant for programs. The same name on another server, one of the agent's own tools, a tool known only by its title,
  or a request with two different ways to say yes once, goes where `requests.permissions` says.
- **It ends with the session,** or when the host goes away. A resumed session has only what its own `start` asks for;
  `approve` is not part of the `fingerprint`.
- **It answers questions, and asks none.** What the agent runs without asking still runs, and what the user has
  forbidden in the agent's settings stays forbidden. If the user's settings say to ask for a tool, `approve` answers
  that question too: agents do not say why they ask.
- **The agent's own tools are not in it,** because a name such as `Bash` would approve every command. With
  `"permissions": "host"` you get the name and the input of each, and answer one by one.

Whether an agent asks at all depends on its mode: see [what runs without a
question](../../COMPATIBILITY.md#what-runs-without-a-question).

### The report

Each item in `applied` has `requirement`, `need`, `source` and, where there is something to add,
`detail`.

| `source` | Who vouches for it | Enough for a required item |
|---|---|---|
| `cadenza` | Cadenza enforces it itself | yes |
| `agent` | the agent confirmed the value, or announces that it supports the requirement | yes |
| `profile` | it was requested in the agent's own way, on a version where its effect was checked | yes |
| `given` | it was passed on, but nothing shows that it took effect | only if you name it in `release` |
| `none` | it is not met | no: `start` fails with `unmet` |

The host's MCP servers are always `given`, because agents do not say when a server failed to start.
Your server can see whether the agent asked for its list of tools; send `release` after that. Qwen
0.21.10, for one, opens the session before it connects to the servers, so a prompt sent at once goes
out without their tools.

If a server is given by address to Antigravity or Vibe, `detail` also says what does not work that way.
With both, a server such as a browser's has to be given as a command:
[what was tried](../../EVALUATION.md#mcp-servers).

### What each agent supports

`commands`, `inherit.servers` and `requests` work with every agent. `model`, `effort` and `mode` work
where the agent announces the setting. The rest depends on the agent and its version: see the
[Agent capability matrix](../../COMPATIBILITY.md#agent-capability-matrix), which links to the evidence.

Cadenza prefers ACP. If the agent announces that it takes the system prompt in the `mode` you ask for,
the prompt goes that way on any version. What ACP has no word for is passed in the agent's own way. That
counts as `profile` on the versions in that table, and on those
[checked on this computer](../../COMPATIBILITY.md#when-an-agent-is-updated). On any other version a
required item stops the start, and one with `"need": "preferred"` is passed on and reported as `given`.
If a check on this computer saw it fail with the version that runs, it is `none`, even if that version is in
the table, and `detail` says what was seen. The option is still passed on when the item is preferred.

- **`turn_off`** works with Claude, Codex, Grok, OpenCode, Qwen and Vibe. Codex and Grok have one switch
  for `web_search` and `web_fetch`: asked for `web_fetch` alone, they get `none`; asked for both,
  `web_fetch` is only `given`. Grok loses its tool for running code together with `subagents`. With
  OpenCode, add `"inherit": {}` if it is required: an agent that the user or the project has defined
  could otherwise be allowed the tool by name.
- **`tools` with Claude and Qwen** also needs `inherit` without `settings` and without `project`.
  Otherwise whatever the user or the project has allowed would run too.
- **`approve`** works with Antigravity, Claude, Grok, Qwen and Vibe, and with Codex once you accept it in `release`:
  if the user has a server of the same name in Codex's settings, Codex calls that one, and only your server can tell.
  Kimi, OpenCode and the others do not say for certain whose a tool is, so it is `none`. With Vibe it is also `none`
  if the server or a tool has `-` in its name.
- **The mode, with `tools`.** Claude and Qwen are kept in `default` and Vibe in `ask`, the only modes
  in which they ask before every tool that is not allowed. Another `mode` is refused with `invalid`.
- **Unlisted tools can still be visible to the model:** the other tools of the host's servers with
  Claude and Qwen, and Vibe's own tools. Calls to them are refused.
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
including the user's rules. A prompt passed over ACP (Claude, and Codex with `append`) can no longer be
changed: the agent keeps the first one, and `system_prompt` is reported as `none`.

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
| `tool` | `id`, [`name`, `origin`, `server`, `subagent`](#whose-a-tool-is), `title`, `status` (`running`, `completed`, `failed`), `only_reads`, `input`, `content`, `places`. A later one with the same `id` carries only what changed. |
| `plan` | `steps`, each with `text` and `status` (`pending`, `running`, `completed`) |
| `commands` | `commands`, each with `name`, `about` and `takes` |
| `usage` | `used` and `size` of the context, in tokens, and `cost` (`amount`, `currency`) |
| `settings` | `settings`, each with `id`, `name`, `about` (`model`, `effort`, `mode`), `value` and `choices` |
| `subagent` | `subagent`, `title`, and `doing` (`working`, `waiting` or an `ending`) with `why`, where the agent tells them |
| `between` | a message between agents: `id`, `from`, `to`, `text`; what follows comes as `more` |
| `request` · `request_closed` | [a request from the agent](#agent-requests) · who closed it: `host`, `person`, `agent` or `policy` |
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
| `name` | the tool's name, without the server's. Left out if the agent does not give it. |
| `origin` | `server`: of an MCP server. `other_server`: of one that the agent has from elsewhere, such as the user's settings; only Claude says so. `agent`: the agent's own. `unknown`: the agent does not say. |
| `server` | the name of that server, with `origin` `server` |
| `subagent` | the subagent that calls it, where the agent only marks the call (Grok's requests, OpenCode). Claude and Codex give a subagent a `session` of its own, and it is that. Antigravity, Kimi and Vibe do not say. |

- **The reason** for a request, where the agent gives one, is in the `content` of its `tool`.
- **A tool ran without a question** if its `id` never came in a `request`.
- **A server's name does not prove which server it is** if the user has another of the same name in the agent's
  settings. This was seen with Codex. A name that nobody else would use avoids it.

### Agent requests

| `kind` | Content | Answer with |
|---|---|---|
| `permission` | `tool`, and `options`, each with `id`, `name` and `effect` | `option`: the `id` of one |
| `form` | `message`, and `fields`, each with `name`, `label`, `required`, `takes` (`text`, `integer`, `number`, `one`, `many`), `choices`, `least`, `most` and `default` | `content`: the values by name |
| `sign_in` | `message`, and `ways`, each with `id`, `name` and `needs_terminal` | `way`: the `id` of one |

- **The host gets only one-time answers:** `allow_once` and `reject_once`. Some agents write permanent
  ones (`allow_always`, `reject_always`) into the project's settings, so only the user can give them, in
  the terminal. To allow something every time, answer every request, or [name the tool](#approving-chosen-tools).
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

The agent can also take a request back, which closes it by `agent`. Two kinds of request are settled
earlier, because the agent is told at the start what it may ask for:

- **Forms with `refuse`** are not asked at all, so the host sees nothing. The agent is told that there are
  no forms, and can leave out what depends on them: Claude, for one, no longer offers its question tool to
  the model. An agent that asks anyway gets a protocol error. To see each form and decline it, choose
  `host` and answer with none of the three.
- **Signing in by a command of the agent** needs a person at a terminal, so the agent may offer it only when
  `sign_in` goes to `terminal`. Otherwise the host gets the other ways, and `ways` can be empty, as with
  Claude. The user then has to sign in once in the ordinary `cadenza-acp`, or with the agent itself. Kimi
  offers its command anyway, with `needs_terminal`; a host that chooses it gets `invalid`.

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
- **The effect of a tool that is already running** when the turn is stopped. Cadenza never resends
  anything.

A host that stops reading is treated as gone once 64 MiB are waiting for it. Windows is not supported.
