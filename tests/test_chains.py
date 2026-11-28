import unittest

from ba_dashboard import COST_KEYS, _chains
from ba_save import Save
from tests.i18n_check import MsgAsserts
from tests._seeds import under_seeds


FAST_FOOD = "ba:businesstype_fastfoodrestaurant"
ELECTRONICS = "ba:businesstype_electronicsstore"
GIFTS = "ba:businesstype_giftshop"
CLOTHING = "ba:businesstype_clothingstore"
LAW = "ba:businesstype_lawfirm"
BOOKS = "ba:businesstype_bookstore"
SUPERMARKET = "ba:businesstype_supermarket"

LABELS = {
    FAST_FOOD: "Fast Food Restaurant",
    ELECTRONICS: "Electronics Store",
    GIFTS: "Gift Shop",
    CLOTHING: "Clothing Store",
    LAW: "Law Firm",
    BOOKS: "Bookstore",
    SUPERMARKET: "Supermarket",
}

FOOD_RANGE = ["burger", "fries", "hotdog", "pizza", "salad", "soda",
              "kabob", "icecream", "apple", "banana", "cup", "napkin"]


def site(street, status, type_slug, kind):
    record = {"key": f"{street}#1", "name": street, "status": status, "typeSlug": type_slug,
              "type": kind, "revenue": 100.0, "profit": 10.0, "staff": 1}
    record.update({k: 1.0 for k in COST_KEYS})
    return record


def shop(street, type_slug):
    return site(street, "office" if type_slug == LAW else "retail",
                type_slug, LABELS[type_slug])


def depot(street):
    return site(street, "overhead", None, "Warehouse")


def factory(street):
    return site(street, "support", "ba:businesstype_factory", "Factory")


def destination(street, items):
    return {"deliveryTargetAddress": {"streetName": street, "streetNumber": 1},
            "stockTargets": {"$items": [{"itemName": name} for name in items]}}


def plan(street, destinations):
    return {"targetAddress": {"streetName": street, "streetNumber": 1},
            "destinations": {"$items": destinations}}


def chains_of(businesses, plans):
    save = Save({"logisticsManagerPlans": {"$items": plans}}, {}, "")
    return {key: c["name"] for c in _chains(save, businesses, []) for key in c["sites"]}


def depot_chain():
    businesses = [depot("store"), shop("gifts", GIFTS), shop("gadgets", ELECTRONICS)]
    plans = [plan("store", [destination("gifts", ["gift", "flower", "umbrella"]),
                            destination("gadgets", ["phone", "watch", "earbuds"])])]
    return chains_of(businesses, plans)["store#1"]


def back_haul():
    businesses = [depot("store"), factory("weaver"), factory("spinner"),
                  shop("gadgets", ELECTRONICS), shop("threads", CLOTHING)]
    plans = [
        plan("store", [destination("weaver", ["cotton"]),
                       destination("spinner", ["cotton"]),
                       destination("gadgets", ["cotton"])]),
        plan("weaver", [destination("threads", ["cotton"])]),
        plan("spinner", [destination("store", ["cotton"])]),
    ]
    chains = chains_of(businesses, plans)
    return "|".join(chains[k] for k in ("store#1", "weaver#1", "spinner#1"))


def cross_fed():
    businesses = [depot("wardrobe"), depot("larder"),
                  shop("burgers", FAST_FOOD), shop("threads", CLOTHING)]
    plans = [
        plan("wardrobe", [destination("larder", ["shirt"]),
                          destination("threads", ["shirt", "jeans", "coat"])]),
        plan("larder", [destination("wardrobe", ["soda"]),
                        destination("burgers", ["burger", "fries", "soda"])]),
    ]
    chains = chains_of(businesses, plans)
    return f"{chains['wardrobe#1']}|{chains['larder#1']}"


def printed_by(call):
    script = f"from tests.test_chains import {call}; print({call}())"
    return {out.strip() for out in under_seeds(script, seeds=("1", "2", "3", "4", "5", "6"))}


class ChainTieTests(unittest.TestCase):
    def test_a_tie_goes_to_the_kind_of_shop_named_first(self):
        self.assertEqual(depot_chain(), "Electronics Stores")

    def test_the_choice_does_not_depend_on_the_hash_seed(self):
        self.assertEqual(printed_by("depot_chain"), {"Electronics Stores"})

    def test_a_loop_between_depots_settles_the_same_way_every_run(self):
        self.assertEqual(printed_by("cross_fed"),
                         {"Clothing Stores|Fast Food Restaurants"})

    def test_a_reading_of_several_kinds_settles_the_same_way_every_run(self):
        self.assertEqual(printed_by("back_haul"),
                         {"Clothing Stores|Clothing Stores|Clothing Stores"})


class SharedDepotTests(MsgAsserts, unittest.TestCase):
    def depot_shops(self, made, sent_on, other_shop, other_range):
        businesses = [factory("works"), depot("store"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("works", [destination("store", [made])]),
            plan("store", [destination(sent_on, [made]),
                           destination(other_shop, other_range)]),
        ]
        return chains_of(businesses, plans)

    def test_a_factory_shipping_only_through_the_depot_follows_its_product(self):
        chains = self.depot_shops("phone", "gadgets", "burgers", FOOD_RANGE)
        self.assertEqual(chains["works#1"], "Electronics Stores")
        self.assertEqual(chains["store#1"], "Fast Food Restaurants")

    def test_the_same_depot_sends_a_food_maker_the_other_way(self):
        chains = self.depot_shops("burger", "burgers", "gadgets", ["phone"])
        self.assertEqual(chains["works#1"], "Fast Food Restaurants")

    def test_a_line_that_splits_between_two_kinds_is_worth_one_vote(self):
        businesses = [factory("works"), depot("store"), shop("gifts", GIFTS),
                      shop("threads", CLOTHING), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("works", [destination("store", ["crate"]), destination("gifts", ["gift"])]),
            plan("store", [destination("threads", ["crate"]),
                           destination("gadgets", ["crate"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Gift Shops")

    def test_goods_that_reach_no_shop_at_all_cast_no_vote(self):
        businesses = [factory("works"), depot("store"), depot("annexe"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("works", [destination("store", ["crate"])]),
            plan("store", [destination("annexe", ["crate"]),
                           destination("burgers", FOOD_RANGE)]),
        ]
        self.assertMsg(chains_of(businesses, plans)["works#1"], "co.chain.name.support")

    def test_a_depot_holding_a_product_it_never_ships_on_speaks_for_nobody(self):
        businesses = [factory("works"), depot("store"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        crates = ["crate1", "crate2", "crate3", "crate4", "crate5", "crate6"]
        plans = [
            plan("works", [destination("store", crates),
                           destination("gadgets", ["watch", "tv", "hifi", "camera", "earbuds"])]),
            plan("store", [destination("burgers", FOOD_RANGE)]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Electronics Stores")

    def test_a_factory_whose_goods_only_ever_sit_in_a_depot_is_support(self):
        businesses = [factory("works"), depot("store"), shop("burgers", FAST_FOOD)]
        plans = [
            plan("works", [destination("store", ["crate"])]),
            plan("store", [destination("burgers", FOOD_RANGE)]),
        ]
        self.assertMsg(chains_of(businesses, plans)["works#1"], "co.chain.name.support")

    def test_a_product_is_traced_through_more_than_one_depot(self):
        businesses = [factory("works"), depot("store"), depot("annexe"),
                      shop("threads", CLOTHING), shop("gadgets", ELECTRONICS),
                      shop("gifts", GIFTS)]
        plans = [
            plan("works", [destination("store", ["phone"])]),
            plan("store", [destination("annexe", ["phone"]), destination("gifts", ["gift"])]),
            plan("annexe", [destination("threads", ["phone"]),
                            destination("gadgets", ["phone"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Clothing Stores")

    def test_one_product_divides_as_its_own_deliveries_divide(self):
        businesses = ([factory("works"), depot("store"), shop("gadgets", ELECTRONICS)]
                      + [shop(f"burgers{i}", FAST_FOOD) for i in range(9)])
        plans = [
            plan("works", [destination("store", ["cola"])]),
            plan("store", [destination(f"burgers{i}", ["cola"]) for i in range(9)]
                          + [destination("gadgets", ["cola"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Fast Food Restaurants")


class CrossFedDepotTests(unittest.TestCase):
    def setUp(self):
        self.clothing = depot("wardrobe")
        self.food = depot("larder")
        self.shops = [shop("burgers", FAST_FOOD), shop("threads", CLOTHING)]
        self.plans = [
            plan("wardrobe", [destination("larder", ["shirt"]),
                              destination("threads", ["shirt", "jeans", "coat", "hat", "socks"])]),
            plan("larder", [destination("wardrobe", ["soda"]),
                            destination("burgers", ["burger", "fries", "soda", "pizza", "salad"])]),
        ]

    def chains(self, businesses):
        return chains_of(businesses, self.plans)

    def test_each_depot_joins_the_shops_it_actually_supplies(self):
        chains = self.chains([self.clothing, self.food] + self.shops)
        self.assertEqual(chains["wardrobe#1"], "Clothing Stores")
        self.assertEqual(chains["larder#1"], "Fast Food Restaurants")

    def test_the_order_the_save_lists_them_in_does_not_decide(self):
        first = self.chains([self.clothing, self.food] + self.shops)
        second = self.chains([self.food, self.clothing] + self.shops)
        self.assertEqual(first, second)
        self.assertEqual(first["wardrobe#1"], "Clothing Stores")
        self.assertEqual(first["larder#1"], "Fast Food Restaurants")

    def test_the_order_the_plans_are_stored_in_does_not_decide_either(self):
        businesses = [self.clothing, self.food] + self.shops
        self.assertEqual(chains_of(businesses, self.plans),
                         chains_of(businesses, list(reversed(self.plans))))

    def test_two_depots_stocking_each_other_with_one_product(self):
        businesses = [depot("alpha"), depot("beta"),
                      shop("gadgets", ELECTRONICS), shop("burgers", FAST_FOOD)]
        plans = [
            plan("alpha", [destination("beta", ["cola"]), destination("gadgets", ["cola"])]),
            plan("beta", [destination("alpha", ["cola"]), destination("burgers", ["cola"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["alpha#1"], "Electronics Stores")
        self.assertEqual(chains["beta#1"], "Fast Food Restaurants")

    def test_a_product_cycle_is_not_decided_by_the_rest_of_the_save(self):
        businesses = [depot("alpha"), depot("beta"),
                      shop("gadgets", ELECTRONICS), shop("burgers", FAST_FOOD)]
        plans = [
            plan("alpha", [destination("beta", ["cola"]), destination("gadgets", ["cola"])]),
            plan("beta", [destination("alpha", ["cola"]), destination("burgers", ["cola"])]),
        ]
        answers = set()
        for extra in range(4):
            more, out = list(businesses), list(plans)
            for i in range(extra):
                more += [depot(f"spare{i}"), shop(f"kiosk{i}", GIFTS)]
                out.append(plan(f"spare{i}", [destination(f"kiosk{i}", ["gift"])]))
            answers.add(chains_of(more, out)["beta#1"])
        self.assertEqual(answers, {"Fast Food Restaurants"})

    def test_sites_elsewhere_in_the_save_do_not_decide_it(self):
        businesses = [self.clothing, self.food] + self.shops
        answers = set()
        for extra in range(4):
            more = list(businesses)
            plans = list(self.plans)
            for i in range(extra):
                more += [depot(f"spare{i}"), shop(f"kiosk{i}", GIFTS)]
                plans.append(plan(f"spare{i}", [destination(f"kiosk{i}", ["gift"])]))
            answers.add(chains_of(more, plans)["wardrobe#1"])
        self.assertEqual(answers, {"Clothing Stores"})


class TransformingFactoryTests(MsgAsserts, unittest.TestCase):
    def test_a_raw_supplier_joins_the_chain_its_buyer_serves(self):
        businesses = [factory("mill"), factory("kitchen"), shop("burgers", FAST_FOOD)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["mill#1"], "Fast Food Restaurants")
        self.assertEqual(chains["kitchen#1"], "Fast Food Restaurants")

    def test_a_buyer_with_a_side_line_still_takes_its_supplier_the_main_way(self):
        businesses = [factory("mill"), factory("kitchen"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("gadgets", ["cola"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["mill#1"], "Fast Food Restaurants")
        self.assertEqual(chains["kitchen#1"], "Fast Food Restaurants")

    def test_a_supplier_of_a_supplier_reaches_the_shops_too(self):
        businesses = [factory("quarry"), factory("mill"), factory("kitchen"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("quarry", [destination("mill", ["grain"])]),
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("gadgets", ["cola"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["quarry#1"], "Fast Food Restaurants")

    def test_a_product_forwarded_unchanged_lands_where_its_buyer_does(self):
        businesses = [factory("quarry"), factory("mill"), factory("kitchen"),
                      shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS),
                      shop("gifts", GIFTS)]
        plans = [
            plan("quarry", [destination("mill", ["grain"])]),
            plan("mill", [destination("kitchen", ["grain"]),
                          destination("gifts", ["gift", "card", "wrap",
                                                "ribbon", "candle", "vase"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("gadgets", ["cola"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["quarry#1"], "Fast Food Restaurants")
        self.assertEqual(chains["mill#1"], "Gift Shops")

    def test_what_a_factory_buys_is_one_vote_however_much_it_makes(self):
        businesses = [factory("mill"), factory("kitchen"), shop("burgers", FAST_FOOD),
                      shop("gadgets", ELECTRONICS), shop("gifts", GIFTS)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"]), destination("gifts", ["gift"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("gadgets", ["cola"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["mill#1"], "Gift Shops")

    def test_a_long_line_of_depots_still_reaches_the_shop(self):
        depth = 9
        businesses = [depot(f"store{i}") for i in range(depth)]
        businesses.append(shop("burgers", FAST_FOOD))
        plans = [plan(f"store{i}", [destination(f"store{i + 1}", ["bun"])])
                 for i in range(depth - 1)]
        plans.append(plan(f"store{depth - 1}", [destination("burgers", ["bun"])]))
        self.assertEqual(chains_of(businesses, plans)["store0#1"],
                         "Fast Food Restaurants")

    def test_a_line_of_factories_relayed_through_depots_still_arrives(self):
        depth = 5
        businesses = []
        for i in range(depth):
            businesses += [factory(f"stage{i}"), depot(f"hop{i}")]
        businesses += [shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = []
        for i in range(depth - 1):
            plans.append(plan(f"stage{i}", [destination(f"hop{i}", [f"part{i}"])]))
            plans.append(plan(f"hop{i}", [destination(f"stage{i + 1}", [f"part{i}"])]))
        plans.append(plan(f"stage{depth - 1}",
                          [destination("burgers", ["burger", "pizza", "fries",
                                                   "soda", "salad"]),
                           destination("gadgets", ["cola"])]))
        self.assertEqual(chains_of(businesses, plans)["stage0#1"],
                         "Fast Food Restaurants")

    def test_a_long_line_of_factories_still_reaches_the_shop(self):
        depth = 8
        businesses = [factory(f"stage{i}") for i in range(depth)]
        businesses += [shop("burgers", FAST_FOOD), shop("gadgets", ELECTRONICS)]
        plans = [plan(f"stage{i}", [destination(f"stage{i + 1}", [f"part{i}"])])
                 for i in range(depth - 1)]
        plans.append(plan(f"stage{depth - 1}",
                          [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                           destination("gadgets", ["cola"])]))
        self.assertEqual(chains_of(businesses, plans)["stage0#1"], "Fast Food Restaurants")

    def test_a_site_that_feeds_nothing_is_support(self):
        businesses = [depot("spare"), shop("burgers", FAST_FOOD)]
        self.assertMsg(chains_of(businesses, [])["spare#1"], "co.chain.name.support")


class BackHaulTests(unittest.TestCase):
    def setUp(self):
        self.businesses = [depot("store"), factory("weaver"), factory("spinner"),
                           shop("gadgets", ELECTRONICS), shop("threads", CLOTHING)]
        self.plans = [
            plan("store", [destination("weaver", ["cotton"]),
                           destination("spinner", ["cotton"]),
                           destination("gadgets", ["cotton"])]),
            plan("weaver", [destination("threads", ["cotton"])]),
            plan("spinner", [destination("store", ["cotton"])]),
        ]

    def test_a_back_haul_reads_the_one_trade_the_cotton_ends_in(self):
        chains = chains_of(self.businesses, self.plans)
        self.assertEqual(chains["store#1"], "Clothing Stores")
        self.assertEqual(chains["weaver#1"], "Clothing Stores")
        self.assertEqual(chains["spinner#1"], "Clothing Stores")

    def test_the_direct_line_out_of_the_loop_is_counted_too(self):
        businesses = self.businesses + [shop("gadgets2", ELECTRONICS)]
        plans = list(self.plans)
        plans[0] = plan("store", [destination("weaver", ["cotton"]),
                                  destination("spinner", ["cotton"]),
                                  destination("gadgets", ["cotton"]),
                                  destination("gadgets2", ["cotton"])])
        self.assertEqual(chains_of(businesses, plans)["store#1"], "Electronics Stores")

    def test_the_rest_of_the_save_does_not_decide_a_back_haul(self):
        answers = set()
        for extra in range(6):
            more, out = list(self.businesses), list(self.plans)
            for i in range(extra):
                more += [depot(f"spare{i}"), shop(f"kiosk{i}", FAST_FOOD)]
                out.append(plan(f"spare{i}", [destination(f"kiosk{i}", ["bun"])]))
            chains = chains_of(more, out)
            answers.add((chains["store#1"], chains["spinner#1"]))
        self.assertEqual(answers, {("Clothing Stores", "Clothing Stores")})


class ReadingTheLinesTests(unittest.TestCase):
    def test_the_same_product_to_the_same_place_twice_is_one_line(self):
        businesses = [depot("store"), shop("gifts", GIFTS), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("store", [destination("gifts", ["gift"])]),
            plan("store", [destination("gifts", ["gift"]), destination("gadgets", ["phone"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["store#1"], "Electronics Stores")

    def test_a_delivery_a_site_makes_to_itself_is_not_a_supply_line(self):
        businesses = [depot("store"), shop("gifts", GIFTS), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("store", [destination("store", ["gift"]),
                           destination("gifts", ["gift"]),
                           destination("gadgets", ["phone"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["store#1"], "Electronics Stores")

    def test_a_vote_is_an_exact_fraction_not_a_rounded_one(self):
        def products(prefix, count):
            return [f"{prefix}{i}" for i in range(count)]

        businesses = [factory("mill"), factory("k1"), factory("k2"), factory("k3"),
                      shop("reads", BOOKS), shop("reads2", BOOKS),
                      shop("threads", CLOTHING), shop("threads2", CLOTHING),
                      shop("mart", SUPERMARKET), shop("diner", FAST_FOOD),
                      shop("gifts", GIFTS), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("mill", [destination("k1", ["flour"]), destination("k2", ["meal"]),
                          destination("k3", ["grain"])]),
            plan("k1", [destination("reads", products("b", 7)),
                        destination("mart", products("b", 7)),
                        destination("diner", products("b", 7))]),
            plan("k2", [destination("reads2", products("c", 2)),
                        destination("gifts", products("c", 2))]),
            plan("k3", [destination("threads", products("d", 10)),
                        destination("threads2", products("d", 10)),
                        destination("gadgets", products("d", 4))]),
        ]
        self.assertEqual(chains_of(businesses, plans)["mill#1"], "Bookstores")


class FactoryLoopTests(unittest.TestCase):
    def ring(self, order):
        businesses = [factory("alpha"), factory("beta"), factory("gamma"),
                      shop("diner", FAST_FOOD), shop("gadgets", ELECTRONICS),
                      shop("gifts", GIFTS)]
        plans = {
            "alpha": plan("alpha", [destination("beta", ["flour"]),
                                    destination("diner", ["burger"])]),
            "beta": plan("beta", [destination("gamma", ["flour"]),
                                  destination("gadgets", ["phone"])]),
            "gamma": plan("gamma", [destination("alpha", ["flour"]),
                                    destination("gifts", ["gift"])]),
        }
        return chains_of(businesses, [plans[name] for name in order])

    def test_a_ring_of_factories_settles_instead_of_running_for_ever(self):
        chains = self.ring(("alpha", "beta", "gamma"))
        self.assertEqual(chains["alpha#1"], "Fast Food Restaurants")
        self.assertEqual(chains["beta#1"], "Electronics Stores")
        self.assertEqual(chains["gamma#1"], "Gift Shops")

    def test_the_order_the_plans_are_stored_in_does_not_decide_a_ring(self):
        orders = [("alpha", "beta", "gamma"), ("gamma", "beta", "alpha"),
                  ("beta", "gamma", "alpha")]
        answers = {tuple(self.ring(order)[k] for k in
                         ("alpha#1", "beta#1", "gamma#1")) for order in orders}
        self.assertEqual(
            answers,
            {("Fast Food Restaurants", "Electronics Stores", "Gift Shops")})

    def test_two_factories_passing_one_product_back_and_forth(self):
        answers = set()
        for order in (("mill", "kitchen"), ("kitchen", "mill")):
            businesses = [depot("silo"), factory("mill"), factory("kitchen"),
                          shop("reads", BOOKS), shop("diner", FAST_FOOD)]
            written = {
                "mill": plan("mill", [destination("kitchen", ["flour"]),
                                      destination("reads", ["bread"])]),
                "kitchen": plan("kitchen", [destination("mill", ["flour"]),
                                            destination("diner", ["burger"])]),
            }
            plans = [plan("silo", [destination("mill", ["flour"])])]
            plans += [written[name] for name in order]
            answers.add(chains_of(businesses, plans)["silo#1"])
        self.assertEqual(answers, {"Bookstores"})


class MakerTests(MsgAsserts, unittest.TestCase):
    def test_a_factory_that_relays_a_product_is_read_by_where_it_relays_it(self):
        businesses = ([factory("works"), factory("kitchen"), shop("gadgets", ELECTRONICS)]
                      + [shop(f"burgers{i}", FAST_FOOD) for i in range(10)])
        plans = [
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("gadgets", ["phone"])]
                            + [destination(f"burgers{i}", ["burger"]) for i in range(10)]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Electronics Stores")

    def test_a_depot_between_a_supplier_and_a_factory_passes_the_trade_back(self):
        businesses = [factory("farm"), depot("central"), factory("kitchen"),
                      shop("diner", FAST_FOOD)]
        plans = [
            plan("farm", [destination("central", ["tomato"])]),
            plan("central", [destination("kitchen", ["tomato"])]),
            plan("kitchen", [destination("diner", ["burger", "pizza"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["farm#1"], "Fast Food Restaurants")
        self.assertEqual(chains["central#1"], "Fast Food Restaurants")

    def test_what_a_factory_only_passes_on_is_not_what_it_makes(self):
        businesses = ([factory("works"), factory("mill"), factory("kitchen"),
                       shop("burgers", FAST_FOOD)]
                      + [shop(f"gadgets{i}", ELECTRONICS) for i in range(5)])
        plans = [
            plan("works", [destination("kitchen", ["phone"])]),
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("burgers", ["burger"])]
                            + [destination(f"gadgets{i}", ["phone"]) for i in range(5)]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["mill#1"], "Fast Food Restaurants")
        self.assertEqual(chains["works#1"], "Electronics Stores")

    def test_a_relay_is_followed_through_a_depot_in_the_middle(self):
        businesses = ([factory("works"), factory("kitchen"), depot("store"),
                       shop("gadgets", ELECTRONICS)]
                      + [shop(f"burgers{i}", FAST_FOOD) for i in range(3)])
        plans = [
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("store", ["phone"])]
                            + [destination(f"burgers{i}", ["burger"]) for i in range(3)]),
            plan("store", [destination("gadgets", ["phone"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["works#1"], "Electronics Stores")

    def test_a_depot_carries_back_what_the_factory_beyond_it_makes(self):
        businesses = [factory("farm"), depot("larder"), factory("kitchen"),
                      depot("annexe"), shop("diner", FAST_FOOD)]
        plans = [
            plan("farm", [destination("larder", ["tomato"])]),
            plan("larder", [destination("kitchen", ["tomato"])]),
            plan("kitchen", [destination("annexe", ["tomato"]),
                             destination("diner", ["burger", "pizza"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["farm#1"], "Fast Food Restaurants")

    def test_a_factory_whose_own_goods_reach_no_shop_lends_nothing(self):
        businesses = [factory("mill"), factory("works"), factory("kitchen"),
                      depot("annexe"), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("annexe", ["burger"]),
                             destination("gadgets", ["phone"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertMsg(chains["mill#1"], "co.chain.name.support")
        self.assertEqual(chains["works#1"], "Electronics Stores")

    def test_two_factories_restocking_each_other_do_not_answer_to_plan_order(self):
        def chains(order):
            businesses = [depot("store"), factory("alpha"), factory("beta"),
                          shop("reads", BOOKS), shop("mart", SUPERMARKET)]
            written = {
                "store": plan("store", [destination("reads", ["bread"])]),
                "alpha": plan("alpha", [destination("store", ["bread"]),
                                        destination("beta", ["dough", "bread"])]),
                "beta": plan("beta", [destination("alpha", ["bread", "dough"]),
                                      destination("mart", ["bread"])]),
            }
            return chains_of(businesses, [written[name] for name in order])

        orders = [("store", "alpha", "beta"), ("store", "beta", "alpha"),
                  ("alpha", "beta", "store"), ("beta", "alpha", "store")]
        self.assertEqual({chains(order)["beta#1"] for order in orders},
                         {"Supermarkets"})

    def test_a_ring_of_makers_is_not_decided_by_the_size_of_the_save(self):
        answers = set()
        for extra in range(5):
            businesses = ([depot("store")] + [factory(f"works{i}") for i in range(4)]
                          + [shop("court", LAW), shop("diner", FAST_FOOD)])
            plans = [
                plan("store", [destination("court", ["paper"])]),
                plan("works0", [destination("works2", ["paper"]),
                                destination("diner", ["burger"])]),
                plan("works1", [destination("works0", ["cog", "burger"])]),
                plan("works2", [destination("store", ["paper"]),
                                destination("works3", ["paper"])]),
                plan("works3", [destination("works1", ["cog"])]),
            ]
            for i in range(extra):
                businesses += [depot(f"spare{i}"), shop(f"kiosk{i}", GIFTS)]
                plans.append(plan(f"spare{i}", [destination(f"kiosk{i}", ["gift"])]))
            answers.add(chains_of(businesses, plans)["works3#1"])
        self.assertEqual(answers, {"Law Firms"})

    def test_a_factory_that_only_hands_goods_along_keeps_nothing_of_its_own(self):
        businesses = [factory("mill"), factory("works"), factory("kitchen"),
                      shop("gadgets", ELECTRONICS)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("gadgets", ["phone"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertMsg(chains["mill#1"], "co.chain.name.support")
        self.assertEqual(chains["works#1"], "Electronics Stores")

    def test_a_factory_sent_its_own_output_back_is_read_as_making_nothing(self):
        businesses = [depot("larder"), factory("kitchen"), depot("central"),
                      shop("diner", FAST_FOOD)]
        plans = [
            plan("larder", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("central", ["bread", "cake"]),
                             destination("diner", ["bread", "cake"])]),
            plan("central", [destination("kitchen", ["bread", "cake"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertMsg(chains["larder#1"], "co.chain.name.support")
        self.assertEqual(chains["kitchen#1"], "Fast Food Restaurants")

    def test_a_relayed_product_that_comes_back_is_still_not_what_it_makes(self):
        businesses = [factory("mill"), factory("works"), factory("kitchen"),
                      depot("store"), shop("gadgets", ELECTRONICS)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("gadgets", ["phone"]),
                             destination("store", ["phone"])]),
            plan("store", [destination("kitchen", ["phone"])]),
        ]
        self.assertMsg(chains_of(businesses, plans)["mill#1"], "co.chain.name.support")

    def test_what_a_factory_hands_to_another_factory_is_not_what_it_makes(self):
        businesses = ([factory("mill"), factory("works"), factory("kitchen"),
                       factory("assembly"), shop("diner", FAST_FOOD)]
                      + [shop(f"gadgets{i}", ELECTRONICS) for i in range(5)])
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("works", [destination("kitchen", ["phone"])]),
            plan("kitchen", [destination("diner", ["burger"]),
                             destination("assembly", ["phone"])]),
            plan("assembly", [destination(f"gadgets{i}", ["gadget"]) for i in range(5)]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["mill#1"], "Fast Food Restaurants")
        self.assertEqual(chains["works#1"], "Electronics Stores")

    def test_surplus_handed_to_another_factory_reads_like_surplus_sold(self):
        businesses = [factory("mill"), factory("kitchen"), factory("bakery"),
                      shop("diner", FAST_FOOD), shop("mart", SUPERMARKET)]
        plans = [
            plan("mill", [destination("kitchen", ["flour"])]),
            plan("kitchen", [destination("diner", ["burger", "pizza", "fries",
                                                   "soda", "salad"]),
                             destination("bakery", ["flour"])]),
            plan("bakery", [destination("mart", ["bread"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["mill#1"], "Supermarkets")

    def test_surplus_sold_on_is_read_as_where_it_was_sold(self):
        businesses = [depot("larder"), factory("kitchen"),
                      shop("burgers", FAST_FOOD), shop("mart", SUPERMARKET)]
        plans = [
            plan("larder", [destination("kitchen", ["tomato"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("mart", ["tomato"])]),
        ]
        chains = chains_of(businesses, plans)
        self.assertEqual(chains["larder#1"], "Supermarkets")
        self.assertEqual(chains["kitchen#1"], "Fast Food Restaurants")

    def test_moving_surplus_does_not_hide_what_a_factory_makes(self):
        businesses = [depot("larder"), factory("kitchen"), depot("annexe"),
                      shop("burgers", FAST_FOOD)]
        plans = [
            plan("larder", [destination("kitchen", ["tomato"])]),
            plan("kitchen", [destination("burgers", ["burger", "pizza", "fries", "soda", "salad"]),
                             destination("annexe", ["tomato"])]),
        ]
        self.assertEqual(chains_of(businesses, plans)["larder#1"], "Fast Food Restaurants")

    def test_a_factory_is_known_by_its_plans_as_well_as_by_its_type(self):
        businesses = [depot("larder"), site("works", "support", None, "Factory"),
                      shop("burgers", FAST_FOOD)]
        plans = [
            plan("larder", [destination("works", ["tomato"])]),
            plan("works", [destination("burgers", ["burger", "pizza"])]),
        ]
        plans[1]["isFactory"] = True
        self.assertEqual(chains_of(businesses, plans)["larder#1"], "Fast Food Restaurants")

    def test_a_site_that_only_stores_is_not_read_as_making_anything(self):
        businesses = [depot("larder"), depot("store"), shop("burgers", FAST_FOOD)]
        plans = [
            plan("larder", [destination("store", ["tomato"])]),
            plan("store", [destination("burgers", ["burger", "pizza"])]),
        ]
        self.assertMsg(chains_of(businesses, plans)["larder#1"], "co.chain.name.support")


class SuppliedByTests(unittest.TestCase):
    def chains(self, plans):
        businesses = [depot("alpha"), depot("beta"),
                      shop("gadgets", ELECTRONICS), shop("burgers", FAST_FOOD)]
        save = Save({"logisticsManagerPlans": {"$items": plans}}, {}, "")
        return {c["name"]: c for c in _chains(save, businesses, [])}

    def plans(self):
        return [
            plan("alpha", [destination("gadgets", ["phone"]),
                           destination("burgers", FOOD_RANGE)]),
            plan("beta", [destination("gadgets", ["phone"]),
                          destination("burgers", FOOD_RANGE)]),
        ]

    def test_the_supplier_named_first_is_the_one_reported(self):
        chains = self.chains(self.plans())
        self.assertEqual(chains["Electronics Stores"]["suppliedBy"], ["alpha"])

    def test_it_is_the_first_named_and_not_the_last(self):
        chains = self.chains(list(reversed(self.plans())))
        self.assertEqual(chains["Electronics Stores"]["suppliedBy"], ["beta"])

    def test_a_delivery_target_with_no_products_names_nobody(self):
        plans = [
            plan("alpha", [{"deliveryTargetAddress": {"streetName": "gadgets",
                                                      "streetNumber": 1},
                            "stockTargets": {"$items": []}},
                           destination("burgers", FOOD_RANGE)]),
            plan("beta", [destination("gadgets", ["phone", "watch"]),
                          destination("burgers", FOOD_RANGE)]),
        ]
        chains = self.chains(plans)
        self.assertEqual(chains["Electronics Stores"]["suppliedBy"], ["beta"])


class FactoryTypeTests(unittest.TestCase):
    def test_the_factory_types_are_the_ones_the_books_treat_as_cost_centres(self):
        from ba_dashboard import COST_CENTRE_TYPES, MAKES_GOODS, OVERHEAD_TYPES
        self.assertEqual(MAKES_GOODS, COST_CENTRE_TYPES - OVERHEAD_TYPES)


class OfficeTests(unittest.TestCase):
    def test_a_depot_that_only_supplies_an_office_joins_the_office_chain(self):
        businesses = [depot("store"), shop("advocates", LAW)]
        plans = [plan("store", [destination("advocates", ["paper", "ink"])])]
        self.assertEqual(chains_of(businesses, plans)["store#1"], "Law Firms")
