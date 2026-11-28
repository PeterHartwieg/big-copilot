from __future__ import annotations

import hashlib
import json
import os
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, ROOT)

import ba_dashboard  # noqa: E402
from tests import es3_fixture  # noqa: E402
from tests import save_fixtures  # noqa: E402
from tests._seeds import under_seeds
from ba_save import Names, load_save  # noqa: E402

SNAPSHOTS = os.path.join(HERE, "fixtures", "payload_snapshot")
UPDATE = os.environ.get("UPDATE_SNAPSHOTS") == "1"
UPDATE_HINT = ("If the change is intended, regenerate the snapshots with "
               "`python tests/test_payload_snapshot.py --update`, review the diff and commit "
               "tests/fixtures/payload_snapshot/.")
WALL_CLOCK = (("meta", "generated"), ("meta", "saved"))
PLACEHOLDER = "<wall clock>"
SAVE_NAME = "payload.hsg"
MAX_DIFFS = 15


def normalise(payload: dict) -> dict:
    for path in WALL_CLOCK:
        node = payload
        for key in path[:-1]:
            node = node[key]
        if path[-1] in node:
            node[path[-1]] = PLACEHOLDER
    return payload


def dump(payload: dict) -> str:
    return json.dumps(normalise(payload), sort_keys=True, indent=1, ensure_ascii=False) + "\n"


def snapshots() -> dict:
    out = {}
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, SAVE_NAME)
        es3_fixture.write_link_save(path)
        out["link"] = dump(ba_dashboard.extract(load_save(path), Names({}), None))

        names = save_fixtures.data_names()
        history = os.path.join(tmp, "history.json")
        for day, case in ((save_fixtures.DAY, "data_day40"),
                          (save_fixtures.DAY + 7, "data_day47_history")):
            save_fixtures.write_data_save(path, day)
            out[case] = dump(ba_dashboard.extract(load_save(path), Names(dict(names)), history))
    return out


def _flatten(value, path="", out=None) -> dict:
    out = {} if out is None else out
    if isinstance(value, dict) and value:
        for key in sorted(value):
            _flatten(value[key], f"{path}.{key}" if path else key, out)
    elif isinstance(value, list) and value:
        for i, item in enumerate(value):
            _flatten(item, f"{path}[{i}]", out)
    else:
        out[path] = value
    return out


def _short(value) -> str:
    text = json.dumps(value, ensure_ascii=False)
    return text if len(text) <= 80 else text[:77] + "..."


def _top(path: str) -> str:
    return path.split(".", 1)[0].split("[", 1)[0]


def diff(expected: str, actual: str) -> str:
    old, new = _flatten(json.loads(expected)), _flatten(json.loads(actual))
    by_top = {}
    for path in list(old) + [p for p in new if p not in old]:
        if path not in new:
            line = f"  - {path}: {_short(old[path])} (gone)"
        elif path not in old:
            line = f"  + {path}: {_short(new[path])} (new)"
        elif old[path] != new[path] or type(old[path]) is not type(new[path]):
            line = f"  ~ {path}: {_short(old[path])} -> {_short(new[path])}"
        else:
            continue
        by_top.setdefault(_top(path), []).append(line)
    if not by_top:
        return "  (same values; only the text differs, e.g. key order or float format)"
    total = sum(len(lines) for lines in by_top.values())
    head = f"  {total} differing paths: " + ", ".join(f"{k}: {len(v)}" for k, v in by_top.items())
    taken = [0] * len(by_top)
    queues = list(by_top.values())
    while sum(taken) < min(MAX_DIFFS, total):
        for i, lines in enumerate(queues):
            if taken[i] < len(lines) and sum(taken) < MAX_DIFFS:
                taken[i] += 1
    shown = [line for i, lines in enumerate(queues) for line in lines[:taken[i]]]
    if total > len(shown):
        shown.append(f"  ... and {total - len(shown)} more")
    return "\n".join([head] + shown)


def read(case: str) -> str | None:
    try:
        with open(os.path.join(SNAPSHOTS, case + ".json"), encoding="utf-8") as fh:
            return fh.read().replace("\r\n", "\n")
    except FileNotFoundError:
        return None


def write_all(texts: dict) -> None:
    os.makedirs(SNAPSHOTS, exist_ok=True)
    for name in sorted(os.listdir(SNAPSHOTS)):
        if name.endswith(".json") and name[:-5] not in texts:
            os.remove(os.path.join(SNAPSHOTS, name))
            print(f"payload snapshot: removed {name}", file=sys.stderr)
    for case, text in texts.items():
        if read(case) == text:
            continue
        with open(os.path.join(SNAPSHOTS, case + ".json"), "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
        print(f"payload snapshot: rewrote {case}.json", file=sys.stderr)


class PayloadSnapshotTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.texts = snapshots()
        if UPDATE:
            write_all(cls.texts)

    def check(self, case: str):
        expected = read(case)
        if expected is None:
            self.fail(f"no snapshot for {case} in {SNAPSHOTS}. {UPDATE_HINT}")
        actual = self.texts[case]
        if actual != expected:
            self.fail(f"extract() payload for {case} differs from "
                      f"tests/fixtures/payload_snapshot/{case}.json:\n{diff(expected, actual)}\n{UPDATE_HINT}")

    def test_link_skeleton(self):
        self.check("link")

    def test_data_company_day_n(self):
        self.check("data_day40")

    def test_data_company_a_week_later_against_its_history(self):
        self.check("data_day47_history")

    def test_the_data_company_reaches_the_producers_it_is_for(self):
        day40 = json.loads(self.texts["data_day40"])
        later = json.loads(self.texts["data_day47_history"])
        self.assertTrue(day40["daily"] and day40["loans"] and day40["homes"] and day40["ownedBuildings"])
        self.assertTrue(day40["hypeExposure"] and day40["market"]["rows"] and day40["market"]["shortages"])
        self.assertIn(("⟦ba:importertypename_jetcargo|Jet Cargo Imports⟧", "ba:street_pier#1"),
                      [(s["where"], s["siteKey"]) for s in day40["market"]["shortages"]])
        self.assertTrue(day40["supply"]["factories"]["sites"] and day40["supply"]["imports"])
        self.assertTrue(day40["alerts"] and day40["staffing"])
        self.assertEqual(day40["hourFindings"], [])
        self.assertFalse(any(r.get("demandEvidence") for r in day40["staffing"]))
        self.assertIn("measured", json.dumps([r.get("basis") for r in day40["staffing"]]))
        self.assertTrue(day40["factoryStaffing"]["cap"] and day40["factoryStaffing"]["dem"])
        self.assertTrue(day40["plan"]["prices"])
        self.assertTrue(day40["trends"] and all(t["ready"] for t in day40["trends"]))
        self.assertIsNone(day40["cashFlow"])
        self.assertEqual((later["ledgerDays"], later["cashFlow"]["days"]), (2, 7))
        self.assertEqual(later["kpi"]["netWorthAsOf"], save_fixtures.DAY)
        self.assertEqual(later["market"]["trendDays"], 7)
        self.assertTrue(later["hypeExposure"])

    def test_no_machine_or_run_specific_values(self):
        for case, text in self.texts.items():
            for marker in (tempfile.gettempdir(), ROOT, os.path.expanduser("~")):
                for form in {marker, marker.replace("\\", "/"), json.dumps(marker)[1:-1]}:
                    self.assertNotIn(form, text, f"{case} holds a local path")

    def test_the_same_bytes_under_two_hash_seeds(self):
        script = ("import hashlib, json; from tests import test_payload_snapshot as t;"
                  "print(json.dumps({k: hashlib.sha256(v.encode()).hexdigest()"
                  " for k, v in t.snapshots().items()}, sort_keys=True))")
        runs = under_seeds(script, unset=("UPDATE_SNAPSHOTS",))
        self.assertEqual(runs[0], runs[1])
        ours = {k: hashlib.sha256(v.encode()).hexdigest() for k, v in self.texts.items()}
        self.assertEqual(json.loads(runs[0]), ours)


if __name__ == "__main__":
    if "--update" in sys.argv:
        sys.argv.remove("--update")
        os.environ["UPDATE_SNAPSHOTS"] = "1"
        UPDATE = True
    unittest.main()
