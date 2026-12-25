from __future__ import annotations

import glob
import json
import os
import sys

try:
    import UnityPy
except ImportError:  # pragma: no cover - depends on the operator's machine
    raise SystemExit(
        "UnityPy is not installed. It is an owner-side dependency, like the one "
        "export_map.py needs, and must not reach the board's requirements:\n"
        "  py -m pip install --target <scratch folder outside this repo> UnityPy\n"
        "then put that folder on PYTHONPATH and run this again."
    )

BUNDLE_DIR = os.path.join(
    "Big Ambitions_Data", "StreamingAssets", "aa", "StandaloneWindows64"
)


def _game_root() -> str:
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    import ba_save

    locale = ba_save.find_game_locale()
    if not locale:
        raise SystemExit(
            "could not find the installed game. Set BA_LOCALE to its "
            "StreamingAssets/locale/en.json and run this again."
        )
    return os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(locale))))


def _bundle(root: str, stem: str) -> str:
    found = sorted(glob.glob(os.path.join(root, BUNDLE_DIR, stem + "_*.bundle")))
    if not found:
        raise SystemExit(f"no {stem} bundle under {os.path.join(root, BUNDLE_DIR)}")
    return found[-1]


def _behaviours(path: str):
    for obj in UnityPy.load(path).objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            tree = obj.read_typetree()
        except Exception:  # an asset whose script this build cannot resolve
            continue
        if isinstance(tree, dict):
            yield tree


def _round(value: float) -> float:
    return round(float(value), 4)


def _day_curve(rows: list) -> list:
    out = [1.0] * 7
    for row in rows:
        out[int(row["dayOfWeekOrdered"]) % 7] = _round(row["multiplier"])
    return out


def _hour_curve(rows: list) -> list:
    out = [0.0] * 24
    for row in rows:
        for hour in range(max(0, int(row["startingHour"])), min(24, int(row["endingHour"]))):
            out[hour] = _round(row["multiplier"])
    return out


def main() -> None:
    root = _game_root()

    types = {}
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_businesstypes")):
        name = tree.get("businessTypeName")
        if not name or "dayFactorMultipliers" not in tree:
            continue
        types[name] = {
            "d": _day_curve(tree["dayFactorMultipliers"]),
            "h": _hour_curve(tree.get("hourlyFactorMultipliers") or []),
            "p": [
                row["itemName"]
                for row in tree.get("businessProducts") or []
                if float(row.get("impact") or 0) >= 1.0
            ],
        }

    items = {}
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_items")):
        name = tree.get("itemName")
        if not name or "productSalesRatio" not in tree:
            continue
        ratio = _round(tree["productSalesRatio"])
        if ratio:
            items[name] = ratio

    if not types or not items:
        raise SystemExit(
            f"read {len(types)} business types and {len(items)} item ratios; "
            "the bundles did not parse as expected"
        )

    out = {
        "types": {name: types[name] for name in sorted(types)},
        "items": {name: items[name] for name in sorted(items)},
    }
    path = os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "ba_demand_curves.json"
    )
    with open(path, "w", encoding="utf-8", newline=chr(10)) as fh:
        json.dump(out, fh, ensure_ascii=False, separators=(",", ":"))
    print(
        f"ba_demand_curves.json: {len(out['types'])} business types, "
        f"{len(out['items'])} item ratios, {os.path.getsize(path) // 1024} KB"
    )


if __name__ == "__main__":
    main()
