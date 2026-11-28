from __future__ import annotations

import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)

import make_demand_curves as curves  # noqa: E402
from ba_dashboard import (  # noqa: E402
    AMENITY_DEMANDS, COST_CENTRE_TYPES, DEMANDS_NOT_MADE, EMPTY_TYPE, GLOBAL_HOOD, JOB_DEMANDS,
    MARKETING_REACH, MARKETING_STRENGTH, OFFICE_TYPES, RETAIL_TYPES, STATION_SKILLS, UNIFORM_DEMAND,
)

ITEM_PREFIX = "ba:itemname_"
BUILDING_PREFIX = "ba:buildingtype_"
PROMOTION_TAG = "ba:buildingtypetag_hasmarketingpromotion"

OTHER_TYPES = {
    "ba:businesstype_appliancestore",
    "ba:businesstype_bank",
    "ba:businesstype_cardealership",
    "ba:businesstype_casino",
    "ba:businesstype_clinic",
    "ba:businesstype_furniturestore",
    "ba:businesstype_gasstation",
    "ba:businesstype_hospital",
    "ba:businesstype_importexport",
    "ba:businesstype_interiorinstallationfirm",
    "ba:businesstype_irs",
    "ba:businesstype_marketingagency",
    "ba:businesstype_movingservice",
    "ba:businesstype_officesupplystore",
    "ba:businesstype_privatedriverservice",
    "ba:businesstype_recruitmentagency",
    "ba:businesstype_school",
    "ba:businesstype_truckgarage",
    "ba:businesstype_wholesalestore",
}


def main() -> None:
    game_root = curves._game_root()

    def read(stem: str) -> list:
        return list(curves._behaviours(curves._bundle(game_root, "defaultlocalgroup_assets_" + stem)))

    differences = 0

    def report(*parts) -> None:
        nonlocal differences
        differences += 1
        print(*parts)

    six = set(AMENITY_DEMANDS) | {UNIFORM_DEMAND}
    types = {t.get("businessTypeName"): t for t in read("businesstypes")}
    known = RETAIL_TYPES | OFFICE_TYPES | COST_CENTRE_TYPES | OTHER_TYPES | {EMPTY_TYPE}
    for name in sorted(n for n in types if n and n not in known):
        report("BUSINESS TYPE", name, "is new: the board does not know it")
    for name in sorted(RETAIL_TYPES):
        if name not in types:
            report("DEMANDS_NOT_MADE", name, "is not in the bundle")
            continue
        made = {d["type"] for d in types[name].get("customerDemandSets") or []}
        if six - made != DEMANDS_NOT_MADE.get(name, set()):
            report("DEMANDS_NOT_MADE", name, "never makes", sorted(six - made))
        extra = sorted(made - six)
        if extra:
            print("  note:", name, "also makes", extra)

    stations = {t["itemName"]: tuple(t["suitableSkills"])
                for t in read("items") if t.get("suitableSkills")}
    for item in sorted(set(stations) | set(STATION_SKILLS)):
        if stations.get(item) != STATION_SKILLS.get(item):
            report("STATION_SKILLS", item, "game", stations.get(item),
                   "board", STATION_SKILLS.get(item))

    demands = {t["demandName"]: t for t in read("jobdemands") if t.get("demandName")}
    for slug in sorted(set(demands) ^ set(JOB_DEMANDS)):
        report("JOB_DEMANDS", slug, "only in the", "game" if slug in demands else "board")
    for slug, (kind, setting, priority) in sorted(JOB_DEMANDS.items()):
        t = demands.get(slug)
        if not t:
            continue
        if t.get("priority") != priority:
            report("JOB_DEMANDS", slug, "priority", t.get("priority"), "board", priority)
        if kind in ("desk", "building"):
            items = {i[len(ITEM_PREFIX):] if i.startswith(ITEM_PREFIX) else i
                     for i in t.get("itemNames") or []}
            if items != set(setting):
                report("JOB_DEMANDS", slug, "items", sorted(items), "board", sorted(setting))

    strength = {t["neighbourhood"]: curves._round(t["marketingStrength"])
                for t in read("neighborhoods") if t.get("neighbourhood") and "marketingStrength" in t}
    strength.pop(GLOBAL_HOOD, None)
    for hood in sorted(set(strength) | set(MARKETING_STRENGTH)):
        if strength.get(hood) != MARKETING_STRENGTH.get(hood):
            report("MARKETING_STRENGTH", hood, "game", strength.get(hood), "board", MARKETING_STRENGTH.get(hood))
    reach = {t["buildingType"].removeprefix(BUILDING_PREFIX): curves._round(t["marketingReachMultiplier"])
             for t in read("buildingtypes")
             if t.get("buildingType") and PROMOTION_TAG in (t.get("tags") or []) and "marketingReachMultiplier" in t}
    for kind in sorted(set(reach) | set(MARKETING_REACH)):
        if reach.get(kind) != MARKETING_REACH.get(kind):
            report("MARKETING_REACH", kind, "game", reach.get(kind), "board", MARKETING_REACH.get(kind))

    named = len([n for n in types if n])
    print(f"{named} business types, {len(RETAIL_TYPES)} retail types, "
          f"{len(stations)} stations, {len(demands)} job demands, {len(strength)} neighbourhoods, "
          f"{len(reach)} promotion building types read; "
          f"{differences} difference(s)")


if __name__ == "__main__":
    main()
