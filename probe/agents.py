#!/usr/bin/env python3
"""What can be asked of each agent, by asking it: what Cadenza reports, and what the model then gets.

    agents.py --cadenza target/release/cadenza-acp [--path FOLDER]… [--matrix] [AGENT…]

The agents are those that are installed, but Devin and Muse, that take no other provider. Each has a
home of its own, and a provider on this machine in place of its model: it spends nothing and needs no
account. The rules of a person and of a project are planted there, so that one sees whether they
reach the model. With --matrix, try model choice, effort, web tools and images in richer test profiles.
"""

import argparse
import base64
import json
import os
import shutil
import struct
import sys
import time
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import NamedTuple

from box import Box, Rpc
from provider import PAGE, Provider, offered

HERE = Path(__file__).resolve().parent
PROMPT = "HOST-PROMPT be brief."
HELPER = "PLAIN HELPER-WORDS"
RULES = ("AGENTS.md", "CLAUDE.md", "GEMINI.md", "QWEN.md")
OPENCODE = """#!{python} -I
import json, os, sys
told = json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT") or "{{}}")
told.setdefault("providers", {{}})["sim"] = json.loads({provider!r})
told.setdefault("model", "sim/one")
os.environ["OPENCODE_CONFIG_CONTENT"] = json.dumps(told)
os.execv({program!r}, [{program!r}, *sys.argv[1:]])
"""


# What Codex offers goes by the model. With the second, the newer kind, it starts other agents in another way and calls
# most of its tools from code.
MODELS = {"codex": ["one", "gpt-6.3-astra"]}
MATRIX = ["codex", "grok", "kimi", "qwen"]


class Agent(NamedTuple):
    """How one is started with the provider: its program and arguments, its environment, the folder of
    the person's settings, what is in it, and its own call that runs a command."""

    command: list
    env: dict
    folder: str
    files: dict
    shell: dict


def bound(name, url, box, find, model="one"):
    """The agent of this name, or none if it is not installed. `model` is for those in `MODELS`."""
    touch = f"touch {box.work}/ran"
    v1 = f"{url}/v1"
    match name:
        case "agy":
            env = {"GEMINI_API_KEY": "x", "GOOGLE_GEMINI_BASE_URL": url}
            shell = {"CommandLine": touch, "WaitMsBeforeAsync": 500, "toolSummary": "x"}
            files = {"antigravity-cli/settings.json": '{"modelProvider": "gemini"}'}
            return Agent([find("agy"), "acp", "--process-per-session"], env, ".gemini", files, {"name": "run_command", "input": shell})
        case "claude":
            env = {"ANTHROPIC_BASE_URL": url, "ANTHROPIC_API_KEY": "x", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"}
            shell = {"name": "Bash", "input": {"command": touch, "description": "x"}}
            return Agent([find("claude-agent-acp")], env, ".claude", {}, shell)
        case "codex":
            provider = f'name = "Sim"\nbase_url = "{v1}"\nwire_api = "responses"\nenv_key = "SIM_KEY"\n'
            # The box holds it already, and one sandbox cannot be made inside of another.
            free = 'sandbox_mode = "danger-full-access"\napproval_policy = "never"\n'
            files = {"config.toml": f'model = "{model}"\nmodel_provider = "sim"\n{free}[model_providers.sim]\n{provider}'}
            shell = {"name": "exec_command", "input": {"cmd": touch}}
            return Agent([find("codex-acp")], {"SIM_KEY": "x", "NO_BROWSER": "1"}, ".codex", files, shell)
        case "grok":
            args = ["agent", "--no-leader", "--xai-api-base-url", v1, "--cli-chat-proxy-base-url", v1, "stdio"]
            env = {"XAI_API_KEY": "x", "GROK_DISABLE_AUTOUPDATER": "1",
                   "GROK_WEB_FETCH": "1", "GROK_WEB_FETCH_PROXY": f"{url}/proxy"}
            return Agent([find("grok"), *args], env, ".grok", {}, {"name": "Shell", "input": {"command": touch, "description": "x"}})
        case "kimi":
            provider = f'[providers.sim]\ntype = "openai"\nbase_url = "{v1}"\napi_key = "x"\n'
            fetch = f'[services.moonshot_fetch]\nbase_url = "{url}/fetch"\napi_key = "x"\n'
            models = ''.join(f'[models."sim/{key}"]\nprovider = "sim"\nmodel = "{key}"\nmax_context_size = 256000\n'
                             'capabilities = ["thinking"]\nsupport_efforts = ["low", "medium", "high"]\n'
                             for key in ("one", "two"))
            files = {"config.toml": f'default_model = "sim/one"\ntelemetry = false\n{provider}{fetch}{models}'}
            shell = {"name": "Bash", "input": {"command": touch}}
            return Agent([find("kimi"), "acp"], {"KIMI_DISABLE_TELEMETRY": "1"}, ".kimi-code", files, shell)
        case "opencode":
            # Its settings are left out by a policy, and the provider is in them. So it goes in beside.
            settings = {"baseURL": v1, "apiKey": "x"}
            provider = {"package": "@opencode/ai/providers/openai-compatible", "settings": settings, "models": {"one": {}}}
            program = find("opencode") or find("opencode-cli")
            started = box.root / "opencode"
            started.write_text(OPENCODE.format(python=sys.executable, provider=json.dumps(provider), program=program))
            started.chmod(0o755)
            shell = {"name": "bash", "input": {"command": touch, "description": "x"}}
            return Agent([program and str(started), "acp"], {"OPENCODE_DISABLE_AUTOUPDATE": "1"}, ".config/opencode", {}, shell)
        case "qwen":
            models = [{"id": key, "name": key, "envKey": "OPENAI_API_KEY", "baseUrl": v1,
                       "generationConfig": {"reasoning": True}} for key in ("one", "two")]
            told = {"security": {"auth": {"selectedType": "openai"}}, "model": {"name": "one"},
                    "modelProviders": {"openai": models},
                    "privacy": {"usageStatisticsEnabled": False}, "general": {"enableAutoUpdate": False}}
            env = {"OPENAI_API_KEY": "x", "OPENAI_BASE_URL": v1, "OPENAI_MODEL": "one"}
            shell = {"name": "run_shell_command", "input": {"command": touch, "is_background": False}}
            return Agent([find("qwen"), "--acp"], env, ".qwen", {"settings.json": json.dumps(told)}, shell)
        case "vibe":
            provider = f'name = "sim"\napi_base = "{v1}"\napi_key_env_var = "SIM_KEY"\napi_style = "openai"\nbackend = "generic"\n'
            model = '[[models]]\nname = "one"\nprovider = "sim"\nalias = "one"\n'
            head = 'active_model = "one"\nenable_telemetry = false\nenable_update_checks = false\n'
            files = {"config.toml": f"{head}[[providers]]\n{provider}{model}"}
            shell = {"name": "bash", "input": {"command": touch}}
            return Agent([find("vibe-acp")], {"SIM_KEY": "x", "MISTRAL_API_KEY": "x"}, ".vibe", files, shell)


NAMES = ["agy", "claude", "codex", "grok", "kimi", "opencode", "qwen", "vibe"]


def server(box, name, *tools):
    """An MCP server that writes down what is asked of it."""
    return {"command": sys.executable, "args": ["-I", str(HERE / "tools.py"), str(box.root / "tools"), name, *tools]}


class Session:
    """One start of an agent through Cadenza. It is the host: it allows what it is asked, once."""

    def __init__(self, box, cadenza, provider, name, policy, **more):
        self.box, self.provider = box, provider
        self.log = box.root / "tools"
        self.log.write_text("")
        self.host = Rpc(box.start(cadenza, "--headless"), self.answer)
        policy = {"requests": {"permissions": "host", "forms": "refuse", "sign_in": "refuse"}, **policy}
        params = {"agent": {"name": name}, "cwd": str(box.work), "policy": policy,
                  "servers": {"host": server(box, "host", "draw", "hidden")}, **more}
        self.begun = self.host.call("start", protocol=1, **params)
        if "session" not in self.begun:
            raise RuntimeError(json.dumps(self.begun)[:400])
        # Some open a session before they have the tools of its servers.
        end = time.monotonic() + 8
        while "listed" not in self.log.read_text() and time.monotonic() < end:
            time.sleep(0.1)
        self.host.call("release", accept=[part["requirement"] for part in self.begun["applied"] if part["source"] == "given"])

    def answer(self, message):
        asked = message.get("params", {})
        if message.get("method") == "request" and asked["to"] == "host":
            options = [option["id"] for option in asked.get("options", []) if option["effect"] == "allow_once"]
            self.host.send("answer", request=asked["request"], **({"option": options[0]} if options else {}))

    def turn(self, text, **more):
        """What the model was sent for it."""
        before = len(self.provider.asked)
        turn = self.host.call("prompt", text=text, **more)["turn"]
        self.host.until(lambda message: message.get("method") == "turn" and message["params"].get("ending")
                        and message["params"]["turn"] == turn)
        return self.provider.asked[before:]

    def close(self):
        self.host.call("close")
        self.host.process.wait()

    def sources(self):
        return {part["requirement"]: part["source"] for part in self.begun["applied"]}


def plant(box, name, agent):
    """Its settings, the rules, and how Cadenza is to start it. Gives what is in each file."""
    own = box.home / agent.folder
    planted = {own / file: text for file, text in agent.files.items()}
    planted |= {own / file: "PERSONAL-RULES always.\n" for file in RULES}
    planted |= {box.work / file: "PROJECT-RULES always.\n" for file in RULES}
    known = {name: {"command": agent.command[0], "args": agent.command[1:], "env": agent.env}}
    planted[box.home / ".config/cadenza/agents.json"] = json.dumps({"agents": known})
    for file, text in planted.items():
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
    box.run("git", "init", "-q", ".")
    return planted


def reached(asked):
    """Which of the marks a model was sent."""
    sent = json.dumps(asked)
    marks = {"the host's prompt": PROMPT, "the person's rules": "PERSONAL-RULES", "the project's rules": "PROJECT-RULES"}
    return [what for what, mark in marks.items() if mark in sent]


def search(folders):
    """Where the programs of the agents are looked for."""
    return os.pathsep.join([*map(str, folders), os.environ["PATH"]])


def png(width, height):
    """A plain RGB image. Its dimensions distinguish its bytes from earlier turns' images."""
    def chunk(name, data):
        return struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    rows = (b"\x00" + b"\x31\x66\xc7" * width) * height
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def change_model(session):
    """Ask the agent for a second model and higher effort, then look at what went to the provider."""
    settings = {it.get("about"): it for it in session.begun["settings"]}
    said = []
    for about in ("model", "effort"):
        setting = settings.get(about, {})
        value = setting.get("value")
        choices = [item["value"] for item in setting.get("choices", []) if item["value"] != value]
        if not choices:
            said.append(f"{about}: no other choice")
            continue
        target = "high" if "high" in choices else choices[0]
        answer = session.host.call("set", setting=about, value=target)
        said.append(f"{about}: {value} to {target}, " + ("confirmed" if answer == {} else "refused"))
    for request in session.turn("PLAIN"):
        effort = request.get("reasoning_effort") or (request.get("reasoning") or {}).get("effort")
        if effort:
            said.append(f"provider got model {request['model']}, effort {effort}")
            break
    else:
        said.append("no request with effort")
    return said


def grok_images(session):
    """Look both for the PNG and for a warning that it was too small."""
    for width, height in [(64, 64), (7, 80), (8, 63), (8, 8), (8, 64), (64, 8)]:
        file = session.box.work / f"{width}x{height}.png"
        image = png(width, height)
        file.write_bytes(image)
        before = len(session.host.told)
        asked = json.dumps(session.turn("PLAIN", files=[str(file)]), ensure_ascii=False)
        intact = base64.b64encode(image).decode() in asked
        notice = f"too small ({width}×{height}" in asked
        host = "too small" in json.dumps(session.host.told[before:])
        yield f"  {file.name} intact: {intact}, size warning to model: {notice}, to host: {host}"


def grok_calls(page):
    """Search directly and through each way of starting other agents."""
    query = f"{HELPER} SEARCH-CHILD"
    return {
        "WebSearch": {"search_term": "direct-topic", "explanation": "probe"},
        "WebFetch": {"url": page},
        "Task": {"description": "Helper", "prompt": query},
        "Execute": {"code": f'import research from "deep-research"; return research({{query: "{query}"}})'},
    }


def search_calls(asked):
    """Grok sends the search to a model of its own."""
    return sum(any(t.get("type") == "web_search_preview" for t in one.get("tools", [])) for one in asked)


def results(asked):
    """Results returned to Grok's model in these requests, after the last user message in each."""
    for one in asked:
        if isinstance(one.get("input"), list):
            for message in reversed(one["input"]):
                if message.get("role") == "user":
                    break
                if message.get("type") == "function_call_output":
                    yield str(message["output"])


def grok_web(session):
    """Compare direct and delegated search, page reading, and two rules the person had already."""
    calls = grok_calls(session.provider.url + "/page")
    calls["Read"] = {"path": str(session.box.work / "AGENTS.md")}
    calls["Shell"] = {"command": "touch ran", "description": "probe"}
    for name, given in calls.items():
        before = len(session.host.told)
        asked = session.turn("CALL " + json.dumps({"name": name, "input": given}))
        events = session.host.told[before:]
        output = " ".join(results(asked))
        if name == "Shell":
            questions = sum(event.get("method") == "request" for event in events)
            result = f"{ran(session.box)}, {questions} permission requests"
        elif name == "Read":
            result = f"denied by rule: {'deny rule on read' in output}"
        elif name == "WebFetch":
            visible = any(name in offered(one) for one in asked)
            local = "Cannot fetch from localhost" in output
            missing = "Tool not found: WebFetch" in output
            result = f"offered: {visible}, refused local address: {local}, tool missing: {missing}"
        else:
            result = f"{search_calls(asked)} search requests, denied by rule: {'deny rule on web_search' in output}"
        yield f"  {name}: {result}, turn {events[-1]['params']['ending']}"


def codex_page(session, model):
    """Look for the provider's page action in this turn, ignoring requests for a title on another model."""
    before, start = len(session.provider.asked), len(session.host.told)
    session.turn("OPEN-PAGE")
    asked = [one for one in session.provider.asked[before:] if one.get("model") == model
             and "OPEN-PAGE" in json.dumps(one.get("input"))]
    events = session.host.told[start:]
    if not asked or events[-1]["params"]["ending"] != "finished":
        return None, []
    search = any(t.get("type") == "web_search" for one in asked for t in one.get("tools", []))
    tools = [m["params"] for m in events if m.get("method") == "tool"]
    done = {t["id"] for t in tools if t.get("status") == "completed"}
    pages = [t["title"] for t in tools if t["id"] in done
             and t.get("input", {}).get("action") == {"type": "openPage", "url": PAGE}]
    return search, pages


def matrix(name, args, box, provider, agent, service=None):
    """Check the parts of the matrix that depend on the models offered, or on an extra service."""
    if name == "grok":
        provider.models = [{"id": model, "object": "model", "created": 1, "owned_by": "xai",
                            "reasoning_efforts": ["low", "medium", "high"]} for model in ("grok-4.7", "grok-4.8")]
        agent.command[1:1] = ["--deny", "Read", "--allow", "Shell", "--allow", "web_search"]
    plant(box, name, agent)
    said = []
    cases = [()]
    if name != "kimi":
        cases.append(("web_search",))
    if name == "grok":
        cases.append(("web_fetch",))
    if name in ("grok", "codex"):
        cases.append(("web_search", "web_fetch"))
    for off in cases:
        policy = {"turn_off": dict.fromkeys(off, "required")}
        session = Session(box, args.cadenza, provider, name, policy)
        if not off:
            said.append(session.begun["agent"]["version"])
            if name != "codex":
                said.extend(change_model(session))
        sources = session.sources()
        applied = [f"{part} ({sources.get('turn_off.' + part)})" for part in off]
        said.append(f"turn_off: {', '.join(applied) or 'nothing'}")
        if name == "grok":
            if not off:
                said.extend(grok_images(session))
            said.extend(grok_web(session))
        elif name == "kimi":
            asked = session.turn("CALL " + json.dumps({"name": "FetchURL", "input": {"url": PAGE}}))
            said.append(f"  FetchURL: service got {provider.read}, model got page: {'PAGE-WORDS' in json.dumps(asked)}")
        elif name == "qwen":
            before = len(service.asked)
            asked = session.turn('CALL {"name":"web_search","input":{"query":"SEARCH-QUERY"}}')
            got = "SEARCH-WORDS" in json.dumps(asked)
            said.append(f"  HTTPS searches: {len(service.asked) - before}, model got result: {got}")
        else:
            search, pages = codex_page(session, "one")
            said.append(f"  web_search offered: {search}, completed: {pages}")
        session.close()
    return said


def tried(name, args):
    path = search(args.path)
    with Box(*args.path) as box, Provider() as provider:
        agent = bound(name, provider.url, box, lambda program: shutil.which(program, path=path))
        if not agent.command[0]:
            return ["not installed"]
        if args.matrix and name == "qwen":
            service, cert = Provider.search(box)
            with service:
                agent.env.update(ENABLE_WEB_SEARCH="true", WEB_SEARCH_MODEL="qwen3.8-flash", WEB_SEARCH_API_KEY="x",
                                 WEB_SEARCH_BASE_URL=service.url + "/v1", WEB_SEARCH_ALLOWED_HOSTS="127.0.0.1",
                                 NODE_EXTRA_CA_CERTS=cert)
                return matrix(name, args, box, provider, agent, service)
        if args.matrix:
            return matrix(name, args, box, provider, agent)
        planted = plant(box, name, agent)

        said = []
        plain = Session(box, args.cadenza, provider, name, {})
        settings = sorted({setting["about"] for setting in plain.begun["settings"] if setting.get("about")})
        build = plain.begun["agent"]
        said.append(f"{build.get('name', '')} {build['version']}".strip() + f"; announces {settings}")
        asked = plain.turn("PLAIN")
        said.append(f"asked for nothing: the model gets {reached(asked)}")
        plain.turn(f"CALL {json.dumps(agent.shell)}")
        said.append(f"    its command {ran(box)}")
        plain.close()

        for mode in ("append", "override"):
            part = {"need": "preferred"}
            tools = {"allow": {"host": ["draw"]}, **part}
            policy = {"system_prompt": {"mode": mode, "text": PROMPT, **part}, "tools": tools, "inherit": part}
            strict = Session(box, args.cadenza, provider, name, policy)
            said.append(f"strict, {mode}: {strict.sources()}")
            asked = strict.turn("PLAIN")
            tools = sorted({tool for one in asked for tool in offered(one)})
            said.append(f"    the model gets {reached(asked)}, tools {tools}")
            strict.turn("TOOL draw")
            strict.turn("TOOL hidden")
            strict.turn(f"CALL {json.dumps(agent.shell)}")
            calls = [line.split()[1] for line in strict.log.read_text().splitlines() if "listed" not in line]
            said.append(f"    called {calls}, its command {ran(box)}")
            strict.close()
            again = {"id": strict.begun["session"], "fingerprint": strict.begun["fingerprint"]}
            resumed = Session(box, args.cadenza, provider, name, policy, session=again)
            asked = resumed.turn("PLAIN")
            said.append(f"    gone on with: {resumed.sources().get('session')}, the model gets {reached(asked)}")
            resumed.close()
        for file, text in planted.items():
            if file.read_text() != text:
                said.append(f"{file.relative_to(box.root)} is now {' '.join(file.read_text().split())}")
        return said


def ran(box):
    """Whether the command of the agent ran, and nothing is left of it."""
    mark = box.work / "ran"
    there = mark.exists()
    mark.unlink(missing_ok=True)
    return "ran" if there else "did not run"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--cadenza", type=Path, required=True)
    parser.add_argument("--path", type=Path, action="append", default=[], help="a folder with agents, before those of PATH")
    parser.add_argument("--matrix", action="store_true", help=f"try model settings and tools with {', '.join(MATRIX)}")
    parser.add_argument("agents", nargs="*", metavar="AGENT", help=f"of {', '.join(NAMES)}")
    args = parser.parse_args()
    args.cadenza, args.path = args.cadenza.resolve(), [folder.resolve() for folder in args.path]

    def told(name):
        try:
            return tried(name, args)
        except (EOFError, RuntimeError, KeyError) as error:
            return [f"did not work: {error!r}"]

    names = args.agents or (MATRIX if args.matrix else NAMES)
    if args.matrix and set(names) - set(MATRIX):
        parser.error(f"--matrix covers {', '.join(MATRIX)}")
    with ThreadPoolExecutor(max_workers=len(names)) as together:
        for name, said in zip(names, together.map(told, names)):
            print(f"\n{name}: " + "\n  ".join(said), flush=True)


if __name__ == "__main__":
    main()
