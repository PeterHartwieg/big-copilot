import unittest
from tests.i18n_check import MsgAsserts, matches, msg_param
from unittest.mock import patch

from tests import test_import_routes as fixtures
from ba_dashboard import (_alerts, _import_drop, _import_level, _import_notes, _import_pass,
                          _level_for, _raise_import, _scheduled_import_gap, _smart_words, _supply,
                          site_key)
from tests.test_import_routes import contract
from tests.test_recipe_identity import WATER


def smart(amount, **options):
    order = contract(amount, **options)
    order["isTarget"] = True
    return order


def drop(amount, is_smart=False, rank=0, day=11):
    return {"day": day, "amount": amount, "smart": is_smart, "rank": rank}


class ImportDropTests(unittest.TestCase):
    def test_plain_contracts_bring_their_amounts(self):
        self.assertEqual(_import_drop(5000, [drop(1000), drop(2000)]), 3000)

    def test_smart_delivery_tops_up_to_its_level(self):
        self.assertEqual(_import_drop(300, [drop(1000, True)]), 700)
        self.assertEqual(_import_drop(1500, [drop(1000, True)]), 0)
        self.assertEqual(_import_drop(-200, [drop(1000, True)]), 1000)

    def test_two_smart_contracts_hold_the_higher_level_not_the_sum(self):
        for order in ([drop(1000, True), drop(1500, True)], [drop(1500, True), drop(1000, True)]):
            with self.subTest(order=[d["amount"] for d in order]):
                self.assertEqual(_import_drop(0, order), 1500)

    def test_a_mixed_depot_follows_the_plan_order(self):
        self.assertEqual(_import_drop(0, [drop(400), drop(1000, True)]), 1000)
        self.assertEqual(_import_drop(0, [drop(1400), drop(1000, True)]), 1400)
        self.assertEqual(_import_drop(0, [drop(1000, True), drop(400)]), 1400)


class ImportLevelTests(unittest.TestCase):
    CASES = [
        ([drop(1000, True)], 0, 1000, 0, 0),
        ([drop(400), drop(1000, True)], 1, 1000, 400, 0),
        ([drop(1000, True), drop(400)], 0, 1000, 0, 400),
        ([drop(1000, True), drop(400), drop(1000, True)], 0, 1000, 0, 400),
        ([drop(500, True), drop(300), drop(600, True)], 0, 500, 0, 300),
        ([drop(500, True), drop(300), drop(900, True)], 2, 900, 300, 0),
        ([drop(1000, True), drop(1500, True)], 1, 1500, 0, 0),
        ([drop(1400), drop(1000, True)], 1, 1000, 1400, 0),
        ([drop(600), drop(500, True), drop(200)], 1, 500, 600, 200),
        ([drop(700)], None, None, 0, 0),
    ]

    def test_the_named_contract_and_the_plain_either_side_of_it(self):
        for drops, at, level, before, after in self.CASES:
            with self.subTest(drops=[(d["amount"], d["smart"]) for d in drops]):
                holds = _import_level(drops)
                self.assertEqual((holds["at"], holds["level"], holds["plainBefore"], holds["plainAfter"]),
                                 (at, level, before, after))

    def test_the_suggested_level_is_what_the_replayed_pass_needs(self):
        drops = [drop(1400), drop(1000, True)]
        self.assertEqual(_level_for(drops, 1, 2000), 2000)
        self.assertEqual(_import_pass(drops, 1, 2000), 2000)
        drops = [drop(600), drop(500, True), drop(200)]
        self.assertEqual(_level_for(drops, 1, 1000), 800)
        self.assertEqual(_import_pass(drops, 1, 800), 1000)
        drops = [drop(500, True), drop(300), drop(600, True)]
        self.assertEqual(_import_level(drops)["at"], 0)
        self.assertEqual(_level_for(drops, 0, 1100), 800)
        self.assertLess(_import_pass(drops, 2, 800), 1100)

    def test_the_search_matches_a_plain_replay_over_many_orders(self):
        import random
        rng = random.Random(3680)
        for case in range(400):
            drops = [drop(rng.choice(range(0, 3001, 50)), rng.random() < .5)
                     for _ in range(rng.randint(1, 5))]
            if not any(d["smart"] for d in drops):
                drops[rng.randrange(len(drops))]["smart"] = True
            at = _import_level(drops)["at"]
            need = rng.randint(1, 8000)
            level = _level_for(drops, at, need)
            with self.subTest(case=case):
                self.assertEqual(level % 10, 0)
                self.assertGreaterEqual(_import_pass(drops, at, level), need)
                smallest = next(n for n in range(0, need + 11, 10)
                                if _import_pass(drops, at, n) >= need)
                self.assertEqual(level, smallest)


class ScheduledGapTests(unittest.TestCase):
    def gap(self, stock, first, *, is_smart):
        return _scheduled_import_gap(
            stock, 100, [1] * 7, 10,
            [drop(first, is_smart, day=11), drop(700, day=15)], 1.0)

    def test_a_smart_drop_on_a_full_depot_brings_only_the_top_up(self):
        plain = self.gap(350, 300, is_smart=False)
        self.assertEqual((plain["runsOut"], plain["catchUp"]), (None, 0))
        level = self.gap(350, 300, is_smart=True)
        self.assertEqual(level["runsOut"], 14)
        self.assertEqual(level["until"], 15)

    def test_the_one_off_counts_that_a_smart_drop_brings_less_after_it(self):
        self.assertEqual(self.gap(350, 300, is_smart=True)["catchUp"], 150)
        self.assertEqual(self.gap(500, 300, is_smart=True)["catchUp"], 0)

    def test_a_level_that_covers_the_week_leaves_only_the_days_before_it(self):
        result = self.gap(0, 500, is_smart=True)
        self.assertEqual((result["runsOut"], result["catchUp"]), (10, 100))

    def test_plain_schedules_keep_their_arithmetic(self):
        result = _scheduled_import_gap(0, 100, [1] * 7, 10,
                                       [{"day": 10, "amount": 100}, {"day": 12, "amount": 600}], .5)
        self.assertEqual((result["catchUp"], result["runsOut"]), (50, 11))


class SmartSupplyTests(MsgAsserts, unittest.TestCase):
    def setUp(self):
        self.routes = fixtures.ImportRoutesTests()

    def depot(self, contracts, **options):
        data = self.routes.build(contracts, **options)
        return data, data["supply"]["factories"]["depots"][1][WATER]

    def test_a_smart_contract_is_a_level_not_a_weekly_sum(self):
        order = smart(3000, last=1200)
        order.update(id="c-1", employeeInstanceId="agent-1", isRepeatingOrder=True)
        _, line = self.depot([order], routed=True)
        self.assertEqual((line["smart"], line["target"], line["weekly"]), (True, 3000, 3000))
        self.assertEqual(line["arrivedLastWeek"], 1200)
        self.assertEqual(line["contracts"], [{
            "order": 0, "group": 0, "product": 0, "id": "c-1", "importer": "1 Pier", "smart": True, "amount": 3000,
            "lastWeek": 1200, "active": True, "repeating": True, "agent": True}])

    def test_missing_flags_read_as_the_games_defaults(self):
        _, line = self.depot([contract(2000)], routed=True)
        self.assertEqual((line["smart"], line["target"], line["weekly"]), (False, None, 2000))
        [only] = line["contracts"]
        self.assertEqual((only["smart"], only["repeating"], only["agent"], only["id"]),
                         (False, False, False, None))

    def test_two_smart_contracts_count_the_higher_level(self):
        _, line = self.depot([smart(3000), smart(1000, pier=2)], routed=True)
        self.assertEqual((line["weekly"], line["target"]), (3000, 3000))
        self.assertEqual([c["order"] for c in line["contracts"]], [0, 1])

    def test_a_mixed_depot_is_modelled_in_the_games_delivery_order(self):
        _, line = self.depot([contract(400), smart(1000, pier=2)], routed=True)
        self.assertEqual((line["smart"], line["target"], line["plainAfter"], line["weekly"]),
                         (True, 1000, 0, 1000))
        _, line = self.depot([smart(1000, pier=2), contract(400)], routed=True)
        self.assertEqual((line["target"], line["plainAfter"], line["weekly"]), (1000, 400, 1400))

    def test_a_mixed_line_names_the_level_and_sizes_the_raise_net_of_what_comes_on_top(self):
        data = self.routes.build([smart(700, destination=("factory", 0)),
                                  contract(400, pier=2, destination=("factory", 0))])
        need = self.routes.need(data)
        self.assertEqual((need["importWeekly"], need["importTarget"], need["importPlainAfter"]),
                         (1100, 700, 400))
        self.assertEqual(need["raiseImport"], 1280)
        [note] = _import_notes(data["businesses"], data["supply"], set())
        self.assertHasMsg(note["text"], "f.smart.plus", level=700, after=400)
        self.assertMsg(note["text"], "f.import.smart.at.raise", at="1 Pier", **{"set": 1280})
        data = self.routes.build([contract(400, pier=2, destination=("factory", 0)),
                                  smart(700, destination=("factory", 0))])
        need = self.routes.need(data)
        self.assertEqual((need["importWeekly"], need["importTarget"], need["importPlainAfter"]),
                         (700, 700, 0))
        self.assertEqual(need["raiseImport"], 1680)

    def test_a_depot_line_reads_as_its_delivery_pass(self):
        for orders, level, after, week in (
            ([smart(1000), contract(400, pier=2), smart(1000)], 1000, 400, 1400),
            ([smart(500), contract(300, pier=2), smart(600, pier=3)], 500, 300, 800),
        ):
            with self.subTest(level=level):
                _, line = self.depot(orders, routed=True)
                self.assertEqual((line["target"], line["plainAfter"], line["weekly"]),
                                 (level, after, week))

    def test_a_line_at_zero_names_its_smart_delivery_contract(self):
        paused, live = smart(0, active=False), smart(0, pier=2)
        paused["id"], live["id"] = "p-1", "a-1"
        data = self.routes.build([paused, live], routed=True)
        line = data["supply"]["factories"]["depots"][1][WATER]
        self.assertEqual((line["zeroOnly"], line["smart"], line["target"]), (True, True, 0))
        self.assertEqual((line["levelImporter"], line["levelId"], line["levelName"]),
                         ("2 Pier", "a-1", "2 Pier"))
        self.assertEqual((line["pass"], line["levelAt"]), ([{"amount": 0, "smart": True}], 0))
        first, second = smart(0), smart(0, pier=2)
        first["id"], second["id"] = "f-1", "s-1"
        line = self.routes.build([first, second], routed=True)["supply"]["factories"]["depots"][1][WATER]
        self.assertEqual((line["levelId"], line["levelAt"]), ("f-1", 0))

    def test_an_importer_with_two_contracts_on_the_line_names_which(self):
        low, plain, high = smart(500), contract(300, pier=2), smart(600)
        high["id"] = "c-3"
        _, line = self.depot([low, plain, high], routed=True)
        self.assertEqual((line["target"], line["levelId"]), (600, "c-3"))
        self.assertMsg(line["levelName"], "sb.py.levelName", importer="1 Pier", n=2,
                       nth=msg_param("sb.py.ord.nd", n=2))
        zero, low, high = contract(0, last=0), smart(500), smart(600)
        _, line = self.depot([zero, low, high, contract(300, pier=2)], routed=True)
        self.assertMsg(line["levelName"], "sb.py.levelName", importer="1 Pier", n=3,
                       nth=msg_param("sb.py.ord.rd", n=3))
        _, line = self.depot([smart(1000), contract(400, pier=2)], routed=True)
        self.assertEqual(line["levelName"], "1 Pier")

    def test_plain_delivered_first_that_passes_the_level_says_so(self):
        self.assertMsg(_smart_words(1000, 0, 1400), "f.smart.passes", level=1000, before=1400)
        self.assertMsg(_smart_words(1000, 200, 600), "f.smart.counting.plus", level=1000, before=600, after=200)

    def test_plain_delivered_first_that_equals_the_level_reaches_it(self):
        self.assertMsg(_smart_words(1000, 0, 1000), "f.smart.reaches", level=1000, before=1000)

    def test_a_raise_without_a_pass_falls_back_as_the_page_does(self):
        self.assertEqual(_raise_import({"smart": True, "plainAfter": 400}, 1800), 1400)
        self.assertEqual(_raise_import({"smart": False, "plainAfter": 0}, 1800), 1800)

    def test_a_contract_set_to_zero_is_listed_but_supplies_nothing(self):
        order = smart(0)
        order["id"] = "z-1"
        data = self.routes.build([order], routed=True)
        line = data["supply"]["factories"]["depots"][1][WATER]
        self.assertEqual((line["weekly"], line["zeroOnly"]), (0, True))
        self.assertEqual([c["id"] for c in line["contracts"]], ["z-1"])
        self.assertIsNone(self.routes.need(data)["importWeekly"])
        self.assertFalse(any(r["s"] == 1 for r in data["supply"]["imports"]))

    def test_an_importer_delivers_all_its_contracts_in_the_place_of_its_first(self):
        orders = [contract(400), smart(1000, pier=2), contract(700)]
        _, line = self.depot(orders, routed=True)
        self.assertEqual(line["weekly"], 1100)
        self.assertEqual([(c["order"], c["importer"]) for c in line["contracts"]],
                         [(0, "1 Pier"), (2, "1 Pier"), (1, "2 Pier")])
        self.assertEqual((line["target"], line["plainBefore"], line["plainAfter"]), (1000, 1100, 0))
        self.assertEqual(line["levelImporter"], "2 Pier")

    def test_paused_contracts_count_in_what_arrived_but_not_in_supply(self):
        _, line = self.depot([smart(3000, last=900), smart(8000, last=500, active=False, pier=2)],
                             routed=True)
        self.assertEqual((line["weekly"], line["arrivedLastWeek"]), (3000, 1400))
        _, line = self.depot([smart(3000, last=900, active=False)], routed=True)
        self.assertEqual((line["weekly"], line["pausedWeekly"], line["smart"]), (0, 3000, True))

    def test_the_fit_asks_whether_the_level_covers_a_full_week(self):
        for level, status in ((1700, "covered"), (1675, "covered"), (1650, "short"),
                              (700, "short")):
            with self.subTest(level=level):
                data = self.routes.build([smart(level, destination=("factory", 0))])
                need = self.routes.need(data)
                self.assertEqual((need["status"], need["importSmart"]), (status, True))
        need = self.routes.need(self.routes.build([smart(700, destination=("factory", 0))]))
        self.assertEqual(need["raiseImport"], 1680)

    def test_feed_findings_say_the_level_is_kept_in_stock(self):
        data = self.routes.build([smart(700, destination=("factory", 0))])
        [note] = _import_notes(data["businesses"], data["supply"], set())
        self.assertHasMsg(note["text"], "f.smart", level=700)
        self.assertMsg(note["text"], "f.import.smart.at.raise", at="1 Pier", **{"set": 1680})
        self.assertNoMsg(note["text"], "f.import.order")
        self.assertNoMsg(note["text"], "f.import.order.raise")
        data = self.routes.build([smart(1650, destination=("factory", 0))])
        [note] = _import_notes(data["businesses"], data["supply"], set())
        self.assertHasMsg(note["text"], "f.smart", level=1650)
        data = self.routes.build([contract(700, destination=("factory", 0))])
        [note] = _import_notes(data["businesses"], data["supply"], set())
        self.assertMsg(note["text"], "f.import.order.raise", order=700)

    def measured(self, contracts):
        real = _supply

        def supply(save, names, businesses, *args, **kwargs):
            businesses[1]["lines"][0].update(units=20000)
            businesses.append({
                "key": site_key(("shop", 7)), "name": "Water Bar", "code": "", "neighbourhood": "",
                "type": "bar", "typeSlug": "bar", "status": "retail",
                "lines": [{"slug": WATER, "item": "Water", "units": 500, "rate": 200, "price": 1}]})
            save.root["logisticsManagerPlans"] = save.root["logisticsManagerPlans"] + [{
                "targetAddress": ("depot", 1), "destinations": [{
                    "deliveryTargetAddress": ("shop", 7),
                    "stockTargets": [{"itemName": WATER, "targetAmount": 400}]}]}]
            return real(save, names, businesses, *args, **kwargs)

        with patch.object(fixtures, "_supply", supply):
            data = self.routes.build(contracts)
        return data, next(r for r in data["supply"]["imports"] if r["s"] == 1)

    def test_a_depot_row_carries_the_setting_and_the_order_finding_says_stock(self):
        data, row = self.measured([smart(1000, last=800)])
        self.assertEqual((row["smart"], row["target"], row["weekly"]), (True, 1000, 1000))
        self.assertEqual((row["orderFit"], row["reason"]), ("short", "order"))
        self.assertEqual(row["arrivedLastWeek"], 800)
        for business in data["businesses"]:
            business.update(revenue=0, opened=0, profit=0, costCentre=True, rent=0, staff=0,
                            customers=0, promotion=0, marketingIndex=0, missingAmenities=[],
                            missingUniformLocker=False, uniformGaps=[], quitWarnings=0,
                            staffDemands=[], staffLacking=[], staffLackingAny=0,
                            staffLackingCompany=0, notTrading=False,
                            satisfaction={"overall": 100})
        result = _alerts(data["businesses"], data["supply"], [], [], [], [], [], 10, 1e9)
        texts = [a["text"] for a in result["lines"] + result["minor"]["rows"]
                 if a["group"] == "order"]
        self.assertTrue(any(matches(t, key, {"use": 1400, "smart": msg_param("f.smart", level=1000)})
                            for t in texts for key in ("f.order.smart", "f.order.smart.dry",
                                                      "f.order.smart.passes", "f.order.smart.lasts")), texts)

    @staticmethod
    def pipes(data):
        return {link["from"]: link["perDay"] for link in data["supply"]["graph"]["links"]
                if link["to"] == "depot#1"}

    def test_the_graph_draws_a_levels_weekly_top_up_not_the_level(self):
        data, _ = self.measured([smart(3000)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 200})
        data, _ = self.measured([contract(3000)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 429})
        data, _ = self.measured([smart(700)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 100})

    def test_with_no_measured_draw_the_pipe_is_what_arrived_last_week(self):
        data = self.routes.build([smart(3000, last=1200)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 171})

    def test_two_levels_split_the_top_up_in_delivery_order(self):
        data, _ = self.measured([smart(3000), smart(1000, pier=2)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 200, "import:pier#2": 0})
        data, _ = self.measured([contract(700), smart(3000, pier=2)])
        self.assertEqual(self.pipes(data), {"import:pier#1": 100, "import:pier#2": 100})

    def test_a_high_level_on_a_full_depot_brings_nothing_in_the_walk(self):
        early, late = smart(1000, last=0), smart(1000, pier=2)
        early["nextDeliveryDay"], late["nextDeliveryDay"] = 11, 16
        _, row = self.measured([early, late])
        self.assertEqual((row["coverFit"], row["catchUp"]), ("ok", 0))
