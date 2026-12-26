#!/usr/bin/env python3
"""What can be asked of each agent, by asking it: what Cadenza reports, and what the model then gets.

    agents.py --cadenza target/release/cadenza-acp [--path FOLDER]… [AGENT…]

The agents are those that are installed, but Devin and Muse, that take no other provider. Each has a
home of its own, and a provider on this machine in place of its model: it spends nothing and needs no
account. The rules of a person and of a project are planted there, so that one sees whether they
reach the model.
"""

import argparse
import json
import os
import shutil
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import NamedTuple

from box import Box, Rpc
from provider import Provider, offered

HERE = Path(__file__).resolve().parent
PROMPT = "HOST-PROMPT be brief."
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
            env = {"XAI_API_KEY": "x", "GROK_DISABLE_AUTOUPDATER": "1"}
            return Agent([find("grok"), *args], env, ".grok", {}, {"name": "Shell", "input": {"command": touch, "description": "x"}})
        case "kimi":
            provider = f'[providers.sim]\ntype = "openai"\nbase_url = "{v1}"\napi_key = "x"\n'
            model = '[models."sim/one"]\nprovider = "sim"\nmodel = "one"\nmax_context_size = 256000\n'
            files = {"config.toml": f'default_model = "sim/one"\ntelemetry = false\n{provider}{model}'}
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
            told = {"security": {"auth": {"selectedType": "openai"}}, "model": {"name": "one"},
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

    def turn(self, text):
        """What the model was sent for it."""
        before = len(self.provider.asked)
        turn = self.host.call("prompt", text=text)["turn"]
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


def tried(name, args):
    path = search(args.path)
    with Box(*args.path) as box:
        provider = Provider()
        agent = bound(name, provider.url, box, lambda program: shutil.which(program, path=path))
        if not agent.command[0]:
            return ["not installed"]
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
    parser.add_argument("agents", nargs="*", metavar="AGENT", help=f"of {', '.join(NAMES)}")
    args = parser.parse_args()
    args.cadenza, args.path = args.cadenza.resolve(), [folder.resolve() for folder in args.path]

    def told(name):
        try:
            return tried(name, args)
        except (EOFError, RuntimeError, KeyError) as error:
            return [f"did not work: {error!r}"]

    names = args.agents or NAMES
    with ThreadPoolExecutor(max_workers=len(names)) as together:
        for name, said in zip(names, together.map(told, names)):
            print(f"\n{name}: " + "\n  ".join(said), flush=True)


if __name__ == "__main__":
    main()
