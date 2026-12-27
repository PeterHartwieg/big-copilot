from contextlib import contextmanager
from pathlib import Path
import json
import os
import hashlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import build_web

ROOT = Path(__file__).resolve().parents[1]

CHECK_INPUTS = tuple(dict.fromkeys(
    build_web.STAMP_INPUTS + ("tools/wiki_topics.json",)
    + tuple(build_web.worker_assets()[1])
    + build_web.PY_COPIED + tuple(f"web/py/{name}" for name in build_web.PY_COPIED)
    + ("web/version.json", "web/index.html", "web/update.js", "web/translate/index.html", "web/wiki-data.min.json")
))

CLI_INPUTS = tuple(dict.fromkeys(
    CHECK_INPUTS
    + build_web.PY_CODE
    + ("template/board.html", "template/board.js", "template/mod-economy-model.js", "template/mod-demand-model.js", "template/open-store-model.js", "template/open-factory-model.js", "web/changelog.json", "web/map.js", "web/map.css",
       "web/wiki.js", "web/wiki.css", "web/wiki-data.json", "web/sitemap.xml", "web/robots.txt")
))
CLI_TREES = ("tools/*.py", "tools/wiki_sample.json", "web/py/*", "web/assets/**/*", "web/maps/*", "web/wiki/**/*", "i18n/*.json")


def place(root, name, data):
    path = Path(root, name)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def copy_inputs(root, names):
    for name in names:
        place(root, name, (ROOT / name).read_bytes())


def standalone(root):
    copy_inputs(root, CLI_INPUTS)
    for pattern in CLI_TREES:
        for source in sorted(ROOT.glob(pattern)):
            if source.is_file():
                place(root, source.relative_to(ROOT).as_posix(), source.read_bytes())


@contextmanager
def kept(root, *names, trees=()):
    paths = [Path(root, name) for name in names]
    for tree in trees:
        paths += [path for path in Path(root, tree).rglob("*") if path.is_file()]
    saved = {path: path.read_bytes() if path.is_file() else None for path in paths}
    try:
        yield
    finally:
        for tree in trees:
            for path in Path(root, tree).rglob("*"):
                if path.is_file() and path not in saved:
                    path.unlink()
        for path, data in saved.items():
            if data is None:
                path.unlink(missing_ok=True)
            else:
                place(root, path.relative_to(root), data)


def setUpModule():
    from tools import i18n, translation_catalogue

    memo = {}

    def remembered(module, name, key):
        original = getattr(module, name)

        def wrapper(*args, **kwargs):
            slot = (name, key(*args, **kwargs))
            if slot not in memo:
                memo[slot] = (args, kwargs, original(*args, **kwargs))
            return memo[slot][2]

        patcher = mock.patch.object(module, name, wrapper)
        patcher.start()
        unittest.addModuleCleanup(patcher.stop)

    def arg(args, kwargs, index, name, default=None):
        return args[index] if len(args) > index else kwargs.get(name, default)

    remembered(i18n, "calls", lambda: ())
    remembered(i18n, "catalogue", lambda *a, **k: (id(arg(a, k, 0, "found")), arg(a, k, 1, "where", False)))
    remembered(i18n, "passed", lambda *a, **k: id(arg(a, k, 0, "found")))
    remembered(i18n, "shipped", lambda *a, **k: (
        arg(a, k, 0, "lang"), id(arg(a, k, 1, "english")), str(arg(a, k, 2, "root", i18n.ROOT)), id(arg(a, k, 3, "params"))))
    remembered(translation_catalogue, "catalogue", lambda *a, **k: (
        arg(a, k, 0, "lang"), id(arg(a, k, 1, "found")), str(arg(a, k, 2, "root", translation_catalogue.ROOT)),
        tuple(id(v) for v in (arg(a, k, 3, "inputs") or {}).values())))


class SharedCopy(unittest.TestCase):
    @staticmethod
    def fill(root):
        raise NotImplementedError

    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        cls.root = folder.name
        cls.fill(cls.root)


def start_check(root):
    return subprocess.Popen(
        [sys.executable, str(Path(root, "build_web.py")), "--check"],
        cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )


@contextmanager
def started():
    runs = []
    try:
        yield runs
    finally:
        for run in runs:
            if run.poll() is None:
                run.kill()
            run.communicate()


def linked_copy(root, target):
    shutil.copytree(root, target, copy_function=os.link, ignore=shutil.ignore_patterns("__pycache__"))
    return target


class WebFresh(unittest.TestCase):
    def test_repository_is_fresh(self):
        stale = build_web.check()
        self.assertEqual(stale, [], f"run python build_web.py --assemble: {', '.join(stale)}")

    def test_stamp_ignores_line_endings(self):
        with tempfile.TemporaryDirectory() as lf, tempfile.TemporaryDirectory() as crlf, \
                tempfile.TemporaryDirectory() as svg_crlf:
            for name in build_web.STAMP_INPUTS:
                if name.endswith((".webp", ".wasm")):
                    raw = (ROOT / name).read_bytes()
                    for target in (lf, crlf, svg_crlf):
                        place(target, name, raw)
                    continue
                unix = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
                dos = unix.replace(b"\n", b"\r\n")
                if name.endswith(".svg"):
                    place(lf, name, unix)
                    place(crlf, name, unix)
                    place(svg_crlf, name, dos)
                    continue
                place(lf, name, unix)
                place(crlf, name, dos)
                place(svg_crlf, name, unix)
            self.assertEqual(build_web.stamp(lf), build_web.stamp(crlf))
            self.assertNotEqual(build_web.stamp(lf), build_web.stamp(svg_crlf))

    def test_worker_fetches_the_manifest_files_and_each_is_a_stamp_input(self):
        worker = (ROOT / "web/worker.js").read_text(encoding="utf-8")
        for group, expected in (("CODE_FILES", build_web.WASM_CODE), ("DATA_FILES", build_web.PY_DATA)):
            listed = re.search(r"const " + group + r" = \[([^\]]*)\]", worker)
            self.assertIsNotNone(listed)
            self.assertEqual(tuple(re.findall(r'"([^"]+)"', listed.group(1))), expected)
        for name in build_web.WASM_CODE:
            self.assertIn(f"web/py/{name}", build_web.STAMP_INPUTS)
        for name in build_web.PY_DATA:
            self.assertIn(f"web/py/{name}", build_web.STAMP_INPUTS)

    def test_manifest_hashes_exact_emitted_bytes_and_is_pinned_in_the_page(self):
        manifest, outputs = build_web.worker_assets()
        self.assertEqual(set(manifest["files"]), set(build_web.WASM_CODE + build_web.PY_DATA))
        wasm_bytes = (ROOT / "web/py/ba_wasm.wasm").read_bytes()
        entry = manifest["files"]["ba_wasm.wasm"]
        self.assertEqual(entry["sha256"], hashlib.sha256(wasm_bytes).hexdigest())
        self.assertEqual(outputs["web/" + entry["url"]], wasm_bytes)
        for name in build_web.PY_COPIED:
            self.assertEqual(build_web.read_text(str(ROOT / "web/py" / name)),
                             build_web.shipped_text(str(ROOT), name), name)
            if name not in build_web.STRIPPED:
                self.assertEqual(build_web.shipped_text(str(ROOT), name),
                                 build_web.read_text(str(ROOT / name)), name)
        for entry in (manifest["worker"], *manifest["files"].values()):
            data = outputs["web/" + entry["url"]]
            if not entry["url"].endswith(".wasm"):
                self.assertNotIn(b"\r\n", data)
            self.assertEqual(hashlib.sha256(data).hexdigest(), entry["sha256"])
            self.assertEqual((ROOT / "web" / entry["url"]).read_bytes(), data)
        html = (ROOT / "web/index.html").read_text(encoding="utf-8")
        embedded = re.search(r"window\.LEDGER_ASSETS = (.+?);</script>", html)
        self.assertEqual(json.loads(embedded.group(1)), manifest)

    def test_no_private_build_token_survives_in_the_assembled_pages(self):
        template = "".join(path.read_text(encoding="utf-8") for path in sorted((ROOT / "template").glob("board*")))
        token = re.compile(r"__[A-Z_]+__")
        private = set(token.findall((ROOT / "build_web.py").read_text(encoding="utf-8"))) - set(token.findall(template))
        self.assertTrue(private, "no private tokens read out of build_web.py")
        for page in ("web/index.html", "web/translate/index.html"):
            html = (ROOT / page).read_text(encoding="utf-8")
            if page == "web/translate/index.html":
                self.assertIn("/*__TT_SITE__*/true", html)
                html = html.replace("/*__TT_SITE__*/true", "")
            self.assertEqual(sorted(t for t in private if t in html), [], page)

    def test_standalone_render_keeps_board_code_and_styles_embedded(self):
        standalone = build_web.render(None, live=True)
        self.assertNotIn("assets/", standalone)
        self.assertNotIn("LEDGER_ASSETS", standalone)
        scripts = re.findall(r"<script>(.*?)</script>", standalone, re.S)
        styles = re.findall(r"<style>(.*?)</style>", standalone, re.S)
        self.assertTrue(any(len(code) > 100000 for code in scripts))
        self.assertTrue(any(len(code) > 100000 for code in styles))

    def test_stamp_tracks_compiler_changes_without_unrelated_dependency_cache_busts(self):
        with tempfile.TemporaryDirectory() as tmp, mock.patch.object(build_web, "STAMP_INPUTS", ("package-lock.json",)):
            lock = {"packages": {"node_modules/esbuild": {"version": "0.28.1", "integrity": "compiler-a"},
                                 "node_modules/playwright": {"version": "1.0.0"}}}
            def write():
                place(tmp, "package-lock.json", json.dumps(lock).encode("utf-8"))
            write()
            original = build_web.stamp(tmp)
            lock["packages"]["node_modules/playwright"]["version"] = "2.0.0"
            write()
            self.assertEqual(build_web.stamp(tmp), original)
            lock["packages"]["node_modules/esbuild"]["integrity"] = "compiler-b"
            write()
            self.assertNotEqual(build_web.stamp(tmp), original)


class CheckedCopy(SharedCopy):
    @staticmethod
    def fill(root):
        copy_inputs(root, CHECK_INPUTS)

    def test_stale_copy_is_reported(self):
        tmp = self.root
        with kept(tmp, "web/py/ba_store_rules.json"):
            copy = Path(tmp, "web/py/ba_store_rules.json")
            copy.write_bytes(copy.read_bytes() + b"\n")
            self.assertIn("web/py/ba_store_rules.json", build_web.check(tmp))

    def test_missing_wasm_binary_is_reported_stale(self):
        tmp = self.root
        with kept(tmp, "web/py/ba_wasm.wasm"):
            Path(tmp, "web/py/ba_wasm.wasm").unlink()
            self.assertIn("web/py/ba_wasm.wasm", build_web.check(tmp))

    def test_stale_wasm_source_fails_closed_when_cargo_is_missing(self):
        with tempfile.TemporaryDirectory() as tmp:
            place(tmp, "Cargo.toml", b"[workspace]\n")
            place(tmp, "crates/ba-wasm/src/lib.rs", b"pub fn a() {}\n")
            place(tmp, "web/py/ba_wasm.wasm", b"\x00asm\x01\x00\x00\x00")
            build_web.write_wasm_stamp(tmp, build_web.wasm_source_hash(tmp),
                                       hashlib.sha256(b"\x00asm\x01\x00\x00\x00").hexdigest(), True)
            self.assertTrue(build_web.wasm_is_fresh(tmp, str(Path(tmp, "web/py/ba_wasm.wasm")), require_opt=True))
            place(tmp, "crates/ba-wasm/src/lib.rs", b"pub fn b() {}\n")
            self.assertFalse(build_web.wasm_is_fresh(tmp, str(Path(tmp, "web/py/ba_wasm.wasm")), require_opt=False))
            with mock.patch.dict(os.environ, {}, clear=False), \
                    mock.patch("shutil.which", return_value=None), \
                    mock.patch("os.path.isfile", side_effect=lambda p: False if str(p).endswith("/cargo") else os.path.exists(p)):
                os.environ.pop("BA_WASM_PATH", None)
                with self.assertRaises(SystemExit):
                    build_web.ensure_wasm(tmp)
            with mock.patch.dict(os.environ, {"BA_WASM_PATH": str(Path(tmp, "missing.wasm"))}):
                with self.assertRaises(SystemExit):
                    build_web.ensure_wasm(tmp)
            prebuilt = place(tmp, "old.wasm", b"\x00asm\x01\x00\x00\x00OLD")
            build_web.write_wasm_stamp(tmp, build_web.wasm_source_hash(tmp),
                                       hashlib.sha256(b"\x00asm\x01\x00\x00\x00").hexdigest(), True)
            with mock.patch.dict(os.environ, {"BA_WASM_PATH": str(prebuilt)}):
                build_web.ensure_wasm(tmp)
            self.assertFalse(build_web.wasm_is_fresh(tmp, str(Path(tmp, "web/py/ba_wasm.wasm")), require_opt=True))
            self.assertFalse(build_web.wasm_is_fresh(tmp, str(Path(tmp, "web/py/ba_wasm.wasm")), require_opt=False))

    def test_the_wiki_s_compact_copy_is_checked(self):
        tmp = self.root
        served = "web/" + build_web.WIKI_SERVED
        self.assertNotIn(served, build_web.check(tmp))
        with kept(tmp, served):
            copy = Path(tmp, served)
            for broken in (copy.read_bytes().replace(b'"schemaVersion":1', b'"schemaVersion":2', 1),
                           Path(tmp, "web/wiki-data.json").read_bytes()):
                with self.subTest(size=len(broken)):
                    copy.write_bytes(broken)
                    self.assertIn(served, build_web.check(tmp))
            copy.unlink()
            self.assertIn(served, build_web.check(tmp))

    def test_generators_are_not_stamp_inputs(self):
        for generator in ("tools/build_wiki_data.py", "tools/wiki_data.py", "tools/wiki_paths.py",
                          "tools/wiki_sample.json", "tools/wiki_topics.json", "tools/i18n.py",
                          "tools/translation_catalogue.py"):
            self.assertNotIn(generator, build_web.STAMP_INPUTS)

    def test_an_edited_article_names_the_wiki_payload(self):
        tmp = self.root
        with kept(tmp, "tools/wiki_topics.json"):
            edited = Path(tmp, "tools/wiki_topics.json")
            edited.write_text(edited.read_text(encoding="utf-8").replace(
                "0.02482", "0.02483", 1), encoding="utf-8")
            self.assertIn("web/wiki-data.json", build_web.check(tmp))

    def test_unrelated_release_changes_leave_content_urls_unchanged(self):
        tmp = self.root
        with kept(tmp, "web/report.js", "web/py/ba_wasm.wasm", "ba_store_rules.json"):
            before = build_web.worker_assets(tmp)[0]
            version = build_web.stamp(tmp)
            report = Path(tmp, "web/report.js")
            report.write_bytes(report.read_bytes() + b"\n// unrelated edit\n")
            self.assertNotEqual(build_web.stamp(tmp), version)
            self.assertEqual(build_web.worker_assets(tmp)[0], before)
            for name, rel in (("ba_wasm.wasm", "web/py/ba_wasm.wasm"), ("ba_store_rules.json", "ba_store_rules.json")):
                source = Path(tmp, rel)
                original = source.read_bytes()
                source.write_bytes(original + b"\n")
                changed = build_web.worker_assets(tmp)[0]
                self.assertNotEqual(changed["files"][name], before["files"][name])
                self.assertEqual(changed["worker"], before["worker"])
                for other in before["files"]:
                    if other != name:
                        self.assertEqual(changed["files"][other], before["files"][other])
                source.write_bytes(original)

    def test_missing_modified_and_crlf_content_assets_are_stale(self):
        tmp = self.root
        assets = build_web.worker_assets()[1]
        for entry in (name for name in assets if name.endswith(("worker.js", "ba_wasm.wasm", "ba_item_prices.json")) or "/manifest-" in name):
            with self.subTest(asset=entry), kept(tmp, entry):
                asset = Path(tmp, entry)
                original = asset.read_bytes()
                asset.unlink()
                self.assertIn(entry, build_web.check(tmp))
                asset.write_bytes(original + b"modified")
                self.assertIn(entry, build_web.check(tmp))
                asset.write_bytes(original)
                self.assertNotIn(entry, build_web.check(tmp))
                if not entry.endswith(".wasm") and b"\n" in original:
                    asset.write_bytes(original.replace(b"\n", b"\r\n"))
                    self.assertIn(entry, build_web.check(tmp))

    def test_manifest_identity_ignores_checkout_line_endings(self):
        tmp = self.root
        sources = (*build_web.PY_COPIED, "web/py/gametext.json", "web/worker.js")
        with kept(tmp, *sources):
            for source in sources:
                file = Path(tmp, source)
                file.write_bytes(file.read_bytes().replace(b"\r\n", b"\n").replace(b"\n", b"\r\n"))
            self.assertEqual(build_web.worker_assets(tmp), build_web.worker_assets())


class CommandLine(SharedCopy):
    @staticmethod
    def fill(root):
        standalone(root)

    def test_command_line_reports_a_stale_copy(self):
        with tempfile.TemporaryDirectory() as siblings:
            sibling = linked_copy(self.root, Path(siblings, "stale"))
            copy = Path(sibling, "web/py/ba_store_rules.json")
            data = copy.read_bytes()
            copy.unlink()
            copy.write_bytes(data + b"\n")
            with started() as runs:
                runs += start_check(self.root), start_check(sibling)
                fresh, stale = [(*run.communicate(), run.returncode) for run in runs]
        self.assertEqual(fresh[2], 0, fresh[0] + fresh[1])
        self.assertIn("web/ is up to date", fresh[0])
        self.assertEqual(stale[2], 1, stale[0] + stale[1])
        self.assertIn("stale: web/py/ba_store_rules.json", stale[0])

    def test_command_line_reports_an_edited_template(self):
        edits = (("board.html", b"<title>"), ("board.js", b"let D = "), ("open-store-model.js", b"const OpenStoreModel = "),
                 ("open-factory-model.js", b"const OpenFactoryModel = "))
        with tempfile.TemporaryDirectory() as siblings, started() as runs:
            for name, before in edits:
                sibling = linked_copy(self.root, Path(siblings, name))
                board = Path(sibling, "template", name)
                data = board.read_bytes()
                board.unlink()
                board.write_bytes(data.replace(before, before + b"x", 1))
                runs.append(start_check(sibling))
            results = {name: (*run.communicate(), run.returncode) for (name, _before), run in zip(edits, runs)}
            for name, _before in edits:
                with self.subTest(name=name):
                    stdout, stderr, returncode = results[name]
                    self.assertEqual(returncode, 1, stdout + stderr)
                    self.assertIn("stale: web/version.json", stdout)
                    self.assertIn("stale: web/index.html", stdout)

    def test_assemble_rebuilds_what_check_compares_without_the_game(self):
        def no_game(*_args, **_kwargs):
            raise AssertionError("assemble() looked for the installed game")

        tmp = self.root
        assembled = ("web/index.html", "web/version.json", "web/sitemap.xml", "web/robots.txt", "web/wiki-data.min.json",
                     *(f"web/py/{name}" for name in build_web.PY_COPIED))
        with kept(tmp, *assembled, "web/translate/index.html", "web/wiki-data.json", "tools/wiki_topics.json",
                  trees=("web/i18n", "web/translations", "web/wiki", "web/assets")), \
                mock.patch("ba_save.load_game_locale", no_game), \
                mock.patch("ba_save.find_game_locale", no_game), \
                mock.patch("build_web.load_game_locale", no_game), \
                mock.patch("build_web.game_data_dir", no_game), \
                mock.patch("build_web.write_public_wiki", no_game), \
                mock.patch("builtins.print"):
            for name in assembled:
                Path(tmp, name).unlink()
            for tree in ("web/i18n", "web/wiki"):
                for path in sorted(Path(tmp, tree).rglob("*"), reverse=True):
                    path.unlink() if path.is_file() else path.rmdir()
            build_web.assemble(tmp)
            self.assertEqual(build_web.check(tmp), [])
            for name in assembled:
                expected = (build_web.shipped_text(tmp, name.removeprefix("web/py/")).encode("utf-8")
                            if name.startswith("web/py/") else
                            (ROOT / name).read_bytes().replace(b"\r\n", b"\n"))
                self.assertEqual(Path(tmp, name).read_bytes().replace(b"\r\n", b"\n"),
                                 expected, name)
            topics = Path(tmp, "tools/wiki_topics.json")
            topics.write_text(topics.read_text(encoding="utf-8").replace(
                "0.02482", "0.02483", 1), encoding="utf-8")
            self.assertIn("web/wiki-data.json", build_web.check(tmp))
            build_web.assemble(tmp)
            self.assertEqual(build_web.check(tmp), [])
