#!/usr/bin/env python3
"""Another program that drives a Cadenza session. It has an agent do one thing after another, and
prints what was applied of its policy, what the agent said, and how each turn ended.

    host.py claude "What is this project?"
    host.py --beside claude "What is this project?"

The first runs without a terminal. In the second Cadenza has this terminal, and whoever sits at it
can take part. What is said between the two programs is the same in both.
"""

import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading


class Failure(Exception):
    """A call that came to nothing. `reason` is a word for the program, and the rest is for people."""

    def __init__(self, error):
        super().__init__(error["message"])
        self.reason = error["data"]["reason"]


class Session:
    def __init__(self, program, beside, answer):
        self.answer = answer
        self.calls = 0
        self.told = []
        self.writing = threading.Lock()
        if beside:
            # Only this person can reach the folder, so nobody else can take Cadenza's place.
            with tempfile.TemporaryDirectory() as folder, socket.socket(socket.AF_UNIX) as way:
                path = os.path.join(folder, "host")
                way.bind(path)
                way.listen(1)
                way.settimeout(10)
                self.process = subprocess.Popen([program, "--host", path])
                self.way, _ = way.accept()
            self.input = self.way.makefile("w", encoding="utf-8")
            self.output = self.way.makefile("r", encoding="utf-8")
        else:
            pipes = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE, "encoding": "utf-8"}
            self.process = subprocess.Popen([program, "--headless"], **pipes)
            self.input, self.output = self.process.stdin, self.process.stdout

    def send(self, method, **params):
        with self.writing:
            self.calls += 1
            call = {"jsonrpc": "2.0", "id": self.calls, "method": method, "params": params}
            self.input.write(json.dumps(call) + "\n")
            self.input.flush()
            return call["id"]

    def read(self):
        """The next message. A request is answered right away: one can come before `start` is."""
        line = self.output.readline()
        if not line:
            raise EOFError("Cadenza is gone")
        message = json.loads(line)
        if message.get("method") == "request" and message["params"]["to"] == "host":
            request = message["params"]
            self.send("answer", request=request["request"], **self.answer(request))
        return message

    def call(self, method, **params):
        """Gives the result. What is told until it comes is kept for later."""
        call = self.send(method, **params)
        while True:
            message = self.read()
            if "method" in message:
                self.told.append(message)
            elif message["id"] == call:
                if "error" in message:
                    raise Failure(message["error"])
                return message["result"]

    def turn(self, text, limit):
        """Has the agent do `text`, for `limit` seconds at most. Gives what it said, and the ending."""
        turn = self.call("prompt", text=text)["turn"]
        stop = threading.Timer(limit, self.send, ["cancel"])
        stop.start()
        said = ""
        while True:
            message = self.told.pop(0) if self.told else self.read()
            params = message.get("params", {})
            if params.get("turn") != turn:
                continue
            if message["method"] == "message" and params["by"] == "agent":
                said += params["text"]
            elif message["method"] == "turn" and params["state"] == "ended":
                stop.cancel()
                return said, params["ending"]


def answers(may_run, fill):
    """What to answer a request with. A real host decides by what it is asked."""

    def answer(request):
        if request["kind"] == "permission":
            effect = "allow_once" if may_run else "reject_once"
            options = [option["id"] for option in request["options"] if option.get("effect") == effect]
            return {"option": options[0]} if options else {}
        if request["kind"] == "form":
            names = {field["name"] for field in request["fields"]}
            return {"content": {name: value for name, value in fill.items() if name in names}}
        # Signing in is for the person to do, once, in Cadenza by itself.
        return {}

    return answer


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("agent", help="one that Cadenza knows, or a command with --command")
    parser.add_argument("prompts", nargs="+", metavar="prompt")
    parser.add_argument("--beside", action="store_true", help="beside a terminal")
    parser.add_argument("--command", action="store_true", help="start the agent by this command")
    parser.add_argument("--allow", action="store_true", help="allow what the agent asks for, each time")
    parser.add_argument("--fill", type=json.loads, default={}, metavar="JSON", help="what to fill forms in with")
    parser.add_argument("--limit", type=float, default=600, metavar="SECONDS", help="stop a turn that takes longer")
    parser.add_argument("--cadenza", default="cadenza-acp", help="the program itself")
    args = parser.parse_args()

    session = Session(args.cadenza, args.beside, answers(args.allow, args.fill))
    lines, finished = [], True
    try:
        begun = session.call(
            "start",
            protocol=1,
            agent={"command" if args.command else "name": args.agent},
            cwd=os.getcwd(),
            policy={
                "effort": {"value": "low", "need": "preferred"},
                "commands": {"allow": []},
                "requests": {"permissions": "host", "forms": "host"},
            },
        )
        # Nothing has reached the model yet. A host that is not content with this closes instead.
        lines += [f"{part['requirement']}: {part['source']}" for part in begun["applied"]]
        session.call("release")
        for prompt in args.prompts:
            said, ending = session.turn(prompt, args.limit)
            lines += [said, f"[{ending}]"]
            finished = finished and ending == "finished"
        session.call("close")
    except Failure as failure:
        lines += [f"{failure} ({failure.reason})", "[failed]"]
        finished = False
    # Until it ends, the terminal is Cadenza's.
    session.process.wait()
    print(*lines, sep="\n")
    return 0 if finished else 1


if __name__ == "__main__":
    sys.exit(main())
