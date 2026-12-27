# Compatibility and comparison

The first part says what each agent can do through Cadenza, and how much of it a program can control through the
[Host API](crates/cadenza-host/README.md). The second puts Cadenza next to Hydra and acpx in the same scenarios.

[README](README.md) · [Host API](crates/cadenza-host/README.md) · [Evaluation](EVALUATION.md)

## Agent capability matrix

Checked from 22 to 27 December 2026 on macOS. The header has the versions that were tried, which are not the only ones
that work: a newer one [is not refused](#when-an-agent-is-updated). Where two versions of an agent gave different
results, each has its column. A column with two versions is of the first, unless a note says otherwise; with the second,
the options that a program sets [were tried](EVALUATION.md#new-versions-of-an-agent) and worked as well. The links lead
to what was done and what came out.

In short, a program can set:

- **the system prompt, the tools and what is inherited** with Claude Code, OpenCode and Qwen;
- **the system prompt and the tools** with Vibe, which still reads the user's settings;
- **the system prompt** with Antigravity, Codex and Grok;
- **none of these** with Devin, Kimi and Muse, which run as the user has set them up.

It can approve chosen tools of its own servers when the agent asks. This works with Antigravity, Claude Code, Grok,
Qwen and Vibe. With Codex, Devin and Muse, [check whose server it is](crates/cadenza-host/README.md#checking-whose-server-it-is).

It can also turn off web search, page reading and subagents with Claude Code, Codex, Grok, OpenCode, Qwen and Vibe.
With Codex, search and page reading go together.

| | Meaning |
|---|---|
| 🔒 | Cadenza does it itself, whatever the agent does |
| ✅ | tried on this version, and it worked: `S` with a simulated model, `R` with a real account or model |
| 🟡 | works in part; the note says what is missing |
| 📄 | the agent says that it can, or offers the model a tool for it; not tried |
| ➡️ | passed on; nothing confirms that it took effect |
| ❌ | it does not work, or no way is known: [why](#why-not) |
| – | the agent was not seen to have such a tool |
| ❔ | not tried |

| Tried on | Antigravity<br>1.6.3, 1.6.4 <sup>47</sup> | Claude Code<br>2.1.355,<br>adapter 0.119.2, 0.120.1 | Codex<br>0.179.0,<br>adapter 2.17.0, 2.18.0 | Devin<br>3000.18.2, 3000.18.13 <sup>49</sup> | Grok<br>2.0.25 | Kimi<br>2.10.2, 2.11.0 | Muse<br>1.5.4, 1.5.5 <sup>49</sup> | OpenCode<br>2.6.7 | Qwen<br>0.21.10 | Qwen<br>0.31.0, 0.31.1, 0.32.0 | Vibe<br>3.2.7, 3.2.9 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **Checked with**, December 2026 | S 23, 25–27<br>R 23 | S 23, 27<br>R 23 | S 23, 27<br>R 23 | R 22–23, 27 | S 23, 25, 27<br>R 22–23 | S 23, 27 | S 23, 27 <sup>1</sup><br>R 23, 25, 27 | S 23, 25, 27<br>R 22 | S 23, 27 | S 23, 27 | S 23, 27<br>R 22 |
| **System prompt** | | | | | | | | | | | |
| [Added to the agent's own](EVALUATION.md#strict-policy) <sup>2</sup> | ✅ S | ✅ S | ✅ S | ❌ | ✅ S <sup>3</sup> | ❌ | ❌ | ✅ S | ❌ | ❌ | ✅ S |
| [In place of the agent's own](EVALUATION.md#strict-policy) <sup>2</sup> | ❌ | ✅ S R | ✅ S R | ❌ | ✅ S <sup>3</sup> | ❌ | ❌ | ✅ S | ✅ S | ✅ S | ❌ |
| **Model, effort, mode** | | | | | | | | | | | |
| [Choose the model](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S R | ✅ S R | ✅ R | ✅ S | ✅ S | ✅ R <sup>49</sup> | ✅ S R | ✅ S | ✅ S | ✅ S |
| [Choose the effort](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S | ✅ R | ✅ R <sup>5</sup> | ✅ S <sup>4</sup> | ✅ S <sup>4</sup> | ❌ | ✅ S R | ✅ S <sup>4</sup> | ✅ S <sup>4</sup> | ✅ S |
| [Choose the mode](EVALUATION.md#model-effort-and-mode) | ✅ S | ✅ S | ✅ S R | ✅ R | ✅ S R | ✅ S | ✅ S R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| Lock them <sup>6</sup> | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| **The user's and the project's settings** | | | | | | | | | | | |
| [Leave out the user's](EVALUATION.md#strict-policy) | ❌ | ✅ S R <sup>7</sup> | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S <sup>8</sup> | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ❌ |
| [Leave out the project's](EVALUATION.md#strict-policy) | ❌ | ✅ S R | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ❌ |
| **MCP servers** | | | | | | | | | | | |
| [The host's, for one session](EVALUATION.md#driven-by-another-program) | ✅ S R | ✅ S R | ✅ S R | ✅ R | ✅ S R | ✅ S | 🟡 R <sup>10</sup> | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [The same, given by address](EVALUATION.md#mcp-servers) | 🟡 S <sup>11</sup> | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | 📄 | ✅ S | ✅ S | ✅ S | 🟡 S <sup>12</sup> |
| [Know that a server started](EVALUATION.md#mcp-server-startup-failures) <sup>13</sup> | ➡️ | ➡️ | 🟡 S | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ | ➡️ |
| Leave out those in the user's `mcp.json` | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Leave out those in the agent's settings](EVALUATION.md#mcp-servers) | ❌ | ✅ S | ❌ | ❌ | ❌ | ❌ | ❌ | ✅ S | ✅ S | ✅ S | ❌ |
| **Tools and commands** | | | | | | | | | | | |
| [Only the host's tools, none of the agent's](EVALUATION.md#strict-policy) | ❌ | ✅ S R <sup>7</sup> | ❌ <sup>14</sup> | ❌ | ❌ <sup>14</sup> | ❌ | ❌ | ✅ S | ✅ S <sup>9</sup> | ✅ S <sup>9</sup> | ✅ S <sup>15</sup> |
| Only the `/` commands the host allows | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| **Web, browser, screen** <sup>16</sup> | | | | | | | | | | | |
| [Searches the web by itself](EVALUATION.md#web-browser-and-screen) | 📄 | 📄 | 📄 | ✅ R | ✅ R | – | ✅ R <sup>17</sup> | 📄 | 📄 <sup>18</sup> | ✅ S <sup>18</sup> | ✅ R |
| [Reads a page by itself](EVALUATION.md#web-browser-and-screen) | – | 📄 | ✅ S <sup>21</sup> | 📄 | 📄 | ✅ S | 📄 <sup>17</sup> | ✅ S | ✅ S | ✅ S | 📄 |
| [Controls a browser by itself](EVALUATION.md#web-browser-and-screen) | – | – | – | – | – | – | – <sup>17</sup> | – | 📄 | – | – |
| [Controls the screen by itself](EVALUATION.md#web-browser-and-screen) | – | – | – | 📄 | – | – | – <sup>17</sup> | – | 📄 | – | – |
| [Starts other agents by itself](EVALUATION.md#subagents) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ S | ✅ S |
| [Controls a browser through an MCP server](EVALUATION.md#mcp-servers) | ✅ S <sup>11</sup> | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ R <sup>10, 52</sup> | ✅ S R | ✅ S | ✅ S | ✅ S R <sup>12</sup> |
| **Turn off a function** <sup>19</sup> | | | | | | | | | | | |
| [Web search](EVALUATION.md#turning-off-one-function) | ❌ | ✅ S | ✅ S <sup>21</sup> | ❌ | ✅ S <sup>51</sup> | – | ❌ | ✅ S <sup>20</sup> | ✅ S | ✅ S | ✅ S |
| [Reading pages](EVALUATION.md#turning-off-one-function) | – | ✅ S | ✅ S <sup>21</sup> | ❌ | ✅ S | ❌ | ❌ | ✅ S <sup>20</sup> | ✅ S | ✅ S | ✅ S |
| [The browser](EVALUATION.md#turning-off-one-function) | – | – | – | – | – | – | – | – | ✅ S | – | – |
| [The screen](EVALUATION.md#turning-off-one-function) | – | – | – | ❌ | – | – | – | – | ✅ S | – | – |
| [Subagents](EVALUATION.md#turning-off-one-function) | ❌ | ✅ S | ✅ S | ❌ | ✅ S <sup>22</sup> | ❌ | ❌ | ✅ S <sup>20</sup> | ✅ S | ✅ S | ✅ S |
| **What the agent asks** | | | | | | | | | | | |
| [Permission, given or refused once](EVALUATION.md#driven-by-another-program) | ✅ S R | ✅ S R | ✅ S R | ✅ R | 🟡 S R <sup>23</sup> | ✅ S | 🟡 R <sup>24</sup> | ✅ S R <sup>25</sup> | ✅ S | ✅ S | ✅ S R |
| Choose who answers: terminal, host, nobody | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Refuse what the host does not answer in time](EVALUATION.md#a-request-that-nobody-answers) <sup>26</sup> | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [Says the tool's name and server](EVALUATION.md#whose-a-tool-is-and-approving-it) <sup>27</sup> | ✅ S | ✅ S | ✅ S | ✅ R <sup>53</sup> | ✅ S | ❌ <sup>28</sup> | 🟡 R <sup>53</sup> | ❌ <sup>29</sup> | ✅ S | ✅ S | ✅ S |
| [Approve only chosen tools of a server](EVALUATION.md#whose-a-tool-is-and-approving-it) <sup>30</sup> | ✅ S | ✅ S | 🟡 S <sup>31</sup> | 🟡 R <sup>32</sup> | ✅ S | ❌ <sup>28</sup> | 🟡 <sup>32</sup> | ❌ <sup>29</sup> | ✅ S <sup>33</sup> | ✅ S <sup>33</sup> | ✅ S <sup>34</sup> |
| [Its own questions, as a form](EVALUATION.md#questions-and-forms) <sup>46</sup> | ✅ S | ✅ S | ✅ S <sup>35</sup> | ✅ R <sup>54</sup> | ✅ S | ✅ S | ✅ R <sup>54</sup> | ✅ S | ❌ <sup>36</sup> | ✅ S | ✅ S |
| [A form of an MCP server](EVALUATION.md#what-the-agent-may-ask-for) | ❌ | ✅ S | ✅ S | ❌ R | ✅ S | ❌ | ❌ R | ❌ <sup>37</sup> | ❌ | ❌ | ❌ |
| [Sign in from the host](EVALUATION.md#what-the-agent-may-ask-for) <sup>38</sup> | 📄 | ❌ | 📄 | 📄 | 📄 | ❌ | 📄 | ❌ | 📄 | 📄 | 📄 |
| **If the host goes away** <sup>39</sup> | | | | | | | | | | | |
| [Come back to the session, with no prompt sent twice](EVALUATION.md#a-host-that-goes-away) | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 | 🔒 |
| [After a restart, the history has a prompt that was cut off](EVALUATION.md#a-host-that-goes-away) | ✅ S | ✅ S | ✅ S | ✅ R <sup>55</sup> | ✅ S | ✅ S | ✅ R <sup>55</sup> | ✅ S | ✅ S | ✅ S | ✅ S |
| **During the work** | | | | | | | | | | | |
| [Subagents shown apart](EVALUATION.md#subagents) | 🟡 S <sup>48</sup> | ✅ S | ✅ S | 🟡 R <sup>56</sup> | ✅ S | ❌ <sup>40</sup> | 🟡 R <sup>56</sup> | ✅ S | 🟡 S <sup>41</sup> | 🟡 S <sup>41</sup> | ❌ <sup>40</sup> |
| [Stop a turn](EVALUATION.md#driven-by-another-program) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Resume in a new process](EVALUATION.md#resuming-after-an-effect) <sup>42</sup> | ✅ S R | ✅ S R | ✅ S R | ✅ R | ✅ S R | ✅ S | ✅ S R | ✅ S R | ✅ S | ✅ S | ✅ S R |
| [Attach a file, as a link](EVALUATION.md#files-and-images) | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ R | ✅ S R | 🟡 S <sup>43</sup> | 🟡 S <sup>43</sup> | ✅ S |
| [Send the whole text of a file](EVALUATION.md#files-and-images) <sup>44</sup> | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ R | ✅ S | ✅ S | ✅ S | ✅ S |
| [Attach an image](EVALUATION.md#files-and-images) <sup>45</sup> | ✅ S | ✅ S | ✅ S | ✅ R | ✅ S <sup>50</sup> | ✅ S | 📄 | ✅ S R | ✅ S | ✅ S | ✅ S |

### Why not

What stands behind each ❌ that has no note of its own:

| | Agent | Why |
|---|---|---|
| A prompt added | Qwen | only a way to replace theirs is known |
| A prompt in place of theirs | Antigravity, Vibe | only a way to add to theirs is known |
| Any prompt, or only the host's tools | Kimi | it ignores its agent file over ACP |
| The effort | Muse | it announces none |
| Leave out settings, and the servers in them | Antigravity, Codex, Grok, Kimi | they read them whatever they are told |
| | Vibe | the commands in the user's `hooks.toml` still run |
| Only the host's tools | Antigravity | what the user has allowed for good still runs |
| Turn off one function | Antigravity, Kimi | no switch was found |
| All of the above but the effort | Devin, Muse | no way was found, and what reaches their model cannot be seen |
| A form of an MCP server | Antigravity | it cancels it |
| | Devin | it declines the form without asking |
| | Muse | the server got no reply and the call timed out after two minutes |
| | Kimi, Qwen, Vibe | they do not support it |
| Sign in from the host | Claude Code, Kimi | their only way is a command in a terminal |
| | OpenCode | its way does nothing when a host chooses it |

### Notes

1. With the `echo` provider that Muse has built in, which answers without a model.
2. What the agent asks a model besides, such as a title for the session, goes without the host's prompt, except with
    OpenCode when its prompt is replaced or its tools are limited. A prompt that Claude Code or Codex took over ACP (all
    of Claude Code's, and Codex's when added), or that Grok took when added, can no longer be changed
    [when the session is resumed](EVALUATION.md#moving-a-session-to-another-policy).
3. Signed in with an API key. Not checked with an account.
4. The model has to offer a choice of effort. The test profiles had two such models each.
5. Devin 3000.18.13 confirmed `thought_level` as `low` when the host set `effort` through Cadenza.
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
13. Codex adapters 2.17.0 and 2.18.0 report startup failures, including a name already taken in the user's settings.
    Claude adapters 0.119.2 and 0.120.1 send a first-turn notice for people. Its text leaves the report at `given`.
    Check for `tools/list` at the host's own server. [Devin](EVALUATION.md#devin-and-muse) asks in the first turn.
14. Asked for a list of tools with `"need": "preferred"`, Codex and Grok still ran their own commands. ❌ does not mean
    “almost”.
15. Vibe still shows its own tools to the model, and refuses them.
16. What the agent does with tools of its own. The next group turns them off one by one.
17. Seen on Muse 1.5.1. Not repeated on 1.5.4.
18. Qwen needs a model set up for search. Only 0.31.0, 0.31.1 and 0.32.0 used the local HTTPS service.
19. With `turn_off` in the policy. The agent's other tools stay unless a note says otherwise. An MCP server that does
    the same stays too. Where it is –, the report says `none`, except for the browser and screen with Qwen 0.31.0,
    0.31.1 and 0.32.0. Both are ruled out by name all the same. A list of tools, where it is ✅, turns them all off.
20. For certain only without the user's and the project's settings: an agent defined there can still be allowed what
    is turned off. Otherwise the report says `given`, and a required item waits for `accept` in `release`.
21. Codex opens pages through `web_search`. Turning off search takes page reading with it. Ask for both to have both
    in the report. For `web_fetch` alone the report says `none`.
22. Its tool that runs code goes with them, since code can start agents too.
23. Asked with a simulated model. On a real account, Grok ran a command without asking.
24. With `approve` or `requests.permissions`, Cadenza sets `MUSE_DISABLE_APPROVAL_JUDGE=1` unless the environment or
    `agents.json` sets it. Muse 1.5.5 [asked](EVALUATION.md#muse-grok--23-december) with that value and otherwise
    let a model decide. [Which calls reach the host](#what-runs-without-a-question) depends on the mode.
25. By default OpenCode does not ask before MCP tools. It does for the tools in `ask`, or with a [rule of the
    user's](EVALUATION.md#opencode).
26. With `timeout` in the policy. Tried with a simulated model and a permission, with all but Devin and Muse. OpenCode
    did not ask.
27. In a field meant for programs. The host gets it as [`name`, `origin` and
    `server`](crates/cadenza-host/README.md#whose-a-tool-is).
28. Kimi writes the name only in the title, which is for people.
29. OpenCode runs a server's tool from code, through a tool of its own, so that the request is for the code. With a
    list of `tools` in the policy the name it gives, such as `docs_fetch`, could also be a tool of its own.
30. With `approve` in the policy: Cadenza says yes once, each time the agent asks for one of them. The rest, the
    agent's own tools included, is asked for as before.
31. Codex asks only in its modes `read-only` and `workspace-write`. On a name clash it uses the user's server.
    Cadenza stops approving that name when it receives the failure (note 13). The permission request alone cannot tell
    the two servers apart. A required `approve` is `given` and prompts wait for the host to
    [check its server](crates/cadenza-host/README.md#checking-whose-server-it-is) and accept.
32. [Devin 3000.18.13 on SWE-2.1](EVALUATION.md#devin-and-muse) ran only the chosen tool. On every version
    `approve` is `given`. Choose a unique server name before `release` and check for `tools/list` in the first turn.
    With Muse 1.5.5, tested by replay, `approve` is `profile` only for ASCII letters and digits. The project's
    `my.docs` can take the name of the host's `my_docs` even if both servers receive `tools/list`.
33. In the mode `default`. In `auto`, in which Qwen begins, a model of its own decides. If that cannot, Qwen asks with
    two ways to say yes once, one of which changes the mode, and Cadenza does not choose between them.
34. Not if the server or a tool has `-` in its name. Vibe writes it as `_`, so another could be taken for it.
35. Only in Codex's Plan mode (the setting `collaboration_mode`).
36. The question comes as a permission request, “Ask user 1 question”. Allowing it sends no answer.
37. The turn waits until it is cancelled.
38. No sign-in was carried through to the end. Where it is ❌, the user signs in once with the agent itself.
39. The host needs a socket and `on_disconnect: {"wait": …}`, and gives each prompt a
    [`key`](crates/cadenza-host/README.md#sending-a-prompt-only-once). Tried with all but Devin and Muse.
40. The subagent is shown as a tool that runs. Its result is in the tool's output with Kimi, and not shown with
    Vibe.
41. What the subagent says is shown apart. Not reported: when it starts and ends. Its tools and permission requests are
    under the main session, and the host gets the [`subagent`](crates/cadenza-host/README.md#whose-a-tool-is) with them.
42. Antigravity and sometimes Codex come back [in another mode](EVALUATION.md#the-mode-after-resuming). Cadenza sets
    the one you ask for.
43. Qwen drops the link, without a word, if the path has a space or a letter outside ASCII, or if the file is ignored
    or outside the folder. Sending the whole text avoids that.
44. With `embed` in the Host API, for UTF-8 text of up to 64 KiB. In the terminal this is done only with Qwen, and
    shown before you send.
45. The model has to take images. For Kimi, Qwen and Vibe the test profile said that it does.
46. What a field or a choice says besides its label is shown under the field, and reaches the host as `detail`.
    Claude puts the text of each of several questions there.
47. Cadenza starts it with its automatic update off, and with a `TMPDIR` of its own, which is removed when the session
    is closed or Cadenza is told to end, though not if Cadenza is killed outright. What you have set stays:
    `AGY_CLI_DISABLE_AUTO_UPDATE` in your environment or in the agent's `env`, and `TMPDIR` in the agent's `env`. A
    command that `agy` was running [goes on if `agy` itself is killed](EVALUATION.md#antigravity-164-subagents-questions-and-process).
    When the model's provider fails, it can end the turn as any other, with the error as the text of its answer, so
    the turn is `finished`, not failed (1.6.4, with errors 500 and 429).
48. Its tool calls and permission requests are shown under the subagent, without a title, a start or an end, and the
    policy's rules for approving hold for them. Antigravity says whose they are only in the id of each call. It does
    not send what the subagent says, and after resuming it does not send the subagent's calls. Seen with 1.6.4.
49. The [27 December checks](EVALUATION.md#devin-and-muse) used Devin 3000.18.13 and Muse 1.5.5 for effort on
    Devin, model and browser on Muse, permissions, tools, forms, subagents, interrupted prompts and text files.
    The other results are for the earlier versions unless marked.
50. Grok leaves out images with a side under 8 pixels or fewer than 512 pixels in all. Only the model gets a warning.
51. Grok still offers the search tool to the model. A call gets a refusal and the turn continues. Page reading stays
    as the user set it unless the policy turns it off too.
52. With a trusted folder, the judge off and `promptUnmatched`. The host allowed four calls to Playwright, one by
    one. Muse's browser tool names contain underscores, so `approve` cannot do that for them.
53. Seen through Cadenza with Devin, which separates the names at the first `__`. Muse was tested by replay.
    Muse rewrites punctuation, so Cadenza reports `unknown` unless both names contain only ASCII letters and digits.
54. Devin asked through Cadenza and Muse directly over ACP. Each took the chosen answer and used it.
55. Cadenza was killed at a permission request. The prompt came back in the history in a new process. Reconnecting
    to the same process was not tried with these two agents.
56. The host saw a Devin subagent's thoughts, tools, usage, text and [permissions](EVALUATION.md#devin-through-the-host)
    apart. Muse sends only a title, start and end.

For what a policy can ask for, the [report of `start`](crates/cadenza-host/README.md#the-report) says `cadenza` for 🔒,
`agent` or `profile` for ✅, `given` for ➡️ and `none` for ❌ and –. On a version newer than those in the header, `profile`
becomes [`expected`](#when-an-agent-is-updated). A model, effort or mode is `agent`, locked or not. If a required item is
`none`, the start stops before any prompt.

## What runs without a question

A program that says yes or no can do so only when the agent asks. This is what each did in the mode it begins in, with
nothing set by the user, for a tool of the host's server, a command of its own (`touch`) and a new file, both in the
project's folder. Devin and Muse ran with real models on 27 December 2026, the rest with a simulated model on
23 December.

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
| Devin 3000.18.13 | `accept-edits` | asks | asks | **runs** | none seen |
| Muse 1.5.5 | `onRequest` | **its own model decides**, asks with the judge off | **runs** | **runs** | none seen |

- **[Devin](EVALUATION.md#devin-and-muse)** in `smart` ran all three. In `ask` it disabled commands, writes and
  server tools that could make changes. In `plan` it wrote only plans.
- **Devin** offers `plan_bypass` as a one-time answer to leaving `plan`. Cadenza treats it as permanent and withholds
  it from the host. A refusal kept Devin in `plan`. The [cloud setup form](EVALUATION.md#devins-bypass-option-and-cloud-forms)
  was tested only with the simulated agent.
- **Muse** in `promptUnmatched` lets its model decide about both the server tool and the command. With the judge off
  (note 24) it asks for both. In `denyUnmatched` it refused both even after the host said yes. It wrote a new file
  in the project in every mode tried.
- **A question of Antigravity's own** comes as a request for permission, for a call whose id begins with
  `interaction_`. Its choices are answers, so Cadenza never approves one by itself. None came up with 1.6.4 and a
  simulated model.
- **On a real account it can ask less.** Claude's check for `auto` runs on Anthropic's servers and could not be reached
  here, so Claude asked instead. Grok ran a command without asking there too.
- **The user's settings change it.** What they have allowed for good runs without a question, and what they have
  forbidden stays forbidden.
- **A host sees it:** a tool whose `id` never came in a `request` ran without one. To be asked for more, choose the
  `mode` in the policy.

## When an agent is updated

The table says what was tried. A newer version of an agent does not stop the start by itself, and needs no new Cadenza.
For each requirement the first of these that holds decides what the report says:

1. **The agent announces it over ACP:** `agent`, on any version. The system prompt then goes over ACP and in no other
   way. Models, efforts and modes always go over ACP, and Cadenza checks the value that the agent confirms.
2. **A [check on this computer](#checking-a-new-version) saw it fail** in this version: `none`, even if the version is in
   the table.
3. **The agent announces it in a `_meta` field that Cadenza knows:** `agent`, on any version. Today that is Antigravity's
   `agentCapabilities._meta.antigravity.systemPrompt.append`, for a prompt added to its own.
4. **The version is in the table, or passed a check on this computer:** `profile`.
5. **The version is newer than the oldest one tried, or has no numbers to compare:** `expected`. `detail` names the
   versions that were tried and the one that runs.
6. **It is older, or the program gives another name than the one tried:** `none` if the item is required, so that the
   start stops, and `given` if it is only preferred. Grok gave no name, so with it any name goes.

**`expected` means asked for, not seen.** ACP has no word for tools, for the user's settings or for turning off a
function, and an agent may ignore an option of its own without saying so. A program that needs proof looks at `source`
before it calls `release`, or runs the check first.

In two cases 4 and 5 give `given` instead. These are `approve` with Codex and Devin, and `turn_off` with OpenCode when
the user's or the project's settings are inherited. A required item then waits until the host accepts it in `release`.

OpenCode and Vibe also show a sign that they took in what they were started with. If it is missing once the session is
open, all that they were told in their own way is `none`. `approve` stays, because the agent is told nothing of it.

An agent's own options have to be on its command line before it says what it can do. If it then announces that it takes
the prompt over ACP, Cadenza starts it once more without them, before any session. An agent that announces it and then
refuses the prompt does not begin when it is required, and begins without it, as `none`, when it is preferred. A session
that is resumed goes on in the way it was made, so that an update of the agent does not lose its prompt.

### Checking a new version

```sh
cargo build --release
python3 probe/verify.py --cadenza target/release/cadenza-acp --record ~/.config/cadenza/checked.json codex
```

This is optional: it turns `expected` into `profile`, or into `none`. The script runs the installed agent in an empty
profile with a simulated model. It first looks at what the agent does without a policy, and then checks that each option
does what it is for, and nothing else. Codex's tools depend on the model. Both model checks must finish, and an
option must work with at least one and fail with neither. Cadenza reads the results in `checked.json` at the next start.

| What the check saw | In `checked.json` | What Cadenza then does |
|---|---|---|
| the option works | `met` | reports `profile`, or `given` in the two cases above |
| it does not: twice in a row a tool is still there, for example, or still works | `failed`, with what was seen | reports `none`, even if that version is in the table or the agent announces it in `_meta`; if the item is required, the start stops |
| a finished check cannot tell, for example because a tool call timed out | the option loses any earlier `met` and keeps any earlier `failed` | goes by the version unless a failure is on record |

- **Each agent's check is saved as it finishes.** For each model the first turn without a policy must finish
  and the host must receive the simulated reply in that turn. A change of agent name, version or way of passing options
  between sessions also breaks off the check. Only confirmed failures for the original build are then recorded.
  Earlier failures stay and the command exits with 1. A missing agent also gives exit 1 if you named it. With no
  names, the script reports missing agents and skips them.
- **A finished run** exits with 1 for a confirmed failure or an unreviewed new tool. Uncertainty alone exits with 0.
- **Each item stands by itself.** One that failed changes nothing for the others. Functions that are turned off by a list
  of `tools` go by what came of `tools`.
- **A new tool needs a person.** A new tool seen in any session with any model keeps every `turn_off` for that
  agent from counting as `met` until you have looked at it. Use `--looked-at TOOL` once for each tool you reviewed.

The [weekly check](.github/workflows/agents.yml) names all eight agents it installs. A missing executable fails the job.

### What still needs a new Cadenza

| Change in the agent | Why | Until then |
|---|---|---|
| An option of its own is removed, and the agent refuses it | Cadenza has to learn the new one | the start fails with the agent's reason, before any prompt |
| An option is ignored, or does something else | the same | `expected`, until a check sees it fail; `none` at once where the agent's sign is missing |
| A new tool does what is to be turned off | its name has to be added | it stays on, and the check names it. A list of `tools` still refuses it. |
| It takes the system prompt over ACP in another form | the protocol has to be followed | the prompt is refused, not lost |
| A different program or adapter under another name | what was checked belongs to the old one | a required item stops the start |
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
- **Cadenza does not start with adapter 0.100.0** under this policy, because that is older than 0.119.2, the oldest
  version that was tried.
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
- Real agents on Linux. Windows is not supported.
