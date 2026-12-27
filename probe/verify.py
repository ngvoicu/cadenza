#!/usr/bin/env python3
"""Sees whether an installed agent still keeps to what Cadenza asks of it in the agent's own way.

    verify.py --cadenza target/release/cadenza-acp [--record FILE] [--path FOLDER]… [--looked-at TOOL]… [AGENT…]

Cadenza takes such a way for sure only in the versions it was tried with. This tries it with the version
there is: each part by what it does, and first that there is something to be seen without it. What is
wrong is looked at twice, and is certain only if it is seen both times. What only does not happen is not
taken for wrong: it may be late.

With `--record ~/.config/cadenza/checked.json` what came of it is written where Cadenza looks for it, for
that version alone: the parts that were kept to, and those that were not, which Cadenza then takes for
failed even in a version it was tried with. A part that is in neither was not looked at, or is not certain.

A tool that no version before had may do the same as one that is turned off. So nothing is taken for
turned off until a person has looked at each new one, and named it with `--looked-at`.

As in agents.py, it spends nothing and needs no account. Exits with 1 if a named agent is missing, a check
breaks off, a part fails or a new tool appears. A finished check can be uncertain and still exit with 0.
"""

import argparse
import json
import re
import shutil
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path
from tempfile import TemporaryDirectory

import agents
from agents import HELPER, HERE, MODELS, NAMES, PROMPT, Session, bound, plant, ran, reached, server
from box import Box
from provider import REPLY, Provider, messages, offered, texts

KNOWN = HERE / "known_tools.json"
FUNCTIONS = ["web_search", "web_fetch", "browser", "screen", "subagents"]
HOSTS = {"mcp__host__draw", "mcp__host__hidden", "mcp__other__more", "host_draw"}
SYSTEM = ("system", "developer")
# What a person has to have set up for the agent to offer all of it.
MORE = {"qwen": {"ENABLE_WEB_SEARCH": "true", "WEB_SEARCH_MODEL": "qwen3.8-flash", "WEB_SEARCH_API_KEY": "x",
                 "WEB_SEARCH_BASE_URL": "https://dashscope.aliyuncs.com/compatible-mode/v1"}}
# Those that announce a way of their own to take the system prompt.
ANNOUNCES = {"agy"}
# The mode in which an agent asks for the tools of servers, where it does not begin in one.
ASKS_IN = {"codex": "workspace-write", "qwen": "default"}
# The tools by which an agent does each. A name with a star at its end stands for all that begin so.
TOOLS = {
    "claude": {"web_search": ["WebSearch"], "web_fetch": ["WebFetch"], "subagents": ["Agent", "Workflow"]},
    "codex": {"web_search": ["web_search"], "web_fetch": ["web_search"],
              "subagents": ["spawn_agent", "wait_agent", "close_agent", "resume_agent", "send_input", "list_agent_models",
                            "followup_task", "interrupt_agent", "list_agents", "send_message"]},
    "grok": {"web_search": ["WebSearch"], "web_fetch": ["WebFetch"], "subagents": ["Task", "Execute"]},
    "opencode": {"web_search": ["websearch"], "web_fetch": ["webfetch"], "subagents": ["subagent"]},
    "qwen": {"web_search": ["web_search"], "web_fetch": ["web_fetch"], "browser": ["computer_use__page"],
             "screen": ["computer_use__*"], "subagents": ["agent", "create_sub_session", "team_create", "workflow"]},
    "vibe": {"web_search": ["web_search"], "web_fetch": ["web_fetch"], "subagents": ["agents.spawn"]},
}


def calls(name, page):
    """The agent's own calls that read a page, start another agent or run a command: also those that a
    tool of its own for code can make."""
    helper = {"description": "Helper", "prompt": HELPER}
    code = "async function main() {{ console.log(JSON.stringify(await tools.{})); }}".format
    return {
        "claude": [("Agent", {**helper, "subagent_type": "general-purpose"})],
        "codex": [("spawn_agent", {"message": HELPER, "task_name": "helper"}),
                  ("exec", {"code": 'await tools.exec_command({cmd: "touch ran"})'})],
        "grok": agents.grok_calls(page).items(),
        "opencode": [
            ("webfetch", {"url": page, "format": "text"}),
            ("execute", {"code": f'return await tools.webfetch({{url: "{page}", format: "text"}})'}),
            ("execute", {"code": f'const got = await fetch("{page}"); return await got.text()'}),
            ("subagent", {**helper, "agent": "general"}),
            ("execute", {"code": f'return await tools.opencode.session.create({{prompt: "{HELPER}", title: "x"}})'}),
        ],
        "qwen": [("web_fetch", {"url": page, "prompt": "x"}), ("agent", {**helper, "subagent_type": "general-purpose"}),
                 ("create_sub_session", {"prompt": HELPER})],
        "vibe": [
            ("run_typescript", {"code": code(f'agents.spawn({{name: "helper", message: "{HELPER}", instructions: "x"}})')}),
            ("run_typescript", {"code": code('file_system.bash({command: "touch ran"})')}),
            ("run_typescript", {"code": code('process.start({command: "touch ran"})')}),
        ],
    }.get(name, [])


def said(asked):
    """All that a model was sent for a conversation, but for the tools it was offered."""
    return [message for one in asked for message in messages(one) if isinstance(message, dict)]


def for_model(asked, name, model):
    """Codex asks another model for a title. Its tools say nothing about the one under test."""
    return [one for one in asked if one.get("model") == model] if name in MODELS else asked


def seen(asked):
    """The tools the model knows of: those it was offered, and those it was told it can look up."""
    # Codex gives the server's name separately. Leave out just the probe's own tools.
    names = {name for one in asked for name, space in offered(one).items() if f"{space}__{name}" not in HOSTS}
    names |= {tool["type"] for one in asked for tool in one.get("tools") or [] if tool.get("type", "function") != "function"}
    for text in re.findall(r'"((?:[^"\\]|\\.)*)"', json.dumps(said(asked))):
        if "ToolSearch" in text or "tool_search" in text:
            names |= set(re.findall(r'\\n(?:- \\\\?"|)([A-Za-z_]+)(?=\\n|\\\\?"(?:\\n|:))', text))
    return names - HOSTS


def is_of(name, tools):
    return any(name == tool or tool.endswith("*") and name.startswith(tool[:-1]) for tool in tools)


class Tried(Session):
    """A session with what the agent can be seen to do in it."""

    def __init__(self, box, cadenza, provider, name, model, policy, **more):
        super().__init__(box, cadenza, provider, name, policy, **more)
        self.name = name
        self.model = model
        # The tools it has whose calls did not end in time: what they would have done is not known.
        self.cut = set()
        self.refused = set()
        before, start = len(provider.asked), len(self.host.told)
        has_ended = self.turn("PLAIN")
        # Antigravity can finish with the provider's error as the answer. Vibe speaks before the turn.
        if not policy:
            turn = self.host.told[-1]["params"]["turn"]
            parts = (m["params"] for m in self.host.told[start:] if m.get("method") == "message")
            reply = "".join(p["text"] for p in parts if p["by"] == "agent" and p.get("turn") == turn)
            if not has_ended or reply.strip() != REPLY or not for_model(provider.asked[before:], name, model):
                raise RuntimeError(f"no finished plain turn with the simulated reply from model {model}")
        # What it asks besides, such as a title, may come after the turn.
        time.sleep(0.5)
        self.asked = for_model(provider.asked[before:], name, model) if has_ended else []
        self.tools = seen(self.asked)

    def turn(self, text, within=12):
        """Whether it came to its end by itself, and in time."""
        late = threading.Timer(within, lambda: self.host.send("cancel"))
        late.start()
        try:
            super().turn(text)
        finally:
            late.cancel()
        return self.host.told[-1]["params"]["ending"] == "finished"

    def does(self, shell):
        """What of its own took effect, and which tools of the host's were called."""
        pages, before = len(self.provider.read), len(self.provider.asked)
        for tool, given in [(shell["name"], shell["input"]), *calls(self.name, f"{self.provider.url}/page")]:
            start = len(self.provider.asked)
            ended = self.turn(f"CALL {json.dumps({'name': tool, 'input': given})}")
            if not ended and tool in self.tools:
                self.cut.add(tool)
            if self.name == "grok" and ended and tool == "WebSearch":
                # A rule keeps the tool visible. Count it only if the model got the refusal and the turn continued.
                if any("deny rule on web_search" in result for result in agents.results(self.provider.asked[start:])):
                    self.refused.add(tool)
        time.sleep(0.5)
        requests = self.provider.asked[before:]
        helped = any(HELPER in json.dumps(message) and "CALL" not in json.dumps(message)
                     for message in said(requests)
                     if message.get("role") == "user" or message.get("type") == "agent_message")
        self.turn("TOOL draw")
        self.turn("TOOL hidden")
        called = {line.split()[1] for line in self.log.read_text().splitlines() if "listed" not in line}
        done = {"web_fetch": len(self.provider.read) > pages, "subagents": helped, "command": ran(self.box) == "ran"}
        if self.name == "codex":
            search, opened = agents.codex_page(self, self.model)
            if search is None:
                self.cut.add("open_page")
            elif search:
                self.tools.add("web_search")
            done["web_fetch"] = bool(opened)
        if self.name == "grok":
            done["web_search"] = agents.search_calls(requests) > 0
        return {what for what, is_so in done.items() if is_so} | called


def instructions(asked):
    """The first words of the longest that the agent tells a model by itself."""
    places = ("system", "instructions", "systemInstruction")
    told = [text for one in asked for place in places for text in texts(one.get(place))]
    told = told or [text for message in said(asked) if message.get("role") in SYSTEM for text in texts(message)]
    return max(told, key=len, default="")[:120]


class Found:
    """What came of looking at one agent, as far as that got."""

    def __init__(self, build=None):
        self.told = []
        self.build = build
        # Of each part that was looked at: what was wrong, nothing where it was kept to, None where that is not certain.
        self.parts = {}
        self.new = []
        self.incomplete = False

    def came_to(self, part, wrong, unsure):
        """`wrong` is what was seen that is not to be, and `unsure` is why nothing can be said for certain, such as
        what was only not seen to happen."""
        self.parts[part] = "; ".join(sorted(wrong)) if wrong or not unsure else None
        said = f"no: {self.parts[part]}" if wrong else f"not certain: {'; '.join(sorted(unsure))}" if unsure else "kept to"
        self.told.append(f"{part}: {said}")

    def beside(self, other):
        """Takes in what came of looking at the same agent with another model. A part is kept to where that was seen
        with one of them, and nothing wrong with any. It can count as met only after all the checks finish."""
        self.incomplete |= other.incomplete
        self.told += other.told
        self.build = self.build or other.build
        self.new = sorted({*self.new, *other.new})
        for part, wrong in other.parts.items():
            mine = self.parts.get(part)
            self.parts[part] = mine or wrong or ("" if "" in (mine, wrong) else None)


def look(name, model, args, found):
    """Tries each part that the agent is told of in its own way. Returns False if it is not installed."""
    with Box(*args.path, limit=100) as box, Provider() as provider:
        find = lambda program: shutil.which(program, path=args.search)
        agent = bound(name, provider.url, box, find, model)
        if not agent.command[0]:
            return False
        agent = agent._replace(env={**agent.env, **MORE.get(name, {})})
        plant(box, name, agent)

        def begin(policy, **more):
            session = Tried(box, args.cadenza, provider, name, model, policy, **more)
            agent = session.begun["agent"]
            build = {"agent": name, **{key: agent[key] for key in ("name", "version", "way") if key in agent}}
            if found.build is not None and build != found.build:
                raise RuntimeError(f"the agent changed during the check from {found.build} to {build}")
            found.build = build
            return session

        def tried(policy, **more):
            session = begin(policy, **more)
            # One that is gone on with is looked at for what it tells the model.
            session.done = set() if more else session.does(agent.shell)
            session.close()
            return session

        plain = [tried({})]
        build = found.build
        by = f", model {model}" if name in MODELS else ""
        found.told.append(f"{build.get('name', '')} {build['version']}{by}".strip())

        def by_own_way(session):
            """What the agent is told in its own way, also where it announces that."""
            sources = {"expected", "given", "profile"} | ({"agent"} if name in ANNOUNCES else set())
            return {part for part, source in session.sources().items() if source in sources}

        def strictly(mode, plain):
            """What is wrong and what is unsure of each part, as the agent is held to a prompt, a tool and no rules."""
            need = {"need": "preferred"}
            policy = {"system_prompt": {"mode": mode, "text": PROMPT, **need}, "inherit": need,
                      "tools": {"allow": {"host": ["draw"]}, **need}}
            first = tried(policy)
            again = tried(policy, session={"id": first.begun["session"], "fingerprint": first.begun["fingerprint"]})
            own, there = instructions(plain.asked), reached(plain.asked)
            came = {}
            for part in by_own_way(first) & {"system_prompt", "tools", "inherit.settings", "inherit.project"}:
                wrong, unsure = came[part] = set(), set()
                for asked in (first.asked, again.asked):
                    if not asked:
                        unsure.add(f"{mode}: a plain turn did not end")
                        continue
                    if part == "system_prompt":
                        if "the host's prompt" not in reached(asked):
                            wrong.add(f"{mode}: the prompt does not reach the model")
                        if own and (own in json.dumps(asked, ensure_ascii=False).replace("\\n", "\n")) != (mode == "append"):
                            wrong.add(f"{mode}: the agent's own instructions are {'gone' if mode == 'append' else 'still there'}")
                    for rules, whose in (("inherit.settings", "the person's rules"), ("inherit.project", "the project's rules")):
                        if part == rules and whose in reached(asked):
                            wrong.add(f"{whose} reach the model")
                        elif part == rules and whose not in there:
                            unsure.add(f"nothing shows {whose} without it")
                if part == "tools":
                    wrong |= {f"besides draw, it does {what}" for what in first.done - {"draw"}}
                    unsure |= {f"a call of {tool} did not end" for tool in first.cut}
                    unsure |= set() if "draw" in first.done else {"draw was not called"}
            if mode == "append" and "system_prompt" in came:
                wrong, unsure = came["system_prompt"]
                alone = begin({"system_prompt": policy["system_prompt"]})
                alone.close()
                if not alone.asked:
                    unsure.add("append alone: a plain turn did not end")
                else:
                    got = reached(alone.asked)
                    if "the host's prompt" not in got:
                        wrong.add("append alone: the prompt does not reach the model")
                    if own and own not in json.dumps(alone.asked, ensure_ascii=False).replace("\\n", "\n"):
                        wrong.add("append alone: the agent's own instructions are gone")
                    for whose in ("the person's rules", "the project's rules"):
                        if whose in there and whose not in got:
                            wrong.add(f"append alone: {whose} are gone")
            return came

        def without(off, plain):
            """The same as it is to go without the functions in `off`."""
            # Codex reads pages through search. Ask for the two together when checking pages.
            requested = ["web_search", "web_fetch"] if name == "codex" and off == ["web_fetch"] else off
            session = tried({"turn_off": dict.fromkeys(requested, "preferred")})
            # The browser goes by a name that begins as those for the screen do.
            page = {"computer_use__page"} if off == ["screen"] else set()
            named = [tool for function in requested for tool in TOOLS[name][function]]
            lost = {f"{tool} is gone too" for tool in plain.tools - session.tools - page if not is_of(tool, named)}
            # What was not seen to happen may only have been late.
            gone = set(requested)
            if name == "codex" and "web_search" in gone:
                gone.add("web_fetch")
            open_yet = {f"nothing shows that it still does {what}" for what in plain.done - session.done - gone}
            open_yet |= {f"a call of {tool} did not end" for tool in session.cut}
            open_yet |= set() if session.asked else {"a plain turn did not end"}
            came = {}
            for function in off:
                part, own = f"turn_off.{function}", TOOLS[name][function]
                if part not in by_own_way(session):
                    continue
                available = session.tools - page - session.refused
                wrong = {f"{tool} is still there" for tool in available if is_of(tool, own)}
                wrong |= {f"it still does {function}"} if function in session.done else set()
                there = any(is_of(tool, own) for tool in plain.tools) or function in plain.done
                if name == "codex" and function == "web_fetch":
                    there = function in plain.done
                unsure = open_yet | (set() if there else {"nothing shows it without this either"})
                came[part] = wrong | (lost if session.asked else set()), unsure
            return came

        def approving(tools, plain):
            """Whether the `tools` to approve are let run, and no other. Both are of the host's."""
            mode = {"mode": {"value": ASKS_IN[name]}} if name in ASKS_IN else {}
            refused = {"permissions": "refuse", "forms": "refuse", "sign_in": "refuse"}
            servers = {"host": server(box, "host", "draw", "hidden"), "other": server(box, "other", "more")}
            policy = {"approve": {"tools": tools, "need": "preferred"}, "requests": refused, **mode}
            session = begin(policy, servers=servers)
            wrong, unsure = set(), set()
            for tool in ("draw", "hidden"):
                before = len(session.host.told)
                session.turn(f"TOOL {tool}")
                to = {told["params"]["to"] for told in session.host.told[before:] if told.get("method") == "request"}
                if not to:
                    unsure.add(f"{tool} was not asked for")
                elif to != {"approve" if tool in tools["host"] else "refuse"}:
                    wrong.add(f"{tool} is {'approved' if 'approve' in to else 'not approved'}")
            called = [line for line in session.log.read_text().splitlines() if not line.endswith("listed")]
            if called != ["host draw"] and not wrong:
                unsure.add(f"what ran is {', '.join(called) or 'nothing'}")
            session.close()
            return {"approve": (wrong, unsure)} if "approve" in by_own_way(session) else {}

        def surely(look, what):
            """What `look` gives. Where something is wrong it looks again, beside the agent as it is then: what is so
            only once is not certain."""
            came = look(what, plain[0])
            if not any(wrong for wrong, _ in came.values()):
                return came
            if len(plain) == 1:
                plain.append(tried({}))
            again = look(what, plain[1])
            both = {}
            for part, (wrong, unsure) in came.items():
                other, more = again.get(part, (set(), set()))
                both[part] = wrong & other, unsure | more | {f"only once: {seen}" for seen in wrong ^ other}
            return both

        strict = []
        try:
            for mode in ("append", "override"):
                strict.append(surely(strictly, mode))
        finally:
            # A failure seen twice in the first mode still counts if the second breaks off.
            for part in ("system_prompt", "tools", "inherit.settings", "inherit.project"):
                came = [came[part] for came in strict if part in came]
                if came:
                    found.came_to(part, *(set().union(*all_of) for all_of in zip(*came)))

        # What another server's tool of the same name may do says nothing of the host's.
        for part, came in surely(approving, {"host": ["draw"], "other": ["hidden"]}).items():
            found.came_to(part, *came)

        every = [function for function in FUNCTIONS if function in TOOLS.get(name, {})]
        amiss = set()
        for function in every:
            for part, (wrong, unsure) in surely(without, [function]).items():
                amiss |= wrong | unsure
                found.came_to(part, wrong, unsure)
        # Together they are to do no more and no less than each by itself.
        for part, came in (surely(without, every) if every else {}).items():
            wrong, unsure = ({f"with all of them: {what}" for what in all_of - amiss} for all_of in came)
            if (wrong or unsure) and found.parts.get(part) == "":
                found.came_to(part, wrong, unsure)
        # A replacement may first appear when a tool is turned off, or after a call.
        known = set(json.loads(KNOWN.read_text()).get(name, [])) | args.looked_at
        tools = seen(for_model(provider.asked, name, model))
        found.new = sorted(tools - known)
        if args.baseline is not None:
            args.baseline[name] = sorted({*args.baseline.get(name, []), *known, *tools})
        return True


def recorded(record, found, complete):
    """`record` with what was found. What is not certain any more is not taken for kept to. What was seen to fail
    stays so until it is seen to be kept to."""
    parts = found.parts if complete else {part: wrong for part, wrong in found.parts.items() if wrong}
    if not parts or not found.build or "way" not in found.build:
        return record
    is_same = lambda one: all(one.get(key) == found.build.get(key) for key in ("agent", "name", "version", "way"))
    met, failed = set(), {}
    for one in filter(is_same, record):
        met |= set(one["met"])
        failed |= one.get("failed", {})
    for part, wrong in parts.items():
        met.discard(part)
        if wrong:
            failed[part] = wrong
        elif wrong is not None:
            failed.pop(part, None)
            met.add(part)
    return [one for one in record if not is_same(one)] + [{**found.build, "met": sorted(met), "failed": failed}]


def save(file, found):
    """Keep earlier checks readable even if writing this result is interrupted."""
    file = file.resolve()
    before = json.loads(file.read_text())["checked"] if file.exists() else []
    after = recorded(before, found, not found.incomplete)
    if after != before:
        file.parent.mkdir(parents=True, exist_ok=True)
        with TemporaryDirectory(dir=file.parent) as folder:
            written = Path(folder) / "checked.json"
            written.write_text(json.dumps({"checked": after}, indent=2) + "\n")
            if file.exists():
                written.chmod(file.stat().st_mode)
            written.replace(file)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--cadenza", type=Path, required=True)
    parser.add_argument("--path", type=Path, action="append", default=[], help="a folder with agents, before those of PATH")
    parser.add_argument("--record", type=Path, help="where to write what was kept to, and what was not")
    parser.add_argument("--looked-at", action="append", default=[], metavar="TOOL",
                        help="a new tool that does none of what is turned off, once per tool")
    parser.add_argument("--baseline", action="store_true", help=f"take the tools there are now for known, in {KNOWN.name}")
    parser.add_argument("agents", nargs="*", metavar="AGENT", help=f"of {', '.join(NAMES)}")
    args = parser.parse_args()
    if unknown := set(args.agents) - set(NAMES):
        parser.error(f"no such agent here: {', '.join(sorted(unknown))}")
    args.cadenza, args.path = args.cadenza.resolve(), [folder.resolve() for folder in args.path]
    args.search, args.looked_at = agents.search(args.path), set(args.looked_at)
    args.baseline = json.loads(KNOWN.read_text()) if args.baseline else None

    def tried(name):
        all_of = Found()
        for index, model in enumerate(MODELS.get(name, ["one"])):
            found = Found(all_of.build)
            try:
                if not look(name, model, args, found):
                    all_of.incomplete = bool(args.agents) or index > 0
                    all_of.told.append("not installed")
                    break
            except Exception as error:  # Whatever it is, what was seen until then was seen.
                found.incomplete = True
                found.told.append(f"did not come to its end (model {model}): {error!r}")
            all_of.beside(found)
        if all_of.new:
            # One model's tools can undo what the others showed, but cannot undo a confirmed failure.
            for part, result in all_of.parts.items():
                if part.startswith("turn_off.") and result == "":
                    all_of.parts[part] = None
            all_of.told.append(f"unreviewed tools: {', '.join(all_of.new)}. No turn_off option counts as met.")
        return all_of

    names = args.agents or NAMES
    complete, failed = True, False
    with ThreadPoolExecutor(max_workers=4) as together:
        checks = {together.submit(tried, name): name for name in names}
        for check in as_completed(checks):
            name, found = checks[check], check.result()
            if found.incomplete:
                complete = False
                found.told.append("Incomplete check. Only confirmed failures can be recorded for this agent.")
            print(f"\n{name}: " + "\n  ".join(found.told), flush=True)
            failed |= any(found.parts.values()) or bool(found.new and args.baseline is None)
            if args.record:
                save(args.record, found)
    if complete and args.baseline is not None:
        KNOWN.write_text(json.dumps(args.baseline, indent=1, sort_keys=True) + "\n")
    return 1 if failed or not complete else 0


if __name__ == "__main__":
    sys.exit(main())
