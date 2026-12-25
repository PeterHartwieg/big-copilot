from __future__ import annotations

import json
import os
import re
import sys
from pathlib import Path

try:
    import UnityPy
except ImportError:  # pragma: no cover - depends on the operator's machine
    raise SystemExit(
        "UnityPy is not installed. It is an owner-side dependency, like the one "
        "make_demand_curves.py needs, and must not reach the board's requirements:\n"
        "  py -m pip install --target <scratch folder outside this repo> UnityPy\n"
        "then put that folder on PYTHONPATH and run this again."
    )

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "tools"))
from make_demand_curves import _behaviours, _game_root  # noqa: E402
from make_item_prices import _price  # noqa: E402
from build_wiki_data import parse_address, site_key, street_label  # noqa: E402
from wiki_data import expand_guides  # noqa: E402

SERVICE = 4
SELF_SERVICE = 2
TICKET = "ba:itemtag_isticket"
SHORT_TAGS = {
    "ba:itemtag_isprivacytoilet": "privacy",
    "ba:itemtag_isbusinessstorage": "storage",
    "ba:itemtag_isuniformlocker": "uniform",
    "ba:itemtag_isshoppingcontainerprovider": "basket",
    "ba:itemtag_iscashregister": "register",
    "ba:itemtag_isweighingscale": "scale",
    "ba:itemtag_shelf": "shelf",
}
STORAGE_TAGS = {"ba:itemtag_isbusinessstorage", "ba:itemtag_iswarehousestorage"}
_PURCHASE = "can be purchased from the following locations"
_ADDRESS_LINK = re.compile(r"\[([^\]]+)\]\(address:\s*([^)]+)\)")


def _streaming_assets(root: str) -> Path:
    for relative in ("Big Ambitions_Data/StreamingAssets", "Data/StreamingAssets"):
        path = Path(root) / relative
        if path.is_dir():
            return path
    raise SystemExit(f"no StreamingAssets under {root}")


def _bundle(root: str, stem: str) -> str:
    found = sorted((_streaming_assets(root) / "aa").glob(f"*/{stem}_*.bundle"))
    if not found:
        raise SystemExit(f"no {stem} bundle under {root}")
    return str(found[-1])


def _behaviours_by_id(path: str) -> dict:
    out = {}
    for obj in UnityPy.load(path).objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            tree = obj.read_typetree()
        except Exception:  # an asset whose script this build cannot resolve
            continue
        if isinstance(tree, dict):
            out[obj.path_id] = tree
    return out


def _round(value) -> float:
    number = round(float(value or 0), 4)
    return int(number) if number == int(number) else number


def _names(values) -> list:
    return sorted({v for v in values or [] if v})


def _requirement_items(req: dict, by_type: dict) -> list:
    if req.get("workstationItemName"):
        return [req["workstationItemName"]]
    bit = int(req.get("itemType") or 0)
    if bit:
        return by_type.get(bit, [])
    return []


def _items(root: str):
    trees = _behaviours_by_id(_bundle(root, "defaultlocalgroup_assets_items"))
    items = {t["itemName"]: t for t in trees.values() if t.get("itemName")}
    placement = {pid: t for pid, t in trees.items() if not t.get("itemName")}
    by_type = {}
    for name, tree in items.items():
        if tree.get("isFurniture"):
            flags = int(tree.get("type") or 0)
            bit = 1
            while bit <= flags:
                if flags & bit:
                    by_type.setdefault(bit, []).append(name)
                bit <<= 1
    return items, placement, by_type


def _furniture(items: dict, placement: dict, by_type: dict, type_slugs: set) -> dict:
    out = {}
    unresolved = set()
    for name, tree in items.items():
        if not tree.get("isFurniture"):
            continue
        row = {}
        customers = int(tree.get("addedCustomersPerHour") or 0)
        if customers:
            row["c"] = customers
        holds = list(tree.get("itemsThatCanShowcase") or [])
        holds += (tree.get("producerSettings") or {}).get("itemsToProduce") or []
        if _names(holds):
            row["h"] = _names(holds)
        tags = _names(SHORT_TAGS.get(tag) for tag in tree.get("tags") or [])
        if tags:
            row["x"] = tags
        kinds = _names(tag.removeprefix("ba:itemtag_") for tag in tree.get("tags") or []
                       if tag.removeprefix("ba:itemtag_") in type_slugs)
        if kinds:
            row["bt"] = kinds
        if STORAGE_TAGS & set(tree.get("tags") or []) and int(tree.get("cargoCapacity") or 0) > 0:
            row["cc"] = int(tree["cargoCapacity"])
        needs = []
        for ref in tree.get("furnitureRequirements") or []:
            req = placement.get(ref.get("m_PathID"))
            if req is None or ref.get("m_FileID"):
                unresolved.add(str(ref))
                continue
            kinds = req.get("businessTypeNames") or ([req["businessTypeName"]] if req.get("businessTypeName") else [])
            if kinds:
                row["no" if req.get("invertResult") else "o"] = _names(k.removeprefix("ba:businesstype_") for k in kinds)
                continue
            group = _names(_requirement_items(req, by_type))
            if group and group not in needs:
                needs.append(group)
        if needs:
            row["m"] = needs
        out[name] = row
    if unresolved:
        raise SystemExit(f"furniture requirements outside the items bundle: {sorted(unresolved)}")
    return out


def _recipe_goods(items: dict) -> set:
    from ba_dashboard import Names, _recipes

    with open(os.path.join(HERE, "web", "py", "gametext.json"), encoding="utf-8") as fh:
        locale = json.load(fh)
    by_label = {}
    for slug, label in locale.items():
        if slug in items:
            by_label.setdefault(label, []).append(slug)
    recipes = _recipes(Names(locale))
    if not recipes:
        raise SystemExit("web/py/gametext.json holds no recipes; run python build_web.py first")
    out = set()
    for product, recipe in recipes.items():
        for slug, label in [(product, recipe["item"])] + [(i["slug"], i["item"]) for i in recipe["ingredients"]]:
            if slug in items:
                out.add(slug)
                continue
            match = by_label.get(label) or []
            if len(match) != 1:
                raise SystemExit(f"recipe item {slug} ({label}) matches {match} in the items bundle")
            out.add(match[0])
    return out


def _products(items: dict, types: list, goods: set = frozenset()) -> dict:
    wanted = set(goods)
    for tree in types:
        wanted.update(row.get("itemName") for row in tree.get("businessProducts") or [])
        if tree.get("hasEntranceFee"):
            wanted.add(tree.get("defaultEntranceFee"))
        if tree.get("hasWeekendOnlyEntranceFee"):
            wanted.add(tree.get("weekendOnlyEntranceFee"))
    wanted.update(n for n, t in items.items()
                  if not t.get("isFurniture") and float(t.get("productSalesRatio") or 0) > 0)
    out = {}
    for name in _names(wanted):
        tree = items.get(name)
        if tree is None:
            raise SystemExit(f"a business type sells {name}, which the items bundle does not hold")
        row = {
            "w": _price(tree.get("wholesalePrice")),
            "p": _price(tree.get("defaultMarketPrice")),
            "r": _round(tree.get("productSalesRatio")),
            "d": 1 if tree.get("isADemandedProduct") else 0,
            "s": 1 if int(tree.get("type") or 0) & SERVICE else 0,
            "k": 1 if TICKET in (tree.get("tags") or []) else 0,
        }
        if tree.get("requiresWeighing"):
            row["wg"] = 1
        hoods = list(tree.get("limitDemandToNeighbourhoods") or [])
        if hoods:
            row["l"] = hoods
        if not row["s"]:
            if int(tree.get("boxSize") or 0) > 0:
                row["bx"] = int(tree["boxSize"])
            if int(tree.get("maxOrderAmountPerImporter") or 0) > 0:
                row["mo"] = int(tree["maxOrderAmountPerImporter"])
        out[name] = row
    return out


def _requirement(tree: dict) -> dict:
    label = tree.get("businessRequirementName") or ""
    row = {"n": label.removeprefix("ba:businessrequirement_") or str(tree.get("m_Name", "")).lower()}
    if tree.get("items"):
        row["i"] = list(tree["items"])
    if tree.get("itemType"):
        row["t"] = int(tree["itemType"])
    if "squareMetersPerItem" in tree:
        row["sq"] = _round(tree["squareMetersPerItem"])
    if "maxItems" in tree:
        row["mx"] = int(tree["maxItems"])
    if tree.get("m_Name") == "AnyPrimaryProduct":
        row["any"] = 1
    if tree.get("m_Name") == "PaidLicensingFees":
        row["lic"] = 1
    return row


def _types(types: list, requirements: dict) -> dict:
    out = {}
    for tree in types:
        rq = []
        for ref in tree.get("businessRequirements") or []:
            req = requirements.get(ref.get("m_PathID"))
            if req is None:
                raise SystemExit(
                    f"{tree['businessTypeName']} points at requirement {ref}, "
                    "which the businessrequirements bundle does not hold"
                )
            rq.append(_requirement(req))
        row = {
            "b": str(tree.get("suitableBuildingType") or "").removeprefix("ba:buildingtype_"),
            "c": 1 if "ba:businesstag_allowplayercreation" in (tree.get("tags") or []) else 0,
            "i": [[p["itemName"], _round(p.get("impact"))] for p in tree.get("businessProducts") or []],
            "a": _round(tree.get("maxAmountPerProduct")),
            "p": _names(p["itemName"] for p in tree.get("businessProducts") or []
                        if float(p.get("impact") or 0) >= 1),
            "n": 1 if tree.get("acceptCustomersWithoutOrderEntries") else 0,
        }
        if tree.get("customerType") == SELF_SERVICE:
            row["ss"] = 1
        if tree.get("hasEntranceFee") and tree.get("defaultEntranceFee"):
            row["f"] = tree["defaultEntranceFee"]
        if tree.get("hasWeekendOnlyEntranceFee") and tree.get("weekendOnlyEntranceFee"):
            row["fw"] = tree["weekendOnlyEntranceFee"]
        row["dm"] = [
            [str(d["type"]).removeprefix("ba:customerdemand_"), _round(d.get("weight"))]
            for d in tree.get("customerDemandSets") or []
        ]
        row["rq"] = rq
        row["sk"] = list(tree.get("employeePrimarySkills") or [])
        out[tree["businessTypeName"]] = row
    return out


def _rival_rules(root: str, items: dict) -> dict:
    layouts = {}
    for path in sorted((_streaming_assets(root) / "BusinessLayouts").glob("*/*/*.json")):
        tree = json.loads(path.read_text(encoding="utf-8-sig"))
        products, skills = set(), []
        for piece in tree.get("Items") or []:
            purchaser = (piece.get("playerItemPurchaserSettings") or {}).get("itemName")
            if purchaser:
                products.add(purchaser)
            item = items.get(piece.get("itemName"))
            if item is None:
                raise SystemExit(f"unknown layout item {piece.get('itemName')} in {path}")
            if int(item.get("type") or 0) & 16:
                skills.extend(item.get("suitableSkills") or [])
        key = "|".join((tree["BusinessType"], tree["BuildingSize"],
                        str(tree["BuildingVersion"]), path.stem.lower()))
        layouts[key] = {"p": sorted(products), "sk": skills}
    sources = {t["businessName"]: int(t["goodsSource"])
               for t in _behaviours(_bundle(root, "defaultlocalgroup_assets_aibusinessdefaults"))
               if t.get("businessName")}
    building_types = {t["buildingType"].removeprefix("ba:buildingtype_"): {
                                 "rent": _round(t["buildingPriceMultiplierForRent"]),
                                 "physical": int("ba:buildingtypetag_sellsphysicalproducts" in (t.get("tags") or []))}
                      for t in _behaviours(_bundle(root, "defaultlocalgroup_assets_buildingtypes"))
                      if "buildingPriceMultiplierForRent" in t}
    sizes = {t["buildingSize"]: int(t["squareMeters"])
             for t in _behaviours(_bundle(root, "defaultlocalgroup_assets_buildingsizes"))
             if t.get("buildingSize")}
    settings = [t for t in _behaviours(_bundle(root, "defaultlocalgroup_assets_assets/addressables/market"))
                if "startDayToEmptyShelvesWhenThereIsAShortage" in t]
    if len(settings) != 1:
        raise SystemExit("expected one ProductMarketSettings asset")
    if not all((layouts, sources, building_types, sizes)):
        raise SystemExit("incomplete rival layouts, business defaults or building facts")
    return {"layouts": layouts, "sources": sources, "buildings": building_types,
            "sizes": sizes, "shortageDelay": int(settings[0]["startDayToEmptyShelvesWhenThereIsAShortage"])}


def _hoods(root: str) -> dict:
    out = {}
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_neighborhoods")):
        key = tree.get("neighbourhood")
        if not key or key == "ba:neighborhood_global" or "workingClassPercentage" not in tree:
            continue
        out[key] = {
            "w": _round(tree["workingClassPercentage"]),
            "m": _round(tree.get("middleClassPercentage")),
            "u": _round(tree.get("upperClassClassPercentage")),
            "ms": _round(tree.get("marketingStrength")),
            "cw": _round(tree.get("customerDemandsWeight")),
            "mi": _round(tree.get("minimumInteriorScore")),
        }
    return out


def _banks(root: str) -> dict:
    out = {}
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_buildings")):
        if "annualInterestRate" not in tree or "maxTotalLoanAmount" not in tree:
            continue
        out[tree["m_Name"]] = {
            "r": _round(tree["annualInterestRate"]),
            "y": _round(tree.get("yearsToPayLoan")),
            "x": _price(tree["maxTotalLoanAmount"]),
            "e": 1 if tree.get("allowSideQuestEmergencyLoan") else 0,
        }
    return out


def _vehicles(root: str) -> tuple[dict, list]:
    motor, non_motor = {}, []
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_vehicletypes")):
        name = tree.get("vehicleTypeName")
        if name:
            if float(tree.get("maxFuel") or 0) > 0:
                motor[name] = _price(tree.get("price"))
            else:
                non_motor.append(name)
    return motor, sorted(non_motor)


def _skills(root: str) -> dict:
    out = {}
    for tree in _behaviours(_bundle(root, "defaultlocalgroup_assets_skills")):
        if tree.get("skillName") and "baseHourlyWage" in tree:
            out[tree["skillName"]] = _round(tree["baseHourlyWage"])
    return out


def _seats(root: str) -> dict:
    out = {}
    for obj in UnityPy.load(_bundle(root, "defaultlocalgroup_assets_prefabs")).objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            script = obj.read(check_read=False).m_Script.read().m_ClassName
        except Exception:  # a component whose script this build cannot resolve
            continue
        if script in ("SeatController", "SeatFoldingController"):
            tree = obj.read_typetree()
            if tree.get("itemName") and tree.get("sittingPositions"):
                out[tree["itemName"]] = len(tree["sittingPositions"])
    return out


def _workout_types(root: str) -> dict:
    env = UnityPy.load(_bundle(root, "defaultlocalgroup_assets_prefabs"))
    exercises, controllers = {}, []
    for obj in env.objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            script = obj.read(check_read=False).m_Script.read().m_ClassName
        except Exception:  # a component whose script this build cannot resolve
            continue
        if script == "WorkoutExercise":
            exercises[obj.path_id] = int(obj.read_typetree()["workoutType"])
        elif "Workout" in script or "Treadmill" in script:
            controllers.append(obj.read_typetree())
    def trains(value):
        if isinstance(value, dict):
            if value.get("m_PathID") in exercises:
                yield exercises[value["m_PathID"]]
            for inner in value.values():
                yield from trains(inner)
        elif isinstance(value, list):
            for inner in value:
                yield from trains(inner)

    out = {}
    for tree in controllers:
        kinds = sorted(set(trains(tree)))
        if tree.get("itemName") and len(kinds) == 1:
            out[tree["itemName"]] = kinds[0]
        elif tree.get("itemName") and kinds:
            raise SystemExit(f"{tree['itemName']} trains {kinds}; the planner counts one type a machine")
    return out


def _vendors(furniture: dict) -> dict:
    with open(os.path.join(HERE, "web", "wiki-data.json"), encoding="utf-8") as fh:
        wiki = expand_guides(json.load(fh))
    with open(os.path.join(HERE, "ba_buildings.json"), encoding="utf-8") as fh:
        sites = {f"{row['s']}#{row['n']}": row for row in json.load(fh) if row.get("s")}

    sold, named = {}, {}
    for guide in (wiki.get("guides") or {}).values():
        for slug, fixture in (guide.get("FIXTURES") or {}).items():
            sold.setdefault("ba:itemname_" + slug, set()).update(fixture.get("vendors") or [])
        for key, supplier in (guide.get("SUPPLIERS") or {}).items():
            named.setdefault(key, supplier)

    link_names = {}
    for page in wiki.get("pages") or []:
        name, body = page.get("key"), page.get("body") or ""
        if name not in furniture or sold.get(name) or _PURCHASE not in body:
            continue
        section = body.split(_PURCHASE, 1)[1].split("\n\n", 1)[0]
        keys = set()
        for label, raw in _ADDRESS_LINK.findall(section):
            address = parse_address(raw)
            if not address:
                raise SystemExit(f"{name}: cannot place the vendor address {raw!r}")
            keys.add(site_key(address))
            link_names.setdefault(site_key(address), (label.strip(), address))
        sold[name] = keys

    vendors = {}
    for name, keys in sold.items():
        if name not in furniture:
            continue
        for key in keys:
            if key not in sites:
                raise SystemExit(f"{name}: vendor {key} is not in ba_buildings.json")
            if key not in vendors:
                supplier = named.get(key)
                if supplier:
                    vendors[key] = {"n": supplier["name"], "a": supplier["street"], "h": supplier["hood"]}
                else:
                    label, address = link_names[key]
                    vendors[key] = {"n": label, "a": street_label(address),
                                    "h": "ba:neighborhood_" + sites[key]["h"]}
        if keys:
            furniture[name]["v"] = sorted(keys)
    return vendors


def main() -> None:
    root = _game_root()

    items, placement, by_type = _items(root)
    types = [t for t in _behaviours(_bundle(root, "defaultlocalgroup_assets_businesstypes"))
             if t.get("businessTypeName")]
    requirements = _behaviours_by_id(_bundle(root, "defaultlocalgroup_assets_businessrequirements"))

    type_slugs = {t["businessTypeName"].removeprefix("ba:businesstype_") for t in types}
    furniture = _furniture(items, placement, by_type, type_slugs)
    for item, kind in _workout_types(root).items():
        if item in furniture:
            furniture[item]["wt"] = kind
    for item, seats in _seats(root).items():
        if item in furniture:
            furniture[item]["st"] = seats
    vendors = _vendors(furniture)
    vehicles, non_motor_vehicles = _vehicles(root)
    out = {
        "products": _products(items, types, _recipe_goods(items)),
        "furniture": furniture,
        "types": _types(types, requirements),
        "hoods": _hoods(root),
        "banks": _banks(root),
        "vendors": vendors,
        "vehicles": vehicles,
        "skills": _skills(root),
        "rival": _rival_rules(root, items),
    }
    if not all(out.values()):
        raise SystemExit(
            "read " + ", ".join(f"{len(v)} {k}" for k, v in out.items())
            + "; the bundles did not parse as expected"
        )
    out = {k: {name: v[name] for name in sorted(v)} for k, v in out.items()}
    out["nonMotorVehicles"] = non_motor_vehicles

    path = os.path.join(HERE, "ba_store_rules.json")
    with open(path, "w", encoding="utf-8", newline=chr(10)) as fh:
        json.dump(out, fh, ensure_ascii=False, separators=(",", ":"))
    print(
        "ba_store_rules.json: " + ", ".join(f"{len(v)} {k}" for k, v in out.items())
        + f", {sum(1 for f in furniture.values() if 'v' in f)} furniture with vendors, "
        f"{os.path.getsize(path) // 1024} KB"
    )


if __name__ == "__main__":
    main()
