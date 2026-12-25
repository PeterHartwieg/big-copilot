import unittest
from tests.i18n_check import MsgAsserts

from ba_dashboard import (
    Names, _feed_notes, _idle_notes, _deepest_use, _import_catch_up,
    _scheduled_import_gap, _supply, site_key,
)
from tests.test_recipe_identity import BEER, RID, WATER, SaveStub

BAG = "ba:itemname_paperbag"
DAY = 10
FACTORY, HUB, DISTRIB, FACTORY2 = ("factory", 0), ("depot", 1), ("depot", 2), ("factory", 1)


def tx(day, items):
    return {"dayOfDelivery": day,
            "deliveryItems": [{"itemName": item, "amountDelivered": amount}
                              for item, amount in items.items()]}


def ship(log, day, source, dest, items):
    log.setdefault(source, []).append(tx(day, {i: -a for i, a in items.items()}))
    if dest is not None:
        log.setdefault(dest, []).append(tx(day, dict(items)))


def import_contract(item, amount, *, smart=False, last=0, day=14):
    order = {"importAddress": ("pier", 1), "isActive": True, "nextDeliveryDay": day,
             "products": [{"itemName": item, "amount": amount, "amountOrderedLastWeek": last,
                           "assignedWarehouse": HUB}]}
    if smart:
        order["isTarget"] = True
    return order


class Fixture:
    def __init__(self, rids=(RID,)):
        self.rids = rids
        self.log = {}
        self.contracts = []
        self.targets = []
        self.units = {FACTORY: {WATER: 50, BEER: 400}, HUB: {WATER: 3000}, DISTRIB: {},
                      FACTORY2: {WATER: 50, BEER: 400}}
        self.machine = {}
        self.also_eats = []

    def run(self, hour=12):
        save = SaveStub([[rid] for rid in self.rids], hours=24)
        save.address = lambda value: value
        save.root["BuildingRegistrations"][0]["itemInstances"][0]["$v"].update(self.machine)
        for number, building in enumerate(save.root["BuildingRegistrations"]):
            building["deliveryTransactions"] = self.log.get(("factory", number), [])
        for site in (HUB, DISTRIB):
            save.root["BuildingRegistrations"].append({
                "RentedByPlayer": True, "StreetName": site[0], "StreetNumber": site[1],
                "itemInstances": [], "deliveryTransactions": self.log.get(site, []),
            })
        plans = {}
        for source, dest, item, amount in self.targets:
            plan = plans.setdefault(source, {"targetAddress": source, "destinations": []})
            plan["destinations"].append({"deliveryTargetAddress": dest,
                                         "stockTargets": [{"itemName": item, "targetAmount": amount}]})
        save.root.update(Hour=hour, Minute=0, importPartnerships=self.contracts,
                         logisticsManagerPlans=list(plans.values()))
        label = {WATER: "Water", BEER: "Beer", BAG: "Paper Bag"}
        self.businesses = [{
            "key": site_key(site), "name": name, "code": "", "neighbourhood": "",
            "type": kind, "typeSlug": kind, "status": "support",
            "lines": [{"slug": slug, "item": label[slug], "units": units, "rate": 0, "price": 0}
                      for slug, units in self.units[site].items()],
        } for site, name, kind in [(FACTORY, "Factory", "factory"), (HUB, "Import Hub", "warehouse"),
                                   (DISTRIB, "Distrib", "warehouse")]
          + ([(FACTORY2, "Factory 2", "factory")] if len(self.rids) > 1 else [])]
        recipes = {BEER: {"slug": BEER, "item": "Beer", "out": 30, "workstation": "bottledgoods",
                          "ingredients": [{"slug": WATER, "item": "Water", "per": 10}] + self.also_eats}}
        self.recipes = recipes
        self.supply = _supply(save, Names({}), self.businesses, DAY, {}, recipes)
        return self.supply

    def need(self, slug=WATER, site=0):
        return next(n for s in self.supply["factories"]["sites"] if s["s"] == site
                    for n in s["needs"] if n["slug"] == slug)

    def row(self, slug=WATER):
        return next(r for r in self.supply["imports"] if r["s"] == 1 and r["slug"] == slug)

    def fact(self, site, slug=WATER):
        return self.supply["facts"][str(site)][slug]


def forwarding_fixture():
    f = Fixture()
    f.targets = [(HUB, FACTORY, WATER, 300), (FACTORY, DISTRIB, WATER, 250)]
    f.contracts = [import_contract(WATER, 1700, last=1680)]
    for day in range(3, 10):
        ship(f.log, day, HUB, FACTORY, {WATER: 240})
    for day, amount in ((3, 100), (4, 100), (5, 50)):
        ship(f.log, day, FACTORY, DISTRIB, {WATER: amount})
    f.log[HUB].append(tx(7, {WATER: 1680}))
    return f


class ForwardingTests(unittest.TestCase):
    def test_arrives_leaves_out_what_the_factory_sent_on(self):
        f = forwarding_fixture()
        f.run()
        self.assertEqual(f.need()["arrives"], 204)


class ProductionLimitTests(unittest.TestCase):
    def run_limited(self, machine, beer=500, shipped_beer=0):
        f = Fixture()
        f.machine = machine
        f.units[FACTORY][BEER] = beer
        f.targets = [(HUB, FACTORY, WATER, 300)]
        f.contracts = [import_contract(WATER, 1700, last=700)]
        for day in range(3, 10):
            ship(f.log, day, HUB, FACTORY, {WATER: 100})
            if shipped_beer:
                ship(f.log, day, FACTORY, None, {BEER: shipped_beer})
        f.run()
        return f

    def test_a_line_at_its_limit_is_held_by_it(self):
        f = self.run_limited({"produceUpTo": True, "produceUpToValue": 500})
        need = f.need()
        self.assertEqual((need["status"], need["why"], need["level"]), ("covered", "limit", "ok"))
        self.assertTrue(need["limited"])
        line = f.supply["factories"]["sites"][0]["lines"][0]
        self.assertEqual((line["limit"], line["limitHeld"]), (500, True))
        self.assertEqual(_feed_notes(f.businesses, f.supply["factories"], set()), [])

    def test_a_machine_set_to_produce_up_to_0_is_switched_off(self):
        f = self.run_limited({"produceUpTo": True, "produceUpToValue": 0}, beer=0)
        site = f.supply["factories"]["sites"][0]
        self.assertEqual((site["machines"], site["lines"], site["needs"]), (1, [], []))
        self.assertEqual(_feed_notes(f.businesses, f.supply["factories"], set()), [])

    def test_without_the_limit_the_same_line_is_not_drawing(self):
        need = self.run_limited({}).need()
        self.assertEqual((need["status"], need["why"], need["level"]), ("stalled", "notDrawn", "warn"))
        need = self.run_limited({"produceUpTo": True, "produceUpToValue": 500}, beer=400).need()
        self.assertEqual(need["why"], "notDrawn")

    def test_output_a_days_shipments_below_the_limit_is_being_made_back(self):
        f = self.run_limited({"produceUpTo": True, "produceUpToValue": 500}, beer=400, shipped_beer=150)
        self.assertEqual(f.need()["why"], "limit")

    def test_shipping_more_than_the_limit_with_nothing_held_is_a_dry_depot(self):
        f = Fixture()
        f.machine = {"produceUpTo": True, "produceUpToValue": 500}
        f.units[FACTORY][BEER] = 0
        f.units[HUB][WATER] = 100
        f.targets = [(HUB, FACTORY, WATER, 300)]
        f.contracts = [import_contract(WATER, 1700, last=700)]
        for day in range(3, 10):
            ship(f.log, day, HUB, FACTORY, {WATER: 100})
            ship(f.log, day, FACTORY, None, {BEER: 600})
        f.run()
        self.assertFalse(f.supply["factories"]["sites"][0]["lines"][0]["limitHeld"])
        self.assertEqual((f.need()["status"], f.need()["why"]), ("short", "dry"))

    def test_the_tolerance_is_bounded_by_a_share_of_the_limit(self):
        f = self.run_limited({"produceUpTo": True, "produceUpToValue": 500}, beer=100, shipped_beer=600)
        self.assertEqual(f.need()["why"], "notDrawn")
        f = self.run_limited({"produceUpTo": True, "produceUpToValue": 500}, beer=400, shipped_beer=600)
        self.assertEqual(f.need()["why"], "limit")


class PacedByLimitTests(unittest.TestCase):
    def run_paced(self, water_held):
        f = Fixture()
        f.machine = {"produceUpTo": True, "produceUpToValue": 500}
        f.units[FACTORY][BEER] = 300
        f.units[FACTORY][WATER] = water_held
        f.targets = [(HUB, FACTORY, WATER, 300)]
        f.contracts = [import_contract(WATER, 1700, last=940)]
        for day in range(3, 10):
            ship(f.log, day, HUB, FACTORY, {WATER: 134})
            ship(f.log, day, FACTORY, None, {BEER: 400})
        f.run()
        return f

    def test_a_line_making_what_leaves_with_its_input_on_hand_is_held_by_its_limit(self):
        f = self.run_paced(200)
        line = f.supply["factories"]["sites"][0]["lines"][0]
        self.assertTrue(line["limitHeld"])
        need = f.need()
        self.assertTrue(need["limited"])
        self.assertEqual((need["status"], need["why"]), ("covered", "limit"))
        self.assertEqual((f.fact(0)["st"], f.fact(0)["why"]), ("covered", "limit"))
        self.assertEqual(_feed_notes(f.businesses, f.supply["factories"], set()), [])

    def test_the_same_line_with_its_input_run_down_is_not_held_by_it(self):
        f = self.run_paced(20)
        self.assertFalse(f.supply["factories"]["sites"][0]["lines"][0]["limitHeld"])
        self.assertEqual((f.fact(0)["st"], f.fact(0)["why"]), ("stalled", "notDrawn"))


class RoundWalkTests(unittest.TestCase):
    def test_the_need_counts_whole_rounds_and_the_delivery_days_round(self):
        flat = [1] * 7
        self.assertEqual(_deepest_use(100, flat, 10, 12, 1.0, rounds=True), 300)
        self.assertEqual(_deepest_use(100, flat, 10, 12, 0.0, rounds=True), 200)
        self.assertEqual(_deepest_use(100, flat, 10, 12, .5), 150)
        self.assertEqual(_import_catch_up(250, 100, flat, 10, 12, 0.0, rounds=True), 0)
        self.assertEqual(_import_catch_up(250, 100, flat, 10, 12, 1.0, rounds=True), 50)

    def test_a_smart_drop_tops_up_after_that_days_round(self):
        drops = [{"day": 11, "amount": 300, "smart": True}, {"day": 14, "amount": 700}]
        result = _scheduled_import_gap(100, 100, [1] * 7, 10, drops, 0.0, rounds=True)
        self.assertEqual((result["runsOut"], result["catchUp"]), (None, 0))
        dry = _scheduled_import_gap(0, 100, [1] * 7, 10, drops, 0.0, rounds=True)
        self.assertEqual((dry["runsOut"], dry["catchUp"]), (11, 100))
        self.assertIsNone(_scheduled_import_gap(0, 100, [1] * 7, 10, drops, 0.0)["runsOut"])

    def run_depot(self, today_round):
        f = Fixture()
        f.units[HUB][WATER] = 1000
        f.targets = [(HUB, FACTORY, WATER, 300)]
        f.contracts = [import_contract(WATER, 1700, smart=True, last=1680)]
        for day in range(3, 11 if today_round else 10):
            ship(f.log, day, HUB, FACTORY, {WATER: 240})
        f.run()
        return f

    def test_the_rows_walk_charges_rounds(self):
        for today_round, due, catch_up in ((True, 4, 0), (False, 5, 200)):
            with self.subTest(today_round=today_round):
                f = self.run_depot(today_round)
                row = f.row()
                self.assertTrue(row["rounds"])
                self.assertEqual(row["due"], due)
                self.assertEqual(row["dueNeed"], 240 * due)
                self.assertEqual(row["catchUp"], catch_up)

    def test_todays_round_is_read_per_item(self):
        f = Fixture()
        f.also_eats = [{"slug": BAG, "item": "Paper Bag", "per": 10}]
        f.units[HUB] = {WATER: 1000, BAG: 1000}
        f.targets = [(HUB, FACTORY, WATER, 300), (HUB, FACTORY, BAG, 300)]
        f.contracts = [import_contract(WATER, 1700, smart=True, last=1680),
                       import_contract(BAG, 1700, smart=True, last=1680)]
        for day in range(3, 10):
            ship(f.log, day, HUB, FACTORY, {WATER: 240, BAG: 240})
        ship(f.log, 10, HUB, FACTORY, {WATER: 240})
        f.run()
        self.assertEqual((f.row(WATER)["due"], f.row(BAG)["due"]), (4, 5))

    def test_the_goods_flow_panel_uses_the_rows_own_walk(self):
        f = self.run_depot(True)
        node = next(n for n in f.supply["graph"]["nodes"] if n["id"] == site_key(HUB))
        item = next(i for i in node["items"] if i["item"] == "Water")
        self.assertEqual(item["need"], f.row()["dueNeed"])
        self.assertEqual((item["provision"], item["keeps"]), (1700, True))


def chain_fixture():
    f = Fixture(rids=(RID, RID))
    f.targets = [(HUB, FACTORY, WATER, 600), (FACTORY, FACTORY2, WATER, 300)]
    f.contracts = [import_contract(WATER, 3400, last=3360)]
    for day in range(3, 10):
        ship(f.log, day, HUB, FACTORY, {WATER: 480})
        ship(f.log, day, FACTORY, FACTORY2, {WATER: 240})
    return f


class FactoryChainTests(unittest.TestCase):
    def test_a_factory_fed_by_a_factory_is_sized_on_the_import_behind_it(self):
        f = chain_fixture()
        f.run()
        first, second = f.need(site=0), f.need(site=3)
        self.assertEqual(first["depotNeed"], 3360)
        self.assertEqual((second["from"], second["importSite"]), (0, 1))
        self.assertEqual((second["depotNeed"], second["importWeekly"]), (3360, 3400))
        self.assertEqual(second["status"], "covered")
        fact = f.fact(1)
        self.assertEqual((fact["use"], fact["parts"]["lines"], fact["parts"]["sites"]), (3360, 3360, 0))


class RouteAdviceTests(MsgAsserts, unittest.TestCase):
    def test_a_raw_material_routed_where_nothing_uses_it_names_the_route(self):
        f = forwarding_fixture()
        f.units[DISTRIB] = {WATER: 5000}
        f.run()
        row = next(r for r in f.supply["idle"] if r["s"] == 2)
        self.assertTrue(row["dead"])
        self.assertEqual(row["routedFrom"], 0)
        notes = _idle_notes(f.businesses, f.supply["idle"], set())
        text = next(n["text"] for n in notes if n["site"] == "Distrib")
        self.assertMsg(text, "f.dead.route", src="Factory", target=250)

    def test_no_route_advice_where_the_depot_sends_it_on(self):
        f = forwarding_fixture()
        f.units[DISTRIB] = {WATER: 5000}
        f.targets.append((DISTRIB, HUB, WATER, 10))
        f.run()
        self.assertFalse([r for r in f.supply["idle"] if r["s"] == 2 and "routedFrom" in r])
