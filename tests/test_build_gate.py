from __future__ import annotations

import json
import os
import tempfile
import unittest
from unittest import mock


import ba_save
import build_web


class BuildGateTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)

    def write(self, *parts, text=None):
        path = os.path.join(self.tmp.name, *parts)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(json.dumps({"ba:itemname_gymcovercharge": "Gym Cover Charge"})
                     if text is None else text)
        return path

    def run_main(self, env):
        with mock.patch.dict(os.environ, env, clear=True), \
                mock.patch.object(ba_save, "_LOCALE_CANDIDATES", ()):
            with self.assertRaises(SystemExit) as caught:
                build_web.main()
        return str(caught.exception)

    def test_no_game_text_says_where_it_looked(self):
        message = self.run_main({})
        self.assertIn("no game text found", message)
        self.assertIn("BA_LOCALE", message)
        self.assertIn("Looked in:", message)

    def test_the_bundle_is_refused_outright(self):
        bundle = next(p for p in ba_save._BUNDLED_LOCALES if os.path.isfile(p))
        message = self.run_main({"BA_LOCALE": bundle})
        self.assertIn("is the text this build ships", message)

    def test_a_locale_outside_an_install_is_refused(self):
        loose = self.write("Desktop", "en.json")
        message = self.run_main({"BA_LOCALE": loose})
        self.assertIn("not inside a game install", message)

    def test_an_empty_locale_is_passed_over_not_taken_for_the_game(self):
        empty = self.write(
            "Big Ambitions_Data", "StreamingAssets", "locale", "en.json", text="{}"
        )
        message = self.run_main({"BA_LOCALE": empty})
        self.assertIn("no game text found", message)
        self.assertNotIn(empty, message.split("Looked in:")[0])

    def test_the_gate_runs_before_anything_is_written(self):
        loose = self.write("Desktop", "en.json")
        with mock.patch.object(build_web, "write_public_wiki") as wiki:
            self.run_main({"BA_LOCALE": loose})
        wiki.assert_not_called()

    def test_a_refused_wiki_build_stops_with_its_message_and_takes_the_flag(self):
        from tools.build_wiki_data import wiki_data
        SourceError = wiki_data.SourceError
        self.assertIs(build_web.SourceError, SourceError)
        locale = self.write("game", "StreamingAssets", "locale", "en.json")
        with mock.patch.object(build_web, "refuse_floor_plan_gaps"), \
                mock.patch.object(build_web, "load_game_locale", return_value=(locale, {})), \
                mock.patch.object(build_web, "bundled_locale", return_value=False), \
                mock.patch.object(build_web, "game_data_dir", return_value=self.tmp.name), \
                mock.patch.object(build_web, "write_public_wiki",
                                  side_effect=SourceError("lost businesstypes-x")) as wiki:
            for allow in (False, True):
                with self.subTest(allow=allow):
                    with self.assertRaises(SystemExit) as caught:
                        build_web.main(allow_fewer_guides=allow)
                    self.assertEqual(str(caught.exception), "wiki: lost businesstypes-x")
                    self.assertIs(wiki.call_args.kwargs["allow_fewer_guides"], allow)
