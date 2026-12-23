"""A small ACP agent that writes down what it is sent, to compare clients with.

    agent.py LOG

It does what the prompt names: `once` and `for-good` ask whether a tool may run, and offer to refuse
it this time, or only for good; `long` works for half a minute; anything else is answered. A session
that is opened again is in the first mode, whichever it was left in, and it does not say so.
"""

import json
import os
import sys
import threading
import time

FOR_GOOD = {"optionId": "never", "name": "Never", "kind": "reject_always"}
REFUSALS = {"once": [FOR_GOOD, {"optionId": "no", "name": "No", "kind": "reject_once"}], "for-good": [FOR_GOOD]}
MODES = [{"id": "careful", "name": "Careful"}, {"id": "plan", "name": "Plan"}, {"id": "free", "name": "Free"}]
MODELS = [{"value": "small", "name": "Small"}, {"value": "large", "name": "Large"}]


class Agent:
    def __init__(self, log):
        self.log = open(log, "a", encoding="utf-8")
        self.stopped = threading.Event()
        self.prompt = None
        self.model = "small"

    def note(self, **what):
        self.log.write(json.dumps({"at": time.time(), "pid": os.getpid(), **what}) + "\n")
        self.log.flush()

    def write(self, **message):
        print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)

    def say(self, session, text):
        content = {"type": "text", "text": text}
        update = {"sessionUpdate": "agent_message_chunk", "content": content}
        self.write(method="session/update", params={"sessionId": session, "update": update})

    def setup(self):
        model = {"id": "model", "name": "Model", "category": "model", "type": "select"}
        return {
            "modes": {"currentModeId": "free", "availableModes": MODES},
            "configOptions": [{**model, "currentValue": self.model, "options": MODELS}],
        }

    def end(self, reason):
        prompt, self.prompt = self.prompt, None
        self.write(id=prompt, result={"stopReason": reason})

    def work(self, session):
        for step in range(300):
            if self.stopped.wait(0.1):
                return self.end("cancelled")
            self.say(session, f"{step} ")
        self.end("end_turn")

    def hear(self, message):
        method, params, call = message.get("method"), message.get("params") or {}, message.get("id")
        self.note(method=method, params=params, result=message.get("result"))
        session = params.get("sessionId", "one")
        if method == "initialize":
            can = {"loadSession": True, "sessionCapabilities": {"list": {}, "resume": {}, "close": {}}}
            about = {"name": "probe", "version": "1"}
            self.write(id=call, result={"protocolVersion": 1, "agentCapabilities": can, "agentInfo": about, "authMethods": []})
        elif method == "session/new":
            self.write(id=call, result={"sessionId": "one", **self.setup()})
        elif method in ("session/load", "session/resume"):
            self.write(id=call, result=self.setup())
        elif method == "session/list":
            self.write(id=call, result={"sessions": []})
        elif method == "session/set_config_option":
            if params["value"] not in [model["value"] for model in MODELS]:
                return self.write(id=call, error={"code": -32602, "message": "No such model"})
            self.model = params["value"]
            self.write(id=call, result={"configOptions": self.setup()["configOptions"]})
        elif method == "session/prompt":
            self.prompt, self.stopped = call, threading.Event()
            text = " ".join(part.get("text", "") for part in params["prompt"])
            asked = next((name for name in ("for-good", "once") if f"PROBE {name}" in text), None)
            if asked:
                tool = {"toolCallId": "t1", "title": "touch file", "kind": "execute", "rawInput": {"command": "touch file"}}
                update = {"sessionUpdate": "tool_call", "status": "pending", **tool}
                self.write(method="session/update", params={"sessionId": session, "update": update})
                options = [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}, *REFUSALS[asked]]
                params = {"sessionId": session, "toolCall": tool, "options": options}
                self.write(id="ask", method="session/request_permission", params=params)
            elif "PROBE long" in text:
                threading.Thread(target=self.work, args=(session,), daemon=True).start()
            else:
                self.say(session, "Done.")
                self.end("end_turn")
        elif method == "session/cancel":
            self.stopped.set()
        elif call == "ask" and self.prompt is not None:
            outcome = (message.get("result") or {}).get("outcome", {})
            self.say(session, f"Told {outcome.get('optionId', outcome.get('outcome'))}.")
            self.end("cancelled" if outcome.get("outcome") == "cancelled" else "end_turn")
        elif method and call is not None:
            self.write(id=call, result={})


def main():
    agent = Agent(sys.argv[1])
    agent.note(method="started", args=sys.argv[2:])
    for line in sys.stdin:
        agent.hear(json.loads(line))
    agent.note(method="gone")


if __name__ == "__main__":
    main()
