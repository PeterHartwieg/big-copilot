"""Big Copilot's own text in other languages: the catalogue tool.

    python tools/i18n.py extract [--where]         the English catalogue, as JSON, to stdout
    python tools/i18n.py status [LANG] [--strict | --complete]  missing, stale, orphaned and mismatched keys
    python tools/i18n.py prune [LANG]              drop orphaned keys and their base and draft marks
    python tools/i18n.py ship [--check]            write web/i18n/<lang>.json (build_web.py calls ship())
    python tools/i18n.py accept LANG [KEY ...]     record the current English as what KEY was translated from
    python tools/i18n.py glossary LANG --out PATH  the game's own words for terms our English uses
    python tools/i18n.py draft-sheet LANG [--out PATH] [--review]  what a translator has to do, with context
    python tools/i18n.py import-draft LANG FILE --model M  take a machine draft in, marked unreviewed
    python tools/i18n.py reviewed LANG KEY ... | --all  a native speaker has checked KEY
    python tools/i18n.py fold [--branch REF --main REF]  take in an older branch's per-language base and draft files

The English is never kept in a file: it stays at the call site, beside its key
(docs/architecture.md, "UI text"), and `extract` reads it from there:

- scripts: tt("key", "English") and tt("key", {one: "...", other: "..."}) in the
  board script (template/board.js), the page's smaller scripts
  (template/board.html), the landing (build_web.py's BANNER) and web/*.js;
- markup: data-tt="key" around English, and data-tt-title, -aria-label,
  -placeholder and -tip beside the attribute they fill;
- Python: msg("key", "English", ...) in ba_dashboard.py and ba_alerts.py
  (the finding sentences);
- the Wiki guides' labels: `guideUi` in tools/wiki_sample.json, one key
  `wiki.ui.<name>` per entry, the one source whose keys are not literals at
  the call site (guide_ui_calls()).

A translation lives in i18n/<lang>.json (flat; plurals as key_one, key_other,
in the language's CLDR categories). i18n/base.json, one file for every
language, keeps the English each translation was made from, which is how a
changed English shows up as stale. It holds one line per key:

    "f.loss": {"en": "Lost {w:$}", "of": ["de", "es"], "was": {"fr": "Lost {w:$} yesterday"}, "ai": {"de": "gpt-6-sol"}}

`en` is an English translations were made from and `of` the languages made
from it, `was` the English of each language made from another one, and `ai`
the machine drafts nobody has reviewed yet, with the model that wrote each.
`en` is whichever English most languages were made from, so it is stored
once; a language named in neither `of` nor `was` has no English recorded for
the key. The commands read and write one language's share through load(),
drafted() and save().

The build ships i18n/<lang>.json minus orphans, placeholder mismatches and
stale keys (English changed, or none recorded) as web/i18n/<lang>.json.
Missing and stale translations never fail the build: the page falls back to
English per key. `status --strict` fails on what is never right: an orphan
(a key no source names any more, with its base and any draft mark) and a
mismatch. The test suite holds main to it (tests/test_i18n_status.py), so a
change that drops or renames a key runs `prune`, which deletes the orphans
from <lang>.json and base.json; git history keeps their text should a key
come back. `status --complete` fails on missing and stale keys too, for a
translation pull request.

A machine draft (`import-draft`) ships like any translation, and its `ai`
mark names the model that wrote it until a native speaker checks it
(`reviewed`, which also accepts it). `status` counts the drafts awaiting
review; they never fail it.

Before base.json each language had an i18n/<lang>.base.json and an
i18n/<lang>.ai.json. A branch from before the change runs `fold` when it
merges main, once the conflicts in <lang>.json are resolved: it reads those
files from the branch's commit, since the merge may have deleted them
(fold()). While one is left in the work tree, load()
and drafted() refuse to read, so every command that reads the translations
(the build's ship() too) stops and names `fold`.

`glossary` and `draft-sheet` read the installed game's text. That text is the
game's, so neither writes into this repository.
"""
from __future__ import annotations

import argparse
import ast
import collections
import html.parser
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if ROOT not in sys.path:
    sys.path.insert(0, ROOT)

BASE_FILE = "base.json"
LEGACY_SUFFIXES = (".base.json", ".ai.json")
JS_FILES = ("web/i18n.js", "web/app.js", "web/update.js", "web/community.js", "web/report.js", "web/map.js", "web/wiki.js", "web/translate.js")
AREAS = ("nav", "land", "app", "foot", "today", "f", "co", "sp", "sb", "gr", "map", "wiki", "comm",
         "upd", "br", "day", "re")
KEY = re.compile(r"[a-z]+(\.[A-Za-z0-9_-]+)+")
PLURAL_CATEGORIES = ("zero", "one", "two", "few", "many", "other")
PLURAL_SUFFIX = re.compile(r"_(" + "|".join(PLURAL_CATEGORIES) + r")$")
FIELD = re.compile(r"\{(\w+)(?::([^{}]+))?\}")
SPECS = re.compile(r",|\$|\$c|day|,?\.\df")
from ba_dashboard import UI_LANGUAGES  # noqa: E402
PLURALS = {code: lang["plurals"] for code, lang in UI_LANGUAGES.items()}
ATTRS = ("data-tt-title", "data-tt-aria-label", "data-tt-placeholder", "data-tt-tip")
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}


class CatalogueError(Exception):
    pass


_JS_TOKEN = re.compile(r"""
    (?P<ws>\s+)
  | (?P<lc>//[^\n]*)
  | (?P<bc>/\*.*?\*/)
  | (?P<str>"(?:[^"\\\n]|\\.|\\\n)*"|'(?:[^'\\\n]|\\.|\\\n)*')
  | (?P<num>\.?\d[\w.]*)
  | (?P<id>[A-Za-z_$\u00c0-\uffff][\w$\u00c0-\uffff]*)
  | (?P<tick>`)
  | (?P<punct>\?\.|\.\.\.|[{}()\[\];,<>+\-*%&|^!~?:=.@#]|/)
""", re.S | re.X)
_REGEX_AFTER = set("(,=:[!&|?{};+-*%<>~^") | {"return", "typeof", "case", "do", "else", "in", "of", "new",
                                              "delete", "void", "throw", "instanceof", "yield", "await", "=>"}


def _js_tokens(src: str):
    i, n = 0, len(src)
    prev = None
    stack = []
    while i < n:
        c = src[i]
        if c == "`":
            j, parts, subst = i + 1, [], False
            while j < n and src[j] != "`":
                if src[j] == "\\":
                    parts.append(src[j:j + 2])
                    j += 2
                elif src.startswith("${", j):
                    subst = True
                    stack.append(0)
                    j += 2
                    break
                else:
                    parts.append(src[j])
                    j += 1
            else:
                yield "tmpl", None if subst else _unescape("".join(parts)), i
                i, prev = j + 1, "tmpl"
                continue
            yield "tmpl", None, i
            i, prev = j, "("
            continue
        if c == "}" and stack and stack[-1] == 0:
            stack.pop()
            j = i + 1
            while j < n and src[j] != "`":
                if src[j] == "\\":
                    j += 2
                elif src.startswith("${", j):
                    stack.append(0)
                    j += 2
                    break
                else:
                    j += 1
            else:
                i, prev = j + 1, "tmpl"
                continue
            i, prev = j, "("
            continue
        if c == "/" and not src.startswith("//", i) and not src.startswith("/*", i) and (
                prev is None or prev in _REGEX_AFTER):
            j, cls = i + 1, False
            while j < n and src[j] != "\n":
                if src[j] == "\\":
                    j += 2
                    continue
                if src[j] == "[":
                    cls = True
                elif src[j] == "]":
                    cls = False
                elif src[j] == "/" and not cls:
                    break
                j += 1
            if j < n and src[j] == "/":
                j += 1
                while j < n and (src[j].isalnum() or src[j] == "_"):
                    j += 1
                i, prev = j, "regex"
                continue
        m = _JS_TOKEN.match(src, i)
        if not m:
            i += 1
            continue
        kind, value = m.lastgroup, m.group()
        i = m.end()
        if kind in ("ws", "lc", "bc"):
            continue
        if kind == "punct" and stack:
            if value == "{":
                stack[-1] += 1
            elif value == "}":
                stack[-1] -= 1
        if kind == "punct" and value == "=" and src.startswith(">", i):
            value, i = "=>", i + 1
        if kind == "str":
            yield "str", _unescape(value[1:-1]), m.start()
        else:
            yield kind, value, m.start()
        prev = value if kind in ("punct", "id") else kind


_ESC = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v", "0": "\0", "\n": ""}


def _unescape(s: str) -> str:
    def one(m):
        e = m.group(1)
        if e[0] == "u":
            return chr(int(e[2:-1] if e[1] == "{" else e[1:], 16))
        if e[0] == "x":
            return chr(int(e[1:], 16))
        return _ESC.get(e, e)
    return re.sub(r"\\(u\{[0-9a-fA-F]+\}|u[0-9a-fA-F]{4}|x[0-9a-fA-F]{2}|.)", one, s, flags=re.S)


def js_calls(src: str, where: str, first_line: int = 1) -> list[dict]:
    toks = list(_js_tokens(src))
    out = []
    line_at = _line_counter(src, first_line)
    for i, (kind, value, at) in enumerate(toks):
        if kind != "id" or value != "tt" or i + 1 >= len(toks) or toks[i + 1][1] != "(":
            continue
        if i and toks[i - 1][1] in (".", "function", "?."):
            continue
        place = f"{where}:{line_at(at)}"
        # Enough tokens for the English and a long params object: a window that
        # ends inside the params reads them as unknown (_js_params).
        args = toks[i + 2:i + 400]

        def literal(t):
            return t[0] in ("str", "tmpl") and t[1] is not None

        if not args or not literal(args[0]) or len(args) < 3 or args[1][1] != ",":
            raise CatalogueError(f"{place}: tt() needs a literal key and English (no ${{}})")
        key, rest = args[0][1], args[2:]
        if literal(rest[0]):
            en, after = rest[0][1], rest[1:]
        elif rest[0][1] == "{":
            en, j = {}, 1
            while j + 2 < len(rest) and rest[j][1] != "}":
                name, colon, text = rest[j], rest[j + 1], rest[j + 2]
                if name[0] not in ("id", "str") or colon[1] != ":" or not literal(text):
                    raise CatalogueError(f"{place}: tt({key!r}) plural English must be {{one: \"…\", other: \"…\"}} literals")
                en[name[1]] = text[1]
                j += 3
                if rest[j][1] == ",":
                    j += 1
            if j >= len(rest) or rest[j][1] != "}":
                raise CatalogueError(f"{place}: tt({key!r}) plural English is not a plain object")
            after = rest[j + 1:]
        else:
            raise CatalogueError(f"{place}: tt({key!r}) needs literal English (no ${{}})")
        if not after or after[0][1] not in (",", ")"):
            raise CatalogueError(f"{place}: tt({key!r}): the English must be one literal, not an expression")
        out.append({"key": key, "en": en, "where": place, "params": _js_params(after)})
    return out


def _js_params(after: list):
    if after[0][1] == ")":
        return set()
    if len(after) < 2 or after[1][1] != "{":
        return None
    names, depth, expect_key = set(), 0, True
    for kind, value, _at in after[2:]:
        if depth == 0 and value == "}":
            return names
        if value in ("{", "[", "("):
            if depth == 0 and expect_key:
                return None
            depth += 1
            continue
        if value in ("}", "]", ")"):
            depth -= 1
            continue
        if depth:
            continue
        if expect_key:
            if kind not in ("id", "str"):
                return None
            names.add(value)
            expect_key = False
        elif value == ",":
            expect_key = True
    return None


def _line_counter(src: str, first_line: int):
    starts = [0] + [m.end() for m in re.finditer("\n", src)]

    def line_at(offset):
        import bisect
        return first_line + bisect.bisect_right(starts, offset) - 1
    return line_at


class _Markup(html.parser.HTMLParser):
    def __init__(self, where, first_line):
        super().__init__(convert_charrefs=True)
        self.where, self.first_line = where, first_line
        self.found, self.scripts, self.open = [], [], []
        self.in_script = None

    def _place(self):
        return f"{self.where}:{self.first_line + self.getpos()[0] - 1}"

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        for cap in self.open:
            cap["depth"] += 0 if tag in VOID else 1
            cap["children"] = True
        for name in ATTRS:
            if a.get(name):
                target = "data-tip" if name == "data-tt-tip" else name[len("data-tt-"):]
                self.found.append({"key": a[name], "en": a.get(target) or "", "where": self._place()})
        if a.get("data-tt") and tag not in VOID:
            self.open.append({"key": a["data-tt"], "depth": 1, "text": [], "children": False,
                              "where": self._place()})
        if tag == "script":
            self.in_script = (self.first_line + self.getpos()[0] - 1)

    def handle_endtag(self, tag):
        if tag == "script":
            self.in_script = None
        for cap in list(self.open):
            cap["depth"] -= 1
            if cap["depth"] == 0:
                self.open.remove(cap)
                if cap["children"]:
                    raise CatalogueError(f"{cap['where']}: data-tt={cap['key']!r} is on an element with "
                                         "element children; put it on the innermost element that holds the words")
                self.found.append({"key": cap["key"], "en": " ".join("".join(cap["text"]).split()),
                                   "where": cap["where"]})

    def handle_data(self, data):
        if self.in_script is not None:
            self.scripts.append((data, self.in_script))
            return
        for cap in self.open:
            cap["text"].append(data)


def markup_calls(text: str, where: str, first_line: int = 1) -> list[dict]:
    p = _Markup(where, first_line)
    p.feed(text)
    p.close()
    found = list(p.found)
    for src, line in p.scripts:
        found.extend(js_calls(src, where, line))
    return found


def python_calls(path: str) -> list[dict]:
    rel = os.path.relpath(path, ROOT).replace(os.sep, "/")
    with open(path, encoding="utf-8") as fh:
        tree = ast.parse(fh.read(), path)
    out = []
    for node in ast.walk(tree):
        if not (isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == "msg"):
            continue
        place = f"{rel}:{node.lineno}"
        if len(node.args) < 2 or not (isinstance(node.args[0], ast.Constant) and isinstance(node.args[0].value, str)):
            raise CatalogueError(f"{place}: msg() needs a literal key and English")
        en_node = node.args[1]
        if isinstance(en_node, ast.Constant) and isinstance(en_node.value, str):
            en = en_node.value
        elif isinstance(en_node, ast.Dict) and all(
                isinstance(k, ast.Constant) and isinstance(k.value, str)
                and isinstance(v, ast.Constant) and isinstance(v.value, str)
                for k, v in zip(en_node.keys, en_node.values)):
            en = {k.value: v.value for k, v in zip(en_node.keys, en_node.values)}
        else:
            raise CatalogueError(f"{place}: msg({node.args[0].value!r}) needs literal English")
        given = {kw.arg for kw in node.keywords}
        if None not in given:
            used = {m.group(1) for text in _forms(en) for m in FIELD.finditer(text)}
            if used - given:
                raise CatalogueError(f"{place}: msg({node.args[0].value!r}) has no param for "
                                     + ", ".join(sorted(used - given)))
        out.append({"key": node.args[0].value, "en": en, "where": place,
                    "params": None if None in given else given})
    return out


def _forms(en) -> list[str]:
    return list(en.values()) if isinstance(en, dict) else [en]


def _file_line(rel: str, needle: str) -> int:
    with open(os.path.join(ROOT, rel), encoding="utf-8") as fh:
        text = fh.read()
    at = text.find(needle)
    return text.count("\n", 0, at) + 1 if at >= 0 else 1


def calls() -> list[dict]:
    import ba_dashboard
    import build_web
    found = []
    with open(os.path.join(ROOT, "template", "board.html"), encoding="utf-8") as fh:
        found += markup_calls(fh.read(), "template/board.html")
    translate = os.path.join(ROOT, "template", "translate.html")
    if os.path.isfile(translate):
        with open(translate, encoding="utf-8") as fh:
            found += markup_calls(fh.read(), "template/translate.html")
    for name in ("board.js", "board-staff.js", "board-write.js"):
        with open(os.path.join(ROOT, "template", name), encoding="utf-8") as fh:
            found += js_calls(fh.read(), "template/" + name)
    found += markup_calls(build_web.BANNER, "build_web.py", _file_line("build_web.py", "BANNER = "))
    for landing in (False, True):
        found += markup_calls(ba_dashboard.footer_html(landing=landing, site=True), "ba_dashboard.py",
                              _file_line("ba_dashboard.py", "def footer_html("))
    for rel in JS_FILES:
        path = os.path.join(ROOT, rel)
        if os.path.isfile(path):
            with open(path, encoding="utf-8") as fh:
                found += js_calls(fh.read(), rel)
    found += python_calls(os.path.join(ROOT, "ba_dashboard.py"))
    found += python_calls(os.path.join(ROOT, "ba_alerts.py"))
    found += guide_ui_calls()
    return found


GUIDE_UI = "tools/wiki_sample.json"


def guide_ui_calls(path: str | None = None) -> list[dict]:
    rel = GUIDE_UI if path is None else os.path.relpath(path, ROOT).replace(os.sep, "/")
    full = os.path.join(ROOT, GUIDE_UI) if path is None else path
    if not os.path.isfile(full):
        return []
    with open(full, encoding="utf-8") as fh:
        ui = (json.load(fh) or {}).get("guideUi") or {}
    line = _file_line(rel, '"guideUi"') if path is None else 1
    out = []
    for name, en in ui.items():
        if not isinstance(en, str) or not en:
            continue
        out.append({"key": f"wiki.ui.{name}", "en": en, "where": f"{rel}:{line}", "params": set()})
    return out


def check_call(c: dict) -> None:
    key, en = c["key"], c["en"]
    if not KEY.fullmatch(key) or key.split(".")[0] not in AREAS:
        raise CatalogueError(f"{c['where']}: key {key!r} is not <area>.<thing> with an area of {', '.join(AREAS)}")
    if PLURAL_SUFFIX.search(key):
        raise CatalogueError(f"{c['where']}: key {key!r} ends in a plural suffix, which the catalogue reserves")
    if isinstance(en, dict) and set(en) != set(PLURALS["en"]):
        raise CatalogueError(f"{c['where']}: {key!r}: plural English takes one and other")
    for text in _forms(en):
        for m in FIELD.finditer(text):
            if m.group(2) and not SPECS.fullmatch(m.group(2)):
                raise CatalogueError(f"{c['where']}: {key!r}: unknown placeholder spec {m.group(2)!r}")


def catalogue(found: list[dict] | None = None, where: bool = False) -> dict:
    found = calls() if found is None else found
    seen = {}
    for c in found:
        check_call(c)
        before = seen.get(c["key"])
        if before is not None and before["en"] != c["en"]:
            raise CatalogueError(f"key {c['key']!r} has two English defaults: {before['where']} "
                                 f"{before['en']!r} and {c['where']} {c['en']!r}")
        if before is None:
            seen[c["key"]] = dict(c, all=[c["where"]])
        elif c["where"] not in before["all"]:
            before["all"].append(c["where"])
    flat = {}
    for key in sorted(seen):
        en = seen[key]["en"]
        entries = {f"{key}_{cat}": text for cat, text in en.items()} if isinstance(en, dict) else {key: en}
        for k, text in entries.items():
            if k in flat:
                raise CatalogueError(f"key {k!r} is both a plural form and a key of its own")
            flat[k] = {"en": text, "where": seen[key]["all"]} if where else text
    return dict(sorted(flat.items()))


def passed(found: list[dict] | None = None) -> dict:
    found = calls() if found is None else found
    out = {}
    for c in found:
        mine = c.get("params")
        if c["key"] not in out:
            out[c["key"]] = None if mine is None else set(mine)
        elif out[c["key"]] is not None:
            out[c["key"]] = None if mine is None else out[c["key"]] & set(mine)
    return out


def fields(text: str) -> set[str]:
    return {f"{m.group(1)}:{m.group(2) or ''}" for m in FIELD.finditer(text)}


def _base_key(key: str) -> str:
    return PLURAL_SUFFIX.sub("", key)


def _english_for(key: str, english: dict) -> tuple[str | None, set | None]:
    base = _base_key(key)
    forms = {k: english[k] for category in PLURAL_CATEGORIES
             if (k := f"{base}_{category}") in english} if base != key else {}
    if forms:
        names = set().union(*(fields(f) for f in forms.values()))
        other = f"{base}_other"
        if other in forms:
            return forms[other], names
        return next(english[k] for k in reversed(english) if k in forms), names
    if key in english:
        return english[key], fields(english[key])
    return None, None


def _names_it(token: str, param: str) -> bool:
    return token.endswith("_name") and token[:-5] in (param, param[:-1] if param.endswith("s") else param)


def fits(key: str, text: str, english: dict, lang: str, params: dict | None = None) -> bool:
    en, names = _english_for(key, english)
    if en is None:
        return False
    got = fields(text)
    m = PLURAL_SUFFIX.search(key)
    plural = bool(m) and _base_key(key) not in english
    own = fields(_english_text(key, english)) if plural else names
    if plural and m.group(1) not in PLURALS.get(lang, PLURALS["en"]):
        return False
    given = (params or {}).get(_base_key(key) if plural else key)
    if given is not None:
        specs = collections.defaultdict(set)
        for f in names:
            name, spec = f.split(":", 1)
            specs[name].add(spec)
        used = set()
        for f in got:
            name, spec = f.split(":", 1)
            if name not in given or (name in specs and spec not in specs[name]):
                return False
            used.add(name)
        for name in {f.split(":", 1)[0] for f in own}:
            if name in used or (name == "n" and plural and m.group(1) in ("one", "zero")):
                continue
            if not any(_names_it(token, name) for token in used - set(specs)):
                return False
        return True
    if not plural:
        return got == names
    return got <= names and (m.group(1) != "other" or own <= got)


def _flat(root: str, name: str) -> dict:
    path = os.path.join(root, "i18n", name)
    if not os.path.isfile(path):
        return {}
    with open(path, encoding="utf-8") as fh:
        data = json.load(fh)
    if not isinstance(data, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in data.items()):
        raise CatalogueError(f"i18n/{name} is not a flat object of strings")
    return data


def _legacy(root: str = ROOT) -> list[str]:
    folder = os.path.join(root, "i18n")
    if not os.path.isdir(folder):
        return []
    return sorted(n for n in os.listdir(folder) if n.endswith(LEGACY_SUFFIXES))


def _current(root: str) -> None:
    left = _legacy(root)
    if left:
        raise CatalogueError(f"i18n/{left[0]} is from before i18n/{BASE_FILE}; "
                             "run python tools/i18n.py fold to take it in")


def _entry_ok(entry) -> bool:
    if not isinstance(entry, dict) or not entry or not set(entry) <= {"en", "of", "was", "ai"}:
        return False
    of, was, ai = entry.get("of", []), entry.get("was", {}), entry.get("ai", {})
    return (("en" in entry) == bool(of) and isinstance(entry.get("en", ""), str)
            and isinstance(of, list) and all(isinstance(lang, str) for lang in of)
            and isinstance(was, dict) and isinstance(ai, dict) and not set(of) & set(was)
            and all(isinstance(v, str) for v in (*was.values(), *ai.values())))


def _store(root: str = ROOT) -> dict:
    path = os.path.join(root, "i18n", BASE_FILE)
    if not os.path.isfile(path):
        return {}
    with open(path, encoding="utf-8") as fh:
        data = json.load(fh)
    if not isinstance(data, dict) or not all(_entry_ok(e) for e in data.values()):
        raise CatalogueError(f'i18n/{BASE_FILE} is not an object of {{"en", "of", "was", "ai"}} entries')
    return data


def _base_of(entry: dict, lang: str) -> str | None:
    was = entry.get("was", {})
    if lang in was:
        return was[lang]
    return entry["en"] if lang in entry.get("of", ()) else None


def _shares(store: dict, lang: str) -> tuple[dict, dict]:
    base, marks = {}, {}
    for key, entry in store.items():
        text = _base_of(entry, lang)
        if text is not None:
            base[key] = text
        if lang in entry.get("ai", {}):
            marks[key] = entry["ai"][lang]
    return base, marks


def load(lang: str, root: str = ROOT) -> tuple[dict, dict]:
    _current(root)
    return _flat(root, f"{lang}.json"), _shares(_store(root), lang)[0]


def drafted(lang: str, root: str = ROOT) -> dict:
    _current(root)
    return _shares(_store(root), lang)[1]


def save(lang: str, table: dict | None = None, base: dict | None = None, marks: dict | None = None,
         root: str = ROOT) -> None:
    _rewrite(root, {lang: (table, base, marks)})


def _rewrite(root: str, changes: dict) -> None:
    store = _store(root)
    langs = sorted({lang for entry in store.values() for part in ("of", "was", "ai") for lang in entry.get(part, ())}
                   | set(changes))
    bases, drafts = {}, {}
    for lang in langs:
        bases[lang], drafts[lang] = _shares(store, lang)
    for lang, (table, base, marks) in changes.items():
        if table is not None:
            _write_table(root, lang, table)
        if base is not None:
            bases[lang] = dict(base)
        if marks is not None:
            drafts[lang] = dict(marks)
    out = {}
    for key in sorted(set().union(*bases.values(), *drafts.values())):
        made = {lang: bases[lang][key] for lang in langs if key in bases[lang]}
        votes = collections.Counter(made.values())
        top = max(votes.values(), default=0)
        en = next((text for text in made.values() if votes[text] == top), None)
        entry = {} if en is None else {"en": en, "of": [lang for lang, text in made.items() if text == en]}
        was = {lang: text for lang, text in made.items() if text != en}
        ai = {lang: drafts[lang][key] for lang in langs if key in drafts[lang]}
        entry.update({name: part for name, part in (("was", was), ("ai", ai)) if part})
        if entry:
            out[key] = entry
    path = os.path.join(root, "i18n", BASE_FILE)
    if not out:
        if os.path.isfile(path):
            os.remove(path)
        return
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(_dump_store(out))


def _dump_store(store: dict) -> str:
    lines = (f" {json.dumps(key, ensure_ascii=False)}: {json.dumps(entry, ensure_ascii=False)}"
             for key, entry in sorted(store.items()))
    return "{\n" + ",\n".join(lines) + "\n}\n"


def _write_table(root: str, lang: str, table: dict) -> None:
    with open(os.path.join(root, "i18n", f"{lang}.json"), "w", encoding="utf-8", newline="\n") as fh:
        json.dump(dict(sorted(table.items())), fh, ensure_ascii=False, indent=1)
        fh.write("\n")


def languages(root: str = ROOT) -> list[str]:
    folder = os.path.join(root, "i18n")
    if not os.path.isdir(folder):
        return []
    return sorted(n[:-5] for n in os.listdir(folder)
                  if n.endswith(".json") and n != BASE_FILE and not n.endswith(LEGACY_SUFFIXES))


def _git(root: str, *args: str):
    import subprocess
    return subprocess.run(["git", "-C", root, *args], capture_output=True, text=True, encoding="utf-8")


def _at(root: str, ref: str, name: str) -> dict:
    got = _git(root, "show", f"{ref}:i18n/{name}")
    return json.loads(got.stdout) if got.returncode == 0 else {}


def merge_sides(root: str = ROOT) -> tuple[str, str] | None:
    def has(ref):
        return _git(root, "rev-parse", "-q", "--verify", ref).returncode == 0
    if has("MERGE_HEAD"):
        return "HEAD", "MERGE_HEAD"
    if has("REBASE_HEAD"):
        for kind in ("rebase-merge", "rebase-apply"):
            path = os.path.join(root, _git(root, "rev-parse", "--git-path", f"{kind}/onto").stdout.strip())
            if os.path.isfile(path):
                with open(path, encoding="utf-8") as fh:
                    return "REBASE_HEAD", fh.read().strip()
    if has("HEAD^2"):
        return "HEAD^1", "HEAD^2"
    return None


def fold(english: dict | None = None, root: str = ROOT, branch: str | None = None, main: str | None = None) -> dict:
    sides = None if branch and main else merge_sides(root)
    if not (branch and main) and sides is None:
        raise CatalogueError("no merge, rebase or merge commit shows which side is the branch; "
                             "give --branch REF and --main REF")
    branch, main = branch or sides[0], main or sides[1]
    for side, ref in (("branch", branch), ("main", main)):
        if _git(root, "rev-parse", "-q", "--verify", f"{ref}^{{commit}}").returncode != 0:
            raise CatalogueError(f"--{side} {ref} is not a commit in {root}")
    names = [os.path.basename(n) for n in _git(root, "ls-tree", "--name-only", f"{branch}:i18n").stdout.split()]
    langs = sorted({n[:-len(s)] for n in names for s in LEGACY_SUFFIXES if n.endswith(s)})
    english = catalogue() if english is None else english
    store = _store(root)
    changes, report = {}, {}
    for lang in langs:
        base, marks = _shares(store, lang)
        old, old_marks = _at(root, branch, f"{lang}.base.json"), _at(root, branch, f"{lang}.ai.json")
        try:
            words = _flat(root, f"{lang}.json")
        except json.JSONDecodeError:
            raise CatalogueError(f"i18n/{lang}.json is not JSON, likely still in conflict; "
                                 "resolve the conflict in it first, then run fold") from None
        ours, theirs = _at(root, branch, f"{lang}.json"), _at(root, main, f"{lang}.json")
        got, taken = {"bases": [], "marked": [], "unmarked": []}, set()

        def mark(key, model):
            if model is None and key in marks:
                del marks[key]
                got["unmarked"].append(key)
            elif model is not None and marks.get(key) != model:
                marks[key] = model
                got["marked"].append(key)

        for key, text in sorted(old.items()):
            now = _english_text(key, english)
            kept = words.get(key) == ours.get(key)
            if kept and (ours.get(key) != theirs.get(key) or key not in base or (text == now and base[key] != now)):
                if base.get(key) != text:
                    base[key] = text
                    got["bases"].append(key)
                mark(key, old_marks.get(key))
                taken.add(key)
        for key in sorted((set(base) | set(marks) | set(old_marks)) - taken):
            if base.get(key) != old.get(key):
                continue
            if words.get(key) == ours.get(key) != theirs.get(key):
                mark(key, old_marks.get(key))
            elif words.get(key) == ours.get(key) == theirs.get(key) and key not in old_marks:
                mark(key, None)
        changes[lang] = (None, base, marks)
        report[lang] = {kind: sorted(keys) for kind, keys in got.items()}
    _rewrite(root, changes)
    for name in set(_legacy(root)) & set(names):
        os.remove(os.path.join(root, "i18n", name))
    return report


def status(lang: str, english: dict | None = None, params: dict | None = None) -> dict:
    if english is None:
        found = calls()
        english, params = catalogue(found), passed(found)
    table, base = load(lang)
    bases = {_base_key(k) for k in table}
    missing = [k for k in english if k not in table and not (
        _base_key(k) != k and _base_key(k) in bases)]
    orphan = [k for k in table if _english_for(k, english)[0] is None]
    mismatch = [k for k in table if k not in orphan and not fits(k, table[k], english, lang, params)]
    stale = [k for k in table if k not in orphan and base.get(k) != _english_text(k, english)]
    return {"missing": missing, "stale": stale, "orphan": orphan, "mismatch": mismatch}


PRUNED = {"table": "i18n/{lang}.json", "base": "{lang}'s English in i18n/base.json",
          "marks": "{lang}'s draft marks in i18n/base.json"}


def prune(lang: str, english: dict | None = None, write: bool = True) -> dict:
    english = catalogue() if english is None else english
    table, base = load(lang)
    marks = drafted(lang)
    live = {k: v for k, v in table.items() if _english_for(k, english)[0] is not None}
    out = {}
    for kind, data in (("table", table), ("base", base), ("marks", marks)):
        gone = sorted(k for k in data if k not in live)
        if gone:
            out[kind] = gone
    if out and write:
        save(lang, {k: v for k, v in table.items() if k in live}, {k: v for k, v in base.items() if k in live},
             {k: v for k, v in marks.items() if k in live})
    return out


def _english_text(key: str, english: dict) -> str | None:
    if key in english:
        return english[key]
    base = _base_key(key)
    return english.get(key) or english.get(f"{base}_other")


def shipped(lang: str, english: dict, root: str = ROOT, params: dict | None = None) -> dict:
    table, base = load(lang, root)
    return {k: v for k, v in sorted(table.items())
            if _english_for(k, english)[0] is not None and fits(k, v, english, lang, params)
            and base.get(k) == _english_text(k, english)}


def _dump(table: dict) -> str:
    return json.dumps(table, ensure_ascii=False, separators=(",", ":"), sort_keys=True) + "\n"


def ship(check: bool = False, root: str = ROOT, english: dict | None = None,
         params: dict | None = None) -> list[str]:
    if english is None:
        found = calls()
        english, params = catalogue(found), passed(found)
    out_dir = os.path.join(root, "web", "i18n")
    stale = []
    langs = languages()
    for lang in langs:
        text = _dump(shipped(lang, english, params=params))
        path = os.path.join(out_dir, f"{lang}.json")
        try:
            with open(path, encoding="utf-8", newline="") as fh:
                same = fh.read().replace("\r\n", "\n") == text
        except OSError:
            same = False
        if same:
            continue
        if check:
            stale.append(f"web/i18n/{lang}.json")
        else:
            os.makedirs(out_dir, exist_ok=True)
            with open(path, "w", encoding="utf-8", newline="\n") as fh:
                fh.write(text)
    if os.path.isdir(out_dir):
        for name in sorted(os.listdir(out_dir)):
            if name.endswith(".json") and name[:-5] not in langs:
                if check:
                    stale.append(f"web/i18n/{name}")
                else:
                    os.remove(os.path.join(out_dir, name))
    return stale


def accept(lang: str, keys: list[str], english: dict | None = None) -> list[str]:
    english = catalogue() if english is None else english
    table, base = load(lang)
    marks = drafted(lang)
    keys = keys or [k for k in table if k not in base]
    done = []
    for k in keys:
        if k not in table:
            raise CatalogueError(f"{k!r} has no {lang} translation")
        text = _english_text(k, english)
        if text is None:
            raise CatalogueError(f"{k!r} is no longer in the English")
        base[k] = text
        done.append(k)
    save(lang, base=base, marks={k: m for k, m in marks.items() if k not in set(done)
                                 and k in table and _english_for(k, english)[0] is not None})
    return done


def live_marks(lang: str, english: dict) -> dict:
    table, _ = load(lang)
    return {k: m for k, m in drafted(lang).items() if k in table and _english_for(k, english)[0] is not None}


def import_draft(lang: str, draft: dict, model: str, english: dict | None = None,
                 params: dict | None = None) -> dict:
    if english is None:
        found = calls()
        english, params = catalogue(found), passed(found)
    table, base = load(lang)
    marks = drafted(lang)
    st = status(lang, english, params)
    redo = set(st["stale"]) | set(st["mismatch"]) | set(marks)
    forms = PLURALS.get(lang, ("one", "other"))
    kept, refused, good = [], {}, {}
    given = collections.defaultdict(set)
    current = [k for k in table if k not in st["stale"] and k not in st["mismatch"]]
    for k in [*draft, *current]:
        if PLURAL_SUFFIX.search(k):
            given[_base_key(k)].add(PLURAL_SUFFIX.search(k).group(1))
    for k, text in sorted(draft.items()):
        plural = PLURAL_SUFFIX.search(k)
        lacking = sorted(set(forms) - given[_base_key(k)]) if plural else []
        if not isinstance(text, str) or not text.strip():
            refused[k] = "empty"
        elif _english_for(k, english)[0] is None:
            refused[k] = "not in the English"
        elif plural and plural.group(1) not in forms:
            refused[k] = f"{lang} has no plural form {plural.group(1)!r}"
        elif lacking:
            refused[k] = f"the draft lacks the plural forms {', '.join(lacking)}"
        elif not fits(k, text, english, lang, params):
            refused[k] = "placeholders unlike the English"
        elif k in table and k not in redo:
            kept.append(k)
        else:
            good[k] = text
    broken = {_base_key(k) for k in refused if PLURAL_SUFFIX.search(k) and PLURAL_SUFFIX.search(k).group(1) in forms}
    taken = []
    for k, text in good.items():
        if PLURAL_SUFFIX.search(k) and _base_key(k) in broken:
            refused[k] = "another plural form of it was refused"
            continue
        table[k], base[k], marks[k] = text, _english_text(k, english), model
        taken.append(k)
    save(lang, table, base, marks)
    return {"taken": taken, "kept": kept, "refused": refused}


def reviewed(lang: str, keys: list[str], english: dict | None = None) -> list[str]:
    english = catalogue() if english is None else english
    keys = keys or sorted(live_marks(lang, english))
    return accept(lang, keys, english) if keys else []


def work_tree(path: str) -> str | None:
    here = os.path.realpath(os.path.abspath(path))
    while True:
        if os.path.exists(os.path.join(here, ".git")):
            return here
        up = os.path.dirname(here)
        if up == here:
            return None
        here = up


def _outside_repo(path: str) -> str:
    full = os.path.normcase(os.path.realpath(os.path.abspath(path)))
    root = os.path.normcase(os.path.realpath(ROOT))
    tree = root if full == root or full.startswith(root + os.sep) else work_tree(path)
    if tree is not None:
        raise SystemExit(f"{path} is inside the git work tree {tree}; the game's text is not ours to "
                         "commit. Write it to a scratch folder instead.")
    return os.path.realpath(os.path.abspath(path))


def glossary(lang: str, english: dict | None = None) -> dict:
    from ba_save import load_game_locale, load_locale
    english = catalogue() if english is None else english
    path, en = load_game_locale()
    if not path:
        raise SystemExit("no installed game found; set BA_LOCALE to the game's en.json")
    other = load_locale(os.path.join(os.path.dirname(path), f"{lang}.json"))
    ours = " \n ".join(english.values()).lower()
    out = {}
    for key, term in en.items():
        if not isinstance(term, str) or key not in other or len(term) < 3 or len(term.split()) > 4:
            continue
        if "{" in term or "<" in term or not re.search(r"[A-Za-z]", term):
            continue
        if re.search(r"(?<![a-z])" + re.escape(term.lower()) + r"(?![a-z])", ours):
            out.setdefault(term, other[key])
    return dict(sorted(out.items()))


def draft_sheet(lang: str, english: dict | None = None, terms: dict | None = None,
                review: bool = False) -> list[dict]:
    full = catalogue(where=True)
    english = {k: v["en"] for k, v in full.items()} if english is None else english
    table, base = load(lang)
    marks = drafted(lang)
    if review:
        st = {"review": sorted(live_marks(lang, english))}
    else:
        st = {s: v for s, v in status(lang, english).items() if s in ("missing", "stale")}
    rows = []
    for state in st:
        for k in st[state]:
            en = english.get(k) or _english_text(k, english) or ""
            row = {"key": k, "state": state, "area": k.split(".")[0], "en": en,
                   "where": full.get(k, full.get(f"{_base_key(k)}_other", {})).get("where", []),
                   "budget": int(len(en) * 1.3 + 0.999)}
            if state == "stale":
                row["was"], row[lang] = base.get(k), table.get(k)
            elif state == "review":
                row[lang], row["model"] = table[k], marks[k]
            if terms:
                low = en.lower()
                row["terms"] = {t: w for t, w in terms.items()
                                if re.search(r"(?<![a-z])" + re.escape(t.lower()) + r"(?![a-z])", low)}
            rows.append(row)
    return rows


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("extract", help="the English catalogue, as JSON")
    p.add_argument("--where", action="store_true", help="each key's English and its call sites")
    p.add_argument("--params", action="store_true",
                   help="instead, the param names each key's calls pass (null where they cannot be read)")
    p = sub.add_parser("status", help="missing, stale, orphaned and mismatched translations")
    p.add_argument("lang", nargs="?")
    how = p.add_mutually_exclusive_group()
    how.add_argument("--strict", action="store_true",
                     help="fail on orphans (and their leftover base or draft marks) and mismatches")
    how.add_argument("--complete", action="store_true",
                     help="fail on anything but a complete, current translation")
    p = sub.add_parser("prune", help="drop orphaned keys from i18n/<lang>.json and i18n/base.json")
    p.add_argument("lang", nargs="?")
    p = sub.add_parser("fold", help="take an older branch's i18n/<lang>.base.json and .ai.json into i18n/base.json")
    p.add_argument("--branch", help="the branch's commit, when no merge or rebase shows it")
    p.add_argument("--main", help="main's commit, when no merge or rebase shows it")
    p = sub.add_parser("ship", help="write web/i18n/<lang>.json")
    p.add_argument("--check", action="store_true", help="write nothing; fail when web/i18n/ is stale")
    p = sub.add_parser("accept", help="record the current English as the base of translated keys")
    p.add_argument("lang")
    p.add_argument("keys", nargs="*")
    p = sub.add_parser("glossary", help="the game's words for terms our English uses (needs the game)")
    p.add_argument("lang")
    p.add_argument("--out", required=True, help="a path outside the repository")
    p = sub.add_parser("draft-sheet", help="what a translator has to do, as JSON")
    p.add_argument("lang")
    p.add_argument("--out", help="a path outside the repository; stdout by default")
    p.add_argument("--no-terms", action="store_true", help="leave out the game's words (no game needed)")
    p.add_argument("--review", action="store_true", help="instead, the machine drafts awaiting review")
    p = sub.add_parser("import-draft", help="take a machine draft in, marked unreviewed")
    p.add_argument("lang")
    p.add_argument("file", help='a JSON object {"key": "text"}')
    p.add_argument("--model", required=True, help="the model that wrote it, recorded per key")
    p = sub.add_parser("reviewed", help="a native speaker has checked these keys")
    p.add_argument("lang")
    p.add_argument("keys", nargs="*")
    p.add_argument("--all", action="store_true", help="every machine-drafted key")
    args = ap.parse_args(argv)
    out = sys.stdout
    if hasattr(out, "reconfigure"):
        out.reconfigure(encoding="utf-8")
    try:
        if args.cmd == "extract" and args.params:
            json.dump({k: None if v is None else sorted(v) for k, v in sorted(passed().items())},
                      out, ensure_ascii=False, indent=1)
            out.write("\n")
        elif args.cmd == "extract":
            json.dump(catalogue(where=args.where), out, ensure_ascii=False, indent=1)
            out.write("\n")
        elif args.cmd == "status":
            found = calls()
            english, params = catalogue(found), passed(found)
            orphans, mismatches, pending = 0, 0, 0
            for lang in [args.lang] if args.lang else languages():
                st = status(lang, english, params)
                print(f"{lang}: {len(english)} English keys; " + ", ".join(f"{len(v)} {k}" for k, v in st.items()))
                for kind, keys in st.items():
                    for k in keys:
                        print(f"  {kind}: {k}")
                marks = live_marks(lang, english)
                if marks:
                    models = collections.Counter(marks.values())
                    print(f"  {len(marks)} machine-drafted, awaiting review ("
                          + ", ".join(f"{n} by {m}" for m, n in sorted(models.items())) + ")")
                left = {kind: keys for kind, keys in prune(lang, english, write=False).items() if kind != "table"}
                for kind, keys in left.items():
                    print(f"  {len(keys)} left in {PRUNED[kind].format(lang=lang)} for keys not translated or orphaned")
                if args.strict or args.complete:
                    orphans += len(st["orphan"]) + sum(len(v) for v in left.values())
                    mismatches += len(st["mismatch"])
                    pending += (len(st["missing"]) + len(st["stale"])) if args.complete else 0
            if orphans:
                print("i18n: orphaned keys or leftover marks; run python tools/i18n.py prune", file=sys.stderr)
            if mismatches:
                print("i18n: placeholder mismatches; fix each translation's placeholders to match its English "
                      "and the params its calls pass", file=sys.stderr)
            if pending:
                print("i18n: missing or stale keys; translate and accept them", file=sys.stderr)
            return 1 if orphans or mismatches or pending else 0
        elif args.cmd == "prune":
            english = catalogue()
            for lang in [args.lang] if args.lang else languages():
                dropped = prune(lang, english)
                print(f"{lang}: " + (", ".join(f"{len(v)} dropped from {PRUNED[k].format(lang=lang)}"
                                               for k, v in dropped.items()) or "nothing to prune"))
        elif args.cmd == "fold":
            for lang, got in fold(branch=args.branch, main=args.main).items():
                print(f"{lang}: from its old files, {len(got['bases'])} English bases and {len(got['marked'])} "
                      f"draft marks taken into i18n/{BASE_FILE}, {len(got['unmarked'])} marks dropped as reviewed")
                for kind, label in (("marked", "mark taken"), ("unmarked", "mark dropped")):
                    for k in got[kind]:
                        print(f"  {label}: {k}")
        elif args.cmd == "ship":
            stale = ship(check=args.check)
            for path in stale:
                print(f"stale: {path} (run python build_web.py --assemble)")
            return 1 if stale else 0
        elif args.cmd == "accept":
            done = accept(args.lang, args.keys)
            print(f"i18n/{BASE_FILE}: {len(done)} {args.lang} keys accepted")
        elif args.cmd == "import-draft":
            with open(args.file, encoding="utf-8") as fh:
                draft = json.load(fh)
            if not isinstance(draft, dict):
                raise CatalogueError(f"{args.file} is not a JSON object")
            got = import_draft(args.lang, draft, args.model)
            print(f"i18n/{args.lang}.json: {len(got['taken'])} drafted keys taken, "
                  f"{len(got['kept'])} kept as a person wrote them, {len(got['refused'])} refused")
            for k, why in got["refused"].items():
                print(f"  refused: {k} ({why})")
            return 1 if got["refused"] else 0
        elif args.cmd == "reviewed":
            if not args.keys and not args.all:
                raise CatalogueError("name the reviewed keys, or give --all")
            english = catalogue()
            done = reviewed(args.lang, args.keys, english)
            print(f"i18n/{BASE_FILE}: {len(done)} {args.lang} keys reviewed, "
                  f"{len(live_marks(args.lang, english))} left")
        elif args.cmd == "glossary":
            path = _outside_repo(args.out)
            terms = glossary(args.lang)
            with open(path, "w", encoding="utf-8") as fh:
                json.dump(terms, fh, ensure_ascii=False, indent=1)
            print(f"{path}: {len(terms)} terms")
        elif args.cmd == "draft-sheet":
            terms = None if args.no_terms else glossary(args.lang)
            rows = draft_sheet(args.lang, terms=terms, review=args.review)
            if args.out:
                with open(_outside_repo(args.out), "w", encoding="utf-8") as fh:
                    json.dump(rows, fh, ensure_ascii=False, indent=1)
                print(f"{args.out}: {len(rows)} keys")
            else:
                if terms:
                    raise SystemExit("the sheet carries the game's words; give --out outside the repository, "
                                     "or --no-terms")
                json.dump(rows, out, ensure_ascii=False, indent=1)
                out.write("\n")
    except CatalogueError as exc:
        print(f"i18n: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
