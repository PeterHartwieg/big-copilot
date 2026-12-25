import json
import os
import sys
import tempfile

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")

import ba_dashboard  # noqa: E402
from ba_save import Names, load_save  # noqa: E402
from tests import cinema_fixture  # noqa: E402
from tests.es3_fixture import write_link_save  # noqa: E402

LONG_HOOD = "ba:neighborhood_garmentdistrict"
LONG_HOOD_NAME = "Bekleidungsgewerbeviertel"
SAME_IN_GERMAN = "ba:itemname_cleaningstation"
LETTUCE = {"ba:itemname_lettuce": "Beutel mit Salat", "ba:itemname_rawlettuce": "Beutel Salat"}
MARKED = {"ba:itemname_cheapflower": "Blume (günstig)", "ba:itemname_expensiveflower": "Blume (teuer)",
          "ba:itemname_classiccheapfemaleclothing": "Kleidung (klassisch, günstig, Damen)"}
WORDS = {"ba:businesstype_giftshop": "Geschenkeladen", "ba:businesstype_warehouse": "Lagerhaus",
         "ba:skill_customerservice": "Kundendienst", "ba:itemname_paperbag": "Papiertüte"}


def english() -> dict:
    with open(os.path.join(ROOT, "web", "py", "gametext.json"), encoding="utf-8") as fh:
        return json.load(fh)


def german(text: dict) -> dict:
    out = {k: f"{v} (DE)" for k, v in text.items() if k.startswith(ba_dashboard.NAME_PREFIXES)}
    out.update(LETTUCE)
    out.update(WORDS)
    out.update(MARKED)
    out[LONG_HOOD] = LONG_HOOD_NAME
    out[SAME_IN_GERMAN] = text[SAME_IN_GERMAN]
    return out


def more_findings(payload: dict, text: dict) -> None:
    gift = payload["businesses"][0]
    cinema = cinema_fixture.rows()
    grid = dict(cinema["grid"], key=gift["key"], name=gift["name"])
    findings = [dict(f, key=gift["key"], site=gift["name"]) for f in cinema["findings"]]
    wave = {"hood": LONG_HOOD, "daysLeft": 3, "count": 2, "startDay": 20, "baseline": None,
            "top": gift["key"], "sites": [{"key": gift["key"], "name": gift["name"], "revenue": 900.0}]}
    raised = ba_dashboard._alerts(payload["businesses"], payload["supply"], payload["chains"], [], [wave],
                                  findings, [grid], payload["meta"]["day"], 0.0)
    depot = next(b for b in payload["businesses"] if b["typeSlug"] == "ba:businesstype_warehouse")
    dry = [ba_dashboard._shortfall_note(
        {"slug": slug, "arrives": 36, "runsOut": "Tuesday", "cover": 2 + n, "shortBy": 1.5,
         "importPerDay": 120, "perDay": 120, "peakPerDay": 180, "covered": False, "paused": False,
         "routed": 0},
        text[slug], depot["name"], depot["key"])
        for n, slug in enumerate(("ba:itemname_paperbag", "ba:itemname_lettuce", "ba:itemname_rawlettuce"))]
    summed = ba_dashboard._condense(dry, 0.0)
    payload["alerts"] = raised["lines"] + summed["lines"]
    payload["minor"] = raised["minor"]
    payload["hourFindings"] = findings
    payload["hours"] = [grid]


def resolved(value):
    if isinstance(value, dict):
        return {k: resolved(v) for k, v in value.items()}
    if isinstance(value, list):
        return [resolved(v) for v in value]
    return ba_dashboard.plain(value)


def cut_findings(text: dict) -> list:
    slugs = list(MARKED)
    shop = {"key": "ba:street_secondavenue#10", "name": "HART. Gifts", "lines": [
        {"slug": slug, "item": text[slug], "units": 400, "rate": 300} for slug in slugs]}
    facts = {"0": {slug: {"role": "shelf", "st": "short", "why": "target", "cad": "daily", "lvl": "critical",
                          "use": 1000, "have": 200} for slug in slugs}}
    notes = ba_dashboard._shelf_notes([shop], {"facts": facts, "shops": [
        {"s": 0, "slug": slug, "peakDay": "Saturday"} for slug in slugs]}, set())
    clothing = slugs[2]
    notes += ba_dashboard._idle_notes([shop], [{
        "s": 0, "slug": clothing, "item": text[clothing], "why": "targetHigh", "target": 3000,
        "perWeek": 490, "stock": 3000, "price": 0, "value": 0, "weeks": 6, "dead": False}], set())
    return notes


def stalled(text: dict) -> dict:
    from tests.test_recipe_identity import BEER, RID, SaveStub
    water, sugar, depot = "ba:itemname_water", "ba:itemname_sugar", "depot#1"
    factory = ba_dashboard.site_key(("factory", 0))
    flow = {"index": {factory: 0, depot: 1}, "held": {}, "edges": {},
            "targets": {(factory, water): (100, depot), (factory, sugar): (100, depot)},
            "imports": {}, "shipped": lambda *a: None, "received": lambda *a: 0,
            "byDay": lambda *a: {}, "roundDays": lambda *a: [], "routed": {}, "routeOnly": {}}
    recipes = {BEER: {"slug": BEER, "item": text[BEER], "out": 30, "workstation": "bottledgoods",
                      "ingredients": [{"slug": water, "item": text[water], "per": 10},
                                      {"slug": sugar, "item": text[sugar], "per": 5}]}}
    site = ba_dashboard._factories(SaveStub([[RID]]), Names(text), [], recipes, flow,
                                   ba_dashboard.History(None), "company")["sites"][0]
    return {"line": site["lines"][0], "needs": site["needs"]}


def fixture() -> dict:
    text = english()
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, "Link Co.hsg")
        write_link_save(path)
        payload = ba_dashboard.extract(load_save(path), Names(text), None)
    more_findings(payload, text)
    return {
        "payload": payload,
        "english": resolved(payload),
        "cuts": cut_findings(text),
        "stalled": stalled(text),
        "de": ba_dashboard.name_table(text, german(text)),
        "longHood": LONG_HOOD, "longHoodName": LONG_HOOD_NAME,
        "sameInGerman": SAME_IN_GERMAN,
    }


if __name__ == "__main__":
    sys.stdout.buffer.write(json.dumps(fixture(), ensure_ascii=False).encode("utf-8"))
