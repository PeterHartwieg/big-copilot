import collections
import contextlib
import io
import json
import math
import os
import random
import tempfile
import unittest
import unittest.mock


import ba_dashboard  # noqa: E402
from ba_dashboard import JOB_DEMANDS, SERVICE_SKILL, SHIFT_CAP, FULL_TIME  # noqa: E402
from ba_save import Names, load_save  # noqa: E402

from tests import test_staffing as ts  # noqa: E402
from tests.test_staffing import (CLEAN_STATION, CLEANING, FIVE_DAYS, FOUR_DAYS, FULLTIME,  # noqa: E402
                                 GUARD, LOCKER, PARTTIME, REGISTER, SERVICE, employee)

COVER = {"ba:skill_cleaning": "clean", "ba:skill_securityguard": "security"}
WEEKEND = (6, 0)


def contract(employee_row: dict) -> dict:
    held = [d for d in (employee_row.get("demands") or {}).get("$items", ()) if d in JOB_DEMANDS]
    rules = [JOB_DEMANDS[slug] for slug in held]
    skills = {s["name"] for s in (employee_row.get("characterData") or {}).get("skills", {}).get("$items", ())}
    return {
        "skills": skills,
        "band": next((tuple(r[1]) for r in rules if r[0] == "hours"), None),
        "days": next((r[1] for r in rules if r[0] == "days"), None),
        "weekendsOff": any(r[0] == "daysoff" for r in rules),
        "blackouts": [tuple(w) for r in rules if r[0] == "noshift" for w in r[1]],
        "nocleaning": any(r[0] == "nocleaning" for r in rules),
        "site": ts.site_key((employee_row["assignedAddress"]["streetName"],
                             employee_row["assignedAddress"]["streetNumber"]))
        if employee_row.get("assignedAddress") else None,
    }


def contracts(save_root: dict) -> dict:
    return {e["id"]: contract(e) for e in save_root["EmployeeInstances"]["$items"]}


def week_of(row: dict, shifts) -> dict:
    out = collections.defaultdict(lambda: {"hours": 0, "days": set(),
                                           "busy": collections.defaultdict(set)})
    for s in shifts:
        if s.get("p") is None:
            continue
        mine = out[row["people"][s["p"]]["id"]]
        mine["hours"] += s["t"] - s["f"]
        mine["days"].add(s["d"])
        mine["busy"][s["d"]].update(range(s["f"], s["t"]))
    return out


def kind_of(row: dict, s: dict) -> str:
    return s.get("k", "serve")


def wanted(row: dict, plan: dict, variant: str) -> dict:
    out = collections.defaultdict(set)
    frame = plan.get("open") or row.get("open") or [[] for _ in range(7)]
    opened = [{h for a, b in frame[wd] for h in range(max(0, a), min(24, b))} for wd in range(7)]
    role_stations = set()
    counts = {}
    for role in row.get("roles") or ():
        key = role.get("key", role["skill"])
        stations = list(role.get("stations") or ())
        role_stations.update(stations)
        counts[key] = stations
    for index, station in enumerate(row["stations"]):
        if index not in role_stations and station.get("skill") in COVER:
            for wd in range(7):
                out[("cover", index, wd)] |= opened[wd]
    need = row.get("need") or {}
    basis = row.get("basis") or {}
    for key, stations in counts.items():
        for wd in range(7):
            for hour in opened[wd]:
                if variant == "full" or (variant == "open" and plan.get("complete")):
                    n = len(stations)
                elif variant == "open":
                    n = len(stations) if basis.get(key, [[None] * 24] * 7)[wd][hour] == "none" \
                        else (need.get(key) or [[0] * 24] * 7)[wd][hour]
                else:
                    n = (need.get(key) or [[0] * 24] * 7)[wd][hour]
                if int(n):
                    out[("role", key, wd, hour)] = (min(int(n), len(stations)), stations)
    return out


def problems(row: dict, plan: dict, variant: str, people: dict, site: str,
             hire: dict | None = None, coverage=True, protect=True, own_all=True,
             skilled_only=False) -> list:
    out = []
    shifts = plan["shifts"]
    manned = set()
    for s in shifts:
        length = s["t"] - s["f"]
        if not (0 < length <= SHIFT_CAP and 0 <= s["f"] and s["t"] <= 24):
            out.append(("shift", f"a {length} h line {s}"))
        for hour in range(s["f"], s["t"]):
            if (s["s"], s["d"], hour) in manned:
                out.append(("station", f"station {s['s']} manned twice day {s['d']} {hour}:00"))
            manned.add((s["s"], s["d"], hour))
    weeks = week_of(row, shifts)
    taken = collections.defaultdict(set)
    for s in shifts:
        if s.get("p") is None:
            continue
        pid = row["people"][s["p"]]["id"]
        rule = people.get(pid)
        if rule is None:
            out.append(("person", f"{pid} is nobody the save holds"))
            continue
        station = row["stations"][s["s"]]
        k = kind_of(row, s)
        if station.get("skill") and station["skill"] not in rule["skills"]:
            out.append(("skill", f"{pid} on {station.get('name')} without {station['skill']}"))
        if k == "clean" and (rule["nocleaning"] or SERVICE_SKILL in rule["skills"]):
            out.append(("cleaning", f"{pid} cleans"))
        if rule["weekendsOff"] and s["d"] in WEEKEND:
            out.append(("weekend", f"{pid} works day {s['d']}"))
        for low, high in rule["blackouts"]:
            if low < s["t"] and s["f"] < high:
                out.append(("blackout", f"{pid} works {s['f']}-{s['t']} inside {low}-{high}"))
        span = set(range(s["f"], s["t"]))
        if span & taken[(pid, s["d"])]:
            out.append(("double", f"{pid} in two places on day {s['d']}"))
        taken[(pid, s["d"])] |= span
    for pid, mine in weeks.items():
        rule = people.get(pid)
        if rule is None:
            continue
        ceiling = (rule["band"] or FULL_TIME)[1]
        if mine["hours"] > ceiling:
            out.append(("ceiling", f"{pid} {mine['hours']} h over {ceiling}"))
        if rule["days"] is not None and len(mine["days"]) > rule["days"]:
            out.append(("days", f"{pid} {len(mine['days'])} days over {rule['days']}"))
        for wd, busy in mine["busy"].items():
            if len(busy) > SHIFT_CAP:
                out.append(("day", f"{pid} {len(busy)} h on day {wd}"))
    named = {p["id"] for p in row["people"]}
    skills = {st.get("skill") for st in row["stations"]}
    here = {pid for pid, rule in people.items()
            if rule["site"] == site and (own_all or pid in named)
            and (not skilled_only or rule["skills"] & skills)} | set(weeks)
    owed_hours = {pid: (float(weeks[pid]["hours"] if pid in weeks else 0), people[pid]["band"][0])
                  for pid in here if pid in people and people[pid]["band"]
                  and (weeks[pid]["hours"] if pid in weeks else 0) < people[pid]["band"][0]}
    said_hours = {row["people"][e["p"]]["id"]: (float(e["hours"]), e["min"])
                  for e in plan.get("shortHours") or ()}
    if "shortHours" in plan and owed_hours != said_hours:
        out.append(("short", f"shortHours {said_hours} but the week owes {owed_hours}"))
    owed_days = {pid: (len(weeks[pid]["days"]) if pid in weeks else 0, people[pid]["days"])
                 for pid in here if pid in people and people[pid]["days"] is not None
                 and (len(weeks[pid]["days"]) if pid in weeks else 0) != people[pid]["days"]}
    said_days = {row["people"][e["p"]]["id"]: (e["days"], e["want"])
                 for e in plan.get("shortDays") or ()}
    if "shortDays" in plan and owed_days != said_days:
        out.append(("short", f"shortDays {said_days} but the week owes {owed_days}"))
    if coverage:
        on = collections.defaultdict(set)
        for s in shifts:
            on[(s["s"], s["d"])].update(range(s["f"], s["t"]))
        for key, want in wanted(row, plan, variant).items():
            if key[0] == "cover":
                missing = want - on[(key[1], key[2])]
                if missing:
                    out.append(("cover", f"{variant}: cover station {key[1]} day {key[2]} "
                                          f"has nobody at {sorted(missing)[:4]}"))
            else:
                n, stations = want
                have = sum(1 for index in stations if key[3] in on[(index, key[2])])
                if have < n:
                    out.append(("cover", f"{variant}: role {key[1]} day {key[2]} {key[3]}:00 "
                                          f"has {have} of {n} stations"))
    if hire is not None:
        open_rows = {i for i, s in enumerate(shifts) if s.get("p") is None}
        claimed = collections.Counter()
        for w in hire.get("hireWeeks") or ():
            busy = collections.defaultdict(set)
            hours = 0
            for slot in w["slots"]:
                i = slot["shift"]
                if i not in open_rows:
                    out.append(("hire", f"a hire week points at line {i}, which is not open"))
                    continue
                s = shifts[i]
                if (s["d"], s["f"], s["t"]) != (slot["d"], slot["f"], slot["t"]):
                    out.append(("hire", f"a hire slot {slot} is not its line {s}"))
                claimed[i] += 1
                span = set(range(slot["f"], slot["t"]))
                if span & busy[slot["d"]]:
                    out.append(("hire", "a hire in two places at once"))
                busy[slot["d"]] |= span
                hours += slot["t"] - slot["f"]
            if hours > FULL_TIME[1] or any(len(b) > SHIFT_CAP for b in busy.values()):
                out.append(("hire", f"a hire week of {hours} h breaks a cap"))
            if hours != w["hours"] or len(busy) != w["days"]:
                out.append(("hire", f"a hire week says {w['hours']} h / {w['days']} d"))
        if any(n > 1 for n in claimed.values()):
            out.append(("hire", "one open line in two hire weeks"))
        if hire.get("hireWeeks") is not None and set(claimed) != open_rows:
            out.append(("hire", f"{len(open_rows - set(claimed))} open lines no hire week holds"))
    if protect:
        current = (row.get("current") or {}).get("list") or ()
        now = week_of(row, current)
        planned = {(row["stations"][s["s"]].get("skill"), kind_of(row, s)) for s in shifts}
        keepable = keepable_weeks(row, plan, current, people)
        for pid, cur in now.items():
            rule = people.get(pid)
            if rule is None or rule["site"] != site or not cur["hours"] or pid not in keepable:
                continue
            if not any((not skill or skill in rule["skills"])
                       and not (k == "clean" and (rule["nocleaning"] or SERVICE_SKILL in rule["skills"]))
                       for skill, k in planned):
                continue
            mine = weeks.get(pid)
            if not mine:
                continue
            band, want = rule["band"], rule["days"]
            if band and mine["hours"] < band[0] and mine["hours"] < cur["hours"]:
                out.append(("kept", f"{variant}: {pid} works {cur['hours']} h here now, "
                                    f"the plan gives {mine['hours']} under {band[0]}"))
            if want is not None and abs(len(mine["days"]) - want) > abs(len(cur["days"]) - want):
                out.append(("kept", f"{variant}: {pid} works {len(cur['days'])} days now, "
                                    f"the plan {len(mine['days'])} against {want}"))
    return out


def keepable_weeks(row: dict, plan: dict, current, people: dict) -> set:
    frame = plan.get("open") or row.get("open") or [[] for _ in range(7)]
    opened = [{h for a, b in frame[wd] for h in range(max(0, a), min(24, b))} for wd in range(7)]
    role_of = {}
    for role in row.get("roles") or ():
        for index in role.get("stations") or ():
            role_of[index] = role.get("key", role["skill"])
    staffed = {role_of.get(s["s"], ("post", s["s"])) for s in plan["shifts"]}
    held = collections.Counter()
    for s in current:
        for hour in range(s["f"], s["t"]):
            held[(s["s"], s["d"], hour)] += 1
    ok, bad, day = set(), set(), collections.Counter()
    for s in current:
        if s.get("p") is None:
            continue
        pid = row["people"][s["p"]]["id"]
        rule = people.get(pid)
        station = row["stations"][s["s"]]
        day[(pid, s["d"])] += s["t"] - s["f"]
        fits = (
            rule is not None
            and set(range(s["f"], s["t"])) <= opened[s["d"]]
            and role_of.get(s["s"], ("post", s["s"])) in staffed
            and s["t"] - s["f"] <= SHIFT_CAP
            and all(held[(s["s"], s["d"], h)] == 1 for h in range(s["f"], s["t"]))
            and (not station.get("skill") or station["skill"] in rule["skills"])
            and not (kind_of(row, s) == "clean"
                     and (rule["nocleaning"] or SERVICE_SKILL in rule["skills"]))
            and not (rule["weekendsOff"] and s["d"] in WEEKEND)
            and not any(a < s["t"] and s["f"] < b for a, b in rule["blackouts"])
        )
        (ok if fits else bad).add(pid)
    bad |= {pid for (pid, _d), hours in day.items() if hours > SHIFT_CAP}
    for pid, mine in week_of(row, current).items():
        rule = people.get(pid)
        if rule and (mine["hours"] > (rule["band"] or FULL_TIME)[1]
                     or (rule["days"] is not None and len(mine["days"]) > rule["days"])):
            bad.add(pid)
    return ok - bad


def shop_plans(row: dict):
    yield "demand", row, row.get("_hire")
    if row.get("fullCover"):
        yield "full", row["fullCover"], row["fullCover"].get("_hire")
    if row.get("openCover"):
        yield "open", row["openCover"], row["openCover"].get("_hire")


def one_business_each(payload: dict) -> list:
    staff = {b["key"]: b.get("staff") for b in payload.get("businesses") or ()}
    seen = collections.defaultdict(set)
    weeks = []
    for row in payload.get("staffing") or ():
        if row.get("failed"):
            continue
        open_ = row.get("openCover")
        on = open_ if open_ and (not open_.get("complete") or not staff.get(row["key"])) else row
        weeks.append((row, on))
    weeks += [(row, row) for row in payload.get("officeStaffing") or () if not row.get("failed")]
    for rows in (payload.get("factoryStaffing") or {}).values():
        weeks += [(row, row) for row in rows if not row.get("failed")]
    for row, plan in weeks:
        for pid in week_of(row, plan["shifts"]):
            seen[pid].add(row["key"])
    return [("site", f"{pid} works at {sorted(keys)}") for pid, keys in seen.items() if len(keys) > 1]


EMPLOYEE_SHAPES = [
    (), (FULLTIME,), (PARTTIME,), (FULLTIME, FOUR_DAYS), (FULLTIME, FIVE_DAYS),
    (PARTTIME, FOUR_DAYS), ("ba:jobdemand_freeweekends",), ("ba:jobdemand_nocleaning",),
    (FULLTIME, FIVE_DAYS, "ba:jobdemand_noevenings"),
    (FULLTIME, FOUR_DAYS, "ba:jobdemand_nomornings"),
    (PARTTIME, FIVE_DAYS, "ba:jobdemand_nonights"),
    (FULLTIME, FOUR_DAYS, "ba:jobdemand_freeweekends", "ba:jobdemand_noafternoons"),
]


def scenario(rng: random.Random) -> dict:
    items, n = [], 1
    for _ in range(rng.randint(1, 3)):
        items.append((n, REGISTER))
        n += 1
    if rng.random() < .6:
        items.append((n, CLEAN_STATION))
        n += 1
    if rng.random() < .3:
        items.append((n, LOCKER))
    a, b = rng.choice([0, 6, 8, 10]), rng.choice([16, 18, 20, 22, 24])
    peak = rng.randint(5, 60)
    hourly = {h: (rng.randint(0, peak) if a <= h < b else 0) for h in range(24)}
    crew = []
    for i in range(rng.randint(1, 10)):
        skills = rng.choice([[SERVICE], [SERVICE], [CLEANING], [GUARD], [SERVICE, CLEANING],
                             [CLEANING, GUARD]])
        crew.append(employee(f"e{i}", skills, demands=rng.choice(EMPLOYEE_SHAPES),
                             here=rng.random() < .8))
    return dict(items=items, employees=crew, hourly=hourly, opens=((a, b),),
                weeks=rng.choice([0, 2, 2]))


def current_from(row: dict, plan: dict, rng: random.Random, keep=0.8) -> list:
    out = []
    for s in plan["shifts"]:
        if s.get("p") is None:
            continue
        pid = row["people"][s["p"]]["id"]
        if not pid or rng.random() > keep:
            continue
        station = row["stations"][s["s"]]
        out.append({"wd": s["d"], "employeeId": pid, "itemInstanceId": station["id"],
                    "startingHour": s["f"], "endingHour": s["t"],
                    "type": ba_dashboard.CLEANING_SHIFT if s.get("k") == "clean" else 1})
    return out


def plan_with(sc: dict, shifts=(), hourly=None) -> tuple:
    for e in sc["employees"]:
        e["assignedWeeklyHours"] = 0
    rows = ts.plan_sites([dict(items=sc["items"], hourly=hourly or sc["hourly"], opens=sc["opens"],
                               weeks=sc["weeks"], shifts=list(shifts))], sc["employees"])
    return rows[0], contracts({"EmployeeInstances": {"$items": sc["employees"]}})


class OracleSweepTest(unittest.TestCase):
    def check_row(self, row, people, label):
        self.assertFalse(row.get("failed"), label)
        for variant, plan, hire in shop_plans(row):
            found = problems(row, plan, variant, people, row["key"], hire)
            self.assertEqual(found, [], f"{label} {variant}")

    def test_the_invariant_shops(self):
        for spec in ts.RosterInvariantTest.SHOPS:
            row, crew = ts.RosterInvariantTest().shop(spec)
            people = contracts({"EmployeeInstances": {"$items": crew}})
            self.check_row(row, people, spec[0])

    def test_random_shops_and_the_weeks_they_start_from(self):
        rng = random.Random(11)
        for n in range(70):
            sc = scenario(rng)
            row, people = plan_with(sc)
            self.check_row(row, people, f"shop {n}")
            source = rng.choice([row, row["fullCover"]])
            week = current_from(row, source, rng)
            quiet = {h: c // rng.choice([2, 3, 5]) for h, c in sc["hourly"].items()}
            again, people = plan_with(sc, week, quiet)
            self.check_row(again, people, f"shop {n} again")

    def test_a_hairdresser_s_head_wash_in_every_variant(self):
        case = ts.HeadWashTest()
        for kw in (dict(weeks=0, days_open=1), dict(day=7, weeks=2, days_open=6,
                                                    hours=set(range(10, 14)))):
            for stylists in (0, 2, 6):
                row, site = case.shop(stylists, **kw)
                crew = [employee(f"p{i}", [case.STYLIST]) for i in range(stylists)]
                people = contracts({"EmployeeInstances": {"$items": crew}})
                for variant, plan, _hire in shop_plans(row):
                    hire = site["plans"].get("open") if variant == "open" else None
                    self.assertEqual(problems(row, plan, variant, people, row["key"], hire), [],
                                     (stylists, kw, variant))

    def test_offices(self):
        from tests.test_staff_hire import office_rows, lawyer
        rng = random.Random(3)
        for n in range(12):
            crew = []
            for i in range(rng.randint(0, 14)):
                person = lawyer(f"l{i:02d}", here=rng.random() < .85)
                person["demands"] = {"$items": list(rng.choice(EMPLOYEE_SHAPES))}
                crew.append(person)
            opens = rng.choice([[[[8, 20]] for _ in range(7)], [[[0, 24]] for _ in range(7)],
                                [[[9, 17]] if wd not in (6, 0) else [] for wd in range(7)]])
            _save, business, rows = office_rows(rng.randint(1, 8), opens, crew)
            people = contracts({"EmployeeInstances": {"$items": crew}})
            for row in rows:
                found = problems(row, row, "office", people, row["key"], row.get("_hire"),
                                 coverage=False, skilled_only=True)
                self.assertEqual(found, [], n)
                self.assertEqual(office_cover(row), [], n)
                opened = row["openCover"]
                self.assertEqual(problems(opened, opened, "office", people, row["key"],
                                          opened.get("_hire"), coverage=False, skilled_only=True), [], n)

    def test_factories(self):
        from tests.test_factory_staffing import People, hand_rows
        rng = random.Random(8)
        for n in range(15):
            lines = [(f"l{i}", rng.randint(1, 4), rng.choice([24, 16, 12]),
                      rng.choice([24, 12, 8, 0]), rng.choice([24, 8, 0]))
                     for i in range(rng.randint(1, 3))]
            crew = People()
            for _ in range(rng.randint(0, 6)):
                crew.add(1, demands=rng.choice(EMPLOYEE_SHAPES))
            for _ in range(rng.randint(0, 2)):
                crew.add(1, demands=rng.choice(EMPLOYEE_SHAPES), addr=None)
            rows = hand_rows(lines, crew)
            people = {r["id"]: factory_contract(r, s) for r, s in zip(crew.save_rows, crew.staff)}
            for mode, found in rows.items():
                for row in found:
                    self.assertEqual(problems(row, row, mode, people, row["key"],
                                              row.get("_hire"), coverage=False, own_all=False),
                                     [], (n, mode))
                    self.assertEqual(factory_cover(row), [], (n, mode))


def factory_contract(save_row: dict, staff_row: dict) -> dict:
    return contract({"demands": {"$items": save_row["demands"]},
                     "characterData": {"skills": {"$items": [{"name": s} for s in staff_row["skills"]]}},
                     "assignedAddress": {"streetName": staff_row["addr"][0],
                                         "streetNumber": staff_row["addr"][1]}
                     if staff_row["addr"] else None})


def office_cover(row: dict) -> list:
    computers, always = row["computers"], row["alwaysOn"]
    opened = [{h for a, b in row["open"][wd] for h in range(a, b)} for wd in range(7)]
    on = collections.defaultdict(set)
    for s in row["shifts"]:
        on[(s["s"], s["d"])].update(range(s["f"], s["t"]))
    out = []
    for index in range(computers):
        for wd in range(7):
            if index < always:
                want = set(range(24))
            elif wd not in WEEKEND or index < math.ceil(computers / 2):
                want = set(range(8, 22))
            else:
                want = set()
            missing = (want & opened[wd]) - on[(index, wd)]
            if missing:
                out.append(("cover", f"computer {index} day {wd} has nobody at {sorted(missing)[:4]}"))
    return out


def factory_cover(row: dict) -> list:
    on = collections.defaultdict(set)
    for s in row["shifts"]:
        on[(s["s"], s["d"])].update(range(s["f"], s["t"]))
    out, index = [], 0
    for line in row["lines"]:
        for _ in range(line["machines"]):
            for wd in range(7):
                missing = set(range(line["from"], line["to"])) - on[(index, wd)]
                if missing:
                    out.append(("cover", f"{line['item']} machine {index} day {wd}"))
            index += 1
    return out


def old_packer_count(lines: list) -> int:
    if not lines:
        return 0
    orders = (lambda s: (s["wd"], s["from"], s["to"], str(s["station"])),
              lambda s: (s["wd"], -(s["to"] - s["from"]), s["from"], str(s["station"])))

    def pack(count, order):
        hires = [] if count is None else [[0, [set() for _ in range(7)]] for _ in range(count)]
        for s in sorted(lines, key=order):
            span = set(range(s["from"], s["to"]))
            able = [i for i, (h, busy) in enumerate(hires)
                    if h + len(span) <= FULL_TIME[1] and len(busy[s["wd"]]) + len(span) <= SHIFT_CAP
                    and busy[s["wd"]].isdisjoint(span)]
            if count is None:
                if not able:
                    hires.append([0, [set() for _ in range(7)]])
                    able = [len(hires) - 1]
                i = able[0]
            elif able:
                i = min(able, key=lambda k: (hires[k][0], k))
            else:
                return None
            hires[i][0] += len(span)
            hires[i][1][s["wd"]] |= span
        return len(hires)

    worst = min(pack(None, order) for order in orders)
    floor = math.ceil(sum(s["to"] - s["from"] for s in lines) / FULL_TIME[1])
    for wd in range(7):
        day = [s for s in lines if s["wd"] == wd]
        if day:
            floor = max(floor, math.ceil(sum(s["to"] - s["from"] for s in day) / SHIFT_CAP),
                        max(sum(1 for s in day if s["from"] <= h < s["to"]) for h in range(24)))
    for count in range(floor, worst + 1):
        if any(pack(count, order) is not None for order in orders):
            return count
    return worst


def random_offices(seed: int, upto: int):
    from tests.test_staff_hire import office_rows, lawyer
    rng = random.Random(100 + seed)
    for n in range(upto):
        crew = []
        for i in range(rng.randint(0, 20)):
            person = lawyer(f"l{i:02d}", here=rng.random() < .85)
            person["demands"] = {"$items": list(rng.choice(EMPLOYEE_SHAPES))}
            crew.append(person)
        opens = rng.choice([[[[8, 20]] for _ in range(7)], [[[0, 24]] for _ in range(7)],
                            [[[9, 17]] if wd not in (6, 0) else [] for wd in range(7)]])
        yield n, office_rows(rng.randint(1, 10), opens, crew)[2]


class HireCountTest(unittest.TestCase):
    def old_packer_beside(self, seen: list):
        real = ba_dashboard._place_hires

        def compare(shifts, pool, state, here, before):
            rows = [dict(r) for r in shifts]
            weeks = {pid: ba_dashboard._copy_state(state[pid]) for pid in state}
            old = 0
            for skill in ba_dashboard._in_order({r["skill"] for r in rows if r["employee"] is None}):
                lines = [r for r in rows if r["employee"] is None and r["skill"] == skill]
                limit = max(1, math.ceil(sum(r["to"] - r["from"] for r in lines) / FULL_TIME[1]))
                spread = ba_dashboard._spread_open(lines, rows, pool, weeks, before, limit)
                old += old_packer_count(spread)
            out = real(shifts, pool, state, here, before)
            seen.append((sum(len(w) for w in out[1].values()), old))
            return out

        return unittest.mock.patch.object(ba_dashboard, "_place_hires", compare)

    def test_a_sweep_never_hires_more_than_the_old_packer(self):
        seen = []
        with self.old_packer_beside(seen):
            for n in (112, 143, 148, 154, 168, 185, 212, 252) + tuple(range(40)):
                sc = scenario(random.Random(1000 + n))
                row, _people = plan_with(sc)
                rng = random.Random(n)
                week = current_from(row, row, rng)
                plan_with(sc, week, {h: c // 2 for h, c in sc["hourly"].items()})
        self.assertGreater(len(seen), 80)
        self.assertEqual([pair for pair in seen if pair[0] > pair[1]], [])

    def test_an_office_sweep_never_hires_more_than_the_old_packer(self):
        seen = []
        with self.old_packer_beside(seen):
            for seed in range(8):
                for _n, _rows in random_offices(seed, 4):
                    pass
        self.assertGreater(len(seen), 20)
        self.assertEqual([pair for pair in seen if pair[0] > pair[1]], [])

    def line(self, wd, start, end):
        return {"wd": wd, "from": start, "to": end, "skill": SERVICE, "kind": "serve", "station": 1}

    def test_the_bound_holds_where_lines_can_be_cut(self):
        nine = [self.line(wd, a, a + 11) for wd in range(4) for a in (0, 11)] + [self.line(4, 0, 11)]
        self.assertLessEqual(ba_dashboard._hire_bound(nine, []), 2)
        sevens = [self.line(wd, a, a + 7) for wd in range(4) for a in (0, 7, 14)]
        self.assertLessEqual(ba_dashboard._hire_bound(sevens, []), 2)

    def test_the_bound_counts_the_room_the_staff_have(self):
        locker = [self.line(wd, a, a + 12) for wd in range(7) for a in (0, 12)]
        guard = {"band": (10, 30)}
        self.assertEqual(ba_dashboard._hire_bound(locker, [guard]), 3)

    def placed(self, lines):
        weeks = ba_dashboard._place_hires([dict(line, employee=None, name=None) for line in lines],
                                          [], {}, {"rostered": set()}, {})[1]
        return sorted(week["hours"] for found in weeks.values() for week in found)

    def test_a_line_is_cut_between_two_hires_where_it_saves_one(self):
        nine = [self.line(wd, a, a + 11) for wd in range(4) for a in (0, 11)] + [self.line(4, 0, 11)]
        self.assertEqual(self.placed(nine), [49, 50])

    def test_no_piece_under_the_shortest_split(self):
        sevens = [self.line(wd, a, a + 7) for wd in range(4) for a in (0, 7, 14)]
        self.assertEqual(len(self.placed(sevens)), 3)

    def test_the_review_s_counts(self):
        row, _ = plan_with(scenario(random.Random(1573)))
        self.assertEqual(sum(h["hire"] for h in row["headcount"].values()), 4)
        self.assertEqual(sum(h["hire"] for h in row["openCover"]["headcount"].values()), 9)
        for n, want in ((30, 7), (77, 13)):
            sc = scenario(random.Random(1000 + n))
            row, _ = plan_with(sc)
            week = current_from(row, row, random.Random(n))
            again, _ = plan_with(sc, week, {h: c // 2 for h, c in sc["hourly"].items()})
            self.assertEqual(sum(h["hire"] for h in again["fullCover"]["headcount"].values()),
                             want, n)

    def test_round_four_s_counts(self):
        sc = scenario(random.Random(1133))
        row, _ = plan_with(sc)
        week = current_from(row, row, random.Random(133))
        again, _ = plan_with(sc, week, {h: c // 2 for h, c in sc["hourly"].items()})
        self.assertEqual(sum(h["hire"] for h in again["headcount"].values()), 6)
        for n, rows in random_offices(19, 12):
            if n == 11:
                self.assertEqual([sum(h["hire"] for h in row["headcount"].values())
                                  for row in rows], [7])

    def office_hires(self, seed, n):
        for index, rows in random_offices(seed, n + 1):
            if index == n:
                return [sum(h["hire"] for h in row["headcount"].values()) for row in rows]

    def test_the_descent_asks_all_ten_tries(self):
        self.assertEqual(self.office_hires(33, 4), [3])

    def cuts_kept(self):
        real_split, real_place = ba_dashboard._split_open, ba_dashboard._place_hires
        cut, seen = set(), []

        def span(row):
            return (str(row["station"]), row["wd"], row["from"], row["to"])

        def split(rows, *rest):
            before = {id(row): span(row) for row in rows}
            real_split(rows, *rest)
            cut.update(span(row) for row in rows if before.get(id(row)) != span(row))

        def place(shifts, *rest):
            cut.clear()
            asked = {span(row) for row in shifts}
            rows, weeks = real_place(shifts, *rest)
            kept = [row for row in rows if span(row) in cut and span(row) not in asked]
            seen.append((sum(len(found) for found in weeks.values()), len(kept)))
            return rows, weeks

        stack = contextlib.ExitStack()
        stack.enter_context(unittest.mock.patch.object(ba_dashboard, "_split_open", split))
        stack.enter_context(unittest.mock.patch.object(ba_dashboard, "_place_hires", place))
        return stack, seen

    def test_no_line_is_cut_where_whole_lines_and_the_swaps_cover(self):
        for n, want in ((143, 8), (16, 5)):
            sc = scenario(random.Random(1000 + n))
            row, _ = plan_with(sc)
            week = current_from(row, row, random.Random(n))
            stack, seen = self.cuts_kept()
            with stack:
                again, _ = plan_with(sc, week, {h: c // 2 for h, c in sc["hourly"].items()})
            self.assertEqual(sum(h["hire"] for h in again["fullCover"]["headcount"].values()),
                             want, n)
            self.assertEqual([pair for pair in seen if pair[1]], [], n)

    def test_the_week_kept_cuts_in_the_order_that_covered(self):
        self.assertEqual(self.office_hires(2, 0), [19])

    def cut_between(self, hires):
        line = dict(self.line(2, 0, 12), employee=None, name=None)
        placeholders = [ba_dashboard._placeholder(SERVICE, n) for n in range(len(hires))]
        state = {}
        for hire, (hours, busy) in zip(placeholders, hires):
            state[hire["id"]] = ba_dashboard._fresh_state()
            state[hire["id"]].update(hours=float(hours), days={2})
            state[hire["id"]]["busy"][2] = set(busy)
        rows = [line]
        ba_dashboard._split_open(rows, placeholders, state, {"rostered": set()})
        return sorted((r["from"], r["to"], r["employee"] and r["employee"][-1]) for r in rows)

    def test_a_scrap_goes_only_to_somebody_already_working(self):
        pool = [dict(ba_dashboard._placeholder(SERVICE, 0), id=pid, name=pid,
                     addr=("st", 1), demands=["ba:jobdemand_fulltime"],
                     blackouts=blackouts, hire=False)
                for pid, blackouts in (("a", [(18, 22)]), ("c", []))]
        hires = [ba_dashboard._placeholder(SERVICE, 0)]
        state = {p["id"]: ba_dashboard._fresh_state() for p in pool + hires}
        rows = []
        for person, lines in ((pool[0], [(wd, 6, 14) for wd in range(1, 6)]),
                              (hires[0], [(3, 18, 22)])):
            for wd, start, end in lines:
                row = dict(self.line(wd, start, end), employee=None, name=None,
                           hours=0, fromBench=False)
                ba_dashboard._take_over(row, person, state)
                rows.append(row)
        here = {"rostered": {"a", hires[0]["id"]},
                "flex": {p["id"]: 1 for p in pool + hires}, "groups": {}}
        ba_dashboard._absorb_scraps(rows, hires, pool, state, here)
        self.assertNotIn("c", [row["employee"] for row in rows])
        self.assertEqual(rows[-1]["employee"], hires[0]["id"])

    def lifted(self, weeks, blackouts, **people):
        def person(pid, **fields):
            base = dict(ba_dashboard._placeholder(SERVICE, 0), id=pid, name=pid, addr=("st", 1),
                        demands=["ba:jobdemand_fulltime"], blackouts=blackouts.get(pid, []),
                        hire=False)
            return dict(base, **fields)
        ids = [pid for pid in weeks if pid] + [pid for pid in people if pid not in weeks]
        pool = [person(pid, **people.get(pid, {})) for pid in ids]
        state = {p["id"]: ba_dashboard._fresh_state() for p in pool}
        shifts = []
        for pid, lines in weeks.items():
            for wd, start, end in lines:
                row = dict(self.line(wd, start, end), station=1 if end <= 15 else 2,
                           employee=None, name=None, hours=0, fromBench=False)
                if pid:
                    ba_dashboard._take_over(row, next(p for p in pool if p["id"] == pid), state)
                shifts.append(row)
        here = {"rostered": {pid for pid in weeks if pid}, "flex": {p["id"]: 1 for p in pool},
                "groups": {}}
        rows, hires = ba_dashboard._place_hires(shifts, pool, state, here,
                                                {p["id"]: (0.0, 0) for p in pool})
        worked = collections.Counter()
        for row in rows:
            if row["employee"] in state:
                worked[row["employee"]] += row["to"] - row["from"]
        return worked, [week["hours"] for found in hires.values() for week in found]

    def test_nobody_is_started_on_a_scrap_to_lift_a_hire(self):
        worked, hires = self.lifted(
            {"a": [(1, 6, 14), (2, 6, 14), (6, 10, 17), (0, 6, 14)],
             None: [(6, 17, 24), (0, 16, 24)]},
            {"a": [(18, 22)], "c": [(18, 22)], "d": [(18, 22)]}, c={}, d={})
        self.assertEqual(dict(worked), {"a": 31})
        self.assertEqual(hires, [15])

    def test_a_bench_member_stands_down_before_the_site_s_own(self):
        worked, hires = self.lifted(
            {"neal": [(1, 6, 11), (2, 6, 15), (3, 6, 15), (4, 6, 15)],
             "eva": [(wd, 15, 23) for wd in range(1, 6)],
             "ricky": [(0, 6, 15), (1, 11, 15), (5, 6, 15), (6, 6, 15)],
             None: [(0, 15, 23), (6, 15, 23)]},
            {"neal": [(18, 22)], "ricky": [(18, 22)]}, neal={"addr": None})
        self.assertNotIn("neal", worked)
        self.assertEqual(worked["ricky"], 31)
        self.assertGreaterEqual(hires[0], 30)

    def test_somebody_with_no_hours_demand_is_not_trimmed_part_way(self):
        worked, hires = self.lifted(
            {"e": [(1, 6, 16), (2, 6, 16), (3, 6, 16)], None: [(6, 16, 24), (0, 16, 24)]},
            {"e": [(18, 22)]}, e={"band": None, "demands": []})
        self.assertNotIn("e", worked)
        self.assertEqual(hires, [46])

    def test_without_a_full_week_to_trim_a_week_with_no_demand_gives(self):
        worked, hires = self.lifted(
            {"e": [(6, 6, 16), (0, 6, 16), (1, 6, 16), (2, 6, 10)],
             None: [(6, 16, 24), (0, 16, 24)]},
            {"e": [(18, 22)]}, e={"band": None, "demands": []})
        self.assertEqual(hires, [30])
        self.assertEqual(dict(worked), {"e": 20})

    def test_a_part_timer_is_stood_down_rather_than_trimmed(self):
        worked, hires = self.lifted(
            {"p": [(wd, 6, 13) for wd in range(1, 5)], None: [(6, 16, 24), (0, 16, 24)]},
            {"p": [(18, 22)]}, p={"band": (10, 30), "demands": ["ba:jobdemand_parttime"]})
        self.assertEqual(hires, [44])
        self.assertNotIn("p", worked)

    def test_hires_level_between_themselves(self):
        worked, hires = self.lifted(
            {"f": [(wd, 6, 14) for wd in range(2, 6)],
             None: [(6, 12, 24), (0, 12, 24), (6, 16, 24), (0, 16, 24)]},
            {"f": [(18, 22)]})
        self.assertEqual(len(hires), 2)
        self.assertTrue(all(hours >= 30 for hours in hires), hires)
        self.assertTrue(all(hours >= 30 for hours in worked.values()), worked)

    def test_idle_people_with_no_demands_take_no_scrap(self):
        worked, hires = self.lifted(
            {"a": [(1, 6, 14), (2, 6, 14), (6, 10, 17), (0, 6, 14)],
             None: [(6, 17, 24), (0, 16, 24)]},
            {"a": [(18, 22)], "c": [(18, 22)], "d": [(18, 22)]},
            c={"band": None, "demands": []}, d={"band": None, "demands": []})
        self.assertEqual(dict(worked), {"a": 31})
        self.assertEqual(hires, [15])

    def test_a_hire_week_takes_hours_off_the_longest_week(self):
        worked, hires = self.lifted({"a": [(wd, 6, 15) for wd in range(5)],
                                     None: [(5, 15, 23), (6, 15, 23)]}, {"a": [(18, 22)]})
        self.assertEqual(hires, [30])
        self.assertEqual(dict(worked), {"a": 31})

    def test_a_short_hire_week_is_lifted_to_full_time(self):
        worked, hires = self.lifted(
            {"neal": [(1, 6, 11), (2, 6, 15), (3, 6, 15), (4, 6, 15)],
             "eva": [(wd, 15, 23) for wd in range(1, 6)],
             "ricky": [(0, 6, 15), (1, 11, 15), (5, 6, 15), (6, 6, 15)],
             None: [(0, 15, 23), (6, 15, 23)]},
            {"neal": [(18, 22)], "ricky": [(18, 22)]})
        self.assertEqual(len(hires), 1)
        self.assertGreaterEqual(hires[0], 30)
        self.assertNotIn("ricky", worked)
        self.assertTrue(all(hours >= 30 for hours in worked.values()), worked)
        self.assertEqual(sum(worked.values()) + sum(hires), 119)

    def test_a_piece_either_end_of_the_line(self):
        self.assertEqual(self.cut_between([(44, range(5, 9)), (43, range(0, 4))]),
                         [(0, 5, "0"), (5, 12, "1")])

    def test_every_cut_point_is_asked(self):
        self.assertEqual(self.cut_between([(42, {7}), (42, {5})]),
                         [(0, 7, "0"), (7, 12, "1")])

    def test_the_review_s_three_shops_hire_what_main_did(self):
        for n, main in ((154, 2), (185, 2), (212, 5)):
            row, _people = plan_with(scenario(random.Random(1000 + n)))
            self.assertLessEqual(sum(h["hire"] for h in row["headcount"].values()), main, n)


class OracleSnapshotTest(unittest.TestCase):
    def payloads(self):
        from tests import es3_fixture
        from tests import save_fixtures
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "payload.hsg")
            es3_fixture.write_link_save(path)
            save = load_save(path)
            yield "link", save, ba_dashboard.extract(save, Names({}), None)
            names = save_fixtures.data_names()
            history = os.path.join(tmp, "history.json")
            for day in (save_fixtures.DAY, save_fixtures.DAY + 7):
                save_fixtures.write_data_save(path, day)
                save = load_save(path)
                yield f"day {day}", save, ba_dashboard.extract(save, Names(dict(names)), history)

    def test_every_plan_in_the_payload(self):
        checked = 0
        for label, save, payload in self.payloads():
            people = {}
            for e in save.items(save.root.get("EmployeeInstances")):
                addr = save.address(e.get("assignedAddress"))
                char = ba_dashboard._character(save, e)
                people[e.get("id")] = {
                    "skills": {s["skill"] for s in ba_dashboard._skill_rows(char)},
                    **{k: v for k, v in contract({"demands": {"$items": [
                        d for d in save.items(e.get("demands")) if isinstance(d, str)]}}).items()
                       if k not in ("skills", "site")},
                    "site": ts.site_key(addr) if addr else None,
                }
            hiring = {site["key"]: site for site in payload["hiring"]["sites"]}
            names = {"demand": "demand", "full": None, "open": "open"}
            for row in payload["staffing"]:
                if row.get("failed"):
                    continue
                site = hiring.get(row["key"]) or {"plans": {}}
                for variant, plan, _ in shop_plans(row):
                    hire = site["plans"].get(names[variant]) if names[variant] else None
                    self.assertEqual(problems(row, plan, variant, people, row["key"], hire), [],
                                     (label, row["name"], variant))
                    checked += 1
            for row in payload.get("officeStaffing") or ():
                if row.get("failed"):
                    continue
                hire = (hiring.get(row["key"]) or {"plans": {}})["plans"].get("office")
                self.assertEqual(problems(row, row, "office", people, row["key"], hire,
                                          coverage=False, skilled_only=True)
                                 + office_cover(row), [], label)
                checked += 1
            for mode, rows in (payload.get("factoryStaffing") or {}).items():
                for row in rows:
                    if row.get("failed"):
                        continue
                    hire = (hiring.get(row["key"]) or {"plans": {}})["plans"].get(mode)
                    self.assertEqual(problems(row, row, mode, people, row["key"], hire,
                                              coverage=False, own_all=False)
                                     + factory_cover(row), [], label)
                    checked += 1
            self.assertEqual(one_business_each(payload), [], label)
        self.assertGreater(checked, 5)


class PlannerFailureTest(unittest.TestCase):
    def setUp(self):
        ba_dashboard._PLAN_FAILURES_SAID.clear()
        self.addCleanup(ba_dashboard._PLAN_FAILURES_SAID.clear)

    def extract(self, data=False):
        from tests import es3_fixture
        from tests import save_fixtures
        with tempfile.TemporaryDirectory() as tmp:
            path = os.path.join(tmp, "payload.hsg")
            if data:
                save_fixtures.write_data_save(path, save_fixtures.DAY)
                names = Names(dict(save_fixtures.data_names()))
            else:
                es3_fixture.write_link_save(path)
                names = Names({})
            return ba_dashboard.extract(load_save(path), names, os.path.join(tmp, "history.json"))

    def broken(self, name, call, times=1):
        err = io.StringIO()
        with unittest.mock.patch.object(ba_dashboard, name, side_effect=ValueError("planner broke")), \
                contextlib.redirect_stderr(err):
            out = [call() for _ in range(times)]
        return out[-1], err.getvalue()

    def assertSaid(self, rows, err):
        self.assertTrue(rows)
        for row in rows:
            self.assertTrue(row["failed"], row)
            self.assertTrue(row["error"].startswith("ValueError: planner broke"), row["error"])
        self.assertEqual(err.count("Traceback (most recent call last)"),
                         len({row["error"] for row in rows}), err)
        self.assertIn("planner broke", err)

    def test_a_shop_whose_demand_plan_fails(self):
        payload, err = self.broken("_plan_site", self.extract, times=2)
        self.assertSaid(payload["staffing"], err)
        self.assertEqual(err.count("could not plan"), 1, err)

    def test_a_shop_whose_full_cover_fails(self):
        payload, err = self.broken("_finish_site", self.extract)
        self.assertSaid(payload["staffing"], err)

    def test_a_factory_whose_plan_fails(self):
        payload, err = self.broken("_factory_site_plan", lambda: self.extract(data=True))
        rows = [row for mode in ba_dashboard.SIZING_MODES for row in payload["factoryStaffing"][mode]]
        self.assertSaid(rows, err)

    def test_an_office_whose_plan_fails(self):
        from tests.test_office_demand import plan
        (row, _, _), err = self.broken("_office_site_plan", plan)
        self.assertSaid([row], err)

    def test_the_fixtures_plan_without_failures(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            payload = self.extract(data=True)
        rows = (payload["staffing"] + list(payload.get("officeStaffing") or ())
                + [row for rows in payload["factoryStaffing"].values() for row in rows])
        self.assertEqual([row for row in rows if row.get("failed") or "error" in row], [])
        self.assertNotIn("could not plan", err.getvalue())


class OracleControlTest(unittest.TestCase):
    def good(self):
        spec = ts.RosterInvariantTest.SHOPS[2]
        row, crew = ts.RosterInvariantTest().shop(spec)
        people = contracts({"EmployeeInstances": {"$items": crew}})
        self.assertEqual(problems(row, row, "demand", people, row["key"], row["_hire"]), [])
        return row, people

    def kinds(self, row, plan, people, variant="demand", hire=None):
        return {kind for kind, _text in problems(row, plan, variant, people, row["key"], hire)}

    def staffed(self, row, who):
        index = next(i for i, p in enumerate(row["people"]) if p["id"] == who)
        return [s for s in row["shifts"] if s.get("p") == index]

    def test_a_thirteen_hour_line(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        s = next(s for s in broken["shifts"] if s.get("p") is not None)
        s["f"], s["t"] = 0, 13
        self.assertIn("shift", self.kinds(broken, broken, people))

    def test_a_line_twice(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        broken["shifts"].append(dict(next(s for s in broken["shifts"] if s.get("p") is not None)))
        found = self.kinds(broken, broken, people)
        self.assertIn("station", found)
        self.assertIn("double", found)

    def test_a_weekend_for_free_weekends(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        s = self.staffed(broken, "f")[0]
        s["d"] = 6
        self.assertIn("weekend", self.kinds(broken, broken, people))

    def test_a_server_on_cleaning(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        s = self.staffed(broken, "a")[0]
        s["k"] = "clean"
        self.assertIn("cleaning", self.kinds(broken, broken, people))

    def test_a_blackout(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        s = self.staffed(broken, "c")[0]
        s["f"], s["t"] = 13, 17
        self.assertIn("blackout", self.kinds(broken, broken, people))

    def test_a_short_week_left_unsaid(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        mine = self.staffed(broken, "d")
        broken["shifts"] = [s for s in broken["shifts"] if s not in mine[1:]]
        for s in mine[1:]:
            broken["shifts"].append(dict(s, p=None))
        self.assertIn("short", self.kinds(broken, broken, people))

    def test_a_station_hour_with_no_line(self):
        row, people = self.good()
        broken = json.loads(json.dumps(row))
        broken["shifts"] = [s for s in broken["shifts"] if s.get("k") != "security"]
        self.assertIn("cover", self.kinds(broken, broken, people))

    def test_a_hire_week_on_a_staffed_line(self):
        row, people = self.good()
        hire = json.loads(json.dumps(row["_hire"]))
        if not hire["hireWeeks"]:
            hire["hireWeeks"] = [{"skill": SERVICE, "hours": 0, "days": 0, "slots": []}]
        staffed = next(i for i, s in enumerate(row["shifts"]) if s.get("p") is not None)
        s = row["shifts"][staffed]
        hire["hireWeeks"][0]["slots"].append({"shift": staffed, "d": s["d"], "f": s["f"],
                                              "t": s["t"], "station": None})
        self.assertIn("hire", self.kinds(row, row, people, hire=hire))

    def test_without_the_head_wash_fix_the_open_plan_leaves_it_empty(self):
        case = ts.HeadWashTest()

        def by_skill(need, grid):
            stations = collections.Counter(s["skill"] for s in grid["stations"])
            out = {}
            for skill, row in need.items():
                cells = [list(day) for day in row["need"]]
                basis = [list(day) for day in row["basis"]]
                count = stations.get(skill, 0)
                for wd in range(7):
                    for start, end in grid["open"][wd]:
                        for hour in range(max(0, start), min(24, end)):
                            if count and basis[wd][hour] == "none":
                                cells[wd][hour] = count
                                basis[wd][hour] = "open"
                out[skill] = dict(row, need=cells, basis=basis)
            return out

        for patched in (False, True):
            with unittest.mock.patch.object(ba_dashboard, "_open_floor",
                                            by_skill if patched else ba_dashboard._open_floor):
                row, _site = case.shop(2, weeks=0, days_open=1)
            crew = contracts({"EmployeeInstances": {"$items": [
                employee(f"p{i}", [case.STYLIST]) for i in range(2)]}})
            found = {k for k, _t in problems(row, row["openCover"], "open", crew, row["key"])}
            self.assertEqual("cover" in found, patched)

    def stub(self):
        crew = [employee("a", [SERVICE], demands=(FULLTIME,)),
                employee("b", [SERVICE], demands=(FULLTIME,))]
        shifts = [{"wd": wd, "employeeId": who, "itemInstanceId": reg, "startingHour": 8,
                   "endingHour": 16, "type": 1}
                  for who, reg, days in (("a", 1, (0, 1, 2, 3)), ("b", 2, (3, 4, 5, 6)))
                  for wd in days]
        sc = dict(items=[(1, REGISTER), (2, REGISTER)], employees=crew,
                  hourly={h: (12 if 8 <= h < 16 else 0) for h in range(24)}, opens=((8, 16),),
                  weeks=2)
        return sc, shifts

    def test_without_the_rule_for_existing_staff_a_week_is_cut_short(self):
        sc, shifts = self.stub()
        row, people = plan_with(sc, shifts)
        self.assertEqual({k for k, _t in problems(row, row, "demand", people, row["key"])}
                         & {"kept"}, set())
        with unittest.mock.patch.object(ba_dashboard, "_weeks_now", lambda current, pool: {}):
            row, people = plan_with(sc, shifts)
        self.assertIn("kept", {k for k, _t in problems(row, row, "demand", people, row["key"])})

    def test_no_hours_at_all_is_not_worse_off(self):
        sc, shifts = self.stub()
        row, people = plan_with(sc, shifts)
        emptied = json.loads(json.dumps(row))
        b = next(i for i, p in enumerate(emptied["people"]) if p["id"] == "b")
        emptied["shifts"] = [x for x in emptied["shifts"] if x.get("p") != b]
        emptied["shortHours"] = [{"p": b, "hours": 0.0, "min": 30, "planned": True}]
        self.assertEqual({k for k, _t in problems(emptied, emptied, "demand", people,
                                                  emptied["key"], coverage=False)}, set())

    def test_a_hire_ranks_after_every_real_person(self):
        real = {"id": "r", "name": "R", "skills": {SERVICE, CLEANING}, "wage": 9.0, "addr": ("x", 1),
                "demands": [], "band": None, "days": None, "weekendsOff": False, "blackouts": [],
                "nocleaning": False, "training": False, "now": 0, "home": set(), "desks": []}
        hire = ba_dashboard._placeholder(SERVICE, 0)
        slot = {"wd": 1, "from": 8, "to": 16, "skill": SERVICE, "kind": "serve", "station": 1}
        state = {"r": ba_dashboard._fresh_state(), hire["id"]: ba_dashboard._fresh_state()}
        here = {"groups": {}, "rostered": {hire["id"]}, "flex": {"r": 2, hire["id"]: 1}}
        self.assertLess(ba_dashboard._placement_rank(real, state["r"], slot, here),
                        ba_dashboard._placement_rank(hire, state[hire["id"]], slot, here))
        self.assertIs(ba_dashboard._best_for(slot, [hire, real], state, here), real)
