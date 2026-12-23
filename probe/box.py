"""A place of its own for a program that is tried: a new home, nothing of the person's, and no
network but this machine. On macOS the system holds it to that. Elsewhere only the environment does.
"""

import json
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

HOME = Path.home()
PRIVATE = [".agents", ".antigravity-ide", ".claude", ".claude.json", ".codex", ".config", ".gemini", ".grok", ".kimi", ".kimi-code",
           ".qwen", ".vibe", "Library/Application Support", "Library/Keychains"]
# Programs that are installed inside of those.
PROGRAMS = [".grok/bin", ".grok/downloads", "Library/Application Support/uv"]


def under(folders):
    return " ".join(f'(subpath "{HOME / folder}")' for folder in folders)


RULES = f"""(version 1)
(allow default)
(deny network-outbound (remote ip "*:*"))
(allow network-outbound (remote ip "localhost:*") (remote unix-socket))
(deny file-write* (subpath "{HOME}"))
(deny file-read* {under(PRIVATE)})
(allow file-read* {under(PROGRAMS)})
(deny mach-lookup (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd.xpc")
  (global-name "com.apple.securityd") (global-name "com.apple.coreservices.launchservicesd") (global-name "com.apple.lsd.open"))
(deny process-exec (literal "/usr/bin/open") (literal "/usr/bin/osascript"))
"""


class Rpc:
    """Another program's side of a channel of JSON-RPC, a message a line."""

    def __init__(self, process, answer=lambda message: None):
        self.process, self.answer = process, answer
        self.calls = 0
        self.told = []

    def write(self, **message):
        self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
        self.process.stdin.flush()

    def send(self, method, **params):
        self.calls += 1
        self.write(id=self.calls, method=method, params=params)
        return self.calls

    def until(self, wanted):
        for line in self.process.stdout:
            message = json.loads(line)
            self.told.append(message)
            self.answer(message)
            if wanted(message):
                return message
        raise EOFError("it is gone")

    def call(self, method, **params):
        call = self.send(method, **params)
        message = self.until(lambda message: message.get("id") == call and "method" not in message)
        return message.get("result", message.get("error"))


class Box:
    """`home` and `work` are new. What is started in it is stopped with it, or after `limit` seconds,
    by its number."""

    def __init__(self, *programs, limit=120):
        self.limit = limit
        self.kept = tempfile.TemporaryDirectory(prefix="probe-", ignore_cleanup_errors=True)
        self.root = Path(self.kept.name).resolve()
        self.home, self.work, self.temp = self.root / "home", self.root / "work", self.root / "tmp"
        for folder in (self.home, self.work, self.temp):
            folder.mkdir()
        # Node and Python are where the person has them, and nothing else is.
        common = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"]
        paths = [*programs, Path(sys.executable).parent, *common]
        self.env = {
            "HOME": str(self.home),
            "TMPDIR": str(self.temp),
            "PATH": ":".join(map(str, paths)),
            "LANG": "en_US.UTF-8",
            "USER": "probe",
            "NO_COLOR": "1",
        }
        self.started = []

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.stop()
        self.kept.cleanup()

    def stop(self):
        for process in self.started:
            if process.poll() is None:
                process.kill()
                process.wait()

    def start(self, *command, **options):
        held = ["/usr/bin/sandbox-exec", "-p", RULES] if sys.platform == "darwin" else []
        given = {"stdin": subprocess.PIPE, "stdout": subprocess.PIPE, "stderr": subprocess.DEVNULL, "encoding": "utf-8", **options}
        process = subprocess.Popen([*held, *map(str, command)], cwd=self.work, env=self.env, **given)
        self.started.append(process)
        watch = threading.Timer(self.limit, process.kill)
        watch.daemon = True
        watch.start()
        return process

    def run(self, *command, text=None, limit=60):
        """Gives what it wrote and how it ended."""
        process = self.start(*command, stderr=subprocess.PIPE)
        said, wrong = process.communicate(text, timeout=limit)
        return said, wrong, process.returncode

    def files(self):
        """What there is in the home, in the project and among the temporary files, by its path."""
        files = [file for top in (self.home, self.work, self.temp) for file in top.rglob("*") if file.is_file()]
        return sorted(str(file.relative_to(self.root)) for file in files)
