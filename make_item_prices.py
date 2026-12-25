from __future__ import annotations

import json
import os
from pathlib import Path
import struct
import sys

try:
    import UnityPy  # noqa: F401
except ImportError:  # pragma: no cover - depends on the operator's machine
    raise SystemExit(
        "UnityPy is not installed. It is an owner-side dependency, like the one "
        "make_demand_curves.py needs, and must not reach the board's requirements:\n"
        "  py -m pip install --target <scratch folder outside this repo> UnityPy\n"
        "then put that folder on PYTHONPATH and run this again."
    )

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from make_demand_curves import _behaviours  # noqa: E402
from ba_save import find_game_locale  # noqa: E402


def _price(value) -> float:
    price = round(float(value or 0), 2)
    return int(price) if price == int(price) else price


def main() -> None:
    locale = find_game_locale()
    if not locale:
        raise SystemExit("could not find the installed game; set BA_LOCALE to its locale/en.json")
    streaming = Path(locale).parents[1]

    def bundle(stem):
        found = sorted(streaming.glob(f"aa/Standalone*/{stem}_*.bundle"))
        if len(found) != 1:
            raise SystemExit(f"expected one {stem} bundle, found {len(found)}")
        return str(found[0])

    items, market_prices = {}, {}
    for tree in _behaviours(bundle("defaultlocalgroup_assets_items")):
        name = tree.get("itemName")
        if not name or "defaultMarketPrice" not in tree:
            continue
        market_prices[name] = float(tree["defaultMarketPrice"])
        if tree.get("isFurniture"):
            items[name] = {"p": _price(tree["defaultMarketPrice"]), "t": int(tree.get("type") or 0)}

    materials = {}
    for tree in _behaviours(bundle("defaultlocalgroup_assets_interiormaterialpresets")):
        uuid = tree.get("uuid")
        if not uuid or "price" not in tree:
            continue
        materials[uuid] = {
            "t": int(tree.get("type") or 0),
            "p": _price(tree["price"]),
            "b": 1 if tree.get("canBePurchased") else 0,
        }

    takeover_types = sorted(
        tree["buildingType"].removeprefix("ba:buildingtype_")
        for tree in _behaviours(bundle("defaultlocalgroup_assets_buildingtypes"))
        if "ba:buildingtypetag_calculateaiownedvaluation" in (tree.get("tags") or [])
    )
    layouts = {}
    for path in sorted((streaming / "BusinessLayouts").glob("*/*/*.json")):
        layout = json.loads(path.read_text(encoding="utf-8-sig"))
        size = layout["BuildingSize"].removeprefix("ba:buildingsize_").upper()
        key = f"{layout['BusinessType']}|{size}{layout['BuildingVersion']}|{path.stem.lower()}"
        total = sum(market_prices[item["itemName"]] for item in layout["Items"])
        value = struct.unpack("f", struct.pack("f", total))[0]
        if key in layouts:
            raise SystemExit(f"duplicate business layout: {key}")
        layouts[key] = value

    if not items or not materials or not layouts or not takeover_types:
        raise SystemExit(
            f"read {len(items)} items, {len(materials)} materials, {len(layouts)} layouts "
            f"and {len(takeover_types)} takeover building types; "
            "the bundles did not parse as expected"
        )

    out = {
        "items": {name: items[name] for name in sorted(items)},
        "materials": {uuid: materials[uuid] for uuid in sorted(materials)},
        "takeover": {"types": takeover_types, "layouts": dict(sorted(layouts.items()))},
    }
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ba_item_prices.json")
    with open(path, "w", encoding="utf-8", newline=chr(10)) as fh:
        json.dump(out, fh, ensure_ascii=False, separators=(",", ":"))
    print(
        f"ba_item_prices.json: {len(out['items'])} items, "
        f"{len(out['materials'])} materials, {len(layouts)} rival layouts, {os.path.getsize(path) // 1024} KB"
    )


if __name__ == "__main__":
    main()
