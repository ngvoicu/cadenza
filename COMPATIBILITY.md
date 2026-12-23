# Compatibility and comparison

The first part says what each agent can do through Cadenza, and how much of it a program can control through the
[Host API](crates/cadenza-host/README.md). The second puts Cadenza next to Hydra and acpx in the same scenarios.

[README](README.md) · [Host API](crates/cadenza-host/README.md) · [Evaluation](EVALUATION.md)

## Agent capability matrix

Checked on 22 and 23 December 2026 on macOS, on the versions in the header. Where two versions of an agent gave
different results, each has its column. The links lead to what was done and what came out.

In short, a program can set:

- **the system prompt, the tools and what is inherited** with Claude Code, OpenCode and Qwen;
- **the system prompt and the tools** with Vibe, which still reads the user's settings;
- **the system prompt** with Antigravity, Codex and Grok;
- **none of these** with Devin, Kimi and Muse, which run as the user has set them up.

| | Meaning |
|---|---|
| 🔒 | Cadenza does it itself, whatever the agent does |
| ✅ | tried on this version, and it worked: `S` with a simulated model, `R` with a real account or model |
| 🟡 | works in part; the note says what is missing |
| 📄 | the agent says that it can, or offers the model a tool for it; not tried |
| ➡️ | passed on; nothing confirms that it took effect |
| 🔧 | not through the policy, but an [option of the agent itself](EVALUATION.md#web-browser-and-screen) does it |
| ❌ | not offered, or no way is known |
| ❔ | not tried |

| | Antigravity<br>1.6.3 | Claude Code<br>2.1.355,<br>adapter 0.119.2 | Codex<br>0.179.0,<br>adapter 2.17.0 | Devin<br>3000.18.2 | Grok<br>2.0.25 | Kimi<br>2.10.2 | Muse<br>1.5.4 | OpenCode<br>2.6.7 | Qwen<br>0.21.10 | Qwen<br>0.31.0 | Vibe<br>3.2.7 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **Checked with**, December 2026 | S 23<br>R 23 | S 23<br>R 23 | S 23<br>R 23 | R 22–23 | S 23<br>R 22–23 | S 23 | S 23 <sup>1</sup><br>R 23 | S 23<br>R 22 | S 23 | S 23 | S 23<br>R 22 |
| **System prompt** | | | | | | | | | | | |
| [Added to the agent's own](EVALUATION.md#strict-policy) <sup>2</sup> | ✅ S | ✅ S | ✅ S | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S |
| [In place of the agent's own](EVALUATION.md#strict-policy) <sup>2</sup> | ❌ | ✅ S R | ✅ S R | ❌ | ✅ S <sup>3</sup> | ❌ | ❌ | ✅ S | ✅ S | ✅ S | ❌ |
| **Model, effort, mode** | | | | | | | | | | | |
| [Choose the model](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S R | ✅ S R | ✅ R | 📄 <sup>4</sup> | 📄 <sup>4</sup> | 📄 | ✅ S R | 📄 <sup>4</sup> | 📄 <sup>4</sup> | ✅ S |
| [Choose the effort](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S | ✅ R | ✅ R <sup>5</sup> | ❌ | ❔ <sup>4</sup> | ❌ | ✅ S R | ✅ S | ❔ <sup>4</sup> | ✅ S |
| [Choose the mode](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S | ✅ S R | ✅ R | ✅ S R | ✅ S | ✅ S R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| Lock them <sup>6</sup> | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| **The user's and the project's settings** | | | | | | | | | | | |
| [Leave out the user's](EVALUATION.md#strict-policy) | ❌ | ✅ S R <sup>7</sup> | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S <sup>8</sup> | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ❌ |
| [Leave out the project's](EVALUATION.md#strict-policy) | ❌ | ✅ S R | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ❌ |
| **MCP servers** | | | | | | | | | | | |
| [The host's, for one session](EVALUATION.md#driven-by-another-program) | ✅ S R | ✅ S R | ✅ S R | ✅ R | ✅ S R | ✅ S | 🟡 R <sup>10</sup> | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [The same, given by address](EVALUATION.md#mcp-servers) | ✅ S | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | ✅ S | 🟡 S <sup>11</sup> |
| Know that a server started <sup>12</sup> | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ |
| Leave out those in the user's `mcp.json` | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Leave out those in the agent's settings](EVALUATION.md#mcp-servers) | ❌ | ✅ S | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S | ✅ S | ✅ S | ❌ |
| **Tools and commands** | | | | | | | | | | | |
| [Only the host's tools, none of the agent's](EVALUATION.md#strict-policy) | ❌ | ✅ S R <sup>7</sup> | ❌ <sup>13</sup> | ❌ | ❌ <sup>13</sup> | ❌ | ❌ | ✅ S | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ✅ S <sup>14</sup> |
| Only the `/` commands the host allows | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| **Web, browser, screen** <sup>15</sup> | | | | | | | | | | | |
| [Searches the web by itself](EVALUATION.md#web-browser-and-screen) | 📄 | 📄 | 📄 | ✅ R | ✅ R | ❌ | ✅ R <sup>16</sup> | 📄 | ❌ | ❌ | ✅ R |
| [Reads a page by itself](EVALUATION.md#web-browser-and-screen) | ❌ | 📄 | ❔ | 📄 | 📄 | 📄 | 📄 <sup>16</sup> | 📄 | 📄 | 📄 | 📄 |
| [Turn off only the web](EVALUATION.md#web-browser-and-screen) | ❌ | ❌ <sup>17</sup> | 🔧 S | ❌ | 🔧 S | ❌ | ❌ | 🔧 S | 🔧 S | 🔧 S | 🔧 S |
| [Controls a browser by itself](EVALUATION.md#web-browser-and-screen) | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ <sup>16</sup> | ❌ | 📄 | ❌ | ❌ |
| [Controls the screen by itself](EVALUATION.md#web-browser-and-screen) | ❌ | ❌ | ❌ | 📄 | ❌ | ❌ | ❌ <sup>16</sup> | ❌ | 📄 | ❌ | ❌ |
| [Turn off only the browser or the screen](EVALUATION.md#web-browser-and-screen) | – | – | – | ❌ | – | – | – | – | 🔧 S | – | – |
| [Controls a browser through an MCP server](EVALUATION.md#mcp-servers) | 🟡 S <sup>18</sup> | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ❔ | ✅ S R | ✅ S | ✅ S | ✅ R <sup>11</sup> |
| Searches the web, or controls the screen, through an MCP server <sup>19</sup> | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ |
| **What the agent asks** | | | | | | | | | | | |
| [Permission, given or refused once](EVALUATION.md#driven-by-another-program) | ✅ S R | ✅ S R | ✅ S R | ✅ R | 🟡 S R <sup>20</sup> | ✅ S | ❌ R <sup>21</sup> | ✅ S R <sup>22</sup> | ✅ S | ✅ S | ✅ S R |
| Choose who answers: terminal, host, nobody | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Its own questions, as a form](EVALUATION.md#questions-and-forms) | ✅ S | ✅ S | ✅ S <sup>23</sup> | ❔ | ❌ | ✅ S | ❔ | ✅ S | ❌ <sup>24</sup> | ✅ S | ✅ S |
| [A form of an MCP server](EVALUATION.md#what-the-agent-may-ask-for) | ❌ | ✅ S | ✅ S | ❔ | ❌ | ❌ | ❔ | ❌ <sup>25</sup> | ❌ | ❌ | ❌ |
| [Sign in from the host](EVALUATION.md#what-the-agent-may-ask-for) <sup>26</sup> | 📄 | ❌ | 📄 | 📄 | 📄 | ❌ | 📄 | ❌ | 📄 | 📄 | 📄 |
| **During the work** | | | | | | | | | | | |
| [Subagents shown apart](EVALUATION.md#subagents) | ❌ <sup>27</sup> | ✅ S | ✅ S | ❔ | 🟡 S <sup>28</sup> | ❌ <sup>27</sup> | ❔ | 🟡 S <sup>28</sup> | 🟡 S <sup>28</sup> | 🟡 S <sup>28</sup> | ❌ |
| [Stop a turn](EVALUATION.md#driven-by-another-program) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Resume in a new process](EVALUATION.md#resuming-after-an-effect) <sup>29</sup> | ✅ S R | ✅ S R | ✅ S R | ✅ R | ✅ S R | ✅ S | ✅ S R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Attach a file](EVALUATION.md#files-and-images) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ❔ | ✅ S R | 🟡 S <sup>30</sup> | 🟡 S <sup>30</sup> | ✅ S |
| [Attach an image](EVALUATION.md#files-and-images) <sup>31</sup> | ✅ S | ✅ S | ✅ S | ✅ R | 📄 | ✅ S | 📄 | ✅ S R | ✅ S | ✅ S | ✅ S |

**Notes**

1. With the `echo` provider that Muse has built in, which answers without a model.
2. What the agent asks a model besides, such as a title for the session, goes without the host's prompt, except with
   OpenCode. A prompt that Claude Code or Codex took over ACP (all of Claude Code's, and Codex's when added) can no
   longer be changed [when the session is resumed](EVALUATION.md#moving-a-session-to-another-policy).
3. Signed in with an API key. Not checked with an account.
4. There was a single model to choose from. For it, Kimi and Qwen 0.31.0 announce no effort.
5. Devin confirmed the value when it was set directly over ACP. It was not tried through Cadenza.
6. The user cannot change what is locked. If the agent changes it by itself, Cadenza stops the turn and tells the host.
7. The user's settings and the agent's tools can be left out only together with the project's settings.
8. OpenCode then has no skills at all.
9. Only both together, the user's and the project's. A list of tools needs that too.
10. Muse starts the servers only in a folder it trusts, or with `--trust-workspace`.
11. Vibe opens a new session with the server for each call. A server that has to remember something between calls, such
    as a browser, has to be given as a command.
12. Agents do not say when a server failed to start. The host's own server can see whether it was asked for its tools.
13. Asked for a list of tools with `"need": "preferred"`, Codex and Grok still ran their own commands. ❌ does not mean
    “almost”.
14. Vibe still shows its own tools to the model, and refuses them.
15. A list of tools turns off all of the agent's own functions at once, where it is ✅.
16. Seen on Muse 1.5.1. Not repeated on 1.5.4.
17. The adapter has an option that does it, but Cadenza has no way yet to pass it on.
18. It worked with a relay in between. When the browser server was given directly by its address, the call [never
    returned](EVALUATION.md#mcp-servers).
19. Such a server is given and called like any other MCP server, but none was tried.
20. Asked with a simulated model. On a real account, Grok ran a command without asking.
21. A model of Muse's approves the calls. In “Deny unmatched actions” Muse refuses them, still without asking.
22. By default OpenCode does not ask before MCP tools. It does for the tools in `ask`, or with a [rule of the
    user's](EVALUATION.md#opencode).
23. Only in Codex's Plan mode (the setting `collaboration_mode`).
24. The question comes as a permission request, “Ask user 1 question”. Allowing it sends no answer.
25. The turn waits until it is cancelled.
26. No sign-in was carried through to the end. Where it is ❌, the user signs in once with the agent itself.
27. The subagent is shown as a tool that runs. Its result is in the tool's output with Kimi, and not shown with
    Antigravity.
28. What the subagent says is shown apart. Not reported: when it starts and ends. With OpenCode and Qwen its tools and
    permission requests are shown as the main agent's.
29. Antigravity and sometimes Codex come back [in another mode](EVALUATION.md#the-mode-after-resuming). Cadenza sets
    the one you ask for.
30. Qwen drops the file, without a word, if its path has spaces or letters outside ASCII. The terminal still sends the
    name in the text; a host should name the file in the prompt too.
31. The model has to take images. For Kimi, Qwen and Vibe the test profile said that it does.

For what a policy can ask for, the [report of `start`](crates/cadenza-host/README.md#the-report) says `cadenza` for 🔒,
`agent` or `profile` for ✅, `given` for ➡️ and `none` for ❌. A model, effort or mode is `agent`, locked or not. If a
mandatory requirement is `none`, the start stops before any prompt. That is also the case for a `profile` on a version
that is not in the table.

## Cadenza, Hydra and acpx

The three have different goals:

| | [Cadenza](README.md) | [acpx 0.27.2](https://github.com/openclaw/acpx) | [Hydra 0.1.234](https://github.com/smagnuso/hydra-acp) |
|---|---|---|---|
| What it is | a terminal client that a program can also drive | a command and a library for automation | a daemon that keeps sessions, with a terminal interface |
| How a program drives it | JSON-RPC over stdin and stdout, or over a socket next to a terminal | commands with JSON output, or a Node library | by speaking ACP to it, as an editor does |

Measured on 23 December 2026 with Cadenza built from commit `f36973f`, on macOS 27.0.1, Apple M4 Pro and Node 26.15.1.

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

The agent script checks the system prompt, the tools and the settings with the agents you have installed. It sends
nothing to a real model. The other rows of the matrix were checked with scripts that are not in the repository.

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
