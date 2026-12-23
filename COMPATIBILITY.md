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

It can approve chosen tools of its own servers and leave everything else as it is with Antigravity, Claude Code, Grok,
Qwen and Vibe, and with Codex in the modes in which it asks.

It can also turn off web search or subagents, each by itself, with Claude Code, Codex, Grok, OpenCode, Qwen and Vibe,
and page reading with all of these but Codex and Grok.

| | Meaning |
|---|---|
| 🔒 | Cadenza does it itself, whatever the agent does |
| ✅ | tried on this version, and it worked: `S` with a simulated model, `R` with a real account or model |
| 🟡 | works in part; the note says what is missing |
| 📄 | the agent says that it can, or offers the model a tool for it; not tried |
| ➡️ | passed on; nothing confirms that it took effect |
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
| [The same, given by address](EVALUATION.md#mcp-servers) | 🟡 S <sup>11</sup> | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | ✅ S | 🟡 S <sup>12</sup> |
| Know that a server started <sup>13</sup> | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ |
| Leave out those in the user's `mcp.json` | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Leave out those in the agent's settings](EVALUATION.md#mcp-servers) | ❌ | ✅ S | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S | ✅ S | ✅ S | ❌ |
| **Tools and commands** | | | | | | | | | | | |
| [Only the host's tools, none of the agent's](EVALUATION.md#strict-policy) | ❌ | ✅ S R <sup>7</sup> | ❌ <sup>14</sup> | ❌ | ❌ <sup>14</sup> | ❌ | ❌ | ✅ S | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ✅ S <sup>15</sup> |
| Only the `/` commands the host allows | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| **Web, browser, screen** <sup>16</sup> | | | | | | | | | | | |
| [Searches the web by itself](EVALUATION.md#web-browser-and-screen) | 📄 | 📄 | 📄 | ✅ R | ✅ R | ❌ | ✅ R <sup>17</sup> | 📄 | 📄 <sup>18</sup> | 📄 <sup>18</sup> | ✅ R |
| [Reads a page by itself](EVALUATION.md#web-browser-and-screen) | ❌ | 📄 | ❔ | 📄 | 📄 | 📄 | 📄 <sup>17</sup> | ✅ S | ✅ S | ✅ S | 📄 |
| [Controls a browser by itself](EVALUATION.md#web-browser-and-screen) | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ | ❌ <sup>17</sup> | ❌ | 📄 | ❌ | ❌ |
| [Controls the screen by itself](EVALUATION.md#web-browser-and-screen) | ❌ | ❌ | ❌ | 📄 | ❌ | ❌ | ❌ <sup>17</sup> | ❌ | 📄 | ❌ | ❌ |
| [Starts other agents by itself](EVALUATION.md#subagents) | ✅ S | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ✅ S | ✅ S |
| [Controls a browser through an MCP server](EVALUATION.md#mcp-servers) | ✅ S <sup>11</sup> | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ❔ | ✅ S R | ✅ S | ✅ S | ✅ S R <sup>12</sup> |
| Searches the web, or controls the screen, through an MCP server <sup>19</sup> | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ | ❔ |
| **Turn off one of them, keep the rest** <sup>20</sup> | | | | | | | | | | | |
| [Web search](EVALUATION.md#turning-off-one-function) | ❌ | ✅ S | ✅ S | ❌ | ✅ S | – | ❌ | ✅ S <sup>21</sup> | ✅ S | ✅ S | ✅ S |
| [Reading pages](EVALUATION.md#turning-off-one-function) | – | ✅ S | ➡️ <sup>22</sup> | ❌ | ➡️ <sup>22</sup> | ❌ | ❌ | ✅ S <sup>21</sup> | ✅ S | ✅ S | ✅ S |
| [The browser](EVALUATION.md#turning-off-one-function) | – | – | – | – | – | – | – | – | ✅ S | – | – |
| [The screen](EVALUATION.md#turning-off-one-function) | – | – | – | ❌ | – | – | – | – | ✅ S | – | – |
| [Subagents](EVALUATION.md#turning-off-one-function) | ❌ | ✅ S | ✅ S | ❌ | ✅ S <sup>23</sup> | ❌ | ❌ | ✅ S <sup>21</sup> | ✅ S | ✅ S | ✅ S |
| **What the agent asks** | | | | | | | | | | | |
| [Permission, given or refused once](EVALUATION.md#driven-by-another-program) | ✅ S R | ✅ S R | ✅ S R | ✅ R | 🟡 S R <sup>24</sup> | ✅ S | ❌ R <sup>25</sup> | ✅ S R <sup>26</sup> | ✅ S | ✅ S | ✅ S R |
| Choose who answers: terminal, host, nobody | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Refuse what the host does not answer in time](EVALUATION.md#a-request-that-nobody-answers) <sup>27</sup> | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Says the tool's name and server](EVALUATION.md#whose-a-tool-is-and-approving-it) <sup>28</sup> | ✅ S | ✅ S | ✅ S | ❔ | ✅ S | ❌ <sup>29</sup> | ❔ | ❌ <sup>30</sup> | ✅ S | ✅ S | ✅ S |
| [Approve only chosen tools of a server](EVALUATION.md#whose-a-tool-is-and-approving-it) <sup>31</sup> | ✅ S | ✅ S | 🟡 S <sup>32</sup> | ❌ <sup>33</sup> | ✅ S | ❌ <sup>29</sup> | ❌ <sup>33</sup> | ❌ <sup>30</sup> | ✅ S <sup>34</sup> | ✅ S <sup>34</sup> | ✅ S <sup>35</sup> |
| [Its own questions, as a form](EVALUATION.md#questions-and-forms) | ✅ S | ✅ S | ✅ S <sup>36</sup> | ❔ | ❌ | ✅ S | ❔ | ✅ S | ❌ <sup>37</sup> | ✅ S | ✅ S |
| [A form of an MCP server](EVALUATION.md#what-the-agent-may-ask-for) | ❌ | ✅ S | ✅ S | ❔ | ❌ | ❌ | ❔ | ❌ <sup>38</sup> | ❌ | ❌ | ❌ |
| [Sign in from the host](EVALUATION.md#what-the-agent-may-ask-for) <sup>39</sup> | 📄 | ❌ | 📄 | 📄 | 📄 | ❌ | 📄 | ❌ | 📄 | 📄 | 📄 |
| **If the host goes away** <sup>40</sup> | | | | | | | | | | | |
| [Come back to the session, with no prompt sent twice](EVALUATION.md#a-host-that-goes-away) | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [After a restart, the history has a prompt that was cut off](EVALUATION.md#a-host-that-goes-away) | ✅ S | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ✅ S | ✅ S |
| **During the work** | | | | | | | | | | | |
| [Subagents shown apart](EVALUATION.md#subagents) | ❌ <sup>41</sup> | ✅ S | ✅ S | ❔ | 🟡 S <sup>42</sup> | ❌ <sup>41</sup> | ❔ | 🟡 S <sup>42</sup> | 🟡 S <sup>42</sup> | 🟡 S <sup>42</sup> | ❌ <sup>41</sup> |
| [Stop a turn](EVALUATION.md#driven-by-another-program) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Resume in a new process](EVALUATION.md#resuming-after-an-effect) <sup>43</sup> | ✅ S R | ✅ S R | ✅ S R | ✅ R | ✅ S R | ✅ S | ✅ S R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Attach a file, as a link](EVALUATION.md#files-and-images) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ❔ | ✅ S R | 🟡 S <sup>44</sup> | 🟡 S <sup>44</sup> | ✅ S |
| [Send the whole text of a file](EVALUATION.md#files-and-images) <sup>45</sup> | ✅ S | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ❔ | ✅ S | ✅ S | ✅ S | ✅ S |
| [Attach an image](EVALUATION.md#files-and-images) <sup>46</sup> | ✅ S | ✅ S | ✅ S | ✅ R | 📄 | ✅ S | 📄 | ✅ S R | ✅ S | ✅ S | ✅ S |

**Notes**

1. With the `echo` provider that Muse has built in, which answers without a model.
2. What the agent asks a model besides, such as a title for the session, goes without the host's prompt, except with
    OpenCode. A prompt that Claude Code or Codex took over ACP (all of Claude Code's, and Codex's when added) can no
    longer be changed [when the session is resumed](EVALUATION.md#moving-a-session-to-another-policy).
3. Signed in with an API key. Not checked with an account.
4. There was a single model to choose from. For it, Kimi and Qwen 0.31.0 announce no effort.
5. Devin confirmed the value when it was set directly over ACP. It was not tried through Cadenza.
6. The user cannot change what is locked. If the agent changes it by itself, Cadenza stops the turn and tells the
    host.
7. The user's settings and the agent's tools can be left out only together with the project's settings.
8. OpenCode then has no skills at all.
9. Only both together, the user's and the project's. A list of tools needs that too.
10. Muse starts the servers only in a folder it trusts, or with `--trust-workspace`.
11. Give such a server as a command. By address, a server that asks the agent something in the middle of a call, as
    the browser's does, [waits for good](EVALUATION.md#mcp-servers).
12. Give a server that has to remember something between calls, such as a browser, as a command. By address, Vibe
    opens a new session with it for each call.
13. Agents do not say when a server failed to start. The host's own server can see whether it was asked for its tools.
14. Asked for a list of tools with `"need": "preferred"`, Codex and Grok still ran their own commands. ❌ does not mean
    “almost”.
15. Vibe still shows its own tools to the model, and refuses them.
16. What the agent does with tools of its own. The next group turns them off one by one.
17. Seen on Muse 1.5.1. Not repeated on 1.5.4.
18. Offered only once the user has set up a model for it.
19. Such a server is given and called like any other MCP server, but none was tried.
20. With `turn_off` in the policy. It is about the agent's own tools: an MCP server that does the same stays. – means
    that no such tool was seen; the report then says `none`, except for the browser and the screen with Qwen 0.31.0,
    which are ruled out by name all the same. A list of tools, where it is ✅, turns all of them off at once.
21. For certain only without the user's and the project's settings: an agent defined there can still be allowed what
    is turned off. Otherwise the report says `given`, and a required item stops the start.
22. Only together with the search, by the same switch. No tool for pages was seen, so nothing shows that it is off: a
    required item stops the start.
23. Its tool that runs code goes with them, since code can start agents too.
24. Asked with a simulated model. On a real account, Grok ran a command without asking.
25. A model of Muse's approves the calls. In “Deny unmatched actions” Muse refuses them, still without asking.
26. By default OpenCode does not ask before MCP tools. It does for the tools in `ask`, or with a [rule of the
    user's](EVALUATION.md#opencode).
27. With `timeout` in the policy. Tried with a simulated model and a permission, with all but Devin and Muse. OpenCode
    did not ask.
28. In a field meant for programs. The host gets it as [`name`, `origin` and
    `server`](crates/cadenza-host/README.md#whose-a-tool-is).
29. Kimi writes the name only in the title, which is for people.
30. OpenCode runs a server's tool from code, through a tool of its own, so that the request is for the code. With a
    list of `tools` in the policy the name it gives, such as `docs_fetch`, could also be a tool of its own.
31. With `approve` in the policy: Cadenza says yes once, each time the agent asks for one of them. The rest, the
    agent's own tools included, is asked for as before.
32. Codex asks only in its modes `read-only` and `workspace-write`. If the user has a server of the same name in
    Codex's settings, it calls that one and says nothing of it. So the report says `given`, and a required `approve`
    keeps every prompt back until the host has [checked its server](crates/cadenza-host/README.md#approving-with-codex).
33. Not available in Cadenza today: how Devin and Muse say whose a tool is was not tried, so neither was this.
34. In the mode `default`. In `auto`, in which Qwen begins, a model of its own decides. If that cannot, Qwen asks with
    two ways to say yes once, one of which changes the mode, and Cadenza does not choose between them.
35. Not if the server or a tool has `-` in its name. Vibe writes it as `_`, so another could be taken for it.
36. Only in Codex's Plan mode (the setting `collaboration_mode`).
37. The question comes as a permission request, “Ask user 1 question”. Allowing it sends no answer.
38. The turn waits until it is cancelled.
39. No sign-in was carried through to the end. Where it is ❌, the user signs in once with the agent itself.
40. The host needs a socket and `on_disconnect: {"wait": …}`, and gives each prompt a
    [`key`](crates/cadenza-host/README.md#sending-a-prompt-only-once). Tried with all but Devin and Muse.
41. The subagent is shown as a tool that runs. Its result is in the tool's output with Kimi, and not shown with
    Antigravity and Vibe.
42. What the subagent says is shown apart. Not reported: when it starts and ends. With OpenCode and Qwen its tools and
    permission requests are under the main session; with OpenCode, and in Grok's requests, the host gets the
    [`subagent`](crates/cadenza-host/README.md#whose-a-tool-is) with them.
43. Antigravity and sometimes Codex come back [in another mode](EVALUATION.md#the-mode-after-resuming). Cadenza sets
    the one you ask for.
44. Qwen drops the link, without a word, if the path has a space or a letter outside ASCII, or if the file is ignored
    or outside the folder. Sending the whole text avoids that.
45. With `embed` in the Host API, for UTF-8 text of up to 64 KiB. In the terminal this is done only with Qwen, and
    shown before you send.
46. The model has to take images. For Kimi, Qwen and Vibe the test profile said that it does.

For what a policy can ask for, the [report of `start`](crates/cadenza-host/README.md#the-report) says `cadenza` for 🔒,
`agent` or `profile` for ✅, `given` for ➡️ and `none` for ❌. A model, effort or mode is `agent`, locked or not. If a
mandatory requirement is `none`, the start stops before any prompt.

## What runs without a question

A program that says yes or no can do so only when the agent asks. This is what each did in the mode it begins in, with
nothing set by the user, for a tool of the host's server, a command of its own (`touch`) and a new file, both in the
project's folder. Simulated model, 23 December 2026.

| Agent | Begins in | A server's tool | Its own command | Its own file | Mode in which it asks for all three |
|---|---|---|---|---|---|
| Antigravity 1.6.3 | `default` | asks | asks | asks | `default` |
| Claude Code, adapter 0.119.2 | `auto` | asked here; otherwise **its own check decides** | **runs** | **runs** | `default` |
| Codex, adapter 2.17.0 | `agent` | **its own model decides** | ❔ | ❔ | ❔ In `workspace-write` and `read-only` it asks for the server's. |
| Grok 2.0.25 | `default` | asks | **runs** | asks | ❔ |
| Kimi 2.10.2 | `default` | asks | asks | **runs** | ❔ |
| OpenCode 2.6.7 | `build` | **runs** | **runs** | **runs** | none; [rules of the user's](EVALUATION.md#opencode), or `tools` in the policy |
| Qwen 0.21.10 and 0.31.0 | `auto` | **its own model decides** | **its own model decides** | **runs** | `default` |
| Vibe 3.2.7 | `accept-edits` | asks | asks | **runs** | `ask` |
| Devin 3000.18.2 | ❔ | asks, on a real account | ❔ | ❔ | ❔ |
| Muse 1.5.4 | ❔ | **its own model decides**, on a real account | ❔ | ❔ | ❔ |

- **On a real account it can ask less.** Claude's check for `auto` runs on Anthropic's servers and could not be reached
  here, so Claude asked instead. Grok ran a command without asking there too.
- **The user's settings change it.** What they have allowed for good runs without a question, and what they have
  forbidden stays forbidden.
- **A host sees it:** a tool whose `id` never came in a `request` ran without one. To be asked for more, choose the
  `mode` in the policy.

## When an agent is updated

The table says what was tested. It is not a list of the only versions that work. For each requirement Cadenza uses the
first of these that holds:

1. **ACP.** If the agent announces that it takes the system prompt in the way you ask for, on any version, the prompt
   goes over ACP and in no other way. Models, efforts and modes always go over ACP, and Cadenza checks the value that
   the agent confirms.
2. **The agent's own option,** on a version where its effect was checked: one in the table, or one that you
   [checked on your computer](#checking-a-new-version). A version number proves nothing by itself, and a check that
   failed on your computer counts for more than the table.
3. **Otherwise** a required item stops the start, before any prompt. A preferred one is still passed on and reported as
   `given`, or as `none` if there is no way or if your check saw it fail.

An agent's own options have to be on its command line before it says what it can do. If it then announces that it takes
the prompt over ACP, Cadenza starts it once more without them, before any session. An agent that announces it and then
refuses the prompt does not begin when it is required, and begins without it, as `none`, when it is preferred. A session
that is resumed goes on in the way it was made, so that an update of the agent does not lose its prompt.

### Checking a new version

```sh
cargo build --release
python3 probe/verify.py --cadenza target/release/cadenza-acp --record ~/.config/cadenza/checked.json codex
```

The script runs the installed agent in an empty profile with a simulated model. It first looks at what the agent does
without a policy, and then checks that each option does what it is for, and nothing else. No new Cadenza is needed: what
comes of it is written to `checked.json`, for that version and that way of passing the option, and Cadenza reads it at
the next start.

| What the check saw | In `checked.json` | What Cadenza then does |
|---|---|---|
| the option works | `met` | reports `profile` |
| it does not: twice in a row a tool is still there, for example, or still works | `failed`, with what was seen | reports `none`, even if that version is in the table; if the item is required, the start stops |
| it cannot tell, for example because a turn did not end in time, or it did not get to it | in neither | goes by the table, as without a check |

- **A failure stays** until a later check of the same version sees the option work. A check that cannot tell, or that
  breaks off, does not remove it.
- **A success is withdrawn** by a check that cannot tell any more.
- **Each item stands by itself.** One that failed changes nothing for the others. Functions that are turned off by a list
  of `tools` go by what came of `tools`.
- **A new tool needs a person.** If the agent has a tool that no earlier version had, no function counts as turned off
  until you have looked at that tool and named it with `--looked-at`.

### What still needs a new Cadenza

| Change in the agent | Why | Until then |
|---|---|---|
| An option of its own is renamed, removed or does something else | Cadenza has to learn the new one. ACP has no word for tools, the user's settings or turning off a function. | the check fails, and required items stop the start |
| A new tool does what is to be turned off | its name has to be added | the check names the tool |
| It takes the system prompt over ACP in another form | the protocol has to be followed | the prompt is refused, not lost |
| A different program or adapter under another name | what was checked belongs to the old one | its own options count as unchecked |
| A setting is no longer announced over ACP | there is nothing to set | `none` |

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

Two scripts check the agents you have installed, without sending anything to a real model. `agents.py` prints what
reached the model under the strictest policy. `verify.py` [passes or fails each option](#checking-a-new-version), the
functions that can be turned off included. The other rows of the matrix were checked with scripts that are not in the
repository.

```sh
cargo build --release
python3 probe/agents.py --cadenza target/release/cadenza-acp
python3 probe/verify.py --cadenza target/release/cadenza-acp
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
