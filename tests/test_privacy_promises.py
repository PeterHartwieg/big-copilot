import json
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[1]
WEB = ROOT / "web"

FETCHED = re.compile(
    r"""<(?:script|img|iframe|source|video|audio)\b[^>]*\bsrc=["'](https?:)?//"""
    r"""|<link\b[^>]*\bhref=["'](https?:)?//"""
    r"""|@import\s+(?:url\()?["']?(https?:)?//"""
    r"""|url\(["']?(https?:)?//""",
    re.I,
)
PAGES = ("index.html", "impressum.html", "privacy.html", "supporters.html", "translate/index.html")
SCRIPTS = ("app.js", "worker.js", "community.js", "map.js", "wiki.js", "update.js", "report.js", "translate.js")
WASM_FILES = ("ba_wasm.wasm",)


class PrivacyPromises(unittest.TestCase):
    def test_pages_fetch_nothing_from_other_hosts(self):
        for name in PAGES + ("fonts/fonts.css",):
            with self.subTest(name=name):
                text = (WEB / name).read_text(encoding="utf-8")
                self.assertIsNone(FETCHED.search(text), f"{name} loads a third-party resource")
                self.assertNotIn("fonts.googleapis.com", text)

    def test_scripts_fetch_only_from_this_site(self):
        loopback = {"127.0.0.1", "localhost"}
        for name in SCRIPTS:
            with self.subTest(name=name):
                text = (WEB / name).read_text(encoding="utf-8")
                hosts = {host.split(":")[0] for host in re.findall(r"https?://([^/\"'`\s]+)", text)}
                hosts -= {"www.w3.org"}
                if name == "app.js":
                    self.assertTrue(hosts, "app.js should still name the game link's loopback")
                    self.assertLessEqual(hosts, loopback, "app.js names a host that is not loopback")
                else:
                    self.assertEqual(hosts, set(), f"{name} names another host")

    def test_wasm_runtime_is_served_from_this_site(self):
        worker = (WEB / "worker.js").read_text(encoding="utf-8")
        self.assertNotIn("pyodide", worker.lower())
        for name in WASM_FILES:
            with self.subTest(name=name):
                self.assertIn(f'"{name}"', worker)
                self.assertTrue((WEB / "py" / name).is_file())

    def test_wasm_binary_contains_no_personal_paths(self):
        home = Path.home().as_posix().encode("utf-8")
        for name in WASM_FILES:
            with self.subTest(name=name):
                raw = (WEB / "py" / name).read_bytes()
                for forbidden in (b"/Users/", b"/home/", b"C:\\Users\\", home):
                    if len(forbidden) > 1:
                        self.assertNotIn(forbidden, raw, f"{name} embeds personal path prefix {forbidden!r}")

    def test_font_files_exist(self):
        css = (WEB / "fonts" / "fonts.css").read_text(encoding="utf-8")
        files = set(re.findall(r"url\(([^)]+\.woff2)\)", css))
        self.assertTrue(files)
        for name in files:
            with self.subTest(name=name):
                self.assertTrue((WEB / "fonts" / name).is_file())

    def test_the_board_page_inlines_its_fonts_and_community_css(self):
        html = (WEB / "index.html").read_text(encoding="utf-8")
        self.assertIsNone(re.search(r'<link[^>]+href="/?(?:fonts/fonts|community)\.css', html))
        self.assertIn(".community-dialog", html)
        faces = set(re.findall(r"url\((fonts/[^)]+\.woff2)\)", html))
        self.assertTrue(faces)
        for name in faces:
            with self.subTest(font=name):
                self.assertTrue((WEB / name).is_file())
        preloads = re.findall(r'<link rel="preload" href="([^"]+)" as="font" type="font/woff2" crossorigin>', html)
        self.assertTrue(preloads)
        self.assertLessEqual(set(preloads), faces)

    def test_the_board_stores_no_presence_id(self):
        community = (WEB / "community.js").read_text(encoding="utf-8")
        self.assertNotIn("localStorage.setItem", community)
        self.assertNotIn("sessionStorage", community)
        self.assertNotIn("indexedDB", community)

    def test_the_site_sets_no_cookies_of_its_own(self):
        for path in [WEB / name for name in SCRIPTS + ("i18n.js",) + PAGES] + [ROOT / "ba_dashboard.py", ROOT / "ba_msg.py", ROOT / "ba_alerts.py", ROOT / "template" / "board.html", *sorted((ROOT / "template").glob("board*.js"))]:
            with self.subTest(name=path.name):
                self.assertNotIn("document.cookie", path.read_text(encoding="utf-8"))
        for path in (ROOT / "server").glob("*.mjs"):
            with self.subTest(name=path.name):
                self.assertNotRegex(path.read_text(encoding="utf-8"), r"(?i)set-cookie")

    def test_no_analytics_script(self):
        for path in (ROOT / "build_web.py", WEB / "index.html"):
            with self.subTest(name=path.name):
                text = path.read_text(encoding="utf-8")
                self.assertNotIn("cloudflareinsights", text)
                self.assertNotIn("ANALYTICS", text)

    def test_worker_keeps_no_request_logs_or_traces(self):
        config = (ROOT / "wrangler.jsonc").read_text(encoding="utf-8")
        self.assertRegex(config, r'"invocation_logs"\s*:\s*false')
        self.assertRegex(config, r'"traces"\s*:\s*\{\s*"enabled"\s*:\s*false\s*\}')

    def test_worker_keeps_every_failure_event(self):
        text = (ROOT / "wrangler.jsonc").read_text(encoding="utf-8")
        observability = json.loads(re.sub(r"(?m)^\s*//.*$", "", text))["observability"]
        self.assertEqual(observability["head_sampling_rate"], 1)
        for name in ("logs", "traces"):
            self.assertGreaterEqual(observability.get(name, {}).get("head_sampling_rate", 1), 1, name)

    def test_worker_code_logs_only_bounded_failure_events(self):
        config = (ROOT / "wrangler.jsonc").read_text(encoding="utf-8")
        self.assertNotIn("logpush", config)
        self.assertNotIn("tail_consumers", config)
        for path in (ROOT / "server").glob("*.mjs"):
            with self.subTest(name=path.name):
                source = path.read_text(encoding="utf-8")
                if path.name == "worker.mjs":
                    helper = re.search(
                        r"function reportFailure\(\{ operation, category \}\) \{(.*?)\n\}",
                        source, re.S,
                    )
                    self.assertIsNotNone(helper, "missing bounded failure helper")
                    self.assertIsNotNone(re.fullmatch(
                        r'\s*console\.error\(\{\s*'
                        r'event: "community_api_failure",\s*'
                        r'operation: \["presence", "vote", "features", "report", "translations"\]\.includes\(operation\) '
                        r'\? operation : "request",\s*'
                        r'category: \["configuration", "limiter", "database", "storage", "github"\]\.includes\(category\) '
                        r'\? category : "unexpected",\s*'
                        r'\}\);\s*', helper.group(1),
                    ), "failure event must contain only fixed, allowlisted fields")
                    source = source[:helper.start()] + source[helper.end():]
                if path.name == "discord_announcer.mjs":
                    helper = re.search(r"function report\(outcome\) \{(.*?)\n\}", source, re.S)
                    self.assertIsNotNone(helper, "missing bounded announcer event helper")
                    self.assertIsNotNone(re.fullmatch(
                        r'\s*console\.error\(\{\s*'
                        r'event: "discord_announcer",\s*'
                        r'outcome: \[(?:"[a-z_]+", )*"[a-z_]+"\]\.includes\(outcome\) \? outcome : "unexpected",\s*'
                        r'\}\);\s*', helper.group(1),
                    ), "announcer event must contain only fixed, allowlisted fields")
                    source = source[:helper.start()] + source[helper.end():]
                self.assertNotRegex(source, r"\bconsole\s*(?:\.|\[)")

    def test_daily_cleanup_is_scheduled(self):
        config = (ROOT / "wrangler.jsonc").read_text(encoding="utf-8")
        crons = re.search(r'"crons"\s*:\s*\[([^\]]*)\]', config)
        self.assertIsNotNone(crons, "wrangler.jsonc schedules no cron")
        schedules = re.findall(r'"([^"]+)"', crons.group(1))
        self.assertTrue(schedules)
        self.assertTrue(any(s.split()[2:] == ["*", "*", "*"] for s in schedules), schedules)
        worker = (ROOT / "server" / "worker.mjs").read_text(encoding="utf-8")
        handler = worker[worker.index("async scheduled("):]
        handler = handler[:handler.index("\n  },")]
        self.assertIn("DELETE FROM community_presence WHERE last_seen <=", handler)
        self.assertIn("24 * 60 * 60", handler)
        self.assertIn("DELETE FROM community_votes WHERE feature_id NOT IN", handler)

    def test_feature_request_text_and_scoped_votes_match_the_notice(self):
        notice = (ROOT / "web" / "privacy.html").read_text(encoding="utf-8")
        self.assertIn("suggested titles and descriptions appear publicly", notice)
        self.assertIn("shared only across visitor feature requests", notice)
        self.assertIn("Restoring hidden text starts voting afresh", notice)
        self.assertIn("within 30 days", notice)
        self.assertIn("permanently erase", notice)
        worker = (ROOT / "server" / "worker.mjs").read_text(encoding="utf-8")
        self.assertIn("cleanupRequestVotes(db)", worker)
        self.assertIn("cleanupRequestText(db,", worker)
        migration = (ROOT / "migrations" / "0003_feature_requests.sql").read_text(encoding="utf-8")
        self.assertIn("WHEN NEW.state IN ('hidden','retired')", migration)
        self.assertIn("DELETE FROM feature_request_votes WHERE request_id = NEW.id", migration)
        self.assertIn("ON DELETE CASCADE", migration)
        module = (ROOT / "server" / "feature_requests.mjs").read_text(encoding="utf-8")
        self.assertIn("now - 29 * 86400", module)

    def test_community_wording_request_carries_only_the_language(self):
        notice = (ROOT / "web" / "privacy.html").read_text(encoding="utf-8")
        self.assertIn("The request carries only the language code.", notice)
        loader = (ROOT / "web" / "i18n.js").read_text(encoding="utf-8")
        loader = loader[loader.index("async function ttLoadCommunity("):]
        loader = loader[:loader.index("\n}\n")]
        self.assertEqual(re.findall(r"/api/[^`]*", loader),
                         ["/api/translations/overlay?lang=${encodeURIComponent(lang)}"])
        self.assertEqual(re.findall(r"fetch\([^)]*\)", loader), ["fetch(url)"])


if __name__ == "__main__":
    unittest.main()
