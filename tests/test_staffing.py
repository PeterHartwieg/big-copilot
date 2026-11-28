import collections
import contextlib
import io
import json
import math
import os
import unittest
import unittest.mock

import ba_dashboard
from ba_dashboard import (
    FULL_TIME,
    JOB_DEMANDS,
    SHIFT_CAP,
    WEEKEND_WEEKDAYS,
    COVER_STATIONS,
    CAPPED_INITIAL_BUILD,
    _arrival_ceiling,
    _bridge_troughs,
    _cut_run,
    _fill_stations,
    _hourly,
    _initial_customers,
    _need_curve,
    _staff,
    _staffing,
    load_demand_curves,
    site_key,
)
from ba_save import Names, Save
from tests._seeds import under_seeds

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SERVICE = "ba:skill_customerservice"
TRAINER = "ba:skill_gymtrainer"
CLEANING = "ba:skill_cleaning"
GUARD = "ba:skill_securityguard"
STAGECREW = "ba:skill_stagecrew"
SHOP = "ba:businesstype_clothingstore"
GYM = "ba:businesstype_gym"
THEATER = "ba:businesstype_theater"


def role(skill, rates, staffed=None):
    return {
        "skill": skill,
        "label": skill,
        "station": "Cash register",
        "counters": sum(rates),
        "stationCount": len(rates),
        "staffed": staffed or [[0] * 24 for _ in range(7)],
        "onShift": [[0] * 24 for _ in range(7)],
        "noun": None,
    }


def grid(roles, customers=None, weeks=None, door=0, thin=None):
    customers = customers or [[None] * 24 for _ in range(7)]
    weeks = weeks if weeks is not None else [2] * 7
    staffed = [
        [min(r["staffed"][wd][h] for r in roles) for h in range(24)] for wd in range(7)
    ]
    return {
        "customers": customers,
        "weeks": weeks,
        "thin": thin if thin is not None else [w < 2 for w in weeks],
        "door": door,
        "roles": roles,
        "staffed": staffed,
        "effective": [
            [min(staffed[wd][h], door) if door else staffed[wd][h] for h in range(24)]
            for wd in range(7)
        ],
    }


class NeedCurveTest(unittest.TestCase):
    def test_measured_hour_is_the_customers_that_came(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 37.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 200
        out = _need_curve(grid([role(SERVICE, [20, 20, 20], staffed)], customers))
        self.assertEqual(out[SERVICE]["basis"][1][12], "measured")
        self.assertEqual(out[SERVICE]["demand"][1][12], 37.0)
        self.assertEqual(out[SERVICE]["need"][1][12], 2)

    def test_an_hour_with_no_report_on_a_measured_day_has_no_basis(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 10.0
        out = _need_curve(grid([role(SERVICE, [20])], customers))
        self.assertEqual(out[SERVICE]["basis"][1][3], "none")
        self.assertEqual(out[SERVICE]["need"][1][3], 0)

    def test_a_capped_hour_is_censored_and_asks_for_one_more_station(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 40
        out = _need_curve(grid([role(SERVICE, [20, 20, 20], staffed)], customers))
        self.assertEqual(out[SERVICE]["basis"][1][12], "censored")
        self.assertEqual(out[SERVICE]["demand"][1][12], 60.0)
        self.assertEqual(out[SERVICE]["need"][1][12], 3)

    def test_the_censored_estimate_never_passes_the_stations_installed(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 40
        out = _need_curve(grid([role(SERVICE, [20, 20], staffed)], customers))
        self.assertEqual(out[SERVICE]["basis"][1][12], "censored")
        self.assertEqual(out[SERVICE]["demand"][1][12], 40.0)
        self.assertEqual(out[SERVICE]["need"][1][12], 2)

    def test_the_door_cap_bounds_a_censored_hour(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 40
        out = _need_curve(
            grid([role(SERVICE, [20, 20, 20], staffed)], customers, door=45)
        )
        self.assertEqual(out[SERVICE]["demand"][1][12], 45.0)

    def test_the_arrival_ceiling_bounds_a_censored_hour(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 40
        ceiling = [[9999] * 24 for _ in range(7)]
        ceiling[1][12] = 44
        out = _need_curve(
            grid([role(SERVICE, [20, 20, 20], staffed)], customers), ceiling=ceiling
        )
        self.assertEqual(out[SERVICE]["basis"][1][12], "censored")
        self.assertEqual(out[SERVICE]["demand"][1][12], 44.0)

    def test_a_ceiling_below_what_was_measured_never_lowers_the_demand(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 40
        ceiling = [[1] * 24 for _ in range(7)]
        out = _need_curve(
            grid([role(SERVICE, [20, 20, 20], staffed)], customers), ceiling=ceiling
        )
        self.assertEqual(out[SERVICE]["demand"][1][12], 40.0)

    def test_a_thin_weekday_is_scaled_from_a_measured_one(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        customers[2][12] = 3.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 200
        weeks = [0, 2, 1, 0, 0, 0, 0]
        day = [1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 1.0]
        out = _need_curve(
            grid([role(SERVICE, [20, 20, 20], staffed)], customers, weeks=weeks),
            day=day,
        )
        self.assertEqual(out[SERVICE]["basis"][2][12], "scaled")
        self.assertEqual(out[SERVICE]["demand"][2][12], 20.0)
        self.assertEqual(out[SERVICE]["need"][2][12], 1)

    def test_without_a_day_curve_a_thin_weekday_gets_nothing(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 40.0
        weeks = [0, 2, 1, 0, 0, 0, 0]
        out = _need_curve(
            grid([role(SERVICE, [20, 20])], customers, weeks=weeks)
        )
        self.assertEqual(out[SERVICE]["basis"][2][12], "none")
        self.assertEqual(out[SERVICE]["demand"][2][12], 0.0)

    def test_nothing_measured_anywhere_is_none_everywhere(self):
        weeks = [1] * 7
        out = _need_curve(grid([role(SERVICE, [20])], weeks=weeks), day=[1.0] * 7)
        self.assertEqual(
            {case for row in out[SERVICE]["basis"] for case in row}, {"none"}
        )
        self.assertEqual(out[SERVICE]["need"][3][9], 0)

    def test_the_scaled_weekday_reads_off_the_best_measured_one(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 10.0
        customers[3][12] = 40.0
        weeks = [0, 2, 1, 4, 0, 0, 0]
        day = [1.0, 1.0, 1.0, 2.0, 1.0, 1.0, 1.0]
        out = _need_curve(
            grid([role(SERVICE, [20, 20, 20])], customers, weeks=weeks), day=day
        )
        self.assertEqual(out[SERVICE]["demand"][2][12], 20.0)

    def test_a_multi_role_site_answers_per_role(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 60.0
        staffed = [[0] * 24 for _ in range(7)]
        staffed[1][12] = 500
        roles = [
            role(SERVICE, [50, 50], staffed),
            role(TRAINER, [20, 20, 20, 20], staffed),
        ]
        out = _need_curve(grid(roles, customers))
        self.assertEqual(out[SERVICE]["need"][1][12], 2)
        self.assertEqual(out[TRAINER]["need"][1][12], 3)

    def test_the_same_grid_twice_gives_the_same_answer(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 37.0
        customers[4][9] = 12.0
        weeks = [0, 2, 1, 3, 2, 0, 1]
        day = [1.0, 1.0, 0.5, 1.2, 1.0, 0.9, 0.8]
        made = [
            json.dumps(
                _need_curve(
                    grid([role(SERVICE, [20, 30])], customers, weeks=weeks, door=40),
                    day=day,
                ),
                sort_keys=True,
            )
            for _ in range(2)
        ]
        self.assertEqual(made[0], made[1])


class FillStationsTest(unittest.TestCase):
    def test_zero_demand_needs_nobody(self):
        self.assertEqual(_fill_stations(0, [20, 20]), 0)

    def test_largest_first(self):
        self.assertEqual(_fill_stations(30, [20, 30, 5]), 1)
        self.assertEqual(_fill_stations(35, [20, 30, 5]), 2)
        self.assertEqual(_fill_stations(35, [20, 20, 20]), 2)

    def test_never_more_stations_than_are_installed(self):
        self.assertEqual(_fill_stations(500, [20, 20]), 2)

    def test_a_site_with_no_station_of_that_role_asks_for_nobody(self):
        self.assertEqual(_fill_stations(40, []), 0)


class ArrivalCeilingTest(unittest.TestCase):
    def setUp(self):
        self.curves = {
            "types": {
                SHOP: {
                    "d": [1.0] * 7,
                    "h": [0.0] * 12 + [1.0] + [0.0] * 11,
                    "p": ["ba:itemname_shirt"],
                }
            },
            "items": {"ba:itemname_shirt": 0.5, "ba:itemname_towel": 9.0},
        }
        self.saved = ba_dashboard._demand_curves
        ba_dashboard._demand_curves = self.curves

    def tearDown(self):
        ba_dashboard._demand_curves = self.saved

    def ceiling(self, build=CAPPED_INITIAL_BUILD - 1, size_cap=30, sqm=100,
                products=("ba:itemname_shirt", "ba:itemname_towel"), type_slug=SHOP,
                promotion=0, door=0):
        initial = _initial_customers(build, size_cap, type_slug, sqm, products)
        return _arrival_ceiling(type_slug, initial, promotion, 0.55, door)

    def test_only_the_types_own_primary_products_size_an_old_game(self):
        self.assertEqual(self.ceiling()[1][12], 28)

    def test_promotion_lifts_it(self):
        self.assertEqual(self.ceiling(promotion=100)[1][12], 65)

    def test_the_door_cap_is_the_games_own_minimum(self):
        self.assertEqual(self.ceiling(door=10)[1][12], 10)

    def test_a_closed_hour_of_the_curve_is_zero(self):
        self.assertEqual(self.ceiling()[1][3], 0)

    def test_an_unknown_business_type_has_no_ceiling(self):
        self.assertIsNone(self.ceiling(type_slug="ba:businesstype_nowhere"))

    def test_a_shop_stocking_nothing_primary_has_no_ceiling_at_all(self):
        self.assertIsNone(self.ceiling(products=["ba:itemname_towel"]))

    def test_an_unknown_building_size_has_no_ceiling_either(self):
        self.assertIsNone(self.ceiling(sqm=0))

    def test_a_save_that_does_not_say_when_it_started_is_an_old_game(self):
        self.assertEqual(self.ceiling(build=None)[1][12], 28)

    def test_a_new_game_sizes_it_off_the_buildings_capacity(self):
        new = CAPPED_INITIAL_BUILD
        self.assertEqual(self.ceiling(build=new)[1][12], 17)
        self.assertEqual(self.ceiling(build=new, sqm=0, products=())[1][12], 17)

    def test_a_new_games_promotion_lifts_it_to_the_door(self):
        self.assertEqual(self.ceiling(build=3682, promotion=100)[1][12], 39)
        self.assertEqual(self.ceiling(build=3682, promotion=100, door=30)[1][12], 30)

    def test_a_venue_layouts_own_capacity_sizes_it(self):
        self.assertEqual(self.ceiling(build=3682, size_cap=175)[1][12], 97)

    def test_a_new_game_on_an_unknown_size_has_no_ceiling(self):
        self.assertIsNone(self.ceiling(build=3682, size_cap=None))

    def test_a_new_game_of_an_unknown_type_has_no_ceiling(self):
        self.assertIsNone(self.ceiling(build=3682, type_slug="ba:businesstype_nowhere"))


class SiteCeilingTest(unittest.TestCase):
    def test_a_new_game_sizes_the_ceiling_off_its_buildings_capacity(self):
        row = plan([(1, REGISTER)], [employee("p0", [SERVICE])], FLAT,
                   build_at_start=3682)
        curve = load_demand_curves()["types"][SHOP]
        self.assertEqual(row["ceiling"], [
            [math.ceil(min(30 * 0.55 * curve["d"][wd] * curve["h"][h], 100))
             for h in range(24)]
            for wd in range(7)
        ])

    def test_an_old_game_holding_no_primary_product_has_no_ceiling(self):
        row = plan([(1, REGISTER)], [employee("p0", [SERVICE])], FLAT,
                   build_at_start=CAPPED_INITIAL_BUILD - 1)
        self.assertIsNone(row["ceiling"])


class DemandCurvesFileTest(unittest.TestCase):
    def setUp(self):
        ba_dashboard._demand_curves = None
        self.addCleanup(setattr, ba_dashboard, "_demand_curves", None)
        self.curves = load_demand_curves()

    def test_it_ships(self):
        self.assertTrue(
            os.path.exists(os.path.join(ROOT, "ba_demand_curves.json")),
            "ba_demand_curves.json is missing; run make_demand_curves.py",
        )
        self.assertTrue(self.curves["types"])
        self.assertTrue(self.curves["items"])

    def test_every_type_carries_seven_days_and_twenty_four_hours(self):
        for slug, curve in self.curves["types"].items():
            self.assertTrue(slug.startswith("ba:businesstype_"), slug)
            self.assertEqual(len(curve["d"]), 7, slug)
            self.assertEqual(len(curve["h"]), 24, slug)
            for value in curve["d"] + curve["h"]:
                self.assertIsInstance(value, (int, float), slug)
                self.assertGreaterEqual(value, 0, slug)
            for name in curve["p"]:
                self.assertTrue(name.startswith("ba:itemname_"), name)

    def test_every_ratio_is_a_positive_number_under_an_item_name(self):
        for name, ratio in self.curves["items"].items():
            self.assertTrue(name.startswith("ba:itemname_"), name)
            self.assertIsInstance(ratio, (int, float), name)
            self.assertGreater(ratio, 0, name)

    def test_the_retail_types_the_board_knows_all_have_a_curve(self):
        missing = [
            slug for slug in ba_dashboard.RETAIL_TYPES if slug not in self.curves["types"]
        ]
        self.assertEqual(missing, [])

    def test_the_copy_the_browser_fetches_matches(self):
        with open(os.path.join(ROOT, "ba_demand_curves.json"), encoding="utf-8") as fh:
            source = json.load(fh)
        with open(
            os.path.join(ROOT, "web", "py", "ba_demand_curves.json"), encoding="utf-8"
        ) as fh:
            shipped = json.load(fh)
        self.assertEqual(source, shipped)


STREET = "ba:street_secondavenue"
NUMBER = 12
KEY = site_key((STREET, NUMBER))
REGISTER = "ba:itemname_cashregister"
BOARD = "ba:itemname_fitnessplanningboard"
BOOTH = "ba:itemname_coatcheckleft"
CLEAN_STATION = "ba:itemname_cleaningstation"
LOCKER = "ba:itemname_securityguardlocker"
LIGHTS = "ba:itemname_boothlighting"
STATIONS = {REGISTER: (SERVICE, 20), BOARD: (TRAINER, 20), BOOTH: (SERVICE, 50),
            LIGHTS: (STAGECREW, 20)}
LABELS = Names(
    {
        SERVICE: "Customer Service",
        TRAINER: "Gym Trainer",
        CLEANING: "Cleaning",
        GUARD: "Security Guard",
        STAGECREW: "Stage Crew",
        REGISTER: "Cash register",
        BOARD: "Fitness planning board",
        BOOTH: "Coat check",
        CLEAN_STATION: "Cleaning station",
        LOCKER: "Security guard locker",
        LIGHTS: "Lighting booth",
    }
)


def employee(eid, skills, wage=20.0, here=True, demands=(), number=NUMBER):
    return {
        "id": eid,
        "hourlyWage": wage,
        "assignedWeeklyHours": 40,
        "characterData": {
            "name": eid.upper(),
            "skills": {"$items": [{"name": s, "value": 50.0} for s in skills]},
        },
        "assignedAddress": (
            {"streetName": STREET, "streetNumber": number} if here else None
        ),
        "demands": {"$items": list(demands)},
    }


def registration(
    items,
    hourly,
    shifts=(),
    opens=((0, 24),),
    open_days=range(7),
    door=100,
    number=NUMBER,
    weeks=2,
    products=(),
    hours=None,
    days=None,
    report_opens=None,
):
    shop_hours = {h for a, b in (report_opens or opens) for h in range(a, b)}
    reports = {"$items": [{"hour": h, "customers": c} for h, c in hourly.items()
                          if c > 0 and h in shop_hours and (hours is None or h in hours)]}
    shut = {"$items": []}
    schedule = []
    for wd in range(7):
        day = 7 if wd == 0 else wd
        schedule.append(
            {
                "day": day,
                "isOpen": wd in open_days,
                "openingHourSlots": {
                    "$items": (
                        [{"startingHour": a, "endingHour": b} for a, b in opens]
                        if wd in open_days
                        else []
                    )
                },
                "workShifts": {"$items": [s for s in shifts if s["wd"] == wd]},
            }
        )
    return {
        "BusinessName": f"HART. Test {number}",
        "businessTypeName": SHOP,
        "StreetName": STREET,
        "StreetNumber": number,
        "creationDay": 1,
        "customerCapacity": door,
        "orderHistory": {
            "$items": [
                {
                    "dayNumber": day,
                    "totalCustomers": sum(hourly.values()),
                    "hourReports": reports if day % 7 in open_days else shut,
                }
                for day in range(1, (7 * weeks if days is None else days) + 1)
            ]
        },
        "retailPrices": {"$items": []},
        "itemInstances": {"$items": [{"$v": {"id": i, "itemName": s}} for i, s in items]},
        "cachedFulfilledCustomerDemands": {"$items": []},
        "cachedAvailableProducts": {"$items": list(products)},
        "scheduleDays": {"$items": schedule},
    }


def business(status="retail", number=NUMBER, days_open=14):
    return {
        "key": site_key((STREET, number)),
        "name": f"HART. Test {number}",
        "status": status,
        "typeSlug": SHOP,
        "basket": 20.0,
        "promotion": 0,
        "daysOpen": days_open,
        "lines": [],
    }


def plan_sites(specs, employees, status="retail", day=None, build_at_start=None):
    save, names, sites, grids, staff = plan_inputs(specs, employees, status, day, build_at_start)
    return _staffing(save, names, sites, grids, staff, 0.55)


def plan_inputs(specs, employees, status="retail", day=None, build_at_start=None):
    specs = [dict(spec) for spec in specs]
    opened = [spec.pop("days_open", 14) for spec in specs]
    manned = [spec.pop("staff", None) for spec in specs]
    types = [spec.pop("type_slug", SHOP) for spec in specs]
    regs = [dict(registration(**spec), businessTypeName=t) for spec, t in zip(specs, types)]
    save = Save(
        {
            "EmployeeInstances": {"$items": employees},
            "BuildingRegistrations": {
                "$items": [dict(reg, RentedByPlayer=True) for reg in regs]
            },
            **({"Day": day} if day is not None else {}),
            **({"buildNumberAtStart": build_at_start} if build_at_start else {}),
        },
        {},
        "test.hsg",
    )
    sites = [
        dict(business(status, reg["StreetNumber"], days), typeSlug=reg["businessTypeName"],
             **({"staff": n} if n else {}))
        for reg, days, n in zip(regs, opened, manned)
    ]
    _by_addr, staff = _staff(save, LABELS)
    crew = {p["id"]: p["skill"] for p in staff}
    grids = _hourly(save, regs, sites, STATIONS, set(), crew, LABELS)
    return save, LABELS, sites, grids, staff


def place_station_hours(days, people=(), skill=SERVICE, current=None):
    grid = {"roles": [{"skill": skill, "label": "x"}],
            "stations": [{"id": "st", "skill": skill, "rate": 1, "name": "St"}]}
    runs = {0: [set() for _ in range(7)]}
    for wd, spans in days.items():
        for start, end in spans:
            runs[0][wd].update(range(start, end))
    need = {skill: {"need": [[1 if h in runs[0][wd] else 0 for h in range(24)] for wd in range(7)],
                    "basis": [["test"] * 24 for _ in range(7)], "stations": runs}}
    people = list(people)
    business = {"key": site_key((STREET, NUMBER)), "name": "Test"}
    state = {p["id"]: ba_dashboard._fresh_state() for p in people}
    return ba_dashboard._place_week(grid, need, ba_dashboard.ALL_DAY_OPEN, [], people,
                                    {p["id"]: p for p in people}, business, [], state,
                                    current=current)


def plan(items, employees, hourly, day=None, build_at_start=None, **kw):
    rows = plan_sites([dict(kw, items=items, hourly=hourly)], employees, day=day,
                      build_at_start=build_at_start)
    return rows[0] if rows else None


FLAT = {h: 15 for h in range(24)}

SCHEDULING = ("hours", "days", "daysoff", "noshift", "nocleaning")
NON_SCHEDULING = ("desk", "building", "insurance", "happiness", "clean")
SCHEDULING_DEMANDS = [
    (slug,) for slug in sorted(JOB_DEMANDS) if JOB_DEMANDS[slug][0] in SCHEDULING
]


def classified(table):
    return {rule[0] for rule in table.values()} == set(SCHEDULING) | set(NON_SCHEDULING)


def kind(row):
    return row.get("k", "serve")


def hours(row):
    return row["t"] - row["f"]


def who(site, row):
    return None if row["p"] is None else site["people"][row["p"]]["id"]


def staffed(site):
    return [row for row in site["shifts"] if row["p"] is not None]


def open_lines(site):
    return [row for row in site["shifts"] if row["p"] is None]


FULLTIME = "ba:jobdemand_fulltime"
PARTTIME = "ba:jobdemand_parttime"
FOUR_DAYS = "ba:jobdemand_fourdaysweek"
FIVE_DAYS = "ba:jobdemand_fivedaysweek"


def demands_of(person):
    held = [d for d in person["demands"]["$items"] if d in JOB_DEMANDS]
    rules = [JOB_DEMANDS[slug] for slug in held]
    return {
        "skills": {s["name"] for s in person["characterData"]["skills"]["$items"]},
        "band": next((r[1] for r in rules if r[0] == "hours"), None),
        "days": next((r[1] for r in rules if r[0] == "days"), None),
        "weekendsOff": any(r[0] == "daysoff" for r in rules),
        "blackouts": [w for r in rules if r[0] == "noshift" for w in r[1]],
        "nocleaning": any(r[0] == "nocleaning" for r in rules),
    }


def opens_of(spec):
    return spec[2]


def named(site, row):
    return None if row["p"] is None else site["people"][row["p"]]["name"]


def where(site, row):
    return site["stations"][row["s"]]["id"]


class CutTest(unittest.TestCase):
    def test_every_run_length_one_to_twenty_four(self):
        for length in range(1, 25):
            cuts = _cut_run(0, length)
            hours = [end - start for start, end in cuts]
            self.assertEqual(sum(hours), length, length)
            self.assertEqual(len(cuts), math.ceil(length / SHIFT_CAP), length)
            self.assertLessEqual(max(hours), SHIFT_CAP, length)
            self.assertLessEqual(max(hours) - min(hours), 1, length)
            self.assertEqual(hours, sorted(hours, reverse=True), length)
            self.assertEqual(cuts[0][0], 0, length)
            self.assertEqual(cuts[-1][1], length, length)

    def test_the_two_shapes_the_scope_names(self):
        self.assertEqual(_cut_run(0, 12), [(0, 12)])
        self.assertEqual(_cut_run(0, 24), [(0, 12), (12, 24)])
        self.assertEqual(_cut_run(0, 13), [(0, 7), (7, 13)])

    def test_an_empty_run_produces_nothing(self):
        self.assertEqual(_cut_run(5, 5), [])
        self.assertEqual(_cut_run(5, 4), [])


class TwelveHourDayTest(unittest.TestCase):
    def person(self):
        return {"id": "a", "skills": {SERVICE}, "band": None, "days": None,
                "weekendsOff": False, "blackouts": [], "nocleaning": False}

    def slot(self, start, end):
        return {"wd": 2, "from": start, "to": end, "skill": SERVICE, "kind": "serve",
                "station": 1}

    def test_a_person_with_eight_hours_takes_four_more_and_not_five(self):
        state = ba_dashboard._fresh_state()
        state["busy"][2].update(range(0, 8))
        state["hours"] = 8.0
        state["days"].add(2)
        self.assertTrue(ba_dashboard._can_work(self.person(), state, self.slot(10, 14)))
        self.assertFalse(ba_dashboard._can_work(self.person(), state, self.slot(10, 15)))

    def test_a_hire_with_eight_hours_takes_four_more_and_not_five(self):
        hire = ba_dashboard._placeholder(SERVICE, 0)
        state = ba_dashboard._fresh_state()
        state["busy"][2].update(range(0, 8))
        state["hours"] = 8.0
        state["days"].add(2)
        self.assertTrue(ba_dashboard._can_work(hire, state, self.slot(10, 14)))
        self.assertFalse(ba_dashboard._can_work(hire, state, self.slot(10, 15)))

    def test_a_day_of_two_long_entries_needs_two_hires(self):
        week = place_station_hours({2: [(0, 7), (12, 19)]})
        self.assertEqual(week["headcount"][SERVICE]["hire"], 2)
        self.assertEqual(sorted(w["hours"] for w in week["hireWeeks"][SERVICE]), [7, 7])
        for hire in week["hireWeeks"][SERVICE]:
            self.assertTrue(all(len(day) <= SHIFT_CAP for day in hire["busy"]))


class HireBandTest(unittest.TestCase):
    FULL = {"id": "f", "name": "F", "skills": {SERVICE}, "wage": 20.0, "addr": (STREET, NUMBER),
            "demands": [], "band": (30, 50), "days": None, "weekendsOff": False, "blackouts": [],
            "nocleaning": False, "training": False, "now": 0, "home": set(), "desks": []}

    def test_a_hire_too_short_for_full_time_is_lifted_to_part_time(self):
        week = place_station_hours({0: [(8, 20)], 1: [(8, 20)], 2: [(8, 20)], 3: [(8, 20)],
                                    4: [(8, 14)]}, people=[dict(self.FULL)])
        [hire] = week["hireWeeks"][SERVICE]
        self.assertGreaterEqual(hire["hours"], ba_dashboard.PART_TIME_FLOOR)
        self.assertLess(hire["hours"], FULL_TIME[0])
        fields = ba_dashboard._hire_fields(dict(week, spareIds=[], bench=[]))
        self.assertEqual([w["band"] for w in fields["hireWeeks"]], ["part"])
        self.assertEqual(fields["shortHires"], [])

    def test_a_hire_nobody_can_lift_is_said(self):
        week = place_station_hours({2: [(0, 7), (12, 19)]})
        fields = ba_dashboard._hire_fields(dict(week, spareIds=[], bench=[]))
        self.assertEqual([w["band"] for w in fields["hireWeeks"]], ["short", "short"])
        self.assertEqual(fields["shortHires"], [{"skill": SERVICE, "hours": 7},
                                                {"skill": SERVICE, "hours": 7}])

    def test_the_bands(self):
        self.assertEqual([ba_dashboard._hire_band(h) for h in (48, 30, 29, 10, 9, 0)],
                         ["full", "full", "part", "part", "short", "short"])


class RosterRulesTest(unittest.TestCase):
    SCHEDULING = SCHEDULING
    DEMANDS = SCHEDULING_DEMANDS + [
        (),
        ("ba:jobdemand_fulltime", "ba:jobdemand_nonights", "ba:jobdemand_freeweekends"),
        ("ba:jobdemand_cleanworkplace",),
    ]

    def test_the_fixture_covers_every_kind_that_bears_on_a_roster(self):
        covered = {JOB_DEMANDS[slug][0] for group in self.DEMANDS for slug in group}
        self.assertEqual(covered & set(SCHEDULING), set(SCHEDULING))

    def test_every_kind_of_demand_is_classified(self):
        self.assertTrue(classified(JOB_DEMANDS))

    def test_a_kind_a_future_build_adds_trips_the_guard(self):
        future = dict(JOB_DEMANDS)
        future["ba:jobdemand_neveralone"] = ("nosolo", None, 1)
        self.assertFalse(classified(future))

    def roster(self):
        items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)]
        people = [
            employee(f"p{i:02d}", [SERVICE, CLEANING, GUARD], wage=20 + i, demands=d)
            for i, d in enumerate(self.DEMANDS)
        ]
        people.append(
            employee("only", [SERVICE], wage=1.0, demands=("ba:jobdemand_fulltime",))
        )
        return plan(items, people, FLAT), {p["id"]: p for p in people}

    def test_a_single_skilled_person_is_only_posted_where_they_can_work(self):
        row, _people = self.roster()
        theirs = {kind(s) for s in row["shifts"] if who(row, s) == "only"}
        self.assertTrue(theirs)
        self.assertEqual(theirs, {"serve"})

    def test_no_shift_breaks_a_rule(self):
        row, people = self.roster()
        self.assertTrue(staffed(row))
        by_person = collections.defaultdict(list)
        for shift in row["shifts"]:
            self.assertLessEqual(hours(shift), SHIFT_CAP)
            self.assertIsNotNone(where(row, shift))
        for shift in staffed(row):
            by_person[who(row, shift)].append(shift)
            self.assertIsNotNone(who(row, shift))
        stations = collections.Counter()
        for shift in row["shifts"]:
            for hour in range(shift["f"], shift["t"]):
                stations[(shift["d"], shift["s"], hour)] += 1
        self.assertEqual(max(stations.values()), 1, "one person per station per hour")

        for eid, shifts in by_person.items():
            rules = [
                JOB_DEMANDS[slug]
                for slug in people[eid]["demands"]["$items"]
                if slug in JOB_DEMANDS
            ]
            worked = sum(hours(s) for s in shifts)
            days = {s["d"] for s in shifts}
            for rule, setting, _priority in rules:
                if rule == "hours":
                    self.assertLessEqual(worked, setting[1], eid)
                elif rule == "days":
                    self.assertLessEqual(len(days), setting, eid)
                elif rule == "daysoff":
                    self.assertFalse(days & {6, 0}, eid)
                elif rule == "noshift":
                    for low, high in setting:
                        for shift in shifts:
                            self.assertFalse(
                                low < shift["t"] and shift["f"] < high, (eid, shift)
                            )
                elif rule == "nocleaning":
                    self.assertFalse([s for s in shifts if kind(s) == "clean"], eid)
            per_day = collections.Counter()
            busy = collections.defaultdict(set)
            for shift in shifts:
                per_day[shift["d"]] += hours(shift)
                for hour in range(shift["f"], shift["t"]):
                    self.assertNotIn(hour, busy[shift["d"]], "one shift per hour")
                    busy[shift["d"]].add(hour)
            self.assertLessEqual(max(per_day.values()), SHIFT_CAP, eid)

    def person_with(self, slug):
        return f"p{self.DEMANDS.index((slug,)):02d}"

    def test_a_blackout_is_tested_by_overlap_not_containment(self):
        row, _people = self.roster()
        nights = [
            s
            for s in row["shifts"]
            if who(row, s) == self.person_with("ba:jobdemand_nonights")
            and (s["f"] < 4 or s["t"] > 22)
        ]
        self.assertEqual(nights, [])

    def test_the_plan_is_byte_identical_twice(self):
        first, _ = self.roster()
        second, _ = self.roster()
        self.assertEqual(
            json.dumps(first["shifts"], sort_keys=True),
            json.dumps(second["shifts"], sort_keys=True),
        )


class HeadcountTest(unittest.TestCase):
    def test_one_register_all_week_against_a_hand_worked_fixture(self):
        row = plan([(1, REGISTER)], [employee("a", [SERVICE])], {h: 1 for h in range(24)})
        counts = row["headcount"][SERVICE]
        self.assertEqual(counts["needed"], 168)
        self.assertEqual((counts["min"], counts["max"]), (4, 5))
        self.assertEqual(counts["have"], 1)
        self.assertEqual(counts["hire"], 3)
        self.assertEqual(counts["spare"], 0)

    def test_spare_is_everyone_the_plan_cannot_give_a_week(self):
        people = [employee(f"p{i}", [SERVICE]) for i in range(9)]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        counts = row["headcount"][SERVICE]
        self.assertEqual((counts["have"], counts["hire"], counts["spare"]), (9, 0, 5))

    def test_spare_is_counted_off_the_plan_not_off_the_arithmetic(self):
        calls = []
        real = ba_dashboard._place_cut_week

        def counting(*a, **k):
            calls.append((list(map(list, a[2][0])), k.get("cuts")))
            return real(*a, **k)

        with unittest.mock.patch.object(ba_dashboard, "_place_cut_week", counting):
            row = plan([(1, REGISTER)], [
                employee(f"p{i}", [SERVICE],
                         demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings"))
                for i in range(3)
            ], {h: 1 for h in range(24)}, opens=((18, 22),))
        evening = [cut for opened, cut in calls if opened == [[18, 22]]]
        self.assertTrue(evening, calls)
        self.assertEqual(set(map(repr, evening)), {"None"}, calls)
        counts = row["headcount"][SERVICE]
        self.assertEqual((counts["have"], counts["min"]), (3, 1))
        self.assertEqual((counts["spare"], counts["hire"]), (3, 1))
        self.assertEqual(staffed(row), [])

    def test_no_nights_staff_are_used_before_anybody_is_hired(self):
        people = [employee(f"n{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
                  for i in range(2)]
        people += [employee(f"d{i}", [SERVICE],
                            demands=("ba:jobdemand_fulltime", "ba:jobdemand_nonights"))
                   for i in range(2)]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        counts = row["headcount"][SERVICE]
        self.assertEqual((counts["spare"], counts["hire"]), (0, 0))
        self.assertEqual(len({s["p"] for s in staffed(row)}), 4)
        self.assertEqual(row["shortHours"], [])
        self.assertEqual(row["shortDays"], [])
        for s in staffed(row):
            if row["people"][s["p"]]["name"].startswith("D"):
                self.assertTrue(4 <= s["f"] and s["t"] <= 22, s)

    def test_a_cut_no_edge_moves_in_is_placed_once(self):
        calls = []
        real = ba_dashboard._place_cut_week

        def counting(*a, **k):
            calls.append((k.get("cuts"), k.get("snap")))
            return real(*a, **k)

        people = [employee(f"m{i}", [SERVICE],
                           demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings"))
                  for i in range(4)]
        people.append(employee("a0", [SERVICE], demands=("ba:jobdemand_fulltime",)))
        with unittest.mock.patch.object(ba_dashboard, "_place_cut_week", counting):
            plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        recut = [snap for cut, snap in calls if cut]
        self.assertTrue(recut, calls)
        self.assertNotIn(False, recut, calls)

    def test_a_worked_person_s_window_is_cut_around_too(self):
        row = plan([(1, REGISTER)], [
            employee("p", [SERVICE], demands=("ba:jobdemand_parttime", "ba:jobdemand_fourdaysweek",
                                              "ba:jobdemand_nonights")),
        ], {h: 1 for h in range(24)}, opens=((3, 21),))
        self.assertEqual(row["headcount"][SERVICE]["hire"], 2)
        self.assertEqual(row["shortDays"], [])

    def test_a_plain_cut_is_kept_where_a_re_cut_hires_nobody_fewer(self):
        people = [employee(f"n{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
                  for i in range(4)]
        people.append(employee("d0", [SERVICE],
                               demands=("ba:jobdemand_fulltime", "ba:jobdemand_nonights")))
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        self.assertEqual(row["headcount"][SERVICE]["hire"], 0)
        self.assertEqual({(s["f"], s["t"]) for s in row["shifts"]}, {(0, 12), (12, 24)})

    def test_security_hiring_is_marked_as_its_own_kind_of_spending(self):
        row = plan(
            [(1, REGISTER), (9, LOCKER)], [employee("a", [SERVICE])], {h: 1 for h in range(24)}
        )
        guard = row["headcount"][GUARD]
        self.assertEqual(guard["kind"], "security")
        self.assertEqual((guard["have"], guard["hire"]), (0, 4))
        self.assertEqual(guard["hireHours"], 168)
        self.assertEqual(guard["hireHours"],
                         sum(w["hours"] for w in row["_hire"]["hireWeeks"] if w["skill"] == GUARD))
        self.assertEqual(row["headcount"][SERVICE]["kind"], "serve")

    def test_a_site_with_nobody_assigned_gets_hiring_lines_and_no_shifts(self):
        row = plan([(1, REGISTER)], [], {h: 1 for h in range(24)})
        self.assertEqual(staffed(row), [])
        self.assertEqual(row["headcount"][SERVICE]["have"], 0)
        self.assertGreater(row["headcount"][SERVICE]["hire"], 0)
        self.assertTrue(open_lines(row))
        self.assertEqual(len(open_lines(row)), len(row["shifts"]))


class CoverTest(unittest.TestCase):
    def test_cleaning_and_security_cover_every_open_hour(self):
        items = [(1, REGISTER), (8, CLEAN_STATION), (9, LOCKER)]
        people = [employee(f"p{i}", [SERVICE]) for i in range(4)]
        people += [employee(f"g{i}", [GUARD]) for i in range(4)]
        people += [employee(f"c{i}", [CLEANING]) for i in range(6)]
        row = plan(items, people, FLAT, opens=((8, 20),))
        for duty in ("clean", "security"):
            covered = [s for s in staffed(row) if kind(s) == duty]
            self.assertEqual(sum(hours(s) for s in covered), 12 * 7, duty)
            for shift in covered:
                self.assertGreaterEqual(shift["f"], 8)
                self.assertLessEqual(shift["t"], 20)

    def test_a_closed_day_is_rostered_by_nobody(self):
        items = [(1, REGISTER), (8, CLEAN_STATION)]
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(8)]
        row = plan(items, people, FLAT, open_days=(1, 2, 3, 4, 5))
        self.assertEqual([s for s in row["shifts"] if s["d"] in (6, 0)], [])
        self.assertEqual(row["open"][6], [])
        self.assertEqual(row["open"][1], [[0, 24]])

    def test_a_customer_service_employee_is_never_put_on_a_cleaning_station(self):
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(6)]
        row = plan([(1, REGISTER), (8, CLEAN_STATION)], people, FLAT)
        self.assertTrue(staffed(row), "the register is still covered")
        for shift in staffed(row):
            self.assertNotEqual(kind(shift), "clean", named(row, shift))
        self.assertTrue(open_lines(row))
        for shift in open_lines(row):
            self.assertEqual(kind(shift), "clean")
        counts = row["headcount"][CLEANING]
        self.assertEqual((counts["have"], counts["spare"]), (0, 0))
        self.assertGreater(counts["hire"], 0)

    def test_a_cleaner_who_cannot_serve_still_cleans(self):
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [employee(f"p{i}", [SERVICE]) for i in range(4)]
            + [employee(f"c{i}", [CLEANING]) for i in range(4)],
            FLAT,
        )
        cleaned = {named(row, s) for s in staffed(row) if kind(s) == "clean"}
        self.assertTrue(cleaned)
        self.assertTrue(all(who.startswith("C") for who in cleaned), cleaned)

    def test_nocleaning_keeps_a_person_off_the_cleaning_station(self):
        items = [(8, CLEAN_STATION)]
        people = [
            employee("no", [CLEANING], wage=1.0, demands=("ba:jobdemand_nocleaning",)),
            employee("yes", [CLEANING], wage=99.0),
        ]
        row = plan(items, people, FLAT)
        self.assertTrue(staffed(row))
        self.assertEqual({who(row, s) for s in staffed(row)}, {"yes"})


class SlackTest(unittest.TestCase):
    def test_slack_never_passes_its_budget(self):
        hourly = {h: 15 for h in range(24)}
        hourly[13] = 0
        for h in range(18, 23):
            hourly[h] = 0
        people = [employee(f"p{i}", [SERVICE]) for i in range(8)]
        row = plan([(1, REGISTER)], people, hourly)
        self.assertLessEqual(row["slack"]["hours"], row["slack"]["budget"])
        self.assertGreater(row["slack"]["hours"], 0)
        covered = {
            hour
            for s in row["shifts"]
            if kind(s) == "serve" and s["d"] == 1
            for hour in range(s["f"], s["t"])
        }
        self.assertIn(13, covered)
        self.assertNotIn(20, covered)


class PayloadTest(unittest.TestCase):
    def row(self):
        items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
        people = [employee(f"p{i}", [SERVICE]) for i in range(8)]
        people += [employee(f"c{i}", [CLEANING]) for i in range(4)]
        return plan(items, people, FLAT)

    def test_the_contract_keys_are_all_there(self):
        row = self.row()
        self.assertEqual(
            set(row),
            {
                "key", "name", "typeSlug", "open", "stations", "people",
                "roles", "need", "basis", "ceiling", "shifts", "headcount",
                "shortHours", "shortDays", "placed", "bench", "slack", "cost",
                "current", "measure", "addPeople", "fullCover", "demandDataComplete",
                "unmeasured",
                "openCover",
                "_hire",
            },
        )
        self.assertEqual(
            set(row["fullCover"]),
            {
                "shifts", "headcount", "shortHours", "shortDays",
                "placed", "bench", "slack", "cost", "addPeople",
                "open", "openAllHours", "openNow", "inGame", "daysMeasured", "daysNeeded",
                "_hire",
            },
        )

    def test_a_serving_shift_indexes_a_station_its_role_lists(self):
        row = self.row()
        known = {index for role in row["roles"] for index in role["stations"]}
        for shift in row["shifts"]:
            if kind(shift) == "serve":
                self.assertIn(shift["s"], known)
        self.assertTrue([s for s in row["shifts"] if kind(s) == "clean"])
        self.assertEqual({row["stations"][i]["skill"] for i in known}, {SERVICE})

    def test_the_tables_are_what_the_indices_point_at(self):
        row = self.row()
        for shift in row["shifts"]:
            self.assertIsNotNone(where(row, shift))
            self.assertIsNotNone(named(row, shift))
        ids = [p["id"] for p in row["people"]]
        self.assertEqual(len(ids), len(set(ids)), "nobody is listed twice")
        posts = [s["id"] for s in row["stations"]]
        self.assertEqual(len(posts), len(set(posts)), "no station is listed twice")

    def test_the_cover_scraps_are_counted_beside_the_rest(self):
        shifts = [
            {"wd": 1, "employeeId": "p1", "itemInstanceId": 8,
             "startingHour": 0, "endingHour": 2, "type": 0},
            {"wd": 2, "employeeId": "p1", "itemInstanceId": 8,
             "startingHour": 0, "endingHour": 2, "type": 0},
            {"wd": 1, "employeeId": "p0", "itemInstanceId": 1,
             "startingHour": 8, "endingHour": 20, "type": 1},
        ]
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(4)],
            FLAT,
            shifts=shifts,
        )
        self.assertEqual(row["current"]["fragments"], 2)
        self.assertEqual(row["current"]["coverFragments"], 2)

    def test_a_serving_scrap_is_not_a_cover_scrap(self):
        shifts = [
            {"wd": 1, "employeeId": "p0", "itemInstanceId": 1,
             "startingHour": 8, "endingHour": 10, "type": 1},
        ]
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(4)],
            FLAT,
            shifts=shifts,
        )
        self.assertEqual((row["current"]["fragments"], row["current"]["coverFragments"]), (1, 0))

    def test_the_current_roster_is_listed_for_the_now_and_plan_toggle(self):
        shifts = [
            {"wd": 1, "employeeId": "p0", "itemInstanceId": 1,
             "startingHour": 8, "endingHour": 10, "type": 1},
            {"wd": 1, "employeeId": "p1", "itemInstanceId": 8,
             "startingHour": 0, "endingHour": 24, "type": 0},
        ]
        items = [(1, REGISTER), (8, CLEAN_STATION)]
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(4)]
        row = plan(items, people, FLAT, shifts=shifts)
        current = row["current"]
        self.assertEqual((current["shifts"], current["fragments"]), (2, 1))
        self.assertEqual(current["cleaning"], 1)
        cleaning, serving = current["list"]
        self.assertEqual(
            cleaning, {"d": 1, "s": 1, "f": 0, "t": 24, "p": 1, "k": "clean"}
        )
        self.assertEqual(serving, {"d": 1, "s": 0, "f": 8, "t": 10, "p": 0})
        self.assertEqual(kind(serving), "serve")
        self.assertEqual((where(row, serving), named(row, serving)), (1, "P0"))
        self.assertEqual((where(row, cleaning), named(row, cleaning)), (8, "P1"))

    def test_the_cover_wage_is_the_part_of_the_bill_the_plan_replaces(self):
        shifts = [
            {"wd": 1, "employeeId": "p0", "itemInstanceId": 1,
             "startingHour": 8, "endingHour": 10, "type": 1},
            {"wd": 1, "employeeId": "p1", "itemInstanceId": 8,
             "startingHour": 0, "endingHour": 24, "type": 0},
        ]
        items = [(1, REGISTER), (8, CLEAN_STATION)]
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(4)]
        row = plan(items, people, FLAT, shifts=shifts)
        self.assertEqual(row["cost"]["current"], 520.0)
        self.assertEqual(row["cost"]["currentCover"], 480.0)

    def test_a_short_week_says_whether_the_plan_could_have_used_them(self):
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [
                employee("p0", [SERVICE], demands=("ba:jobdemand_fulltime",)),
                employee("c0", [CLEANING], demands=("ba:jobdemand_fulltime",)),
            ],
            FLAT,
            weeks=0,
            opens=((8, 12),),
        )
        by_name = {row["people"][r["p"]]["name"]: r for r in row["shortHours"]}
        self.assertEqual(set(by_name), {"P0", "C0"})
        self.assertTrue(by_name["C0"]["planned"])
        self.assertEqual(by_name["C0"]["hours"], 28)
        self.assertFalse(by_name["P0"]["planned"])
        self.assertEqual(by_name["P0"]["hours"], 0)

    def test_the_measure_block_says_how_far_off_a_week_of_its_own_is(self):
        row = self.row()
        self.assertEqual(row["measure"], {"days": 14, "need": 2, "open": 14})

    def test_a_shop_with_no_reports_counts_none_rather_than_dropping_the_block(self):
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [employee("c0", [CLEANING])],
            FLAT,
            weeks=0,
        )
        self.assertEqual(row["measure"]["days"], 0)
        self.assertTrue(row["shifts"])

    def test_a_thin_week_is_counted_even_though_it_reads_nothing(self):
        row = plan([(1, REGISTER)], [employee("p0", [SERVICE])], FLAT, weeks=1)
        self.assertEqual(row["measure"]["days"], 7)
        self.assertTrue(all(b == "none" for days in row["basis"].values()
                            for day in days for b in day))

    def test_the_bench_needs_a_myemployees_step_first(self):
        row = plan(
            [(1, REGISTER)],
            [employee("bench", [SERVICE], here=False)],
            {h: 1 for h in range(24)},
        )
        self.assertTrue(row["shifts"])
        self.assertEqual(row["people"], [{"id": "bench", "name": "BENCH"}])
        self.assertEqual(row["bench"], [{"p": 0, "skill": SERVICE, "skills": [SERVICE]}])
        self.assertTrue(all(s["p"] == 0 for s in staffed(row)))

    def test_a_site_with_no_measured_weekday_gets_no_recommendation(self):
        reg = registration([(1, REGISTER)], FLAT)
        reg["orderHistory"]["$items"] = reg["orderHistory"]["$items"][:7]
        save = Save(
            {
                "EmployeeInstances": {"$items": [employee("a", [SERVICE])]},
                "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]},
            },
            {},
            "test.hsg",
        )
        sites = [business()]
        _by_addr, staff = _staff(save, LABELS)
        grids = _hourly(
            save, [reg], sites, STATIONS, set(),
            {p["id"]: p["skill"] for p in staff}, LABELS,
        )
        [row] = _staffing(save, LABELS, sites, grids, staff, 0.55)
        self.assertEqual({c for r in row["basis"][SERVICE] for c in r}, {"none"})
        self.assertEqual([s for s in row["shifts"] if kind(s) == "serve"], [])


class MultiRoleTest(unittest.TestCase):
    def test_each_role_packs_its_own_stations(self):
        actor, ticket, concession, costume, lighting, sound, dressing = (
            "ba:skill_actor", "ba:itemname_boothticket", "ba:itemname_concessionsstandregister",
            "ba:itemname_boothcostume", LIGHTS, "ba:itemname_boothsound",
            "ba:itemname_dressingroom")
        stations = {ticket: (SERVICE, 50), concession: (SERVICE, 50), costume: (STAGECREW, 100),
                    lighting: (STAGECREW, 100), sound: (STAGECREW, 100), dressing: (actor, 80)}
        names = Names(dict(LABELS.locale, **{
            actor: "Actor", ticket: "Ticket Booth", concession: "Concessions Stand Register",
            costume: "Costume Booth", lighting: "Lighting Booth", sound: "Sound Booth",
            dressing: "Dressing Room"}))
        items = [(1, ticket), (2, ticket), (3, concession), (4, concession), (5, costume),
                 (6, lighting), (7, sound), (8, dressing)]
        reg = registration(items=items, hourly={h: 60 for h in range(24)})
        people = ([employee(f"s{i}", [SERVICE]) for i in range(8)]
                  + [employee(f"c{i}", [STAGECREW]) for i in range(6)]
                  + [employee(f"a{i}", [actor]) for i in range(3)])
        save = Save({"EmployeeInstances": {"$items": people},
                     "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]}},
                    {}, "test.hsg")
        sites = [dict(business(), typeSlug=THEATER)]
        _by_addr, staff = _staff(save, names)
        grids = _hourly(save, [reg], sites, stations, set(),
                        {p["id"]: p["skill"] for p in staff}, names)
        [row] = _staffing(save, names, sites, grids, staff, 0.55)
        need = {key: row["need"][key][1][12] for key in row["need"]}
        self.assertEqual(need, {
            actor: 1, SERVICE: 2, f"{SERVICE}|{concession}": 2, STAGECREW: 1,
            f"{STAGECREW}|{lighting}": 1, f"{STAGECREW}|{sound}": 1})
        served = {row["stations"][s["s"]]["id"]
                  for s in staffed(row) if kind(s) == "serve" and s["d"] == 1
                  and s["f"] <= 12 < s["t"]}
        self.assertEqual(served, {1, 2, 3, 4, 5, 6, 7, 8})
        self.assertEqual(sorted(row["headcount"]), sorted([actor, SERVICE, STAGECREW]))

    def test_a_hairdresser_plans_its_chairs_and_its_head_wash(self):
        stylist, chair, wash = ("ba:skill_hairstylist", "ba:itemname_hairdresserchair",
                                "ba:itemname_hairdresserheadwash")

        def help_page(fees):
            return ("is a special *employee station*\n\n"
                    + "".join(f"* [x](fees-{fee})\n" for fee in fees))

        names = Names(dict(LABELS.locale, **{
            stylist: "Hair Stylist", chair: "Hairdresser Chair", wash: "Hairdresser Head Wash",
            f"help_{chair}_content": help_page(["haircuttingfee", "hairstylingfee"]),
            f"help_{wash}_content": help_page(["hairshampooingfee"]),
        }))
        stations = {chair: (stylist, 5), wash: (stylist, 10)}
        items = [(1, wash), (2, chair), (3, chair), (4, chair)]
        reg = registration(items=items, hourly={h: 8 for h in range(24)})
        people = [employee(f"p{i}", [stylist]) for i in range(10)]
        save = Save({"EmployeeInstances": {"$items": people},
                     "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]}},
                    {}, "test.hsg")
        sites = [dict(business(), typeSlug="ba:businesstype_hairdresser")]
        _by_addr, staff = _staff(save, names)
        grids = _hourly(save, [reg], sites, stations, set(),
                        {p["id"]: p["skill"] for p in staff}, names)
        [row] = _staffing(save, names, sites, grids, staff, 0.55)
        split = f"{stylist}|{wash}"
        self.assertEqual(row["need"][stylist][1][12], 2)
        self.assertEqual(row["need"][split][1][12], 1)
        served = {row["stations"][s["s"]]["id"]
                  for s in staffed(row) if kind(s) == "serve" and s["d"] == 1
                  and s["f"] <= 12 < s["t"]}
        self.assertEqual(len(served & {2, 3, 4}), 2)
        self.assertIn(1, served)
        self.assertEqual(list(row["headcount"]), [stylist])


class SkillPreferenceTest(unittest.TestCase):
    STYLIST = "ba:skill_hairstylist"
    CHAIR = "ba:itemname_hairdresserchair"
    WASH = "ba:itemname_hairdresserheadwash"

    def salon(self, cashier=True, service=True, legacy=False, wrong_stations=False,
              cashier_hair=True):
        names = Names(dict(LABELS.locale, **{
            self.STYLIST: "Hair Stylist", self.CHAIR: "Hairdresser Chair",
            self.WASH: "Hairdresser Head Wash",
            f"help_{self.CHAIR}_content":
                "is a special *employee station*\n\n* [x](fees-haircuttingfee)\n",
            f"help_{self.WASH}_content":
                "is a special *employee station*\n\n* [x](fees-hairshampooingfee)\n",
        }))
        people = []
        for pid, hair, customer in [("a_stylist", 100, 1), ("b_stylist", 100, 1)] + (
                [("z_cashier", 1, 100)] if cashier else []):
            person = employee(pid, [], demands=(FULLTIME,))
            person["characterData"]["skills"]["$items"] = [
                {"name": self.STYLIST, "value": hair},
            ] + ([{"name": SERVICE, "value": customer}] if service else [])
            if pid == "z_cashier" and not cashier_hair:
                person["characterData"]["skills"]["$items"] = [
                    s for s in person["characterData"]["skills"]["$items"]
                    if s["name"] != self.STYLIST]
            if legacy:
                person.update(person.pop("characterData"))
            people.append(person)
        old = [{"wd": day, "employeeId": pid, "itemInstanceId": station,
                "startingHour": 8, "endingHour": 14, "type": 1}
               for day in range(7)
               for pid, station in (("a_stylist", 1), ("z_cashier", 2), ("b_stylist", 3))
               ] if wrong_stations else []
        reg = registration([(1, REGISTER), (2, self.CHAIR), (3, self.WASH)],
                           {h: 4 for h in range(8, 14)}, opens=((8, 14),), shifts=old)
        save = Save({"EmployeeInstances": {"$items": people},
                     "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]}},
                    {}, "synthetic.hsg")
        sites = [dict(business(), typeSlug="ba:businesstype_hairdresser")]
        _, staff = _staff(save, names)
        stations = {REGISTER: (SERVICE, 20), self.CHAIR: (self.STYLIST, 5),
                    self.WASH: (self.STYLIST, 10)}
        grids = _hourly(save, [reg], sites, stations, set(),
                        {p["id"]: p["skill"] for p in staff}, names)
        [row] = _staffing(save, names, sites, grids, staff, 0.55)
        return row

    def test_specialists_work_the_register_and_both_hair_stations(self):
        for legacy in (False, True):
            with self.subTest(legacy=legacy):
                row = self.salon(legacy=legacy)
                for shifts in (row["shifts"], row["openCover"]["shifts"]):
                    covered = collections.Counter()
                    for s in shifts:
                        station = where(row, s)
                        self.assertIsNotNone(s["p"])
                        if station == 1:
                            self.assertEqual(who(row, s), "z_cashier")
                        else:
                            self.assertIn(who(row, s), ("a_stylist", "b_stylist"))
                        covered[station] += hours(s)
                    self.assertEqual(covered, {1: 42, 2: 42, 3: 42})
                self.assertEqual(row["shortHours"], [])
                self.assertEqual(row["headcount"][self.STYLIST]["needed"], 84)

    def test_a_dedicated_cashier_and_stylists_cover_all_three_plan_variants(self):
        for cashier_hair in (False, True):
            with self.subTest(cashier_hair=cashier_hair):
                row = self.salon(cashier_hair=cashier_hair)
                for variant in (row, row["openCover"], row["fullCover"]):
                    covered, worked = collections.Counter(), collections.Counter()
                    for s in variant["shifts"]:
                        station = where(row, s)
                        covered[station] += hours(s)
                        if s["p"] is not None:
                            self.assertEqual(who(row, s) == "z_cashier", station == 1)
                            worked[station] += hours(s)
                    wanted = 168 if variant is row["fullCover"] else 42
                    self.assertEqual(covered, {1: wanted, 2: wanted, 3: wanted})
                    self.assertEqual(set(worked), {1, 2, 3})

    def test_secondary_customer_service_never_fills_a_missing_cashier(self):
        row = self.salon(cashier=False)
        self.assertFalse(any(where(row, s) == 1 for s in staffed(row)))
        self.assertEqual({where(row, s) for s in staffed(row)}, {2, 3})
        self.assertTrue(any(where(row, s) == 1 for s in open_lines(row)))

    def test_stylists_without_customer_service_never_work_registers(self):
        row = self.salon(cashier=False, service=False)
        self.assertFalse(any(where(row, s) == 1 for s in staffed(row)))
        self.assertEqual({where(row, s) for s in staffed(row)}, {2, 3})

    def test_specialization_corrects_existing_wrong_salon_stations(self):
        row = self.salon(wrong_stations=True)
        for s in staffed(row):
            self.assertEqual(who(row, s) == "z_cashier", where(row, s) == 1)
        self.assertEqual({where(row, s) for s in staffed(row)}, {1, 2, 3})
        self.assertEqual(row["shortHours"], [])

    def test_a_stronger_bench_member_does_not_displace_assigned_staff(self):
        own = employee("a_here", [SERVICE], wage=10, demands=(FULLTIME,))
        bench = employee("z_bench", [SERVICE], wage=30, here=False, demands=(FULLTIME,))
        own["characterData"]["skills"]["$items"][0]["value"] = 10
        bench["characterData"]["skills"]["$items"][0]["value"] = 100
        row = plan([(1, REGISTER)], [own, bench], {h: 4 for h in range(8, 14)},
                   opens=((8, 14),))
        self.assertEqual({who(row, s) for s in staffed(row)}, {"a_here"})
        self.assertEqual(sum(hours(s) for s in staffed(row)), 42)
        self.assertEqual(row["bench"], [])
        self.assertEqual(row["shortHours"], [])

    def test_same_skill_workers_keep_their_stations_despite_different_levels(self):
        old = [{"wd": day, "employeeId": pid, "itemInstanceId": station,
                "startingHour": 8, "endingHour": 14, "type": 1}
               for day in range(7) for pid, station in (("a_low", 1), ("z_high", 2))]
        for extra in (None, CLEANING, "ba:skill_lawyer"):
            with self.subTest(extra_skill=extra):
                people = [employee("a_low", [SERVICE], demands=(FULLTIME,)),
                          employee("z_high", [SERVICE], demands=(FULLTIME,))]
                for person, level in zip(people, (60, 61)):
                    person["characterData"]["skills"]["$items"][0]["value"] = level
                if extra:
                    people[0]["characterData"]["skills"]["$items"].append(
                        {"name": extra, "value": 59})
                items = [(1, REGISTER), (2, REGISTER)]
                if extra == CLEANING:
                    items.append((3, CLEAN_STATION))
                row = plan(items, people, {h: 30 for h in range(8, 14)},
                           opens=((8, 14),), shifts=old)
                actual = collections.Counter()
                for s in staffed(row):
                    actual[(who(row, s), where(row, s))] += hours(s)
                self.assertEqual(actual, {("a_low", 1): 42, ("z_high", 2): 42})
                self.assertEqual(row["shortHours"], [])

    def test_equal_levels_keep_the_first_saved_skill_as_primary(self):
        for skills, expected in (([SERVICE, self.STYLIST], SERVICE),
                                 ([self.STYLIST, SERVICE], self.STYLIST)):
            with self.subTest(skills=skills):
                person = employee("tie", skills)
                save = Save({"EmployeeInstances": {"$items": [person]}}, {}, "synthetic.hsg")
                _, staff = _staff(save, LABELS)
                self.assertEqual(staff[0]["skill"], expected)
                planned = ba_dashboard._plan_people(save, staff)["tie"]
                self.assertEqual(planned["skills"], {expected})


class HeadWashTest(unittest.TestCase):
    STYLIST, CHAIR, WASH = ("ba:skill_hairstylist", "ba:itemname_hairdresserchair",
                            "ba:itemname_hairdresserheadwash")

    def shop(self, stylists, day=None, **reg):
        def help_page(fees):
            return ("is a special *employee station*\n\n"
                    + "".join(f"* [x](fees-{fee})\n" for fee in fees))

        names = Names(dict(LABELS.locale, **{
            self.STYLIST: "Hair Stylist", self.CHAIR: "Hairdresser Chair",
            self.WASH: "Hairdresser Head Wash",
            f"help_{self.CHAIR}_content": help_page(["haircuttingfee", "hairstylingfee"]),
            f"help_{self.WASH}_content": help_page(["hairshampooingfee"]),
        }))
        stations = {self.CHAIR: (self.STYLIST, 5), self.WASH: (self.STYLIST, 10)}
        items = [(1, self.WASH), (2, self.WASH), (3, self.CHAIR), (4, self.CHAIR), (5, self.CHAIR)]
        days_open = reg.pop("days_open")
        r = registration(items=items, hourly={h: 8 for h in range(24)}, opens=((9, 21),), **reg)
        people = [employee(f"p{i}", [self.STYLIST]) for i in range(stylists)]
        save = Save({"EmployeeInstances": {"$items": people},
                     "BuildingRegistrations": {"$items": [dict(r, RentedByPlayer=True)]},
                     **({"Day": day} if day is not None else {})},
                    {}, "test.hsg")
        sites = [dict(business(days_open=days_open), typeSlug="ba:businesstype_hairdresser",
                      staff=stylists)]
        _by_addr, staff = _staff(save, names)
        grids = _hourly(save, [r], sites, stations, set(), {p["id"]: p["skill"] for p in staff}, names)
        [row] = _staffing(save, names, sites, grids, staff, 0.55)
        [site] = ba_dashboard._hiring(save, sites, [row], {}, [])["sites"]
        return row, site

    def washes(self, row):
        return {i for i, s in enumerate(row["stations"]) if s["id"] in (1, 2)}

    def serving(self, row, shifts):
        wash = self.washes(row)
        out = collections.Counter()
        for s in shifts:
            if kind(s) == "serve":
                out["wash" if s["s"] in wash else "chair"] += s["t"] - s["f"]
        return out

    def check(self, row, site, plans):
        split = f"{self.STYLIST}|{self.WASH}"
        variants = {"demand": row["shifts"], "fullCover": row["fullCover"]["shifts"],
                    "openCover": row["openCover"]["shifts"]}
        for name in plans:
            hours = self.serving(row, variants[name])
            self.assertGreater(hours["wash"], 0, name)
            self.assertGreater(hours["chair"], 0, name)
        wash = self.washes(row)
        on = collections.Counter()
        for s in row["openCover"]["shifts"]:
            if s["s"] in wash:
                for hour in range(s["f"], s["t"]):
                    on[(s["d"], hour)] += 1
        unread = [(wd, h) for wd in range(7) for h in range(9, 21) if row["basis"][split][wd][h] == "none"]
        self.assertTrue(unread)
        self.assertEqual({on[cell] for cell in unread}, {2})
        weeks = site["plans"]["open"]["hireWeeks"]
        at = collections.Counter()
        for week in weeks:
            for slot in week["slots"]:
                at["wash" if slot["station"] in (1, 2) else "chair"] += slot["t"] - slot["f"]
        self.assertGreater(at["wash"], 0)
        self.assertGreater(at["chair"], 0)
        return split

    def test_a_new_shop_never_read_plans_its_head_washes_everywhere(self):
        row, site = self.shop(2, weeks=0, days_open=1)
        self.check(row, site, ("fullCover", "openCover"))

    def test_a_shop_with_under_nine_days_plans_its_head_washes_everywhere(self):
        row, site = self.shop(2, day=7, weeks=2, days_open=6, hours=set(range(10, 14)))
        self.assertFalse(row["openCover"]["complete"])
        self.check(row, site, ("demand", "fullCover", "openCover"))
        own = [s for s in row["openCover"]["shifts"] if s["p"] is not None and kind(s) == "serve"]
        self.assertGreater(self.serving(row, own)["wash"], 0)
        gap = site["unstaffed"]["open"]
        self.assertEqual(gap["hours"], sum(s["t"] - s["f"] for s in own))
        self.assertEqual([(r["skill"], r["idle"]) for r in gap["roles"]], [(self.STYLIST, 2)])


class SurvivalTest(unittest.TestCase):
    def test_a_save_with_no_retail_site_plans_nothing(self):
        save = Save({"EmployeeInstances": {"$items": []},
                     "BuildingRegistrations": {"$items": []}}, {}, "t.hsg")
        self.assertEqual(_staffing(save, LABELS, [], [], [], 0.55), [])

    def test_an_office_and_a_factory_get_no_row(self):
        reg = registration([(1, REGISTER)], FLAT)
        save = Save(
            {
                "EmployeeInstances": {"$items": []},
                "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]},
            },
            {}, "t.hsg",
        )
        for status in ("office", "support", "overhead", "vacant"):
            sites = [dict(business(), status=status)]
            grids = _hourly(save, [reg], sites, STATIONS, set(), {}, LABELS)
            self.assertEqual(_staffing(save, LABELS, sites, grids, [], 0.55), [])

    def test_people_with_nothing_on_them(self):
        broken = {
            "id": None, "hourlyWage": None, "characterData": None,
            "assignedAddress": {"streetName": STREET, "streetNumber": NUMBER},
            "demands": None,
        }
        row = plan([(1, REGISTER)], [broken], FLAT)
        self.assertEqual(staffed(row), [])
        self.assertTrue(open_lines(row))

    def test_a_station_nobody_can_man(self):
        row = plan([(1, BOARD)], [employee("a", [SERVICE])], FLAT, type_slug=GYM)
        self.assertEqual(staffed(row), [])
        self.assertGreater(row["headcount"][TRAINER]["hire"], 0)
        self.assertTrue(open_lines(row))
        self.assertEqual({r["s"] for r in open_lines(row)}, {0})

    def test_a_site_open_no_hours_at_all(self):
        items = [(1, REGISTER), (8, CLEAN_STATION)]
        row = plan(items, [employee("a", [SERVICE, CLEANING])], FLAT, open_days=())
        self.assertEqual(row["shifts"], [])
        self.assertEqual(row["open"], [[]] * 7)
        self.assertEqual(row["slack"]["budget"], 0)

    def test_a_site_with_no_station_at_all(self):
        row = plan([], [employee("a", [SERVICE])], FLAT)
        self.assertEqual((row["shifts"], row["roles"], row["headcount"]), ([], [], {}))

    def test_the_whole_row_survives_json(self):
        json.dumps(self.row_for_json())

    def row_for_json(self):
        people = [employee(f"p{i}", [SERVICE, CLEANING, GUARD]) for i in range(6)]
        return plan([(1, REGISTER), (8, CLEAN_STATION), (9, LOCKER)], people, FLAT)


class OneWeekPerPersonTest(unittest.TestCase):
    def sites(self):
        return plan_sites(
            [
                dict(items=[(1, REGISTER)], hourly={h: 1 for h in range(24)}, number=12,
                     staff=1),
                dict(items=[(2, REGISTER)], hourly={h: 1 for h in range(24)}, number=14,
                     staff=1),
            ],
            [employee("free", [SERVICE], here=False,
                      demands=("ba:jobdemand_fulltime",))],
        )

    def test_nobody_works_two_shops_at_once(self):
        rows = self.sites()
        self.assertEqual(len(rows), 2)
        worked = collections.defaultdict(set)
        for row in rows:
            for shift in staffed(row):
                for hour in range(shift["f"], shift["t"]):
                    cell = (shift["d"], hour)
                    self.assertNotIn(cell, worked[who(row, shift)], "two shops at once")
                    worked[who(row, shift)].add(cell)

    def test_the_week_never_passes_the_band_across_sites(self):
        rows = self.sites()
        hours = collections.Counter()
        for row in rows:
            for shift in staffed(row):
                hours[who(row, shift)] += shift["t"] - shift["f"]
        self.assertTrue(hours)
        self.assertLessEqual(max(hours.values()), FULL_TIME[1])

    def test_a_bench_member_belongs_to_the_site_that_took_them(self):
        first, second = self.sites()
        self.assertTrue(staffed(first))
        self.assertEqual(first["bench"], [{"p": 0, "skill": SERVICE, "skills": [SERVICE]}])
        self.assertEqual(second["bench"], [])
        self.assertEqual(staffed(second), [])
        self.assertEqual(first["headcount"][SERVICE]["have"], 1)
        self.assertEqual(second["headcount"][SERVICE]["have"], 0)

    def test_the_bench_goes_to_the_same_site_on_every_run(self):
        first = json.dumps([r["shifts"] for r in self.sites()], sort_keys=True)
        second = json.dumps([r["shifts"] for r in self.sites()], sort_keys=True)
        self.assertEqual(first, second)


class BenchReservationTest(unittest.TestCase):
    def world_after(self, spec, crew):
        save, names, sites, grids, staff = plan_inputs([spec], crew)
        world = ba_dashboard._plan_world(save, staff)
        [row] = _staffing(save, names, sites, grids, staff, 0.55, world)
        return row, [p["id"] for p in world["bench"]]

    def test_full_cover_draws_on_the_bench_but_reserves_nobody(self):
        crew = [employee("own", [SERVICE], demands=("ba:jobdemand_fulltime",)),
                employee("free", [SERVICE], here=False)]
        row, left = self.world_after(dict(items=[(1, REGISTER)], hourly={h: 1 for h in range(8, 12)},
                                          opens=((8, 12),), staff=1), crew)
        self.assertEqual(row["bench"], [])
        self.assertTrue(row["fullCover"]["bench"])
        self.assertEqual(left, ["free"])

    def test_the_open_hours_plan_of_a_new_shop_reserves_its_draw(self):
        crew = [employee("free", [SERVICE], here=False)]
        row, left = self.world_after(dict(items=[(1, REGISTER)], hourly={}, weeks=0,
                                          opens=((8, 20),)), crew)
        self.assertTrue(row["openCover"]["bench"])
        self.assertEqual(left, [])


class UnmeasuredSiteTest(unittest.TestCase):
    def row(self):
        return plan(
            [(1, REGISTER), (8, CLEAN_STATION), (9, LOCKER)],
            [employee("a", [SERVICE, CLEANING, GUARD])],
            {},
            weeks=0,
            opens=((8, 20),),
        )

    def test_it_gets_a_row_with_cover_and_hiring_lines(self):
        row = self.row()
        self.assertIsNotNone(row)
        self.assertEqual({c for r in row["basis"][SERVICE] for c in r}, {"none"})
        self.assertEqual([s for s in row["shifts"] if kind(s) == "serve"], [])
        self.assertEqual(
            sum(hours(s) for s in row["shifts"] if kind(s) == "clean"), 12 * 7
        )
        self.assertGreater(row["headcount"][GUARD]["hire"], 0)

    def test_the_hour_grid_still_skips_it(self):
        reg = registration([(1, REGISTER)], {}, weeks=0)
        save = Save(
            {"EmployeeInstances": {"$items": []},
             "BuildingRegistrations": {"$items": [dict(reg, RentedByPlayer=True)]}},
            {}, "t.hsg",
        )
        [grid] = _hourly(save, [reg], [business()], STATIONS, set(), {}, LABELS)
        self.assertFalse(grid["reported"])


class CensoredBaseTest(unittest.TestCase):
    def test_a_fast_role_is_not_told_to_grow_for_a_slow_one(self):
        customers = [[None] * 24 for _ in range(7)]
        customers[1][12] = 20.0
        trainers = [[0] * 24 for _ in range(7)]
        trainers[1][12] = 40
        cashiers = [[0] * 24 for _ in range(7)]
        cashiers[1][12] = 20
        roles = [
            role(TRAINER, [20, 20, 20], trainers),
            role(SERVICE, [20], cashiers),
        ]
        out = _need_curve(grid(roles, customers))
        self.assertEqual(out[TRAINER]["basis"][1][12], "censored")
        self.assertEqual(out[TRAINER]["demand"][1][12], 40.0)
        self.assertEqual(out[TRAINER]["need"][1][12], 2)


class BridgeOrderTest(unittest.TestCase):
    def wanted(self, gaps):
        out = {}
        for skill, missing in gaps.items():
            days = [set(range(0, 24)) for _ in range(7)]
            for hour in missing:
                days[1].discard(hour)
            out[skill] = {0: days}
        return out

    def test_a_cheap_long_gap_beats_an_expensive_short_one(self):
        wanted = self.wanted({SERVICE: [12], TRAINER: [12, 13]})
        spent, cost = _bridge_troughs(
            wanted, {SERVICE: 100.0, TRAINER: 1.0}, 2, [[[0, 24]]] * 7
        )
        self.assertEqual((spent, cost), (2, 2.0))
        self.assertIn(12, wanted[TRAINER][0][1])
        self.assertNotIn(12, wanted[SERVICE][0][1])

    def test_a_gap_between_two_opening_slots_is_never_bridged(self):
        wanted = self.wanted({SERVICE: [12]})
        spent, cost = _bridge_troughs(
            wanted, {SERVICE: 1.0}, 24, [[[0, 12], [13, 24]]] * 7
        )
        self.assertEqual((spent, cost), (0.0, 0.0))
        self.assertNotIn(12, wanted[SERVICE][0][1])


class TwoOpeningSlotsTest(unittest.TestCase):
    def row(self):
        items = [(1, REGISTER), (8, CLEAN_STATION)]
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(8)]
        return plan(items, people, FLAT, opens=((8, 12), (13, 17)))

    def test_nobody_is_rostered_into_the_closed_hour(self):
        row = self.row()
        self.assertTrue(row["shifts"])
        for shift in row["shifts"]:
            self.assertFalse(shift["f"] <= 12 < shift["t"], shift)
            self.assertGreaterEqual(shift["f"], 8)
            self.assertLessEqual(shift["t"], 17)

    def test_the_payload_carries_both_slots(self):
        self.assertEqual(self.row()["open"][1], [[8, 12], [13, 17]])


class HiringResidueTest(unittest.TestCase):
    def test_two_shifts_on_one_day_cannot_be_one_hire(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_freeweekends",))
            for i in range(4)
        ]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        counts = row["headcount"][SERVICE]
        self.assertEqual(counts["have"], 4)
        self.assertEqual(math.ceil(48 / FULL_TIME[1]), 1)
        self.assertEqual(counts["hire"], 2)
        self.assertEqual([s for s in staffed(row) if s["d"] in (6, 0)], [])

    def test_the_uncovered_weekend_is_on_the_page_as_well_as_in_the_count(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_freeweekends",))
            for i in range(4)
        ]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        open_rows = open_lines(row)
        self.assertEqual(
            sorted((r["d"], r["f"], r["t"]) for r in open_rows if r["d"] in (6, 0)),
            [(0, 0, 12), (0, 12, 24), (6, 0, 12), (6, 12, 24)],
        )
        self.assertEqual([r for r in staffed(row) if r["d"] in (6, 0)], [])
        self.assertEqual({r["s"] for r in open_rows}, {0})
        weekend = sum(hours(r) for r in open_rows if r["d"] in (6, 0))
        self.assertEqual(weekend, 48)
        weeks = row["_hire"]["hireWeeks"]
        self.assertEqual(len(weeks), 2)
        self.assertTrue(all(w["hours"] >= FULL_TIME[0] for w in weeks), weeks)
        self.assertEqual(sum(w["hours"] for w in weeks), sum(hours(r) for r in open_rows))
        without = plan(
            [(1, REGISTER)],
            [employee(f"p{i}", [SERVICE]) for i in range(4)],
            {h: 1 for h in range(24)},
        )
        self.assertEqual(open_lines(without), [])
        paid = sum(hours(r) for r in staffed(row))
        self.assertEqual(paid * 20.0, row["cost"]["weekly"])


class ShortfallTest(unittest.TestCase):
    def test_somebody_given_no_shift_at_all_is_still_short(self):
        people = [
            employee(f"p{i:02d}", [SERVICE, CLEANING],
                     demands=("ba:jobdemand_fulltime",))
            for i in range(40)
        ]
        row = plan([(1, REGISTER), (8, CLEAN_STATION)], people, {h: 1 for h in range(24)})
        idle = [r for r in row["shortHours"] if r["hours"] == 0]
        self.assertTrue(idle)
        self.assertEqual(idle[0]["min"], 30)
        self.assertEqual(row["shortHours"][0]["hours"], 0)

    def test_a_four_day_week_is_four_days_not_at_most_four(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_fourdaysweek",))
            for i in range(7)
        ]
        row = plan([(1, REGISTER)], people, FLAT, opens=((8, 12),))
        days_of = collections.defaultdict(set)
        for shift in row["shifts"]:
            days_of[shift["p"]].add(shift["d"])
        self.assertTrue(row["shortDays"])
        listed = {entry["p"] for entry in row["shortDays"]}
        for entry in row["shortDays"]:
            self.assertEqual(entry["want"], 4)
            self.assertLess(entry["days"], 4)
        for person, days in days_of.items():
            self.assertLessEqual(len(days), 4)
            if len(days) == 4:
                self.assertNotIn(person, listed)

    def test_nobody_is_ever_given_more_days_than_their_count(self):
        people = [
            employee("one", [SERVICE], demands=("ba:jobdemand_fourdaysweek",)),
        ]
        row = plan([(1, REGISTER)], people, FLAT)
        days = {s["d"] for s in staffed(row)}
        self.assertLessEqual(len(days), 4)


class OneBusinessEachTest(unittest.TestCase):
    def hours_of(self, row):
        out = collections.Counter()
        for shift in staffed(row):
            out[named(row, shift)] += hours(shift)
        return out

    def test_a_week_is_filled_a_person_at_a_time_not_spread_over_everybody(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
            for i in range(9)
        ]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        worked = self.hours_of(row)
        self.assertEqual(len(worked), row["headcount"][SERVICE]["min"])
        self.assertEqual(sum(worked.values()), row["headcount"][SERVICE]["needed"])
        for name, worked_hours in worked.items():
            self.assertGreaterEqual(worked_hours, FULL_TIME[0], name)
        self.assertEqual(row["headcount"][SERVICE]["spare"], 9 - len(worked))
        self.assertEqual(
            {row["people"][r["p"]]["name"] for r in row["shortHours"]},
            {p["characterData"]["name"] for p in people} - set(worked),
        )

    def test_nobody_is_given_more_than_a_full_time_week(self):
        people = [employee(f"p{i}", [SERVICE, CLEANING]) for i in range(9)]
        row = plan([(1, REGISTER), (8, CLEAN_STATION)], people, {h: 1 for h in range(24)})
        for name, worked_hours in self.hours_of(row).items():
            self.assertLessEqual(worked_hours, FULL_TIME[1], name)
        self.assertEqual(row["shortHours"], [])

    def test_the_bigger_contract_starts_the_week(self):
        for ids in (("a_part", "b_full"), ("a_full", "b_part")):
            part, full = (ids[0], ids[1]) if "part" in ids[0] else (ids[1], ids[0])
            row = plan([(1, REGISTER)], [
                employee(part, [SERVICE], demands=("ba:jobdemand_parttime",)),
                employee(full, [SERVICE], demands=("ba:jobdemand_fulltime",)),
            ], FLAT, opens=((0, 12),), open_days=(1, 2, 3, 4))
            worked = self.hours_of(row)
            self.assertEqual(list(worked), [full.upper()], ids)
            self.assertEqual(worked[full.upper()], 48, ids)

    def test_the_site_s_only_guard_is_not_spent_on_a_register(self):
        for skills in (([GUARD, SERVICE], [SERVICE]), ([SERVICE], [GUARD, SERVICE])):
            row = plan([(1, REGISTER), (9, LOCKER)], [
                employee("p0", skills[0], demands=("ba:jobdemand_fulltime",)),
                employee("p1", skills[1], demands=("ba:jobdemand_fulltime",)),
            ], FLAT, opens=((8, 14),))
            self.assertEqual(open_lines(row), [], skills)
            self.assertEqual(row["headcount"][GUARD]["hire"], 0, skills)

    def test_the_bench_is_a_last_resort_even_at_equal_hours(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
            for i in range(4)
        ] + [employee("free", [SERVICE], here=False,
                      demands=("ba:jobdemand_fulltime",))]
        row = plan([(1, REGISTER)], people, {h: 1 for h in range(24)})
        self.assertEqual(row["bench"], [])
        self.assertNotIn("FREE", self.hours_of(row))

    def test_the_residue_is_not_left_on_whoever_was_rostered_last(self):
        people = [
            employee(f"p{i}", [SERVICE, GUARD], demands=("ba:jobdemand_fulltime",))
            for i in range(6)
        ]
        row = plan(
            [(1, REGISTER), (2, REGISTER)], people, {h: 30 for h in range(24)}, opens=((8, 20),)
        )
        worked = self.hours_of(row)
        self.assertEqual(sorted(worked.values()), [36, 36, 48, 48])
        self.assertEqual([r["hours"] for r in row["shortHours"]], [0, 0])
        self.assertEqual(len(worked), 4)

    def test_a_week_too_small_to_share_is_not_shuffled_for_nothing(self):
        people = [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
            for i in range(4)
        ]
        row = plan([(1, REGISTER)], people, FLAT, opens=((10, 18),))
        worked = self.hours_of(row)
        self.assertEqual(sorted(worked.values()), [8, 48])
        self.assertEqual(
            [r["hours"] for r in row["shortHours"] if r["hours"]], [8])

    def test_security_cover_does_not_use_a_servers_secondary_skill(self):
        people = [employee("server", [SERVICE, GUARD], wage=10.0),
                  employee("guard", [GUARD], wage=20.0)]
        row = plan([(1, REGISTER), (9, LOCKER)], people,
                   {h: 15 if 8 <= h < 12 else 0 for h in range(24)},
                   opens=((8, 12), (14, 18)))
        serving = [s for s in staffed(row) if kind(s) == "serve"]
        security = [s for s in staffed(row) if kind(s) == "security"]
        self.assertEqual({who(row, s) for s in serving}, {"server"})
        self.assertEqual({who(row, s) for s in security}, {"guard"})
        self.assertTrue(any(s["f"] >= 14 for s in security))
        self.assertEqual(sum(hours(s) for s in row["shifts"] if kind(s) == "security"), 56)


class DayCountTest(unittest.TestCase):
    def weeks(self, row):
        out = {}
        for shift in staffed(row):
            who = named(row, shift)
            mine = out.setdefault(who, {"hours": 0, "days": set(), "lines": 0})
            mine["hours"] += hours(shift)
            mine["days"].add(shift["d"])
            mine["lines"] += 1
        return out

    def test_a_five_day_week_is_built_by_sharing_a_day(self):
        people = [
            employee(f"p{i}", [SERVICE],
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek"))
            for i in range(4)
        ]
        row = plan([(1, REGISTER)], people, FLAT, opens=((8, 20),))
        weeks = self.weeks(row)
        self.assertTrue(all(r["days"] == 0 for r in row["shortDays"]))
        self.assertEqual(len(weeks) + len(row["shortDays"]), len(people))
        for who, mine in weeks.items():
            self.assertEqual(len(mine["days"]), 5, who)
            self.assertGreaterEqual(mine["hours"], FULL_TIME[0], who)
            self.assertLessEqual(mine["hours"], FULL_TIME[1], who)
        self.assertEqual(len(staffed(row)), 10)

    def test_no_line_is_shorter_than_four_hours(self):
        row = plan([(1, REGISTER)], [
            employee("a_five", [SERVICE],
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek")),
            employee("b_full", [SERVICE], demands=("ba:jobdemand_fulltime",)),
        ], FLAT, opens=((8, 19),))
        self.assertTrue(staffed(row))
        for shift in row["shifts"]:
            self.assertGreaterEqual(hours(shift), 4, shift)
            self.assertLessEqual(hours(shift), SHIFT_CAP, shift)
        self.assertEqual(row["shortDays"], [])

    def test_a_four_day_week_needs_no_cutting_when_the_days_are_there(self):
        row = plan(
            [(1, REGISTER)],
            [employee("one", [SERVICE],
                      demands=("ba:jobdemand_fulltime", "ba:jobdemand_fourdaysweek"))],
            FLAT, opens=((8, 20),),
        )
        mine = self.weeks(row)["ONE"]
        self.assertEqual((len(mine["days"]), mine["lines"]), (4, 4))
        self.assertEqual(mine["hours"], 48)

    def test_a_day_nobody_can_spare_is_reported_rather_than_forced(self):
        people = [
            employee("a_five", [SERVICE],
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek"))
        ]
        row = plan([(1, REGISTER)], people, FLAT, opens=((8, 20),), open_days=(1, 2, 3, 4))
        short = {row["people"][r["p"]]["name"]: (r["days"], r["want"])
                 for r in row["shortDays"]}
        self.assertEqual(short, {"A_FIVE": (4, 5)})
        for shift in row["shifts"]:
            self.assertEqual(hours(shift), SHIFT_CAP, shift)


class ExchangeTest(unittest.TestCase):
    def weeks(self, row):
        out = {}
        for shift in staffed(row):
            mine = out.setdefault(named(row, shift), {"hours": 0, "days": set()})
            mine["hours"] += hours(shift)
            mine["days"].add(shift["d"])
        return out

    def test_a_crowded_shop_settles_everybody(self):
        people = [
            employee("p00", [GUARD], wage=26.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_freeweekends")),
            employee("p01", [SERVICE, CLEANING], wage=29.0),
            employee("p02", [SERVICE, CLEANING], wage=10.0,
                     demands=("ba:jobdemand_fulltime",)),
            employee("p03", [SERVICE], wage=18.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
            employee("p04", [SERVICE, CLEANING, GUARD], wage=10.0,
                     demands=("ba:jobdemand_parttime", "ba:jobdemand_fourdaysweek")),
            employee("p05", [SERVICE, CLEANING], wage=17.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fourdaysweek")),
            employee("p06", [SERVICE, CLEANING, GUARD], wage=26.0,
                     demands=("ba:jobdemand_parttime", "ba:jobdemand_fourdaysweek")),
            employee("b0", [CLEANING], wage=11.0, here=False,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
        ]
        row = plan(
            [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)],
            people, FLAT, opens=((6, 23),), open_days=(0, 1, 2, 4, 5, 6),
        )
        self.assertEqual([r for r in row["shortDays"] if r["days"]], [],
                         "every day count is met")
        self.assertEqual([r for r in row["shortHours"] if r["hours"]], [],
                         "nobody is left on a partial week")
        for who, week in self.weeks(row).items():
            self.assertGreaterEqual(week["hours"], 10, who)
            self.assertLessEqual(week["hours"], FULL_TIME[1], who)

    def test_two_guards_who_share_the_locker_are_kept(self):
        row = plan([(9, LOCKER)], [
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
        ], FLAT, opens=((8, 20),))
        self.assertEqual(sum(h["hire"] for h in row["headcount"].values()), 0)
        weeks = self.weeks(row)
        self.assertEqual(sorted(weeks), ["G1", "G2"])
        for who, week in weeks.items():
            self.assertGreaterEqual(week["hours"], 30, who)
        self.assertEqual(sum(week["hours"] for week in weeks.values()), 84)

    def assert_no_short_week(self, row, band_floor):
        for who, week in self.weeks(row).items():
            self.assertFalse(0 < week["hours"] < band_floor[who], (who, week))

    def test_a_cut_that_leaves_a_guard_short_is_not_made(self):
        row = plan([(9, LOCKER)], [
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings",
                                             "ba:jobdemand_fourdaysweek")),
        ], FLAT, opens=((8, 20),))
        self.assert_no_short_week(row, {"G1": 30, "G2": 30})
        self.assertNotIn("G2", self.weeks(row))
        self.assertEqual(sum(h["hire"] for h in row["headcount"].values()), 1)

    def test_one_role_s_failed_cut_leaves_another_s_alone(self):
        row = plan([(8, CLEAN_STATION), (9, LOCKER)], [
            employee("c1", [CLEANING], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("c2", [CLEANING], demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings",
                                             "ba:jobdemand_fourdaysweek")),
        ], FLAT, opens=((8, 20),))
        self.assertEqual(row["headcount"][CLEANING]["hire"], 0)
        self.assert_no_short_week(row, {"C1": 30, "C2": 30, "G1": 30, "G2": 30})

    def test_another_cut_hour_where_the_middle_leaves_a_line(self):
        row = plan([(9, LOCKER)], [
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_parttime", "ba:jobdemand_nomornings")),
        ], FLAT, opens=((8, 20),), open_days=(0, 1, 2, 3, 4, 5))
        self.assertEqual(sum(h["hire"] for h in row["headcount"].values()), 0)
        self.assertEqual(sorted(week["hours"] for week in self.weeks(row).values()), [30, 42])

    def test_a_full_timer_is_not_cut_to_part_time_by_the_pieces(self):
        row = plan([(9, LOCKER)], [
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_parttime", "ba:jobdemand_nomornings")),
        ], FLAT, opens=((8, 20),), open_days=(0, 1, 2, 3))
        self.assert_no_short_week(row, {"G1": 30, "G2": 10})
        self.assertEqual(sum(h["hire"] for h in row["headcount"].values()), 0)
        self.assertEqual({who: week["hours"] for who, week in self.weeks(row).items()},
                         {"G1": 32, "G2": 16})

    def test_one_role_s_undo_keeps_a_two_role_person_s_other_pieces(self):
        row = plan([(8, CLEAN_STATION), (9, LOCKER)], [
            employee("c1", [CLEANING], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("x", [CLEANING, GUARD],
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
            employee("g1", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("g2", [GUARD], demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings",
                                             "ba:jobdemand_fourdaysweek")),
        ], FLAT, opens=((8, 20),))
        self.assertEqual(row["headcount"][CLEANING]["hire"], 0)
        self.assertEqual(self.weeks(row)["X"]["hours"], 42)
        self.assert_no_short_week(row, {"C1": 30, "X": 30, "G1": 30, "G2": 30})

    def test_a_week_that_cannot_be_reached_is_not_cut_at_all(self):
        row = plan([(1, REGISTER)], [
            employee(f"p{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
            for i in range(4)
        ], FLAT, opens=((10, 18),))
        worked = sorted(week["hours"] for week in self.weeks(row).values())
        self.assertEqual(worked, [8, 48])
        for shift in row["shifts"]:
            self.assertEqual(hours(shift), 8, shift)

    def test_a_donor_on_their_ceiling_can_still_be_paid_back(self):
        people = [
            employee("p00", [SERVICE], wage=25.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
            employee("p01", [CLEANING, GUARD], wage=22.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fourdaysweek")),
            employee("p02", [SERVICE], wage=25.0),
            employee("p03", [SERVICE, CLEANING], wage=23.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nonights")),
            employee("p04", [SERVICE], wage=24.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek")),
            employee("p05", [CLEANING], wage=28.0, demands=("ba:jobdemand_fulltime",)),
            employee("b0", [SERVICE], wage=10.0, here=False),
        ]
        row = plan([(1, REGISTER), (2, REGISTER)], people,
                   {h: max(1, int(41 * (1 - abs(h - 14) / 14))) for h in range(24)})
        weeks = self.weeks(row)
        self.assertIn("P04", weeks)
        self.assertEqual(len(weeks["P04"]["days"]), 5, "the five days the trade buys")
        self.assertNotIn("P04", {row["people"][r["p"]]["name"]
                                 for r in row["shortDays"]})

    def test_a_tail_that_will_not_fit_is_tried_shorter(self):
        row = plan(
            [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)],
            [employee("p00", [SERVICE], wage=17.0, demands=("ba:jobdemand_parttime",)),
             employee("p01", [SERVICE, GUARD], wage=11.0,
                      demands=("ba:jobdemand_fulltime", "ba:jobdemand_nonights")),
             employee("b0", [SERVICE, GUARD], wage=10.0, here=False,
                      demands=("ba:jobdemand_fulltime", "ba:jobdemand_nocleaning"))],
            {h: max(1, int(21 * (1 - abs(h - 14) / 14))) for h in range(24)},
            opens=((10, 18),),
        )
        self.assertEqual([r for r in row["shortHours"] if r["hours"]], [],
                         "nobody is left on a partial week")
        for who, week in self.weeks(row).items():
            self.assertGreaterEqual(week["hours"], FULL_TIME[0], who)

    def test_the_exchange_is_refused_when_the_finished_weeks_would_not_do(self):
        row = plan([(1, REGISTER)], [
            employee("p00", [SERVICE], wage=12.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek")),
            employee("p01", [SERVICE, CLEANING, GUARD], wage=20.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek")),
            employee("p02", [SERVICE, GUARD], wage=22.0, demands=("ba:jobdemand_parttime",)),
            employee("p03", [CLEANING], wage=17.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nomornings")),
            employee("p04", [SERVICE], wage=28.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_nocleaning")),
        ], {h: max(1, int(18 * (1 - abs(h - 14) / 14))) for h in range(24)},
            opens=((9, 17),))
        self.assertEqual({w: v["hours"] for w, v in self.weeks(row).items()},
                         {"P00": 40, "P01": 16})

    def test_a_week_goes_to_the_contract_that_fits_it(self):
        for wages in ((20.0, 10.0), (10.0, 20.0)):
            row = plan([(1, REGISTER)], [
                employee("full", [SERVICE], wage=wages[0],
                         demands=("ba:jobdemand_fulltime",)),
                employee("none", [SERVICE], wage=wages[1]),
            ], FLAT, opens=((8, 20),), open_days=range(4))
            self.assertEqual({w: v["hours"] for w, v in self.weeks(row).items()},
                             {"FULL": 48}, f"wages {wages}")
            self.assertEqual(row["shortHours"], [], f"wages {wages}")

    def test_a_day_count_that_cannot_be_met_leaves_the_week_where_it_is(self):
        row = plan([(1, REGISTER)], [
            employee("none", [SERVICE], wage=10.0),
            employee("part", [SERVICE], wage=20.0,
                     demands=("ba:jobdemand_parttime", "ba:jobdemand_fourdaysweek")),
        ], FLAT, opens=((8, 15),), open_days=(0, 1, 2))
        self.assertEqual({w: mine["hours"] for w, mine in self.weeks(row).items()},
                         {"NONE": 21})
        self.assertEqual([(r["days"], r["want"]) for r in row["shortDays"]], [(0, 4)])

    def test_a_week_too_small_for_the_band_is_left_where_it_is(self):
        row = plan([(1, REGISTER)], [
            employee("full", [SERVICE], wage=20.0, demands=("ba:jobdemand_fulltime",)),
            employee("none", [SERVICE], wage=10.0),
        ], FLAT, opens=((8, 15),), open_days=range(4))
        self.assertEqual({w: v["hours"] for w, v in self.weeks(row).items()},
                         {"NONE": 28})
        self.assertEqual([r["hours"] for r in row["shortHours"]], [0])

    def test_the_hours_are_settled_again_once_the_days_have_moved(self):
        row = plan([(4, BOOTH)], [
            employee("p01", [SERVICE, TRAINER], wage=9.0,
                     demands=("ba:jobdemand_fourdaysweek", "ba:jobdemand_noafternoons")),
            employee("p06", [SERVICE], wage=22.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek",
                              "ba:jobdemand_noevenings")),
            employee("p07", [SERVICE, CLEANING], wage=31.0,
                     demands=("ba:jobdemand_fourdaysweek", "ba:jobdemand_freeweekends")),
            employee("p10", [SERVICE, CLEANING], wage=28.0,
                     demands=("ba:jobdemand_fulltime",)),
        ], {0: 2, 1: 3, 2: 0, 3: 0, 4: 2, 5: 4, 6: 4, 7: 5, 8: 5, 9: 11, 10: 9,
            11: 7, 12: 10, 13: 12, 14: 10, 15: 11, 16: 7, 17: 12, 18: 3, 19: 5,
            20: 9, 21: 4, 22: 3, 23: 0},
            opens=((5, 12), (13, 24)))
        week = self.weeks(row)
        self.assertEqual(week["P06"]["hours"], 30)
        self.assertEqual(len(week["P06"]["days"]), 5)
        self.assertEqual(row["shortHours"], [])
        self.assertEqual(row["shortDays"], [])
        self.assertEqual(len(row["shifts"]), 20)
        self.assertLessEqual(
            len([s for s in staffed(row) if named(row, s) == "P06"]), 8)

    def test_a_third_person_can_take_the_hours_the_donor_cannot(self):
        row = plan([(1, REGISTER)], [
            employee("p00", [SERVICE], wage=28.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek")),
            employee("p01", [SERVICE, CLEANING], wage=22.0,
                     demands=("ba:jobdemand_fulltime", "ba:jobdemand_noevenings")),
            employee("p02", [SERVICE, GUARD], wage=14.0,
                     demands=("ba:jobdemand_nocleaning",)),
        ], {h: max(1, int(55 * (1 - abs(h - 14) / 14))) for h in range(24)},
            open_days=(0, 3, 4, 5, 6))
        week = self.weeks(row)
        self.assertEqual(row["shortDays"], [], "the fifth day is bought")
        self.assertEqual(len(week["P00"]["days"]), 5)
        self.assertEqual({who: mine["hours"] for who, mine in week.items()},
                         {"P00": 50, "P01": 30, "P02": 40})

    def test_a_donor_is_not_stripped_of_the_only_day_they_work(self):
        employees = [employee("donor", [SERVICE], demands=(PARTTIME, FOUR_DAYS)),
                     employee("taker", [SERVICE], demands=(FULLTIME,))]
        save = Save({"EmployeeInstances": {"$items": employees}}, {}, "synthetic.hsg")
        _, staff = _staff(save, LABELS)
        people = ba_dashboard._plan_people(save, staff)
        pool = list(people.values())
        state = {pid: ba_dashboard._fresh_state() for pid in people}
        shifts = []
        for pid, days, length in (("donor", range(4), 7), ("taker", range(4, 7), 8)):
            for day in days:
                row = dict(wd=day, station=1, skill=SERVICE, kind="serve",
                           **{"from": 8, "to": 8 + length}, employee=pid,
                           name=pid.upper(), hours=length, fromBench=False)
                shifts.append(row)
                ba_dashboard._take_over(row, people[pid], state)
        ba_dashboard._top_up_short(shifts, pool, state, set(people))
        self.assertEqual(len(state["donor"]["days"]), 4)
        self.assertEqual(state["taker"]["hours"], 30)
        self.assertEqual(state["donor"]["hours"], 22)
        self.assertTrue(all(state["donor"]["busy"][day] for day in range(4)))

    def test_the_bench_is_listed_under_the_roles_it_would_really_work(self):
        row = plan(
            [(1, REGISTER), (8, CLEAN_STATION)],
            [employee("bench", [SERVICE, CLEANING], here=False),
             employee("c0", [CLEANING])],
            FLAT,
        )
        self.assertEqual([r["skills"] for r in row["bench"]], [[SERVICE]])
        self.assertEqual(row["headcount"][CLEANING]["have"], 1, "the real cleaner")


class RosterInvariantTest(unittest.TestCase):
    DUTY = {skill: duty for duty, skill in COVER_STATIONS.values()}

    SHOPS = [
        ("one register, four long days", [(1, REGISTER)], ((8, 20),), (0, 1, 2, 3), FLAT,
         [("p0", [SERVICE], 10.0, (), True), ("p1", [SERVICE], 20.0, (FULLTIME,), True)]),
        ("two registers around the clock", [(1, REGISTER), (2, REGISTER)],
         ((0, 24),), tuple(range(7)),
         {hour: max(1, int(41 * (1 - abs(hour - 14) / 14))) for hour in range(24)},
         [("p00", [SERVICE], 25.0, (FULLTIME, "ba:jobdemand_nomornings"), True),
          ("p01", [CLEANING, GUARD], 22.0, (FULLTIME, FOUR_DAYS), True),
          ("p02", [SERVICE], 25.0, (), True),
          ("p03", [SERVICE, CLEANING], 23.0, (FULLTIME, "ba:jobdemand_nonights"), True),
          ("p04", [SERVICE], 24.0, (FULLTIME, FIVE_DAYS), True),
          ("p05", [CLEANING], 28.0, (FULLTIME,), True),
          ("b0", [SERVICE], 10.0, (), False)]),
        ("everything at once", [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)],
         ((6, 22),), tuple(range(7)), FLAT,
         [("a", [SERVICE], 12.0, (PARTTIME, FOUR_DAYS), True),
          ("b", [SERVICE], 14.0, (PARTTIME, FOUR_DAYS), True),
          ("c", [SERVICE], 16.0, (FULLTIME, FIVE_DAYS, "ba:jobdemand_noafternoons"), True),
          ("d", [CLEANING], 11.0, (FULLTIME,), True),
          ("e", [CLEANING, GUARD], 13.0, (PARTTIME,), True),
          ("f", [GUARD], 15.0, (FULLTIME, "ba:jobdemand_freeweekends"), True),
          ("g", [SERVICE, GUARD], 17.0, (FULLTIME, FOUR_DAYS), True),
          ("h", [SERVICE], 9.0, (FULLTIME, FOUR_DAYS), False),
          ("i", [CLEANING], 9.0, (FULLTIME,), False)]),
        ("a short week nobody can fill", [(1, REGISTER)], ((10, 14),), tuple(range(7)), FLAT,
         [(f"p{i}", [SERVICE], 10.0 + i, (FULLTIME,), True) for i in range(3)]),
        ("blackouts and weekends", [(1, REGISTER), (8, CLEAN_STATION)],
         ((0, 24),), tuple(range(7)), FLAT,
         [("night", [SERVICE], 10.0, (FULLTIME, "ba:jobdemand_nonights"), True),
          ("morn", [SERVICE], 11.0, (FULLTIME, "ba:jobdemand_nomornings"), True),
          ("even", [SERVICE], 12.0, (FULLTIME, "ba:jobdemand_noevenings"), True),
          ("week", [SERVICE], 13.0, (FULLTIME, "ba:jobdemand_freeweekends"), True),
          ("cleanA", [CLEANING], 14.0, (FULLTIME,), True),
          ("cleanB", [CLEANING], 15.0, (PARTTIME,), True)]),
        ("a week that only settles by cutting", [(1, REGISTER)], ((0, 12),),
         (1, 2, 3, 4, 5), FLAT,
         [("a_five", [SERVICE], 10.0, (FULLTIME, FIVE_DAYS), True),
          ("b_full", [SERVICE], 20.0, (FULLTIME,), True)]),
        ("nobody to share a fifth day with", [(1, REGISTER)], ((8, 20),),
         tuple(range(7)), FLAT,
         [("lonely", [SERVICE], 10.0, (FULLTIME, FIVE_DAYS), True)]),
        ("a crew the doors cannot fill", [(1, REGISTER), (9, LOCKER)], ((8, 20),),
         (0, 1, 2, 3, 4), {hour: 30 for hour in range(24)},
         [("g", [GUARD], 10.0, (FULLTIME,), True),
          ("s", [SERVICE], 11.0, (FULLTIME,), True),
          ("t", [SERVICE], 12.0, (FULLTIME,), True)]),
        ("two counters at the same hours", [(1, REGISTER), (2, REGISTER)], ((9, 15),),
         tuple(range(7)), {hour: 60 for hour in range(24)},
         [(f"p{i}", [SERVICE], 10.0 + i, (FULLTIME,), True) for i in range(3)]),
        ("a part-timer in the middle of a trade", [(1, REGISTER), (9, LOCKER)],
         ((0, 24),), (0, 1, 2, 3),
         {hour: max(2, 40 - abs(hour - 11) * 3) for hour in range(24)},
         [("p0", [SERVICE, CLEANING], 10.0, (PARTTIME, FOUR_DAYS), True),
          ("p1", [SERVICE], 12.0, (FULLTIME, "ba:jobdemand_noevenings"), True),
          ("p2", [SERVICE, CLEANING], 14.0, (PARTTIME, FOUR_DAYS), True)]),
    ]

    def shop(self, spec):
        _label, items, opens, days, customers, crew = spec
        people = [
            employee(who, skills, wage=wage, demands=demands, here=here)
            for who, skills, wage, demands, here in crew
        ]
        return plan(items, people, customers, opens=opens, open_days=days), people

    def weeks_of(self, row):
        out = collections.defaultdict(
            lambda: {"hours": 0, "days": set(), "busy": collections.defaultdict(set)})
        for shift in staffed(row):
            mine = out[row["people"][shift["p"]]["id"]]
            mine["hours"] += hours(shift)
            mine["days"].add(shift["d"])
            mine["busy"][shift["d"]].update(range(shift["f"], shift["t"]))
        return out

    def test_no_week_breaks_a_rule(self):
        for spec in self.SHOPS:
            label, _items, opens, open_days = spec[0], spec[1], spec[2], spec[3]
            row, people = self.shop(spec)
            self.assertTrue(row, label)
            rules = {p["id"]: demands_of(p) for p in people}
            stations = {index: post for index, post in enumerate(row["stations"])}
            manned = set()
            taken = collections.defaultdict(set)
            for shift in row["shifts"]:
                length = hours(shift)
                post = stations[shift["s"]]
                duty = self.DUTY.get(post.get("skill"), "serve")
                self.assertTrue(0 < length <= SHIFT_CAP, f"{label}: a {length} h shift")
                self.assertIn(shift["d"], open_days, f"{label}: the doors are shut")
                self.assertTrue(
                    any(low <= shift["f"] and shift["t"] <= high for low, high in opens),
                    f"{label}: {shift['f']}-{shift['t']} is outside the doors")
                for hour in range(shift["f"], shift["t"]):
                    key = (shift["s"], shift["d"], hour)
                    self.assertNotIn(key, manned, f"{label}: a station manned twice")
                    manned.add(key)
                if shift["p"] is None:
                    continue
                pid = row["people"][shift["p"]]["id"]
                rule = rules[pid]
                if post.get("skill"):
                    self.assertIn(post["skill"], rule["skills"], f"{label}: {pid} cannot")
                if duty == "clean":
                    self.assertNotIn(SERVICE, rule["skills"], f"{label}: {pid} serves")
                    self.assertFalse(rule["nocleaning"], f"{label}: {pid} refuses cleaning")
                if rule["weekendsOff"]:
                    self.assertNotIn(shift["d"], WEEKEND_WEEKDAYS, f"{label}: {pid}")
                self.assertFalse(
                    set(range(shift["f"], shift["t"])) & taken[(pid, shift["d"])],
                    f"{label}: {pid} is in two places on day {shift['d']}")
                taken[(pid, shift["d"])].update(range(shift["f"], shift["t"]))
                for low, high in rule["blackouts"]:
                    self.assertFalse(low < shift["t"] and shift["f"] < high,
                                     f"{label}: {pid} works inside a blackout")
            for pid, mine in self.weeks_of(row).items():
                rule = rules[pid]
                ceiling = (rule["band"] or FULL_TIME)[1]
                self.assertLessEqual(mine["hours"], ceiling, f"{label}: {pid} over the ceiling")
                if rule["days"] is not None:
                    self.assertLessEqual(len(mine["days"]), rule["days"], f"{label}: {pid}")
                for day, busy in mine["busy"].items():
                    self.assertLessEqual(len(busy), SHIFT_CAP, f"{label}: {pid} day {day}")

    def test_the_warnings_name_everybody_the_week_leaves_short(self):
        for spec in self.SHOPS:
            label = spec[0]
            row, people = self.shop(spec)
            rules = {p["id"]: demands_of(p) for p in people}
            weeks = self.weeks_of(row)
            here = {
                p["id"] for p in people
                if p["assignedAddress"] or p["id"] in weeks
            }
            owed_hours = {
                pid: (float(weeks[pid]["hours"]), rules[pid]["band"][0])
                for pid in here
                if rules[pid]["band"] and weeks[pid]["hours"] < rules[pid]["band"][0]
            }
            self.assertEqual(
                {row["people"][e["p"]]["id"]: (float(e["hours"]), e["min"])
                 for e in row["shortHours"]},
                owed_hours, f"{label}: shortHours")
            owed_days = {
                pid: (len(weeks[pid]["days"]), rules[pid]["days"])
                for pid in here
                if rules[pid]["days"] is not None
                and len(weeks[pid]["days"]) != rules[pid]["days"]
            }
            self.assertEqual(
                {row["people"][e["p"]]["id"]: (e["days"], e["want"])
                 for e in row["shortDays"]},
                owed_days, f"{label}: shortDays")

    def test_the_hours_are_conserved(self):
        for spec in self.SHOPS:
            label = spec[0]
            row, _people = self.shop(spec)
            drawn = collections.Counter()
            stations = {index: post for index, post in enumerate(row["stations"])}
            for shift in row["shifts"]:
                post = stations[shift["s"]]
                if post.get("skill"):
                    drawn[post["skill"]] += hours(shift)
            for skill, count in row["headcount"].items():
                self.assertEqual(drawn[skill], count["needed"], f"{label}: {skill}")


class KeptWeekTest(unittest.TestCase):
    def shop(self, crew, shifts, hourly=None, **kw):
        return plan([(1, REGISTER), (2, REGISTER)], crew,
                    hourly or {h: (12 if 8 <= h < 20 else 0) for h in range(24)},
                    opens=((6, 22),), shifts=shifts, **kw)

    def week(self, i, days, start=6, end=18, register=1):
        return [{"wd": d, "employeeId": i if isinstance(i, str) else f"s{i}", "itemInstanceId": register,
                 "startingHour": start, "endingHour": end, "type": 1} for d in days]

    def hours(self, row):
        out = collections.Counter()
        for s in staffed(row):
            out[who(row, s)] += hours(s)
        return out

    def test_nobody_satisfied_now_is_cut_to_a_stub(self):
        crew = [employee(f"s{i}", [SERVICE], demands=(FULLTIME,)) for i in range(6)]
        pairs = [(reg, day) for reg in (1, 2) for day in range(7)]
        shifts = []
        for i in range(6):
            for reg, day in pairs[2 * i:2 * i + 2]:
                shifts += self.week(i, [day], 6, 18, reg) + self.week(i, [(day + 3) % 7], 18, 22, reg)
        row = self.shop(crew, shifts)
        for plan_row in (row, row["fullCover"], row["openCover"]):
            got = {}
            for s in staffed(plan_row):
                got[who(row, s)] = got.get(who(row, s), 0) + hours(s)
            self.assertTrue(all(h >= 30 for h in got.values()), got)
            idle = {f"s{i}" for i in range(6)} - set(got)
            self.assertEqual(set(plan_row["_hire"]["spare"]), idle)

    def test_a_stub_keeps_the_week_they_have(self):
        crew = [employee("a", [SERVICE], demands=(FULLTIME,)),
                employee("b", [SERVICE], demands=(FULLTIME,))]
        shifts = self.week("a", [0, 1, 2, 3], 8, 16) + self.week("b", [3, 4, 5, 6], 8, 16, 2)

        def run():
            row = plan([(1, REGISTER), (2, REGISTER)], crew,
                       {h: (12 if 8 <= h < 16 else 0) for h in range(24)},
                       opens=((8, 16),), shifts=shifts)
            return self.hours(row)

        got = run()
        self.assertTrue(all(h == 0 or h >= 30 for h in got.values()), got)
        with unittest.mock.patch.object(ba_dashboard, "_weeks_now", lambda current, pool: {}):
            bare = run()
        self.assertTrue(any(0 < h < 30 for h in bare.values()), bare)

    def test_a_cut_that_keeps_them_satisfied_is_made_and_named(self):
        crew = [employee("a", [SERVICE], demands=(FULLTIME,)),
                employee("b", [SERVICE], demands=(FULLTIME,))]
        for e in crew:
            e["assignedWeeklyHours"] = 48
        shifts = self.week(0, [0, 1, 2, 3], 8, 20) + self.week(1, [4, 5, 6, 0], 8, 20, register=2)
        row = self.shop(crew, shifts, {h: (6 if 8 <= h < 20 else 0) for h in range(24)})
        got = self.hours(row)
        self.assertTrue(all(h >= 30 for h in got.values()), got)
        self.assertEqual(row["shortHours"], [])
        cut = {pid for pid, h in got.items() if h < 48}
        self.assertTrue(cut)
        self.assertEqual({f["id"] for f in row["_hire"]["fewer"]}, cut)

    def test_somebody_with_no_hours_demand_gives_way(self):
        crew = [employee("a", [SERVICE], demands=(FULLTIME,)), employee("z", [SERVICE])]
        shifts = self.week("a", [0, 1, 2]) + self.week("z", [3, 4, 5], register=2)
        row = self.shop(crew, shifts, {h: (6 if 8 <= h < 14 else 0) for h in range(24)})
        got = self.hours(row)
        self.assertGreaterEqual(got["a"], 30)
        self.assertLessEqual(got["a"] + got["z"], 42)

    def test_somebody_short_now_is_not_made_shorter(self):
        crew = [employee(f"s{i}", [SERVICE], demands=(FULLTIME,)) for i in range(4)]
        shifts = []
        shifts += self.week(0, [0, 1, 2]) + self.week(1, [3, 4, 5])
        shifts += self.week(2, [6, 0, 1], register=2) + self.week(3, [3, 4], 8, 18, register=2)
        row = self.shop(crew, shifts, {h: (6 if 8 <= h < 14 else 0) for h in range(24)})
        self.assertTrue(self.hours(row)["s3"] == 0 or self.hours(row)["s3"] >= 20)


class CurrentSecurityTest(unittest.TestCase):
    def test_a_locker_shift_is_counted_as_security(self):
        shifts = [
            {"wd": 1, "employeeId": "g", "itemInstanceId": 9,
             "startingHour": 0, "endingHour": 12, "type": 1},
        ]
        row = plan(
            [(1, REGISTER), (9, LOCKER)],
            [employee("g", [GUARD, SERVICE])],
            FLAT,
            shifts=shifts,
        )
        self.assertEqual(row["current"]["security"], 1)
        [now] = row["current"]["list"]
        self.assertEqual(kind(now), "security")


class ResidueMembershipTest(unittest.TestCase):
    def test_an_assigned_employee_given_no_day_at_all_is_in_shortdays(self):
        people = [
            employee(f"p{i:02d}", [SERVICE], demands=("ba:jobdemand_fourdaysweek",))
            for i in range(40)
        ]
        row = plan([(1, REGISTER)], people, FLAT)
        worked = {s["p"] for s in row["shifts"]}
        idle = [r for r in row["shortDays"] if r["days"] == 0]
        self.assertTrue(idle, "somebody with no day at all is still short of four")
        self.assertEqual(idle[0]["want"], 4)
        self.assertNotIn(idle[0]["p"], worked)
        self.assertEqual(len(row["shortDays"]), 40 - len(
            [p for p in worked if p is not None
             and sum(1 for s in row["shifts"] if s["p"] == p) >= 4]
        ))

    def sites_with_an_unplaceable_bench(self):
        return plan_sites(
            [
                dict(items=[(1, REGISTER)], hourly={h: 1 for h in range(24)}, number=12),
                dict(items=[(2, REGISTER)], hourly={h: 1 for h in range(24)}, number=14),
            ],
            [
                employee("here12", [SERVICE], number=12,
                         demands=("ba:jobdemand_fulltime",)),
                employee("here14", [SERVICE], number=14,
                         demands=("ba:jobdemand_fulltime",)),
                employee("spare", [GUARD], here=False,
                         demands=("ba:jobdemand_fulltime",)),
            ],
        )

    def test_a_bench_member_nobody_took_belongs_to_no_site(self):
        rows = self.sites_with_an_unplaceable_bench()
        self.assertEqual(len(rows), 2)
        for row in rows:
            named_here = {person["id"] for person in row["people"]}
            self.assertNotIn("spare", named_here)
            self.assertEqual(row["bench"], [])
            for entry in row["shortHours"] + row["shortDays"]:
                self.assertNotEqual(row["people"][entry["p"]]["id"], "spare")

    def test_each_site_names_its_own_person_and_nobody_else(self):
        first, second = self.sites_with_an_unplaceable_bench()
        self.assertEqual([p["id"] for p in first["people"]], ["here12"])
        self.assertEqual([p["id"] for p in second["people"]], ["here14"])
        self.assertEqual(first["headcount"][SERVICE]["have"], 1)
        self.assertEqual(second["headcount"][SERVICE]["have"], 1)
        self.assertNotIn(GUARD, first["headcount"])


class OddSaveTest(unittest.TestCase):
    def test_a_product_that_is_not_a_name_is_ignored(self):
        row = plan(
            [(1, REGISTER)],
            [employee("a", [SERVICE])],
            FLAT,
            products=[{"not": "a name"}, 7, None, "ba:itemname_classiccheapmaleclothing"],
        )
        self.assertIsNotNone(row)
        self.assertTrue(row["shifts"])

    SPECS = [
        dict(items=[(1, REGISTER)], hourly={h: 1 for h in range(24)}, number=12),
        dict(items=[(2, REGISTER)], hourly={h: 1 for h in range(24)}, number=14),
    ]

    def test_a_site_that_cannot_be_planned_says_so_and_costs_nothing_else(self):
        people = [employee("a", [SERVICE], number=12), employee("b", [SERVICE], number=14)]
        real = ba_dashboard._plan_site

        def explode(save, names, business, building, *args, **kw):
            if business["key"].endswith("#12"):
                raise ValueError("this site is broken")
            return real(save, names, business, building, *args, **kw)

        with unittest.mock.patch.object(ba_dashboard, "_plan_site", explode), \
                contextlib.redirect_stderr(io.StringIO()):
            rows = plan_sites(self.SPECS, people)
        self.assertEqual(len(rows), 2)
        broken, whole = rows
        self.assertTrue(broken.pop("error").startswith("ValueError: this site is broken, in "))
        self.assertEqual(
            broken,
            {"key": site_key((STREET, 12)), "name": "HART. Test 12",
             "typeSlug": SHOP, "failed": True},
        )
        self.assertNotIn("failed", whole)
        self.assertTrue(whole["shifts"])

    def test_a_site_that_fails_after_placing_people_leaves_no_trace(self):
        people = [
            employee("b", [SERVICE], number=14, demands=("ba:jobdemand_fulltime",)),
            employee("free", [SERVICE], here=False,
                     demands=("ba:jobdemand_fulltime",)),
        ]
        real = ba_dashboard._current_roster

        def explode(save, building, stations):
            if building["StreetNumber"] == 12:
                raise ValueError("this site's schedule is malformed")
            return real(save, building, stations)

        with unittest.mock.patch.object(ba_dashboard, "_current_roster", explode), \
                contextlib.redirect_stderr(io.StringIO()):
            rows = plan_sites(self.SPECS, people)
        self.assertEqual(len(rows), 2)
        broken, whole = rows
        self.assertTrue(broken["failed"])

        alone = plan_sites([self.SPECS[1]], people)[0]
        self.assertEqual(
            json.dumps(whole["shifts"], sort_keys=True),
            json.dumps(alone["shifts"], sort_keys=True),
        )
        self.assertEqual(
            [p["id"] for p in whole["people"]], [p["id"] for p in alone["people"]]
        )
        self.assertIn("free", {p["id"] for p in whole["people"]})
        self.assertEqual(whole["headcount"][SERVICE]["have"],
                         alone["headcount"][SERVICE]["have"])


class HashSeedTest(unittest.TestCase):
    SCRIPT = """
import json
from tests import test_staffing as t
row = t.plan(
    [(1, t.REGISTER), (2, t.REGISTER), (8, t.CLEAN_STATION), (9, t.LOCKER)],
    [t.employee("p%d" % i, [t.SERVICE, t.CLEANING, t.GUARD], wage=20 + i,
                demands=("ba:jobdemand_fulltime",) if i % 2 else
                        ("ba:jobdemand_fulltime", "ba:jobdemand_fivedaysweek"))
     for i in range(8)],
    t.FLAT,
)
print(json.dumps(row["shifts"], sort_keys=True))
"""

    def test_two_hash_seeds_give_the_same_shifts(self):
        made = under_seeds(self.SCRIPT)
        self.assertEqual(made[0], made[1])
        self.assertTrue(json.loads(made[0]))


class WeekTakeTest(unittest.TestCase):
    @staticmethod
    def person(pid):
        return {"id": pid, "name": pid.upper(), "addr": 1}

    @staticmethod
    def line(pid, wd, start, end, station=1):
        return {"wd": wd, "station": station, "skill": SERVICE, "kind": "serve",
                "from": start, "to": end, "employee": pid, "name": pid.upper(),
                "hours": end - start, "fromBench": False}

    def week_with(self, *lines):
        state = {"a": ba_dashboard._fresh_state(), "b": ba_dashboard._fresh_state()}
        for row in lines:
            ba_dashboard._take_over(row, self.person(row["employee"]), state)
        return state

    def test_a_piece_keeps_the_day_even_when_it_empties_it(self):
        state = self.week_with(self.line("a", 2, 8, 16))
        week = state["a"]
        ba_dashboard._week_take(week, 2, 12, 16)
        self.assertEqual(week["hours"], 4)
        self.assertEqual(week["busy"][2], set(range(8, 12)))
        self.assertEqual(week["days"], {2})
        ba_dashboard._week_take(week, 2, 8, 12)
        self.assertEqual(week["busy"][2], set())
        self.assertEqual(week["days"], {2})
        self.assertEqual(week["stations"], {(1, 2)}, "the station is not its business")

    def test_a_whole_line_drops_the_day_only_once_it_is_empty(self):
        state = self.week_with(self.line("a", 3, 6, 10), self.line("a", 3, 14, 18))
        trial = ba_dashboard._copy_state(state["a"])
        ba_dashboard._week_take(trial, 3, 6, 10, drop_day=True)
        self.assertEqual(trial["days"], {3}, "the evening line still works that day")
        ba_dashboard._week_take(trial, 3, 14, 18, drop_day=True)
        self.assertEqual(trial["days"], set())
        self.assertEqual(trial["hours"], 0)
        self.assertEqual(state["a"]["hours"], 8, "the copy leaves the real week alone")
        self.assertEqual(state["a"]["busy"][3], set(range(6, 10)) | set(range(14, 18)))
        self.assertEqual(state["a"]["days"], {3})

    def test_week_off_keeps_a_station_another_line_still_holds(self):
        first, second = self.line("a", 1, 6, 10), self.line("a", 1, 14, 18)
        other = self.line("a", 1, 10, 14, station=2)
        rows = [first, second, other]
        state = self.week_with(*rows)
        ba_dashboard._week_off(first, self.person("a"), state, rows)
        self.assertEqual(state["a"]["stations"], {(1, 1), (2, 1)})
        self.assertEqual(state["a"]["days"], {1})
        self.assertEqual((first["employee"], first["name"], first["fromBench"]),
                         (None, None, False))
        ba_dashboard._week_off(other, self.person("a"), state, rows)
        self.assertEqual(state["a"]["stations"], {(1, 1)})
        ba_dashboard._week_off(second, self.person("a"), state, rows)
        self.assertEqual(state["a"]["stations"], set())
        self.assertEqual(state["a"]["days"], set())
        self.assertEqual(state["a"]["hours"], 0)

    def test_hand_over_moves_the_whole_line(self):
        row = self.line("a", 4, 8, 16)
        rows = [row]
        state = self.week_with(row)
        ba_dashboard._hand_over(row, self.person("a"), self.person("b"), state, rows)
        self.assertEqual((state["a"]["hours"], state["a"]["days"], state["a"]["stations"]),
                         (0, set(), set()))
        self.assertEqual((state["b"]["hours"], state["b"]["days"], state["b"]["stations"]),
                         (8, {4}, {(1, 4)}))
        self.assertEqual((row["employee"], row["name"]), ("b", "B"))

    def test_piece_over_leaves_the_donor_the_head(self):
        row = self.line("a", 5, 8, 16)
        rows = [row]
        state = self.week_with(row)
        piece = ba_dashboard._piece_over(row, self.person("a"), self.person("b"),
                                         state, rows, 3)
        self.assertEqual((row["from"], row["to"], row["hours"]), (8, 13, 5))
        self.assertEqual((piece["from"], piece["to"], piece["employee"]), (13, 16, "b"))
        self.assertEqual(state["a"]["busy"][5], set(range(8, 13)))
        self.assertEqual((state["a"]["hours"], state["a"]["days"], state["a"]["stations"]),
                         (5, {5}, {(1, 5)}))
        self.assertEqual(state["b"]["busy"][5], set(range(13, 16)))
