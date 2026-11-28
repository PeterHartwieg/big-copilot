from __future__ import annotations

import json
import os
import sys

OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "ba_buildings.json")

HOODS = {
    "midtown",
    "hellskitchen",
    "murrayhill",
    "lowermanhattan",
    "garmentdistrict",
    "industrycity",
    "thehamptons",
}


def _write(rows: list) -> None:
    with open(OUT, "w", encoding="utf-8", newline=chr(10)) as fh:
        json.dump(rows, fh, ensure_ascii=False, separators=(",", ":"))


def _read() -> list:
    try:
        with open(OUT, encoding="utf-8") as fh:
            return json.load(fh)
    except FileNotFoundError:
        return []


def game_versions() -> dict:
    try:
        import UnityPy
    except ImportError:  # pragma: no cover - depends on the operator's machine
        raise SystemExit(
            "UnityPy is not installed. It is an owner-side dependency and must not "
            "reach the board's requirements:\n"
            "  py -m pip install --target <scratch folder outside this repo> UnityPy\n"
            "then put that folder on PYTHONPATH and run this again."
        )
    from make_demand_curves import _bundle, _game_root

    path = _bundle(_game_root(), "defaultlocalgroup_assets_buildings")
    out = {}
    for obj in UnityPy.load(path).objects:
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            tree = obj.read_typetree()
        except Exception:  # an asset whose script this build cannot resolve
            continue
        if not isinstance(tree, dict) or "BuildingVersion" not in tree:
            continue
        out[(tree["StreetName"], int(tree["StreetNumber"]))] = (
            tree["BuildingType"].removeprefix("ba:buildingtype_"),
            tree["BuildingSize"].removeprefix("ba:buildingsize_").upper(),
            int(tree["BuildingVersion"]),
            int(round(tree["totalSqm"])),
        )
    return out


def add_versions() -> None:
    rows = _read()
    if not rows:
        raise SystemExit("no ba_buildings.json to add versions to; run the companion step first")
    game = game_versions()
    missing, clash = 0, []
    for r in rows:
        found = game.get((r["s"], r["n"]))
        if not found:
            missing += 1
            r.pop("v", None)
            r.pop("q", None)
            continue
        kind, size, version, total = found
        if (kind, size) != (r["t"], r["z"]):
            clash.append(f"{r['n']} {r['s']}: table {r['t']} {r['z']}, game {kind} {size}")
        r["v"] = version
        r["q"] = total
    if clash:
        raise SystemExit("the table and the game disagree:\n  " + "\n  ".join(clash[:20]))
    _write(rows)
    print(f"ba_buildings.json: versions and totals for {len(rows) - missing} of {len(rows)} buildings, "
          f"{os.path.getsize(OUT) // 1024} KB")


def main() -> None:
    if sys.argv[1:] == ["--versions"]:
        add_versions()
        return
    if len(sys.argv) != 2:
        raise SystemExit("usage: python make_buildings.py <companion_buildings.json> | --versions")
    with open(sys.argv[1], encoding="utf-8") as fh:
        city = json.load(fh)
    kept = {(r["s"], r["n"]): {k: r[k] for k in ("v", "q") if k in r} for r in _read()}

    rows = []
    for b in city:
        hood = b["neighborhood_id"]
        if hood not in HOODS:
            raise SystemExit(
                f"unknown neighbourhood id {b['neighborhood_id']!r} on {b['id']}; "
                "add it to HOODS"
            )
        rows.append(
            {
                "s": "ba:street_" + b["id"].split("-", 1)[1],
                "n": int(b["street_number"]),
                "h": hood,
                "t": b["building_type"],
                "z": b["building_size"].removeprefix("ba:buildingsize_").upper(),
                "m": b["square_meters"],
                "x": b["traffic_index"],
            }
        )
        rows[-1].update(kept.get((rows[-1]["s"], rows[-1]["n"]), {}))
    rows.sort(key=lambda r: (r["s"], r["n"]))

    _write(rows)
    print(f"ba_buildings.json: {len(rows)} buildings, {os.path.getsize(OUT) // 1024} KB")


if __name__ == "__main__":
    main()
