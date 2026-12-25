import math
import unittest

from ba_dashboard import RECIPE_ITEMS, SUPPLY_MARGIN, Names, _line_use, _supply, site_key
from tests.test_factory_staffing import line_of, rostered_chain
from tests.test_supply_facts import BEER, FACTORY, RECIPES, RID, SHOP_A, SHOP_B, WATER, Company, beer_chain

MALTINGS = ("upper_road", 7)


def lines_at(c, addr):
    site = next(s for s in c.supply["factories"]["sites"]
                if c.business_list[s["s"]]["key"] == site_key(addr))
    return site["lines"]


def run_with(c, recipes, history=None):
    c.business_list = c.businesses()
    c.supply = _supply(c.save(), Names({}), c.business_list, c.day, {}, recipes, history)
    return c


class LineUseTests(unittest.TestCase):
    def test_a_line_whose_shops_sell_past_24_hours_is_short_by_machines(self):
        _site, line = line_of(rostered_chain([24], sold_a=1000))
        self.assertEqual(line["makes"], 720)
        self.assertEqual((line["soldDay"], line["needDay"]), (1000, round(1000 * (1 + SUPPLY_MARGIN))))
        self.assertEqual(line["production"], {"status": "short", "level": "critical",
                                              "more": 1, "makesWith": 1440})
        self.assertEqual(line["needHours"], {"cap": 24, "dem": 24})
        self.assertEqual((line["status"], line["dem"]["status"]), ("covered", "covered"))

    def test_more_machines_follow_the_recipe_rate(self):
        _site, line = line_of(rostered_chain([24], sold_a=2000))
        need = 2000 * (1 + SUPPLY_MARGIN)
        self.assertEqual(line["production"]["more"], math.ceil(need / 720) - 1)
        self.assertEqual(line["production"]["makesWith"], math.ceil(need / 720) * 720)

    def test_only_the_margin_past_capacity_is_a_warning(self):
        _site, line = line_of(rostered_chain([24], sold_a=650))
        self.assertEqual(line["production"], {"status": "short", "level": "warn", "more": 1, "makesWith": 1440})

    def test_a_line_that_keeps_up_is_covered(self):
        _site, line = line_of(rostered_chain([24], sold_a=200))
        self.assertEqual((line["soldDay"], line["needDay"]), (200, 230))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})

    def test_sold_does_not_depend_on_the_hours_on_the_schedule(self):
        _site, line = line_of(rostered_chain([6], sold_a=1000))
        self.assertEqual((line["makes"], line["soldDay"]), (720, 1000))
        self.assertEqual(line["production"]["more"], 1)

    def test_no_demand_read_means_no_figures(self):
        self.assertEqual(_line_use(1, 30, 720, None, None), {"soldDay": None, "needDay": None, "production": None})

    def test_a_line_nothing_draws_on_reads_zero_and_covered(self):
        _site, line = line_of(rostered_chain([24], sold_a=0, bar_target=0))
        self.assertEqual((line["soldDay"], line["needDay"], line["production"]),
                         (0, 0, {"status": "covered", "level": "ok"}))

    def test_exactly_at_capacity_with_the_margin_is_covered(self):
        use = 720 / (1 + SUPPLY_MARGIN)
        self.assertEqual(_line_use(1, 30, 720, use, use)["production"], {"status": "covered", "level": "ok"})


class SoldIsMeasuredTests(unittest.TestCase):
    def test_a_new_shops_coming_week_is_in_the_need_not_in_sold(self):
        c = beer_chain(opened_b=16, sold_b=75, sold_days_b=[[17, 50], [18, 75], [19, 100]])
        line = lines_at(c, FACTORY)[0]
        self.assertEqual(line["soldDay"], 275)
        self.assertEqual(line["needDay"], round(400 * (1 + SUPPLY_MARGIN)))

    def test_a_shelf_with_a_target_and_no_sales_sizes_hours_not_machines(self):
        _site, line = line_of(rostered_chain([24], sold_a=0, bar_units=0))
        self.assertEqual((line["soldDay"], line["needDay"]), (0, 0))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})
        self.assertEqual(line["needHours"]["dem"], math.ceil(400 * (1 + SUPPLY_MARGIN) / 30))

    def test_a_new_shops_top_up_asks_for_no_machines(self):
        c = Company()
        c.factory(FACTORY, "Brewery")
        c.shop(SHOP_A, "Beer Bar")
        c.shop(SHOP_B, "Beer Shop", opened=c.day - 2, trade_days=2)
        c.hold(FACTORY, WATER, 500)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 200, 600)
        c.hold(SHOP_B, BEER, 100, 0)
        c.plan(FACTORY, SHOP_A, BEER, 400)
        c.plan(FACTORY, SHOP_B, BEER, 600)
        run_with(c, RECIPES)
        line = lines_at(c, FACTORY)[0]
        self.assertEqual((line["makes"], line["soldDay"], line["needDay"]), (720, 600, 690))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})

    def test_a_downstream_lines_top_up_asks_its_feeder_for_no_machines(self):
        rid, malt = next((r, i) for r, i in sorted(RECIPE_ITEMS.items()) if i != BEER)
        recipes = {
            BEER: {"slug": BEER, "item": "Beer", "out": 30, "workstation": "bottledgoods",
                   "ingredients": [{"slug": malt, "item": "Malt", "per": 10}]},
            malt: {"slug": malt, "item": "Malt", "out": 20, "workstation": "bottledgoods", "ingredients": []},
        }
        c = Company()
        c.factory(MALTINGS, "Maltings", rid=rid)
        c.factory(FACTORY, "Brewery")
        c.shop(SHOP_A, "Beer Bar")
        c.hold(MALTINGS, malt, 100)
        c.hold(FACTORY, malt, 250)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 0, 0)
        c.plan(MALTINGS, FACTORY, malt, 300)
        c.plan(FACTORY, SHOP_A, BEER, 600)
        run_with(c, recipes)
        line = lines_at(c, MALTINGS)[0]
        self.assertEqual((line["soldDay"], line["needDay"]), (0, 0))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})

    def test_a_target_far_above_sales_asks_for_no_machines(self):
        _site, line = line_of(rostered_chain([24], sold_a=200, bar_target=5000))
        self.assertEqual((line["soldDay"], line["needDay"]), (200, 230))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})

    def test_a_line_only_a_downstream_factory_eats_sells_nothing(self):
        rid, malt = next((r, i) for r, i in sorted(RECIPE_ITEMS.items()) if i != BEER)
        recipes = {
            BEER: {"slug": BEER, "item": "Beer", "out": 30, "workstation": "bottledgoods",
                   "ingredients": [{"slug": malt, "item": "Malt", "per": 10}]},
            malt: {"slug": malt, "item": "Malt", "out": 20, "workstation": "bottledgoods", "ingredients": []},
        }
        c = Company()
        c.factory(MALTINGS, "Maltings", rid=rid)
        c.factory(FACTORY, "Brewery")
        c.shop(SHOP_A, "Beer Bar")
        c.hold(MALTINGS, malt, 100)
        c.hold(FACTORY, malt, 250)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 200, 300)
        c.plan(MALTINGS, FACTORY, malt, 300)
        c.plan(FACTORY, SHOP_A, BEER, 400)
        run_with(c, recipes)
        line = lines_at(c, MALTINGS)[0]
        self.assertEqual(line["soldDay"], 0)
        self.assertEqual(line["needDay"], round(100 * (1 + SUPPLY_MARGIN)))
        self.assertEqual(lines_at(c, FACTORY)[0]["soldDay"], 300)


class SharedProductTests(unittest.TestCase):
    def test_two_lines_making_one_product_split_sold_and_need(self):
        class History:
            def named(self, _character):
                return {"rid-x": BEER}

        c = Company()
        c.site(FACTORY, "Brewery", kind="ba:businesstype_factory", machines=[RID, "rid-x"])
        c.shop(SHOP_A, "Beer Bar")
        c.hold(FACTORY, WATER, 500)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 200, 1500)
        c.plan(FACTORY, SHOP_A, BEER, 400)
        run_with(c, RECIPES, History())
        lines = lines_at(c, FACTORY)
        self.assertEqual(len(lines), 2)
        for line in lines:
            self.assertEqual((line["makes"], line["soldDay"], line["needDay"]),
                             (720, 750, round(750 * (1 + SUPPLY_MARGIN))))
            self.assertEqual(line["production"], {"status": "short", "level": "critical",
                                                  "more": 1, "makesWith": 1440})


class TwoStatusesTests(unittest.TestCase):
    def test_an_order_short_and_a_production_short_are_two_statuses(self):
        c = Company()
        c.factory(FACTORY, "Brewery")
        c.shop(SHOP_A, "Beer Bar")
        c.hold(FACTORY, WATER, 250)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 200, 1000)
        c.plan(FACTORY, SHOP_A, BEER, 400)
        c.contract(FACTORY, WATER, 500)
        c.run()
        _site, line = line_of(c)
        self.assertEqual(line["production"]["status"], "short")
        self.assertEqual(line["production"]["more"], 1)
        for mode in ("cap", "dem"):
            with self.subTest(mode=mode):
                order = c.fact(FACTORY, WATER, mode)
                self.assertEqual((order["st"], order["why"]), ("short", "order"))
        self.assertEqual(line["status"], "covered")


class SwitchedOffTests(unittest.TestCase):
    def test_a_machine_set_to_produce_up_to_0_leaves_its_line(self):
        c = Company()
        c.factory(FACTORY, "Brewery", machines=3)
        c.shop(SHOP_A, "Beer Bar")
        c.hold(FACTORY, WATER, 500)
        c.hold(FACTORY, BEER, 300)
        c.hold(SHOP_A, BEER, 200, 1000)
        c.plan(FACTORY, SHOP_A, BEER, 400)
        save = c.save()
        factory = next(r for r in save.root["BuildingRegistrations"]
                       if (r["StreetName"], r["StreetNumber"]) == FACTORY)
        factory["itemInstances"][2]["$v"].update(produceUpTo=True, produceUpToValue=0)
        c.business_list = c.businesses()
        c.supply = _supply(save, Names({}), c.business_list, c.day, {}, RECIPES)
        site = next(s for s in c.supply["factories"]["sites"]
                    if c.business_list[s["s"]]["key"] == site_key(FACTORY))
        [line] = site["lines"]
        self.assertEqual((site["machines"], line["machines"], line["makes"]), (3, 2, 1440))
        self.assertEqual(line["production"], {"status": "covered", "level": "ok"})
        [water] = site["needs"]
        self.assertEqual(water["perDay"], 2 * 10 * 24)
        self.assertEqual(site["_offPosts"], [{"id": "m-2", "item": "Beer", "slot": 3}])
