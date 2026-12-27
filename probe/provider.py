"""A provider of models on this machine, in the four forms that agents speak. It has no model: it does
what the last thing said asks for. `TOOL name` calls that tool of the server `host` once, `CALL` and
an object with `name` and `input` calls just that, offered or not, and `PLAIN` is answered.

What it was sent is kept in `asked`, so that one can see what a model would have been told. It has a page to
read too, at `/page`.
"""

import json
import re
import ssl
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from uuid import uuid4

PAGE = "https://example.test/page"
REPLY = "Done."
FORMS = {"/messages": "anthropic", "/responses": "responses", "/chat/completions": "chat"}
MARK = r"\bTOOL (\w+)|\bCALL (\{.*?\}\})|\bPLAIN\b|\bSEARCH-CHILD\b"
ANSWERED = ('"tool_result"', '"function_call_output"', '"custom_tool_call_output"', '"functionResponse"', '"role": "tool"')


def texts(value):
    """All that is said in a message, whatever its form."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        return [text for item in value for text in texts(item)]
    if isinstance(value, dict):
        return [text for key in ("text", "content", "parts") if key in value for text in texts(value[key])]
    return []


def offered(asked):
    """The tools the model is offered, by name, each with the space it is in."""
    lists = [asked.get("tools") or []]
    lists += [item["tools"] for item in asked.get("input") or [] if isinstance(item, dict) and item.get("tools")]
    names = {}
    for tool in (tool for tools in lists for tool in tools):
        for one in tool.get("functionDeclarations") or [tool]:
            name = one.get("name") or one.get("function", {}).get("name")
            if tool.get("type") == "namespace":
                names.update({inner["name"]: name for inner in tool["tools"]})
            elif name:
                names[name] = None
    return names


def messages(asked):
    """The conversation in a model request, including a prompt sent as a single string."""
    said = asked.get("messages") or asked.get("contents") or asked.get("input") or []
    return said if isinstance(said, list) else [{"role": "user", "content": said}]


def wanted(asked):
    """The call to answer with, as the name of a tool, its input and its space. None for words."""
    said = messages(asked)
    marks = [(at, re.findall(MARK, " ".join(texts(message)))) for at, message in enumerate(said)
             if message.get("role") == "user" and not any(mark in json.dumps(message) for mark in ANSWERED)]
    marks = [(at, found[-1]) for at, found in marks if found]
    if not marks:
        return None
    at, (name, call) = marks[-1]
    since = [json.dumps(message) for message in said[at + 1:]]
    answers = sum(any(mark in message for mark in ANSWERED) for message in since)
    looked = any('"name": "ToolSearch"' in message for message in since)
    names = offered(asked)
    if answers > looked or not names:
        return None
    if call:
        call = json.loads(call)
        return call["name"], call["input"], names.get(call["name"])
    if not name:
        if "SEARCH-CHILD" in " ".join(texts(said[at])):
            return "WebSearch", {"search_term": "child-topic", "explanation": "probe"}, None
        return None
    if direct := next((tool for tool in names if tool.endswith(name)), None):
        return direct, {}, names[direct]
    # Qwen has its model look for the tools of servers, but takes a call without that too.
    if "tool_search" in names:
        return f"mcp__host__{name}", {}, None
    # Some agents offer one tool to call the others with.
    for tool, given in {
        "ToolSearch": {"query": f"select:mcp__host__{name}"},
        "CallMcpTool": {"server": "host", "toolName": name, "arguments": {}},
        "call_mcp_tool": {"ServerName": "host", "ToolName": name, "Arguments": {}},
        "execute": {"code": f"return await tools.host.{name}({{}})"},
        "exec": {"code": f"text(JSON.stringify(await tools.mcp__host__{name}({{}})))"},
        "run_typescript": {"code": f"async function main() {{ console.log(JSON.stringify(await tools.mcp_host.{name}({{}}))); }}"},
    }.items():
        if tool in names:
            return (f"mcp__host__{name}", {}, None) if tool == "ToolSearch" and looked else (tool, given, None)
    return None


def fresh():
    """An id that no other answer has: agents join the ones that share it."""
    return uuid4().hex


def anthropic(asked, call):
    usage = {"input_tokens": 10, "output_tokens": 1}
    message = {"id": fresh(), "type": "message", "role": "assistant", "model": asked.get("model"), "content": [], "stop_reason": None}
    yield {"type": "message_start", "message": {**message, "usage": usage}}
    if call:
        block = {"type": "tool_use", "id": "", "name": call[0], "input": {}}
        delta = {"type": "input_json_delta", "partial_json": json.dumps(call[1])}
    else:
        block, delta = {"type": "text", "text": ""}, {"type": "text_delta", "text": REPLY}
    yield {"type": "content_block_start", "index": 0, "content_block": block}
    yield {"type": "content_block_delta", "index": 0, "delta": delta}
    yield {"type": "content_block_stop", "index": 0}
    yield {"type": "message_delta", "delta": {"stop_reason": "tool_use" if call else "end_turn"}, "usage": {"output_tokens": 5}}
    yield {"type": "message_stop"}


def responses(asked, call):
    response, said = fresh(), fresh()
    yield {"type": "response.created", "response": {"id": response}}
    # Qwen delegates searches to a separate endpoint. Codex lets its provider open a page as a search action.
    search = isinstance(asked.get("input"), str) and "SEARCH-QUERY" in asked["input"]
    page = any("OPEN-PAGE" in text for text in texts(asked.get("input")))
    output = []
    if search or (page and any(t.get("type") == "web_search" for t in asked.get("tools", []))):
        sources = [{"type": "url", "url": PAGE, "title": "Sample page"}]
        action = {"type": "search", "query": "SEARCH-QUERY", "sources": sources} if search else {
            "type": "open_page", "url": PAGE,
        }
        web = {"type": "web_search_call", "id": fresh(), "status": "completed", "action": action}
        yield {"type": "response.output_item.added", "output_index": 0, "item": {**web, "status": "in_progress"}}
        yield {"type": "response.output_item.done", "output_index": 0, "item": web}
        output.append(web)
    if call:
        item = {"type": "function_call", "id": said, "call_id": "", "name": call[0], "arguments": json.dumps(call[1])}
        # Codex takes code as it is, and not as the argument of a function.
        if call[0] == "exec":
            item = {"type": "custom_tool_call", "id": said, "call_id": "", "name": call[0], "input": call[1]["code"]}
        item |= {"namespace": call[2]} if call[2] else {}
    else:
        text = "SEARCH-WORDS" if search else REPLY
        item = {"type": "message", "id": said, "role": "assistant", "content": [{"type": "output_text", "text": text}]}
        yield {"type": "response.output_item.added", "output_index": len(output), "item": {**item, "content": []}}
        yield {"type": "response.output_text.delta", "item_id": said, "output_index": len(output),
               "content_index": 0, "delta": text}
    yield {"type": "response.output_item.done", "output_index": len(output), "item": item}
    details = {"input_tokens_details": None, "output_tokens_details": None}
    usage = {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15, **details}
    yield {"type": "response.completed", "response": {"id": response, "output": [*output, item], "usage": usage}}


def chat(asked, call):
    about = {"id": fresh(), "object": "chat.completion.chunk", "created": 1, "model": asked.get("model")}
    if call:
        function = {"name": call[0], "arguments": json.dumps(call[1])}
        delta = {"role": "assistant", "tool_calls": [{"index": 0, "id": "", "type": "function", "function": function}]}
    else:
        delta = {"role": "assistant", "content": REPLY}
    yield {**about, "choices": [{"index": 0, "delta": delta, "finish_reason": None}]}
    yield {**about, "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls" if call else "stop"}]}
    yield {**about, "choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}}
    yield "[DONE]"


def gemini(asked, call):
    part = {"functionCall": {"name": call[0], "args": call[1], "id": ""}} if call else {"text": REPLY}
    usage = {"promptTokenCount": 10, "candidatesTokenCount": 5, "totalTokenCount": 15}
    candidate = {"index": 0, "content": {"role": "model", "parts": [part]}, "finishReason": "STOP"}
    yield {"candidates": [candidate], "usageMetadata": usage, "modelVersion": "simulated", "responseId": fresh()}


class Provider(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, tls=None):
        super().__init__(("127.0.0.1", 0), Request)
        if tls:
            self.socket = tls.wrap_socket(self.socket, server_side=True)
        self.models = [{"id": "one", "object": "model"}]
        self.asked = []
        # Each time that the page at `/page` was read.
        self.read = []
        scheme = "https" if tls else "http"
        self.url = f"{scheme}://127.0.0.1:{self.server_address[1]}"
        threading.Thread(target=self.serve_forever, daemon=True).start()

    @classmethod
    def search(cls, box):
        """Qwen accepts a search endpoint only over HTTPS. Only its test process trusts this certificate."""
        cert, key = box.root / "cert.pem", box.root / "key.pem"
        config = box.root / "openssl.cnf"
        config.write_text("[req]\ndistinguished_name=dn\nx509_extensions=ext\n[dn]\n"
                          "[ext]\nsubjectAltName=IP:127.0.0.1\n")
        _, _, status = box.run("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                               "-keyout", key, "-out", cert, "-subj", "/CN=127.0.0.1", "-config", config)
        if status:
            raise RuntimeError("openssl could not make the certificate for the local search service")
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        tls.load_cert_chain(cert, key)
        return cls(tls), str(cert)

    def __exit__(self, *args):
        self.shutdown()
        super().__exit__(*args)

    def handle_error(self, *_):
        """An agent that stops in the middle of an answer is no error here."""


class Request(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def answer(self, body, kind="application/json"):
        body = body.encode()
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.startswith("/page"):
            self.server.read.append(self.path)
            return self.answer("<html><body>PAGE-WORDS</body></html>", "text/html")
        self.answer(json.dumps({"object": "list", "data": self.server.models, "models": []}))

    def do_HEAD(self):
        self.answer("")

    def body(self):
        if self.headers.get("transfer-encoding") != "chunked":
            return self.rfile.read(int(self.headers.get("content-length") or 0))
        whole = b""
        while size := int(self.rfile.readline().strip() or b"0", 16):
            whole += self.rfile.read(size)
            self.rfile.readline()
        self.rfile.readline()
        return whole

    def do_POST(self):
        path = self.path.split("?")[0]
        body = self.body()
        if path == "/fetch":
            self.server.read.append(json.loads(body)["url"])
            return self.answer("PAGE-WORDS", "text/markdown")
        form = next((form for end, form in FORMS.items() if path.endswith(end)), "gemini" if "enerateContent" in path else None)
        if not form or "count" in path:
            return self.answer(json.dumps({"input_tokens": 10, "totalTokens": 10}))
        asked = json.loads(body)
        self.server.asked.append(asked)
        number = len(self.server.asked)
        lines = []
        for event in globals()[form](asked, wanted(asked)):
            # Each call has a number of its own.
            text = event if isinstance(event, str) else json.dumps(event).replace('"id": ""', f'"id": "call_{number}"')
            text = text.replace('"call_id": ""', f'"call_id": "call_{number}"')
            name = f"event: {event['type']}\n" if form in ("anthropic", "responses") else ""
            lines.append(f"{name}data: {text}\n\n")
        self.answer("".join(lines), "text/event-stream")
