from __future__ import annotations

import ast
import json
import os
import re
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

import ba_dashboard  # noqa: E402
from tests import es3_fixture  # noqa: E402
from ba_save import Names, load_save  # noqa: E402


def read(name: str) -> str:
    with open(os.path.join(ROOT, name), encoding="utf-8") as fh:
        return fh.read()


def between(text: str, start: str, end: str, what: str) -> str:
    count = text.count(start)
    if count != 1:
        raise AssertionError(f"{what}: anchor {start!r} is there {count} times, expected once")
    at = text.index(start)
    stop = text.find(end, at + len(start))
    if stop < 0:
        raise AssertionError(f"{what}: end anchor {end!r} not found after {start!r}")
    return text[at:stop]


ARCH = read("docs/architecture.md")
DASHBOARD = read("ba_dashboard.py")
ALERTS = read("ba_alerts.py")
PAGE = read("template/board.html")
BOARD_PARTS = {name: read("template/" + name)
               for name in sorted(os.listdir(os.path.join(ROOT, "template")))
               if name.startswith("board") and name.endswith(".js")}
BOARD = "\n".join(BOARD_PARTS.values())
TOKEN = re.compile(r"__[A-Z_]+__")
LOADER = os.path.join(HERE, "_board.cjs")


def diff_message(what: str, doc: set, code: set, doc_side: str = "in the doc",
                 code_side: str = "in the code") -> str:
    lines = [what]
    if code - doc:
        lines.append(f"  {code_side} but not {doc_side}: {', '.join(sorted(code - doc))}")
    if doc - code:
        lines.append(f"  {doc_side} but not {code_side}: {', '.join(sorted(doc - code))}")
    return "\n".join(lines)


class PayloadTableTests(unittest.TestCase):
    @staticmethod
    def doc_keys() -> set:
        table = between(ARCH, "## The payload contract", "\n## ", "payload contract section")
        return set(re.findall(r"^\| `(\w+)` \|", table, re.M))

    @staticmethod
    def payload_keys() -> set:
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "registry.hsg")
            es3_fixture.write_link_save(path)
            return set(ba_dashboard.extract(load_save(path), Names({}), None)) | ba_dashboard.OPTIONAL_KEYS

    def test_the_payload_table_has_a_row_for_every_key_extract_returns(self):
        doc, code = self.doc_keys(), self.payload_keys()
        self.assertTrue(doc, "no rows read out of the payload table")
        self.assertEqual(doc, code, diff_message(
            "docs/architecture.md, The payload contract, does not match extract()'s keys:", doc, code))


class BuildTokenTests(unittest.TestCase):
    @staticmethod
    def doc_tokens() -> set:
        sentence = between(ARCH, "`build_web.py` has a second, private set of tokens",
                           "Those are substituted", "private token list")
        return set(TOKEN.findall(sentence))

    @staticmethod
    def code_tokens() -> set:
        return set(TOKEN.findall(read("build_web.py"))) - set(TOKEN.findall(PAGE + BOARD))

    def test_the_private_token_list_matches_build_web(self):
        doc, code = self.doc_tokens(), self.code_tokens()
        self.assertTrue(doc, "no tokens read out of the private token list")
        self.assertEqual(doc, code, diff_message(
            "docs/architecture.md's private build_web.py tokens do not match build_web.py:", doc, code))


def _produced_groups() -> set:
    dashboard, alerts = ast.parse(DASHBOARD), ast.parse(ALERTS)
    groups, unresolved = set(), []
    amenity = set()
    for node in ast.walk(dashboard):
        if isinstance(node, ast.Assign) and any(
                isinstance(t, ast.Name) and t.id == "AMENITY_DEMANDS" for t in node.targets):
            amenity = {v.elts[0].value for v in node.value.values}
    functions = [(fn, tree is alerts) for tree in (dashboard, alerts) for fn in ast.walk(tree)]
    for fn, in_alerts in functions:
        if not isinstance(fn, ast.FunctionDef) or fn.name == "note":
            continue
        own = list(_own_nodes(fn))
        loops = [n for n in own if isinstance(n, ast.For)]
        for call in own:
            if not (isinstance(call, ast.Call) and isinstance(call.func, ast.Name)):
                continue
            if call.func.id == "_finding" or (call.func.id == "note" and in_alerts):
                arg = call.args[2] if len(call.args) > 2 else next(
                    (k.value for k in call.keywords if k.arg == "group"), None)
                if isinstance(arg, ast.Constant):
                    groups.add(arg.value)
                elif isinstance(arg, ast.Name) and _from_loop(arg.id, loops, groups):
                    pass
                elif isinstance(arg, ast.Name) and _amenity_unpack(arg.id, own):
                    groups |= amenity
                else:
                    unresolved.append(f"{fn.name}: {ast.unparse(call)[:80]}")
    if unresolved:
        raise AssertionError("finding groups this test cannot read:\n  " + "\n  ".join(unresolved))
    return groups


def _from_loop(name: str, loops: list, groups: set) -> bool:
    for loop in loops:
        if not (isinstance(loop.target, ast.Tuple) and isinstance(loop.iter, (ast.Tuple, ast.List))):
            continue
        names = [t.id if isinstance(t, ast.Name) else None for t in loop.target.elts]
        if name in names:
            i = names.index(name)
            groups |= {row.elts[i].value for row in loop.iter.elts}
            return True
    return False


def _own_nodes(fn: ast.FunctionDef):
    stack = list(fn.body)
    while stack:
        node = stack.pop()
        yield node
        if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.Lambda)):
            stack.extend(ast.iter_child_nodes(node))


def _amenity_unpack(name: str, nodes: list) -> bool:
    return any(isinstance(n, ast.Assign) and isinstance(n.value, ast.Subscript)
               and isinstance(n.value.value, ast.Name) and n.value.value.id == "AMENITY_DEMANDS"
               and any(isinstance(t, ast.Tuple) and any(isinstance(e, ast.Name) and e.id == name
                                                          for e in t.elts) for t in n.targets)
               for n in nodes)


class FindingGroupTests(unittest.TestCase):
    @staticmethod
    def board_kinds() -> set:
        script = ("const vm = require('node:vm');\n"
                  "const board = require(" + json.dumps(str(LOADER)) + ").loadBoard();\n"
                  "console.log(JSON.stringify(vm.runInContext('ALERT_GROUPS.map(g => g.id)', board)));")
        out = subprocess.run(["node", "-e", script], check=True, text=True, capture_output=True)
        return set(json.loads(out.stdout))

    def test_every_alert_group_is_a_group_the_findings_emit(self):
        board, python = self.board_kinds(), _produced_groups()
        self.assertTrue(board, "no ids read out of ALERT_GROUPS")
        self.assertEqual(board, python, diff_message(
            "ALERT_GROUPS does not match the finding groups Python emits:", board, python,
            doc_side="on the board (ALERT_GROUPS)", code_side="emitted by Python (note()/_finding())"))
