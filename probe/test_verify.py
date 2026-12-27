"""Regression tests for the exit status and the record read by Cadenza."""

import io
import json
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import agents
import verify


class VerifyTests(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.record = Path(self.folder.name) / "checked.json"
        self.build = {"agent": "codex", "name": "Codex", "version": "2.17.0", "way": "test"}
        self.record.write_text(json.dumps({"checked": [{**self.build, "met": [], "failed": {"tools": "old failure"}}]}))

    def check(self, *names):
        argv = ["verify.py", "--cadenza", "unused", "--record", str(self.record), *names]
        with patch.object(sys, "argv", argv), redirect_stdout(io.StringIO()) as output:
            status = verify.main()
        return status, output.getvalue()

    def checked(self):
        records = json.loads(self.record.read_text())["checked"]
        self.assertEqual(len(records), 1)
        return records[0]

    def test_only_a_rule_refusal_in_this_finished_turn_counts_for_grok(self):
        deny = {"type": "function_call_output", "output": "deny rule on web_search"}
        user = {"role": "user", "content": "call WebSearch"}
        cases = [
            ([user, deny], True, True),
            ([user, deny], False, False),
            ([deny, user], True, False),
            ([user], True, False),
        ]
        for messages, ended, expected in cases:
            with self.subTest(messages=messages, ended=ended):
                provider = SimpleNamespace(asked=[], read=[], url="local")

                def turn(prompt):
                    if '"WebSearch"' in prompt:
                        provider.asked.append({"input": messages})
                        return ended
                    if '"Task"' in prompt:
                        provider.asked.append({"tools": [{"type": "web_search_preview"}], "input": "child search"})
                    return True

                box = SimpleNamespace(work=self.record.parent)
                log = box.work / "tools"
                log.touch()
                session = SimpleNamespace(name="grok", provider=provider, log=log, tools={"WebSearch"},
                                          turn=turn, refused=set(), cut=set(), box=box)
                with patch("time.sleep"):
                    done = verify.Tried.does(session, {"name": "Shell", "input": {}})
                self.assertEqual("WebSearch" in session.refused, expected)
                self.assertIn("web_search", done, "a child still searched despite the rule")

    def test_only_named_agents_have_to_be_installed(self):
        with (
            patch.object(verify, "NAMES", ["codex"]),
            patch("shutil.which", return_value=None),
            patch.object(verify, "Provider"),
        ):
            optional, told = self.check()
            self.assertIn("not installed", told)
            self.assertEqual(optional, 0)
            named, told = self.check("codex")
            self.assertIn("not installed", told)
            self.assertNotEqual(named, 0)

    def test_looked_at_does_not_take_the_agent_name_for_a_tool(self):
        with (
            patch.object(verify, "NAMES", ["codex"]),
            patch("shutil.which", return_value=None),
            patch.object(verify, "Provider"),
        ):
            status, told = self.check("--looked-at", "FreshSearch", "codex")
        self.assertEqual(status, 1, told)
        self.assertIn("codex: not installed", told)
        self.assertEqual(self.checked()["failed"], {"tools": "old failure"})
        self.assertEqual(self.checked()["met"], [])

    def test_an_exception_before_any_result_fails_the_check(self):
        with patch.object(verify, "look", side_effect=EOFError("gone")):
            status, told = self.check("kimi")
        self.assertIn("EOFError", told)
        self.assertNotEqual(status, 0)

    def codex(self, change=None, *options):
        """Stand in for Codex at the session boundary. The verifier still checks each turn and writes the record."""
        record = {**self.build, "met": [], "failed": {"turn_off.web_search": "old failure"}}
        self.record.write_text(json.dumps({"checked": [record]}))

        def start(session, /, box, cadenza, provider, name, policy, **more):
            session.box, session.provider = box, provider
            # Vibe speaks before the first turn.
            session.host = SimpleNamespace(told=[{"method": "message", "params": {"by": "agent", "text": "Welcome"}}])
            session.number = 0
            session.log = box.root / "tools"
            session.log.write_text("")
            session.off = policy.get("turn_off", {})
            applied = [{"requirement": "turn_off." + part, "source": "profile"} for part in session.off]
            session.begun = {"agent": self.build.copy(), "session": "s", "fingerprint": "f", "applied": applied}

        def turn(session, text):
            tools = []
            if "web_search" not in session.off:
                tools.append({"type": "web_search"})
            if "subagents" not in session.off:
                tools.append({"name": "spawn_agent"})
            request = {"model": session.model, "input": text, "tools": tools}
            session.number += 1
            session.reply = ["Do", "ne."]
            ending = change and change(session, request)
            session.provider.asked.append(request)
            for chunk in session.reply:
                params = {"turn": session.number, "by": "agent", "text": chunk}
                session.host.told.append({"method": "message", "params": params})
            params = {"turn": session.number, "ending": ending or "finished"}
            session.host.told.append({"method": "turn", "params": params})

        with (
            patch("shutil.which", return_value="/unused"),
            patch.object(verify, "plant"),
            patch.object(verify, "Provider") as provider,
            patch.object(agents.Session, "__init__", start),
            patch.object(agents.Session, "turn", turn),
            patch.object(agents.Session, "close"),
            patch("time.sleep"),
        ):
            provider.return_value.__enter__.side_effect = lambda: SimpleNamespace(asked=[], read=[], url="local")
            return self.check(*options, "codex")

    def test_every_model_needs_its_own_reply_on_the_finished_plain_turn(self):
        for case in ("all turns fail", "only a title", "other model", "provider error", "wrong turn", "thought"):
            with self.subTest(case=case):
                def change(session, request):
                    if session.model == "one":
                        return
                    if case == "all turns fail":
                        return "failed"
                    if request["input"] != "PLAIN":
                        return
                    if case == "other model":
                        request["model"] = "one"
                    elif case == "provider error":
                        session.reply = ["Error 400"]
                    else:
                        session.reply = []
                        if case == "only a title":
                            request["instructions"] = "Generate a title"
                        elif case == "wrong turn":
                            params = {"turn": session.number - 1, "by": "agent", "text": "Done."}
                            session.host.told.append({"method": "message", "params": params})
                        elif case == "thought":
                            params = {"turn": session.number, "by": "thought", "text": "Done."}
                            session.host.told.append({"method": "message", "params": params})

                status, told = self.codex(change)
                self.assertEqual(status, 1, told)
                self.assertIn("Incomplete check", told)
                self.assertIn("no finished plain turn", told)
                self.assertIn("model gpt-6.3-astra", told)
                self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
                self.assertEqual(self.checked()["met"], [])

    def test_a_tool_timeout_leaves_the_result_uncertain_without_breaking_off(self):
        def change(session, request):
            if "web_search" in session.off and request["input"] == "OPEN-PAGE":
                return "cancelled"

        status, told = self.codex(change)
        self.assertEqual(status, 0, told)
        self.assertIn("turn_off.web_search: not certain", told)
        self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
        self.assertEqual(self.checked()["met"], ["turn_off.subagents"])

    def test_a_new_tool_on_either_model_holds_back_every_turn_off(self):
        for model in agents.MODELS["codex"]:
            with self.subTest(model=model):
                def change(session, request):
                    if session.model == model:
                        request["tools"].append({"name": "FreshSearch"})

                status, told = self.codex(change)
                self.assertEqual(status, 1, told)
                self.assertIn("FreshSearch", told)
                self.assertNotIn("Incomplete check", told)
                self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
                self.assertEqual(self.checked()["met"], [])
                status, told = self.codex(change, "--looked-at", "FreshSearch")
                self.assertEqual(status, 0, told)
                self.assertEqual(self.checked()["met"], ["turn_off.subagents", "turn_off.web_search"])

    def test_a_new_tool_does_not_hide_a_confirmed_failure(self):
        def change(session, request):
            if session.model == "one" and "subagents" in session.off:
                request["tools"].append({"name": "spawn_agent"})
            if session.model != "one":
                request["tools"].append({"name": "FreshSearch"})

        status, told = self.codex(change)
        self.assertEqual(status, 1, told)
        self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure",
                                                    "turn_off.subagents": "spawn_agent is still there"})
        self.assertEqual(self.checked()["met"], [])

    def test_a_new_tool_in_a_later_session_or_call_holds_back_every_turn_off(self):
        for when in ("only with a policy", "only during a call"):
            with self.subTest(when=when):
                def change(session, request):
                    if session.model == "one":
                        return
                    if when == "only with a policy":
                        appears = session.off and request["input"] == "PLAIN"
                    else:
                        appears = request["input"].startswith("CALL ")
                    if appears:
                        request["tools"].extend([{"name": "FreshSearch"}, {"name": "FreshFetch"}])

                status, told = self.codex(change)
                self.assertEqual(status, 1, told)
                self.assertIn("FreshFetch, FreshSearch", told)
                self.assertNotIn("Incomplete check", told)
                self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
                self.assertEqual(self.checked()["met"], [])
                status, told = self.codex(change, "--looked-at", "FreshSearch", "--looked-at", "FreshFetch")
                self.assertEqual(status, 0, told)
                self.assertEqual(self.checked()["met"], ["turn_off.subagents", "turn_off.web_search"])

    def test_a_tool_only_offered_to_another_model_does_not_count(self):
        def change(session, request):
            session.provider.asked.append({"model": "title", "input": "PLAIN", "tools": [{"name": "FreshTitle"}]})

        status, told = self.codex(change)
        self.assertEqual(status, 0, told)
        self.assertNotIn("FreshTitle", told)
        self.assertEqual(self.checked()["met"], ["turn_off.subagents", "turn_off.web_search"])

    def test_similar_names_do_not_make_new_tools_exempt_from_review(self):
        def change(session, request):
            request["tools"].extend([
                {"name": "mcp__other__more"}, {"name": "host_draw"},
                {"type": "namespace", "name": "mcp__other", "tools": [{"name": "more"}]},
                {"name": "search_more"}, {"name": "redraw"},
            ])

        status, told = self.codex(change)
        self.assertEqual(status, 1, told)
        self.assertIn("unreviewed tools: redraw, search_more.", told)
        self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
        self.assertEqual(self.checked()["met"], [])

    def test_a_different_build_in_another_model_or_session_breaks_off_the_check(self):
        for key in ("version", "name", "way"):
            for when in ("second model", "during first model"):
                with self.subTest(key=key, when=when):
                    def change(session, request):
                        changed = session.model != "one" if when == "second model" else "web_fetch" in session.off
                        if changed:
                            session.begun["agent"][key] = "changed"
                            if when == "during first model":
                                request["tools"].append({"type": "web_search"})

                    status, told = self.codex(change)
                    self.assertEqual(status, 1, told)
                    self.assertIn("Incomplete check", told)
                    self.assertIn("the agent changed during the check", told)
                    self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure"})
                    self.assertEqual(self.checked()["met"], [])

    def test_only_a_completed_page_action_on_the_requested_codex_model_counts(self):
        action = {"type": "openPage", "url": agents.PAGE}
        page = {"id": "p", "title": "Open page", "input": {"action": action}}
        cases = [
            ("one", "p", "finished", (True, ["Open page"])),
            ("one", "other", "finished", (True, [])),
            ("one", "p", "cancelled", (None, [])),
            ("title", "p", "finished", (None, [])),
        ]
        for model, completed, ending, expected in cases:
            with self.subTest(model=model, completed=completed, ending=ending):
                def turn(prompt):
                    provider.asked.append({"model": model, "input": prompt, "tools": [{"type": "web_search"}]})
                    host.told.append({"method": "tool", "params": page})
                    host.told.append({"method": "tool", "params": {"id": completed, "status": "completed"}})
                    host.told.append({"method": "turn", "params": {"ending": ending}})

                provider, host = SimpleNamespace(asked=[]), SimpleNamespace(told=[])
                session = SimpleNamespace(turn=turn, host=host, provider=provider)
                self.assertEqual(agents.codex_page(session, "one"), expected)

    def test_codex_search_alone_is_no_proof_that_pages_were_read(self):
        status, told = self.codex()
        self.assertEqual(status, 0, told)
        self.assertIn("turn_off.web_fetch: not certain", told)
        self.assertEqual(self.checked()["met"], ["turn_off.subagents", "turn_off.web_search"])

    def test_eof_on_the_second_codex_model_preserves_failures_and_grants_nothing(self):
        def change(session, request):
            if session.model != "one":
                if "subagents" in session.off:
                    raise EOFError("second model stopped")
                if "web_fetch" in session.off:
                    request["tools"].append({"type": "web_search"})

        status, told = self.codex(change)
        self.assertIn("second model stopped", told)
        self.assertNotEqual(status, 0)
        self.assertEqual(self.checked()["failed"], {"turn_off.web_search": "old failure",
                                                    "turn_off.web_fetch": "web_search is still there"})
        self.assertEqual(self.checked()["met"], [])

    def test_a_missing_grok_fails_the_run_but_codex_keeps_its_completed_check(self):
        def look(name, model, args, found):
            if name == "grok":
                return False
            found.build = self.build
            found.came_to("tools", set(), set())
            return True

        with patch.object(verify, "look", side_effect=look):
            status, told = self.check("codex", "grok")
        self.assertIn("grok: not installed", told)
        self.assertNotEqual(status, 0)
        self.assertEqual(self.checked()["failed"], {})
        self.assertEqual(self.checked()["met"], ["tools"])

    def test_a_confirmed_failure_or_a_new_tool_fails_a_finished_check(self):
        for wrong, new in [({"draw was refused"}, []), (set(), ["FreshTool"])]:
            with self.subTest(wrong=wrong, new=new):
                def look(name, model, args, found):
                    found.build = self.build
                    found.came_to("approve", wrong, set())
                    found.new = new
                    return True

                with patch.object(verify, "look", side_effect=look):
                    status, _ = self.check("codex")
                self.assertEqual(status, 1)

    def test_a_completed_uncertain_check_keeps_the_failure_and_exits_zero(self):
        def look(name, model, args, found):
            found.build = self.build
            found.came_to("tools", set(), {"a call did not end"})
            return True

        with patch.object(verify, "look", side_effect=look):
            status, _ = self.check("codex")
        self.assertEqual(status, 0)
        self.assertEqual(self.checked()["failed"], {"tools": "old failure"})

    def test_a_completed_retest_with_one_positive_model_can_clear_the_failure(self):
        def look(name, model, args, found):
            found.build = self.build
            found.came_to("tools", set(), set() if model == "one" else {"no tool offered"})
            return True

        with patch.object(verify, "look", side_effect=look):
            status, _ = self.check("codex")
        self.assertEqual(status, 0)
        self.assertEqual(self.checked()["failed"], {})
        self.assertEqual(self.checked()["met"], ["tools"])
