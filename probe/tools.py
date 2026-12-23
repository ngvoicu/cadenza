"""An MCP server with the tools it is given the names of: tools.py LOG SERVER TOOL…

It writes down when it is asked for its tools, and each call.
"""

import json
import sys

log, server, *names = sys.argv[1:]


def note(what):
    with open(log, "a", encoding="utf-8") as file:
        file.write(f"{server} {what}\n")


for line in sys.stdin:
    message = json.loads(line)
    match message.get("method"):
        case "initialize":
            version = message["params"]["protocolVersion"]
            result = {"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": server, "version": "1"}}
        case "tools/list":
            schema = {"type": "object", "properties": {}}
            result = {"tools": [{"name": name, "description": f"Does {name}", "inputSchema": schema} for name in names]}
            note("listed")
        case "tools/call":
            note(message["params"]["name"])
            result = {"content": [{"type": "text", "text": "Done"}]}
        case _:
            result = {}
    if "id" in message:
        print(json.dumps({"jsonrpc": "2.0", "id": message["id"], "result": result}), flush=True)
