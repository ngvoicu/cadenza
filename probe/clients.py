#!/usr/bin/env python3
"""Cadenza, acpx and Hydra side by side: the same agent, the same scenarios, what each one does.

    npm install --prefix DIR --ignore-scripts acpx@0.27.2 @hydra-acp/cli@0.1.234
    clients.py --cadenza target/release/cadenza-acp --packages DIR

The agent is agent.py, that writes down what it is sent. Every run has a home of its own and no
network. A scenario that a client has no way for says so: that is no failure of it.
"""

import argparse
import json
import os
import shutil
import socket
import statistics
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from agents import PROMPT, bound, plant, ran, reached
from box import Box, Rpc
from provider import Provider, offered

AGENT = Path(__file__).resolve().parent / "agent.py"
RUNTIME = """
const [library, python, agent, log] = process.argv.slice(1);
const { createAcpRuntime, createAgentRegistry, createFileSessionStore } = await import(library);
const runtime = createAcpRuntime({
  cwd: process.cwd(),
  sessionStore: createFileSessionStore({ stateDir: process.env.HOME + "/store" }),
  agentRegistry: createAgentRegistry({ overrides: { probe: [python, "-I", agent, log] } }),
  permissionMode: "deny-all",
  onPermissionRequest: async ({ raw }) =>
    ({ outcome: "selected", optionId: raw.options.find((option) => option.kind === "allow_once").optionId }),
});
const handle = await runtime.ensureSession({ sessionKey: "one", agent: "probe", mode: "oneshot" });
const turn = runtime.startTurn({ handle, requestId: "1", mode: "prompt", text: "PROBE once" });
for await (const event of turn.events) if (event.type === "text_delta") process.stdout.write(event.text);
console.log((await turn.result).stopReason);
await runtime.close({ handle, reason: "done" });
"""


class Trial:
    """One client in a box, with an agent that has a log."""

    def __init__(self, box, programs):
        self.box, self.programs = box, programs
        self.log = box.root / "log"
        self.agent = [sys.executable, "-I", str(AGENT), str(self.log)]

    def heard(self, method=None):
        """What the agent was sent, or only by one method."""
        lines = self.log.read_text().splitlines() if self.log.exists() else []
        notes = [json.loads(line) for line in lines]
        return [note for note in notes if method is None or note["method"] == method]

    def wait(self, method, limit=30):
        end = time.monotonic() + limit
        while time.monotonic() < end:
            if notes := self.heard(method):
                return notes[-1]
            time.sleep(0.002)
        raise TimeoutError(method)

    def answered(self):
        """What the last permission was answered with."""
        outcome = [note["result"]["outcome"] for note in self.heard() if note.get("result")][-1]
        if outcome["outcome"] != "selected":
            return outcome["outcome"]
        return {"yes": "allow_once", "no": "reject_once", "never": "reject_always"}[outcome["optionId"]]

    def prompts(self):
        return len(self.heard("session/prompt"))

    def before_the_last_prompt(self):
        """The mode the last process of the agent was in when it was prompted."""
        last = self.heard("started")[-1]["pid"]
        modes = [note["params"]["modeId"] for note in self.heard("session/set_mode") if note["pid"] == last]
        return modes[-1] if modes else "free"

    def bind_claude(self):
        """Has Claude Code as the agent, with a provider on this machine. Gives the provider, and what
        has the model call for a command."""
        provider = Provider()
        agent = bound("claude", provider.url, self.box, shutil.which)
        plant(self.box, "claude", agent)
        self.box.env |= agent.env
        self.agent = agent.command
        return provider, f"CALL {json.dumps(agent.shell)}"

    def stop(self):
        """Ends what it left behind on purpose."""


class Cadenza(Trial):
    name = "Cadenza"

    def host(self, answer=None):
        host = Rpc(self.box.start(self.programs.cadenza, "--headless"))

        def respond(message):
            asked = message.get("params", {})
            if message.get("method") == "request" and asked["to"] == "host" and answer:
                option = next(option["id"] for option in asked["options"] if option["effect"] == answer)
                host.send("answer", request=asked["request"], option=option)

        host.answer = respond
        return host

    def begin(self, host, policy=None, **more):
        agent = {"command": self.agent[0], "args": self.agent[1:]}
        policy = policy or {"requests": {"permissions": "host"}}
        return host.call("start", protocol=1, agent=agent, cwd=str(self.box.work), policy=policy, **more)

    def turn(self, host, text):
        turn = host.call("prompt", text=text)["turn"]
        ended = lambda message: message.get("method") == "turn" and message["params"].get("ending")
        return host.until(lambda message: ended(message) and message["params"]["turn"] == turn)["params"]["ending"]

    def whole(self, text, answer=None, **more):
        host = self.host(answer)
        begun = self.begin(host, **more)
        host.call("release", accept=[part["requirement"] for part in begun["applied"] if part["source"] == "given"])
        ending = self.turn(host, text)
        host.call("close")
        host.process.wait()
        return begun, ending

    def drive(self):
        return f"turn ended: {self.whole('PROBE hello')[1]}"

    def refuse(self, kind):
        self.whole(f"PROBE {kind}", policy={"requests": {"permissions": "refuse"}})
        return self.answered()

    def decide(self):
        self.whole("PROBE once", answer="allow_once")
        return self.answered()

    def model(self):
        answer = self.begin(self.host(), policy={"model": {"value": "huge"}})
        return f"prompts sent: {self.prompts()}, told: {answer['message']}"

    def mode(self):
        host = self.host()
        session = self.begin(host)["session"]
        host.call("set", setting="mode", value="plan")
        host.call("release")
        self.turn(host, "PROBE hello")
        host.call("close")
        host.process.wait()
        begun, _ = self.whole("PROBE hello", session={"id": session})
        found = next(setting["value"] for setting in begun["settings"] if setting.get("about") == "mode")
        unasked = f"not asked for: prompted in {self.before_the_last_prompt()}, told {found} before it"
        self.whole("PROBE hello", session={"id": session}, policy={"mode": {"value": "plan"}})
        return f"asked for: prompted in {self.before_the_last_prompt()}; {unasked}"

    def server(self):
        self.whole("PROBE hello", servers={"notes": {"command": "/bin/cat"}})
        return str([server["name"] for server in self.heard("session/new")[-1]["params"]["mcpServers"]])

    def policy(self):
        policy = {"system_prompt": {"mode": "override", "text": "Be brief"}, "tools": {"allow": {}}}
        answer = self.begin(self.host(), policy=policy)
        unmet = {part["requirement"]: part["detail"] for part in answer["data"]["unmet"]}
        return f"prompts sent: {self.prompts()}, told: {unmet}"

    def claude(self):
        provider, call = self.bind_claude()
        policy = {"system_prompt": {"mode": "override", "text": PROMPT}, "tools": {"allow": {}}, "inherit": {}}
        host = self.host()
        begun = host.call("start", protocol=1, agent={"name": "claude"}, cwd=str(self.box.work), policy=policy)
        if unmet := begun.get("data", {}).get("unmet"):
            return f"it does not start: {unmet[0]['detail']}"
        host.call("release")
        self.turn(host, call)
        told = {part["requirement"]: part["source"] for part in begun["applied"]}
        return f"{got(provider)}; a command {ran(self.box)}; told before it: {told}"

    def long(self):
        host = self.host()
        self.begin(host)
        host.call("release")
        host.send("prompt", text="PROBE long")
        return host.process


class Acpx(Trial):
    name = "acpx"

    def __init__(self, box, programs):
        super().__init__(box, programs)
        self.kept = False

    def acpx(self, *args):
        agent = " ".join(self.agent)
        return [self.programs.packages / "node_modules/.bin/acpx", "--ttl", "1", "--agent", agent, *args]

    def drive(self):
        said, _, code = self.box.run(*self.acpx("--format", "json", "exec", "PROBE hello"))
        ending = json.loads(said.splitlines()[-1])["result"]["stopReason"]
        return f"turn ended: {ending}, exit {code}"

    def refuse(self, kind):
        self.box.run(*self.acpx("--deny-all", "exec", f"PROBE {kind}"))
        return self.answered()

    def decide(self):
        library = self.programs.packages / "node_modules/acpx/dist/runtime.js"
        node = ["node", "--input-type=module", "-e", RUNTIME, library, sys.executable, AGENT, self.log]
        self.box.run(*node)
        return self.answered() + ", by its library"

    def model(self):
        _, wrong, code = self.box.run(*self.acpx("--model", "huge", "exec", "PROBE hello"))
        return f"prompts sent: {self.prompts()}, told: {wrong.strip()}, exit {code}"

    def mode(self):
        for args in (["sessions", "new"], ["set-mode", "plan"], ["PROBE hello"], ["PROBE hello"]):
            self.box.run(*self.acpx(*args))
            # Past the time for which it keeps the agent, so that the next one is new.
            time.sleep(3)
        return f"prompted in {self.before_the_last_prompt()}"

    def server(self):
        config = self.box.root / "servers.json"
        config.write_text(json.dumps({"mcpServers": [{"name": "notes", "type": "stdio", "command": "/bin/cat", "args": []}]}))
        self.box.run(*self.acpx("--mcp-config", str(config), "exec", "PROBE hello"))
        return str([server["name"] for server in self.heard("session/new")[-1]["params"]["mcpServers"]])

    def policy(self):
        said, wrong, code = self.box.run(*self.acpx("--system-prompt", "Be brief", "--allowed-tools", "", "exec", "PROBE hello"))
        sent = self.heard("session/new")[-1]["params"].get("_meta")
        return f"prompts sent: {self.prompts()}, given to the agent: {json.dumps(sent)}, told: {wrong.strip() or 'nothing'}, exit {code}"

    def claude(self):
        provider, call = self.bind_claude()
        strict = ["--system-prompt", PROMPT, "--allowed-tools", "", "--deny-all"]
        self.box.run(*self.acpx(*strict, "exec", call))
        begun = f"{got(provider)}; a command {ran(self.box)}"
        self.box.run(*self.acpx(*strict, "sessions", "new"))
        self.box.run(*self.acpx("set-mode", "default"))
        self.box.run(*self.acpx("--deny-all", call))
        return f"{begun}, and {ran(self.box)} in the mode in which Claude asks"

    def long(self, kept=False):
        """In a turn of its own, or in a session that a process of its own keeps."""
        if not kept:
            return self.box.start(*self.acpx("exec", "PROBE long"))
        self.box.run(*self.acpx("sessions", "new"))
        self.kept = True
        return self.box.start(*self.acpx("PROBE long"))

    def stop(self):
        if self.kept:
            self.box.run(*self.acpx("cancel"))


class Hydra(Trial):
    name = "Hydra"

    def __init__(self, box, programs):
        super().__init__(box, programs)
        with socket.create_server(("127.0.0.1", 0)) as free:
            port = free.getsockname()[1]
        own = box.home / ".hydra-acp"
        own.mkdir()
        agent = {"command": self.agent[0], "args": self.agent[1:]}
        daemon = {"host": "127.0.0.1", "port": port}
        (own / "config.json").write_text(json.dumps({"daemon": daemon, "defaultAgent": "probe", "agents": {"probe": agent}}))
        self.program = programs.packages / "node_modules/.bin/hydra-acp"

    def stop(self):
        self.box.run(self.program, "daemon", "stop")

    def editor(self, answer=None):
        """A program that speaks ACP to it, as an editor does."""
        editor = Rpc(self.box.start(self.program, "acp"))

        def respond(message):
            if message.get("method") == "session/request_permission" and answer:
                option = next(option["optionId"] for option in message["params"]["options"] if option["kind"] == answer)
                editor.write(id=message["id"], result={"outcome": {"outcome": "selected", "optionId": option}})

        editor.answer = respond
        editor.call("initialize", protocolVersion=1, clientCapabilities={}, clientInfo={"name": "probe", "version": "1"})
        return editor

    def open(self, editor, **more):
        return editor.call("session/new", cwd=str(self.box.work), mcpServers=[], **more)["sessionId"]

    def turn(self, editor, session, text):
        return editor.call("session/prompt", sessionId=session, prompt=[{"type": "text", "text": text}])["stopReason"]

    def drive(self):
        editor = self.editor()
        return f"turn ended: {self.turn(editor, self.open(editor), 'PROBE hello')}"

    def refuse(self, kind):
        self.box.run(self.program, "cat", text=f"PROBE {kind}\n")
        return self.answered() + ", by `cat`"

    def decide(self):
        editor = self.editor("allow_once")
        self.turn(editor, self.open(editor), "PROBE once")
        return self.answered()

    def model(self):
        _, wrong, code = self.box.run(self.program, "cat", "--model", "huge", text="PROBE hello\n")
        log = (self.box.home / ".hydra-acp/daemon.1.log").read_text().splitlines()
        noted = next((json.loads(line)["msg"] for line in log if "huge" in line), "nothing")
        told = "of it" if "huge" in wrong else "nothing of it"
        by_cat = f"`cat`: prompts sent: {self.prompts()}, told {told}, exit {code}, in its log: {noted}"
        editor = self.editor()
        refused = editor.call("session/set_config_option", sessionId=self.open(editor), configId="model", value="huge")
        return f"{by_cat}; an editor is told: {refused.get('message', 'that it is set')}"

    def mode(self):
        editor = self.editor()
        session = self.open(editor)
        editor.call("session/set_mode", sessionId=session, modeId="plan")
        self.turn(editor, session, "PROBE hello")
        self.box.run(self.program, "session", "kill", session)
        editor = self.editor()
        editor.call("session/load", sessionId=session, cwd=str(self.box.work), mcpServers=[])
        self.turn(editor, session, "PROBE hello")
        return f"prompted in {self.before_the_last_prompt()}, agents started: {len(self.heard('started'))}"

    def server(self):
        editor = self.editor()
        notes = {"name": "notes", "command": "/bin/cat", "args": [], "env": []}
        editor.call("session/new", cwd=str(self.box.work), mcpServers=[notes])
        return str([server["name"] for server in self.heard("session/new")[-1]["params"]["mcpServers"]])

    def policy(self):
        return "no option for either"

    claude = policy

    def long(self):
        editor = self.editor()
        session = self.open(editor)
        editor.send("session/prompt", sessionId=session, prompt=[{"type": "text", "text": "PROBE long"}])
        return editor.process


def got(provider):
    """What the model was sent."""
    tools = {tool for asked in provider.asked for tool in offered(asked)}
    return f"the model gets {reached(provider.asked)} and the tools {sorted(tools) or 'none'}"


def is_there(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def gone(pid, limit=10):
    """Waits for it to be gone, and it is an error if it is not."""
    end = time.monotonic() + limit
    while is_there(pid):
        if time.monotonic() > end:
            raise TimeoutError(f"the agent {pid} is still there")
        time.sleep(0.05)


def left(trial, end, **how):
    """What still runs three seconds after the end of whoever drove, or of the client itself."""
    process = trial.long(**how)
    agent = trial.wait("session/prompt")["pid"]
    time.sleep(0.5)
    end(process)
    time.sleep(3)
    client = "it runs on" if process.poll() is None else "it ended"
    return f"{client}, the agent {'works on' if is_there(agent) else 'is gone'}"


def abandon(process):
    """What a client sees when the program that drives it is gone: nobody at its input and output."""
    process.stdin.close()
    process.stdout.close()


def kill(process):
    process.kill()
    process.wait()


def processes():
    listed = subprocess.run(["ps", "-axo", "pid=,ppid=,rss="], capture_output=True, text=True, check=True).stdout
    return {int(pid): (int(parent), int(size)) for pid, parent, size in map(str.split, listed.splitlines())}


def weighed(trial):
    """The processes of the client while the agent works: those above it, and the one it was driven by."""
    process = trial.long()
    agent = trial.wait("session/prompt")["pid"]
    time.sleep(1)
    held = processes()
    above, at = {process.pid}, held[agent][0]
    while at > 1 and at != os.getpid():
        above.add(at)
        at = held[at][0]
    below = [pid for pid in held if held[pid][0] == process.pid and pid != agent]
    sizes = [held[pid][1] / 1024 for pid in above | set(below)]
    return len(sizes), sum(sizes)


def opened(trial, warm=False):
    """How long it takes from its start until the agent is asked for a session, in milliseconds.
    `warm` is for a client with a daemon: it is there already."""
    if warm:
        trial.box.run(trial.program, "daemon", "start")
    begun = time.time()
    trial.long()
    return (trial.wait("session/new")["at"] - begun) * 1000


SCENARIOS = {
    "one prompt": lambda trial: trial.drive(),
    "refused, reject_once there": lambda trial: trial.refuse("once"),
    "refused, only reject_always there": lambda trial: trial.refuse("for-good"),
    "the program allows it": lambda trial: trial.decide(),
    "a model there is not": lambda trial: trial.model(),
    "gone on with in another mode": lambda trial: trial.mode(),
    "a server for this session": lambda trial: trial.server(),
    "a prompt and tools it cannot have": lambda trial: trial.policy(),
    "a prompt of its own and no tools, Claude Code": lambda trial: trial.claude(),
}
ENDS = {"whoever drives it is gone in a turn": abandon, "it is killed in a turn": kill}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--cadenza", type=Path, required=True)
    parser.add_argument("--packages", type=Path, required=True, help="where acpx and Hydra are installed")
    parser.add_argument("--rounds", type=int, default=10, help="how often to measure")
    parser.add_argument("--only", default="", help="scenarios with this in their name")
    args = parser.parse_args()
    args.cadenza, args.packages = args.cadenza.resolve(), args.packages.resolve()

    def tried(client, scenario):
        with Box() as box:
            trial = client(box, args)
            try:
                return scenario(trial), [file for file in box.files() if file != "home/.hydra-acp/config.json"]
            finally:
                trial.stop()
                box.stop()
                for note in trial.heard("started"):
                    gone(note["pid"])

    clients = {client.name: client for client in (Cadenza, Acpx, Hydra)}
    trials = [(name, label, client, scenario) for name, scenario in SCENARIOS.items() for label, client in clients.items()]
    for name, end in ENDS.items():
        trials += [(name, label, client, lambda trial, end=end: left(trial, end)) for label, client in clients.items()]
        trials.append((name, "acpx, a kept session", Acpx, lambda trial, end=end: left(trial, end, kept=True)))
    trials = [trial for trial in trials if args.only in trial[0]]
    said = None
    with ThreadPoolExecutor(max_workers=8) as together:
        for (name, label, *_), (done, files) in zip(trials, together.map(lambda trial: tried(*trial[2:]), trials)):
            if name != said:
                print(f"\n{name}")
                said = name
            print(f"  {label}: {done}")
            if files and name in ("one prompt", "gone on with in another mode"):
                print(f"    files left: {files}")
    if args.only in "cost" and args.rounds:
        # One at a time, and in turn, so that none is measured while another works.
        warm = "Hydra, its daemon there"
        times, sizes = {label: [] for label in [*clients, warm]}, {label: [] for label in clients}
        for _ in range(args.rounds):
            for label, client in clients.items():
                times[label].append(tried(client, opened)[0])
                sizes[label].append(tried(client, weighed)[0])
            times[warm].append(tried(Hydra, lambda trial: opened(trial, warm=True))[0])
        print("\ncost, medians")
        for label, taken in times.items():
            print(f"  {label}: {statistics.median(taken):.0f} ms to a session ({min(taken):.0f} to {max(taken):.0f})")
        for label, weights in sizes.items():
            memory = statistics.median(size for _, size in weights)
            print(f"  {label}: {memory:.0f} MiB in {'/'.join(map(str, {many for many, _ in weights}))} processes")


if __name__ == "__main__":
    main()
