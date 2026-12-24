import copy
import os
import tempfile
import unittest
from unittest.mock import patch

import ba_dashboard
from ba_alerts import _price_notes
from ba_save import Names, load_save
from tests.save_fixtures import BEER, GIFT, SODA, UMBRELLA, data_company, write_data_save

MIDTOWN = "ba:neighborhood_midtown"
LOWER = "ba:neighborhood_lowermanhattan"


class PricingTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.root = data_company()

    def core(self):
        path = os.path.join(self.dir.name, "save.hsg")
        with patch("tests.save_fixtures.data_company", return_value=copy.deepcopy(self.root)):
            write_data_save(path)
        return ba_dashboard.extract(load_save(path), Names({}), None)

    def pricing(self):
        return self.core()["pricing"]

    def rival(self, name):
        return next(r for r in self.root["BuildingRegistrations"] if r and r.get("BusinessName") == name)

    def shop_of(self, item):
        return next(r for r in self.root["BuildingRegistrations"]
                    if r.get("RentedByPlayer") and any(p["itemName"] == item for p in r.get("retailPrices") or ()))

    def row(self, pricing, item, hood=None):
        rows = [r for r in pricing["rows"] if r["slug"] == item and hood in (None, r["hood"])]
        return rows[0] if rows else None

    def set_price(self, reg, item, price):
        next(p for p in reg["retailPrices"] if p["itemName"] == item)["price"] = price

    def test_a_rivals_lower_price_is_the_reference(self):
        row = self.row(self.pricing(), BEER)
        self.assertEqual((row["hood"], row["asked"], row["best"]), (MIDTOWN, 4.5, 7.56))
        site = row["sites"][0]
        self.assertEqual(site["state"], "under")
        self.assertAlmostEqual(site["gain"], (7.56 - 6.0) * site["paid"], delta=0.05)

    def test_without_a_cheaper_rival_the_usual_price_is_the_reference(self):
        self.set_price(self.rival("Corner Gifts"), BEER, 400.0)
        row = self.row(self.pricing(), BEER)
        self.assertEqual(row["best"], int(row["usual"] * 168.2) / 100)

    def test_a_closed_rival_sets_no_reference(self):
        self.rival("Corner Gifts")["temporarilyClosed"] = True
        self.assertIsNone(self.row(self.pricing(), BEER)["asked"])

    def test_a_monopoly_adds_its_bonus(self):
        with_bonus = self.row(self.pricing(), GIFT)
        self.assertTrue(with_bonus["monopoly"])
        for entry in self.root["productMarketEntries"]:
            for value in entry["demandValues"]:
                value["hasPlayerMonopoly"] = False
        without = self.row(self.pricing(), GIFT)
        self.assertAlmostEqual(with_bonus["best"] - without["best"], 0.3 * without["usual"], delta=0.011)

    def test_the_ceiling_never_passes_the_games_limit(self):
        self.assertEqual(ba_dashboard._price_ceiling(9000, 1.5, True), 9999.99)

    def test_a_price_above_the_ceiling_is_over_and_gains_nothing(self):
        self.set_price(self.shop_of(BEER), BEER, 9.0)
        row = self.row(self.pricing(), BEER)
        self.assertEqual((row["sites"][0]["state"], row["gain"]), ("over", 0))

    def test_a_price_at_the_ceiling_is_ok(self):
        self.set_price(self.shop_of(BEER), BEER, 7.56)
        self.assertEqual(self.row(self.pricing(), BEER)["sites"][0]["state"], "ok")

    def test_an_own_cheaper_shop_holds_the_other_back(self):
        with patch.object(ba_dashboard, "_price_listings", return_value=(
                {(BEER, MIDTOWN): [("a#1", 5.0, 10), ("b#2", 12.0, 10)]}, {}, set())), \
             patch.object(ba_dashboard, "_price_level", return_value=1.2):
            row = self.row(self.pricing(), BEER)
        self.assertEqual([s["state"] for s in row["sites"]], ["under", "held"])
        self.assertLess(row["now"], 12.0)
        self.assertEqual(row["best"], 14.39)
        self.assertEqual([s["below"] for s in row["sites"]], [True, True])

    def test_a_cheaper_shop_without_sales_is_still_one_to_raise(self):
        with patch.object(ba_dashboard, "_price_listings", return_value=(
                {(BEER, MIDTOWN): [("a#1", 5.0, 0), ("b#2", 6.0, 500)]}, {}, set())):
            core = self.core()
        row = self.row(core["pricing"], BEER)
        self.assertEqual([(s["below"], s["gain"] > 0) for s in row["sites"]], [(True, False), (True, True)])
        found = next(a for a in core["alerts"] if a["group"] == "price")
        self.assertEqual(found["ev"]["top"][0]["price"], 5.0)

    def test_a_supplier_event_withholds_the_product(self):
        self.assertIsNone(self.row(self.pricing(), UMBRELLA))

    def test_a_product_that_did_not_sell_gains_nothing(self):
        self.assertEqual(self.row(self.pricing(), SODA)["gain"], 0)

    def test_free_units_are_not_counted(self):
        before = self.row(self.pricing(), BEER)["sites"][0]["paid"]
        for entry in self.shop_of(BEER)["orderHistory"]:
            for sale in list(entry["itemSales"]):
                entry["itemSales"].append({
                    **sale, "totalPrice": 0.0,
                    "itemSoldBreakdownEntries": [{"amount": sale["amountSold"], "price": 0}]})
        self.assertEqual(self.row(self.pricing(), BEER)["sites"][0]["paid"], before)

    def test_a_mod_that_reads_prices_withholds_everything(self):
        for reason in ("footfall", "economyUnknown"):
            with patch.object(ba_dashboard.ModRules, "price_response_unknown", reason):
                core = self.core()
            self.assertEqual((core["pricing"]["rows"], core["pricing"]["unavailable"]), ([], reason))
            self.assertFalse([a for a in core["alerts"] if a["group"] == "price"])

    def manage(self, manual=()):
        person = self.root["EmployeeInstances"][0]
        self.root["pricingManagerPlans"] = [{
            "assignedEmployeeId": person["id"], "supervisedNeighborhood": MIDTOWN,
            "manuallyPricedItems": list(manual)}]

    def test_a_pricing_managers_products_leave_the_total(self):
        before = self.pricing()
        self.manage()
        after = self.pricing()
        self.assertTrue(self.row(after, BEER)["managed"])
        self.assertIn(MIDTOWN, after["managers"])
        self.assertAlmostEqual(before["gain"] - after["gain"], self.row(before, BEER)["gain"], delta=0.02)

    def test_a_product_typed_over_the_manager_stays_in(self):
        self.manage([BEER])
        pricing = self.pricing()
        self.assertFalse(self.row(pricing, BEER)["managed"])
        self.assertEqual(pricing["managers"][MIDTOWN]["manual"], [BEER])

    def test_one_company_wide_finding(self):
        core = self.core()
        found = [a for a in core["alerts"] if a["group"] == "price"]
        self.assertEqual(len(found), 1)
        self.assertEqual((found[0]["worth"], found[0]["siteKey"]), (core["pricing"]["gain"], None))
        self.assertEqual([t["slug"] for t in found[0]["ev"]["top"]], [GIFT, BEER])

    def test_no_finding_for_managed_or_tiny_gains(self):
        site = {"key": "a#1", "price": 1.0, "gain": 0.4, "below": True}
        row = {"slug": BEER, "hood": LOWER, "best": 1.1, "gain": 0.4, "managed": False, "sites": [site]}
        self.assertEqual(_price_notes({"rows": [row], "gain": 0.4}), [])
        self.assertEqual(_price_notes({"rows": [{**row, "gain": 50, "managed": True}], "gain": 0}), [])
        self.assertEqual(_price_notes({}), [])


if __name__ == "__main__":
    unittest.main()
