import json
import sys

import ba_dashboard
from ba_dashboard import _hour_findings

KEY = "ba:street_broadwaystreet#4"
SERVICE = "ba:skill_customerservice"
PROJ = "ba:skill_projectionist"
DOOR = 150

MONDAY = {
    10: (50, 1, 2),
    12: (25, 1, 1),
    14: (5, 2, 1),
    15: (5, 2, 1),
    16: (5, 2, 1),
}


def week(value):
    return [[value] * 24 for _ in range(7)]


def role(skill, label, station, noun, rate, stations):
    return {
        "skill": skill,
        "label": label,
        "station": station,
        "stationKey": "ba:itemname_" + station.lower().replace(" ", ""),
        "noun": noun,
        "one": station.lower(),
        "many": station.lower() + "s",
        "counters": rate * stations,
        "stationCount": stations,
        "staffed": week(0),
        "onShift": week(0),
        "posts": week(0),
    }


def grid():
    service = role(SERVICE, "Customer Service", "Concessions Stand Register", None, 50, 2)
    service["stationKey"] = "ba:itemname_concessionsstandregister"
    proj = role(PROJ, "Projectionist", "Projection Booth", "projection booths", 25, 2)
    proj["stationKey"] = "ba:itemname_boothprojection"
    roles = (service, proj)
    customers = week(None)
    staffed, on_shift = week(0), week(0)
    for hour, (seen, sp, pp) in MONDAY.items():
        customers[1][hour] = float(seen)
        for post, manned, rate in ((service, sp, 50), (proj, pp, 25)):
            post["posts"][1][hour] = manned
            post["staffed"][1][hour] = manned * rate
            post["onShift"][1][hour] = manned
        staffed[1][hour] = min(r["staffed"][1][hour] for r in roles)
        on_shift[1][hour] = min(r["onShift"][1][hour] for r in roles)
    return {
        "key": KEY,
        "name": "Picture House",
        "office": False,
        "reported": True,
        "postRate": None,
        "customers": customers,
        "weeks": [0, 2, 0, 0, 0, 0, 0],
        "thin": [True, False, True, True, True, True, True],
        "staffed": staffed,
        "onShift": on_shift,
        "effective": [[min(v, DOOR) for v in row] for row in staffed],
        "door": DOOR,
        "cap": DOOR,
        "counters": min(r["counters"] for r in roles),
        "stationCount": 4,
        "basket": 20.0,
        "peak": 50,
        "roles": list(roles),
        "stations": [],
        "open": [[[0, 24]] for _ in range(7)],
    }


def rows():
    g = grid()
    g["capHours"] = len(ba_dashboard._capped_cells(g))
    business = {
        "key": KEY,
        "name": "Picture House",
        "status": "retail",
        "typeSlug": "ba:businesstype_cinema",
    }
    wages = {KEY: {SERVICE: 18.0, PROJ: 22.0}}
    findings = _hour_findings([g], [business], wages)
    return {"grid": g, "findings": findings}


if __name__ == "__main__":
    sys.stdout.write(json.dumps(rows()))
