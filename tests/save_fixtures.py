from __future__ import annotations

import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
from tests.es3_fixture import address, encode  # noqa: E402

DAY = 40
CHARACTER = "PAYLOADco"

HUB = ("ba:street_eighthavenue", 4)
BREWERY = ("ba:street_eighthavenue", 8)
LIQUOR = ("ba:street_eighthstreet", 5)
GIFTS = ("ba:street_broadwaystreet", 19)
HOME = ("ba:street_broadwaystreet", 13)
RIVAL = ("ba:street_broadwaystreet", 9)
FOR_SALE = ("ba:street_broadwaystreet", 11)
BANK = ("ba:street_broadwaystreet", 1)
PIER = ("ba:street_pier", 1)

OWN_UNDER = ("ba:street_fifthavenue", 59)
OWN_FULL = ("ba:street_fifthavenue", 23)
OWN_PENDING = ("ba:street_tenthavenue", 1)
VILLA = ("ba:street_oceancrestroad", 3)
VILLA_FOR_SALE = ("ba:street_easthamptonsway", 3)
SHOP_FOR_SALE = ("ba:street_fifthavenue", 4)
REPRICED = DAY - 5
RECURRING = {"econoview_row_salaries": 350.0, "tax_rent": 30.0, "tax_import": 12.5,
             "ba:transaction_healthinsurance_label": 4.0}
ONCE = {"boattypename_LuxuryYacht": 8000.0, "tax_vehicle": 4000.0, "Metro Wholesale": 240.0,
        "9 7th Avenue": 480.0}

BEER, WATER = "ba:itemname_beer", "ba:itemname_water"
GIFT, UMBRELLA, BAG = "ba:itemname_cheapgift", "ba:itemname_umbrella", "ba:itemname_paperbag"
SODA = "ba:itemname_sodacan"
BEER_RECIPE = "LScSWfyqVU+2BYQazKeF6g=="
MIDTOWN, LOWER = "ba:neighborhood_midtown", "ba:neighborhood_lowermanhattan"
INDUSTRY, HELLS = "ba:neighborhood_industrycity", "ba:neighborhood_hellskitchen"
SERVICE, CLEANING, FACTORY_WORKER = "ba:skill_customerservice", "ba:skill_cleaning", "ba:skill_factoryworker"
OPENED = 3
RIVAL_ID = "RIVALoneRIVALoneRIVALo=="
PRESET = "PRESETdataAAAAAAAAAAAA=="

WEEK = (1.3, 0.8, 0.9, 0.9, 1.0, 1.2, 1.4)


def data_names() -> dict:
    station = ("**{name}** is a special *employee station* that requires employees with"
               " [{skill}](skill-{slug}) skill.\n\n**Customer Capacity:** {cap}")
    return {
        BEER: "Beer", WATER: "Water", GIFT: "Gift (Cheap)", UMBRELLA: "Umbrella",
        BAG: "Paper Bag", SODA: "Soda Can",
        "ba:itemname_cashregister": "Cash Register",
        "ba:itemname_cleaningstation": "Cleaning Station",
        "ba:itemname_bottlingmachine": "Bottling Machine",
        "ba:itemname_shelf": "Shelf",
        "ba:businesstype_liquorstore": "Liquor Store",
        "ba:businesstype_giftshop": "Gift Shop",
        "ba:businesstype_warehouse": "Warehouse",
        "ba:businesstype_factory": "Factory",
        "ba:businesstype_empty": "Empty",
        SERVICE: "Customer Service", CLEANING: "Cleaning", FACTORY_WORKER: "Factory Worker",
        "ba:jobdemand_freeweekends": "Free weekends",
        MIDTOWN: "Midtown", LOWER: "Lower Manhattan", INDUSTRY: "Industry City",
        HELLS: "Hell's Kitchen", "ba:neighborhood_global": "Global",
        "help_ba:itemname_cashregister_content": station.format(
            name="Cash Register", skill="Customer Service", slug="customerservice", cap=20),
        "help_ba:itemname_cleaningstation_content": (
            "**Cleaning Station** is a special *employee station* that requires employees with"
            " [Cleaning](skill-cleaning) skill."),
        "help_recipes_beerrecipe_content": (
            "**Beer Recipe** can be manufactured in a [Factory](businesstypes-factory).\n\n"
            "**Required Workstation**:\n* [Bottled Goods Workstation](furniture-bottledgoodsworkstation)\n\n"
            "**Required Raw Ingredients Per Hour:**\n\n* 25 X [Water](products-water)\n\n"
            "**Max Production Rate Per Hour:**\n\n* 25 [Beer](products-beer)"),
        "help_factory_workstation_bottledgoods_content": (
            "A **Bottled Goods Workstation** is created by adding Production Machines:\n"
            "* [Bottling Machine](furniture-bottlingmachine)\n\n"
            "To an Assembly Machine\n* [Food Assembly Machine](furniture-foodassemblymachine)\n\n"
            "The workstation can be used to create:\n* [Beer](recipes-beerrecipe)"),
        "help_ba:businesstype_liquorstore_content": (
            "**Liquor Store** businesses operate out of retail buildings.\n\n"
            "Businesses of this type primarily sell:\n\n* [Beer](products-beer)\n"
            "* [Soda Can](products-sodacan)\n\nAnd can additionally sell:\n\n* [Umbrella](products-umbrella)"),
        "help_ba:businesstype_giftshop_content": (
            "**Gift Shop** businesses operate out of retail buildings.\n\n"
            "Businesses of this type primarily sell:\n\n* [Gift (Cheap)](products-cheapgift)\n"
            "* [Umbrella](products-umbrella)\n\nAnd can additionally sell:\n\n* [Soda Can](products-sodacan)"),
    }


def _item(item_id: str, name: str, **fields) -> dict:
    return {"$k": item_id, "$v": {"id": item_id, "itemName": name, **fields}}


def _shelf(item_id: str, cargo: dict) -> dict:
    return _item(item_id, "ba:itemname_shelf", cargoInstances=[
        {"itemName": slug, "amount": amount} for slug, amount in cargo.items()])


def _shift(start, end, employee, station, kind=1) -> dict:
    return {"startingHour": start, "endingHour": end, "employeeId": employee,
            "itemInstanceId": station, "type": kind}


def _week(opening, shifts) -> list:
    return [{"day": d, "isOpen": True,
             "openingHourSlots": [{"startingHour": opening[0], "endingHour": opening[1]}],
             "workShifts": list(shifts)} for d in range(1, 8)]


def _lift(day: int) -> float:
    return WEEK[day % 7] * (1.2 if WAVE[0] <= day < WAVE[1] else 1.0)


def _sales(day: int, base: dict, customers: int, hours: range, hyped: bool = False,
           rush: dict | None = None) -> dict:
    f = _lift(day) if hyped else WEEK[day % 7]
    seen = round(customers * f)
    rush = rush or {}
    assert set(rush) <= set(hours), "a rush hour outside the open hours"
    rest = [h for h in hours if h not in rush]
    left = seen - sum(rush.values())
    spread = {h: left // len(rest) + (1 if i < left % len(rest) else 0) for i, h in enumerate(rest)}
    per_hour = [rush.get(h, spread.get(h)) for h in hours]
    return {
        "dayNumber": day, "totalCustomers": seen,
        "itemSales": [{"itemName": slug, "amountSold": round(units * f),
                       "totalPrice": float(round(units * f) * price)}
                      for slug, (units, price) in base.items()],
        "hourReports": [{"hour": h, "customers": n} for h, n in zip(hours, per_hour)],
    }


LIQUOR_SALES = {BEER: (250, 6.0)}
LIQUOR_RUSH = {17: 24, 18: 24}
GIFT_SALES = {GIFT: (80, 12.0), UMBRELLA: (20, 15.0)}
RENT = {LIQUOR: 225.0, GIFTS: 100.0, HUB: 460.0, BREWERY: 445.0}
LOAN_PAYMENT = 300.0
WAVE = (DAY - 5, DAY + 10)


def _statement(addr, sales, cogs, wages, rent, profit=None, resources=None) -> dict:
    profit = sales - cogs - wages - rent if profit is None else profit
    return {"Address": address(*addr), "TotalSales": float(sales), "TotalResources": float(cogs),
            "SalaryExpenses": float(wages), "RentExpenses": float(rent),
            "MarketingExpenses": 0.0, "Theft": 0.0, "LicensingFees": 0.0,
            "TotalProfit": float(profit),
            "Resources": [{"ItemName": slug, "Amount": float(amount)}
                          for slug, amount in (resources or {}).items()]}


def _summary(d: int) -> dict:
    f = WEEK[d % 7]
    beer = round(250 * _lift(d)) * 6.0
    gifts = round(80 * f) * 12.0 + round(20 * f) * 15.0
    statements = [
        _statement(LIQUOR, beer, beer * 0.2, 456, RENT[LIQUOR]),
        _statement(GIFTS, gifts, gifts * 0.5, 180, RENT[GIFTS]),
        _statement(HUB, 0, 0, 0, RENT[HUB]),
        _statement(BREWERY, 0, 260, 192, RENT[BREWERY], resources={WATER: 200}),
    ]
    business = sum(s["TotalProfit"] for s in statements)
    return {
        "dayNumber": d,
        "businessIncomeStatements": statements,
        "residentialStatements": [{"Address": address(*HOME)}],
        "realEstateStatements": _estate_statements(d),
        "totalBusinessProfit": business,
        "totalLoanExpenses": -LOAN_PAYMENT, "totalHealthInsuranceExpenses": -30.0,
        "totalResidentialExpenses": 45.0, "parkingFees": -5.0,
        "totalProfit": business - LOAN_PAYMENT - 30.0 - 45.0 - 5.0,
    }


def _log(d: int) -> tuple[list, list]:
    hub, brewery = [], []
    if d % 7 == 1:
        hub.append({"dayOfDelivery": d, "deliveryItems": [{"itemName": WATER, "amountDelivered": 3000}]})
    hub.append({"dayOfDelivery": d, "deliveryItems": [{"itemName": WATER, "amountDelivered": -400}]})
    brewery.append({"dayOfDelivery": d, "deliveryItems": [{"itemName": WATER, "amountDelivered": 400}]})
    brewery.append({"dayOfDelivery": d, "deliveryItems": [{"itemName": BEER, "amountDelivered": -250}]})
    return hub, brewery


def _f32(x: float) -> float:
    return struct.unpack("<f", struct.pack("<f", x))[0]


def _market_rent(type_mult: float, hood_mult: float, traffic: int) -> float:
    price = _f32(_f32(20554.0) * _f32(type_mult))
    price = _f32(price * _f32(hood_mult))
    price = _f32(price * (_f32(1.3) - (100 - traffic) / 100.0))
    return _f32(price * _f32(0.00056))


LIQUOR_RENT = _market_rent(1.0, 2.2, 10)
ESTATE = {
    LIQUOR: (5337, LIQUOR_RENT, 20, 250000.0),
    OWN_UNDER: (1317, _market_rent(1.0, 0.55, 35), 12, 2900000.0),
    OWN_FULL: (2849, _market_rent(1.0, 0.9, 48), 15, 12300000.0),
    OWN_PENDING: (1006, _market_rent(1.0, 0.5, 50), 18, 4100000.0),
}


def _estate_day(addr, d: int) -> tuple[float, float]:
    rent = ESTATE[addr][1]
    if addr == LIQUOR:
        if d < REPRICED:
            return round(rent - 0.005, 2), 80.0
        return round(rent * 1.2, 2), 80.0 - 2 * (d - REPRICED)
    if addr == OWN_UNDER:
        return 4.0, min(100.0, 40.0 + (d - (DAY - 21)))
    if addr == OWN_FULL:
        return rent, 100.0
    return round(rent * 1.2, 2), 50.0


def _estate_statements(d: int, multiplier: float = 1.0) -> list:
    out = []
    for addr, (sqm, _rent, bought, _paid) in ESTATE.items():
        if d >= bought:
            price, occ = _estate_day(addr, d)
            out.append({"Address": address(*addr), "Amount": price * sqm * occ / 100 * multiplier})
    return out


def _estate(day: int) -> list:
    out = []
    for addr, (sqm, rent, bought, paid) in ESTATE.items():
        price, occ = _estate_day(addr, day - 1)
        pending = (round(rent - 0.005, 2), 4) if addr == OWN_PENDING else (0.0, 0)
        out.append({"address": address(*addr), "purchaseDay": bought, "purchasePrice": paid,
                    "totalSqm": sqm, "occupancy": occ, "pricePerSqm": price,
                    "pendingPricePerSqm": pending[0], "daysUntilUpdatingPricePerSqm": pending[1]})
    out.append({"address": address(*VILLA), "purchaseDay": 30, "purchasePrice": 23650000.0,
                "totalSqm": 8496, "occupancy": 38.0, "pricePerSqm": 8.63,
                "pendingPricePerSqm": 0.0, "daysUntilUpdatingPricePerSqm": 0})
    return out


def data_company(day: int = DAY, per_year: int = 60) -> dict:
    past = range(max(OPENED + 1, day - per_year - 1), day)
    orders = range(max(OPENED, day - 14), day)
    hub_log, brewery_log = [], []
    for d in range(max(OPENED + 1, day - 20), day):
        h, b = _log(d)
        hub_log += h
        brewery_log += b

    liquor = {
        "StreetName": LIQUOR[0], "StreetNumber": LIQUOR[1], "RentedByPlayer": True,
        "BusinessName": "HART. Spirits", "businessTypeName": "ba:businesstype_liquorstore",
        "creationDay": OPENED, "RentPerDay": RENT[LIQUOR], "customerCapacity": 30,
        "securityLevelPercentage": 40.0,
        "satisfaction": {"overall": 82.0, "customerService": 90.0, "pricing": 75.0,
                         "cleanliness": 88.0, "facility": 70.0},
        "promotion": {"total": 120.0, "trafficIndex": 60.0, "marketing": 20.0},
        "itemInstances": [
            _item("REGliquor", "ba:itemname_cashregister"),
            _item("CLEANliquor", "ba:itemname_cleaningstation"),
            _item("LOCKERliquor", "ba:itemname_uniformlocker"),
            _shelf("SHELFliquor1", {BEER: 260}),
            _shelf("SHELFliquor2", {BEER: 140, SODA: 0}),
        ],
        "uniformsBySkill": [{"$k": SERVICE, "$v": PRESET}],
        "cachedFulfilledCustomerDemands": ["ba:customerdemand_toilet", "ba:customerdemand_sink"],
        "scheduleDays": _week((8, 22), [
            _shift(8, 16, "EMPana", "REGliquor"), _shift(14, 22, "EMPben", "REGliquor"),
            _shift(8, 20, "EMPcy", "CLEANliquor", kind=0)]),
        "orderHistory": [_sales(d, LIQUOR_SALES, 160, range(8, 22), hyped=True, rush=LIQUOR_RUSH) for d in orders],
        "retailPrices": [{"itemName": BEER, "price": 6.0}, {"itemName": SODA, "price": 2.5}],
        "deliveryTransactions": [],
    }
    gifts = {
        "StreetName": GIFTS[0], "StreetNumber": GIFTS[1], "RentedByPlayer": True,
        "BusinessName": "HART. Gifts", "businessTypeName": "ba:businesstype_giftshop",
        "creationDay": OPENED, "RentPerDay": RENT[GIFTS], "customerCapacity": 30,
        "securityLevelPercentage": 0.0,
        "satisfaction": {"overall": 64.0, "customerService": 70.0, "pricing": 60.0,
                         "cleanliness": 40.0, "facility": 55.0},
        "promotion": {"total": 80.0, "trafficIndex": 50.0, "marketing": 0.0},
        "itemInstances": [
            _item("REGgifts", "ba:itemname_cashregister"),
            _shelf("SHELFgifts1", {GIFT: 300}),
            _shelf("SHELFgifts2", {UMBRELLA: 30}),
        ],
        "uniformsBySkill": [],
        "cachedFulfilledCustomerDemands": ["ba:customerdemand_toilet"],
        "scheduleDays": _week((9, 19), [_shift(9, 19, "EMPdee", "REGgifts")]),
        "orderHistory": [_sales(d, GIFT_SALES, 70, range(9, 19)) for d in orders],
        "retailPrices": [{"itemName": GIFT, "price": 12.0}, {"itemName": UMBRELLA, "price": 15.0}],
        "deliveryTransactions": [],
        "dirtSpots": [{"dirtiness": 30.0}, {"dirtiness": 2.0}],
    }
    hub = {
        "StreetName": HUB[0], "StreetNumber": HUB[1], "RentedByPlayer": True,
        "BusinessName": "HART. Hub", "businessTypeName": "ba:businesstype_warehouse",
        "creationDay": OPENED, "RentPerDay": RENT[HUB],
        "itemInstances": [_shelf("PALLEThub", {WATER: 1500})],
        "scheduleDays": [], "orderHistory": [], "retailPrices": [],
        "deliveryTransactions": hub_log,
        "vehicleSlots": [{"vehicleInstanceId": "TRUCKhub", "employeeDriverId": None},
                         {"vehicleInstanceId": None, "employeeDriverId": None}],
    }
    brewery = {
        "StreetName": BREWERY[0], "StreetNumber": BREWERY[1], "RentedByPlayer": True,
        "BusinessName": "HART. Brewery", "businessTypeName": "ba:businesstype_factory",
        "creationDay": OPENED, "RentPerDay": RENT[BREWERY],
        "itemInstances": [
            _item("MACHINEone", "ba:itemname_bottlingmachine", priority=0, selectedRecipeId=BEER_RECIPE,
                  workstationType="ba:factoryworkstationtype_bottledgoodsworkstation"),
            _item("MACHINEtwo", "ba:itemname_bottlingmachine", priority=1, selectedRecipeId=BEER_RECIPE,
                  workstationType="ba:factoryworkstationtype_bottledgoodsworkstation",
                  produceUpTo=True, produceUpToValue=900),
            _shelf("PALLETbrewery", {WATER: 500, BEER: 900}),
        ],
        "scheduleDays": _week((0, 24), [_shift(8, 20, "EMPeli", "MACHINEone")]),
        "orderHistory": [], "retailPrices": [],
        "deliveryTransactions": brewery_log,
    }
    home = {"StreetName": HOME[0], "StreetNumber": HOME[1], "RentedByPlayer": True,
            "BusinessName": None, "businessTypeName": "ba:businesstype_empty", "RentPerDay": 45.0,
            "itemInstances": [], "scheduleDays": [], "orderHistory": [], "retailPrices": []}
    rival = {"StreetName": RIVAL[0], "StreetNumber": RIVAL[1], "RentedByPlayer": False,
             "BusinessName": "Corner Gifts", "businessTypeName": "ba:businesstype_giftshop",
             "creationDay": 12, "businessOwnerRivalId": RIVAL_ID, "buildingOwnerRivalId": RIVAL_ID,
             "itemInstances": [], "scheduleDays": [], "orderHistory": [],
             "retailPrices": [{"itemName": GIFT, "price": 11.0}, {"itemName": BEER, "price": 4.5}]}

    def person(pid, name, skills, where, hours, days, wage=18.0, **more):
        return {"id": pid, "characterData": {"name": name, "skills": [
                    {"name": s, "value": v} for s, v in skills]},
                "hourlyWage": wage, "assignedWeeklyHours": hours, "assignedWeeklyDays": list(days),
                "satisfaction": 80.0, "dayHired": OPENED, "assignedAddress": address(*where), **more}

    week = (1, 2, 3, 4, 5, 6, 7)
    employees = [
        person("EMPana", "Ana Silva", [(SERVICE, 70.0), (CLEANING, 30.0)], LIQUOR, 56, week,
               demands=["ba:jobdemand_freeweekends"], hasSendQuitWarning=True),
        person("EMPben", "Ben Ode", [(SERVICE, 55.0)], LIQUOR, 56, week),
        person("EMPcy", "Cy Moss", [(CLEANING, 60.0)], LIQUOR, 84, week, wage=14.0),
        person("EMPdee", "Dee Park", [(SERVICE, 65.0)], GIFTS, 70, week, satisfaction=55.0),
        person("EMPeli", "Eli Stone", [(FACTORY_WORKER, 50.0)], BREWERY, 84, week, wage=16.0,
               isAbsent=True),
    ]

    def demand(slug, values):
        return {"itemName": slug, "demandValues": [
            {"neighborhood": hood, "demand": v, "providers": p, "hasPlayerMonopoly": mono}
            for hood, (v, p, mono) in values.items()]}

    drift = (day - DAY) // 7
    market = [
        demand(BEER, {MIDTOWN: (80 + 6 * drift, 2, False), LOWER: (55, 3, False),
                      INDUSTRY: (30, 1, False), HELLS: (62 - 8 * drift, 0, False),
                      "ba:neighborhood_global": (60, 9, False)}),
        demand(GIFT, {MIDTOWN: (45, 2, False), LOWER: (70 - 10 * drift, 1, True),
                      INDUSTRY: (20, 0, False), HELLS: (58, 1, False)}),
        demand(UMBRELLA, {MIDTOWN: (35, 4, False), LOWER: (40, 1, False),
                          INDUSTRY: (15, 0, False), HELLS: (25, 2, False)}),
        demand(SODA, {MIDTOWN: (50, 5, False), LOWER: (66 + 5 * drift, 2, False),
                      INDUSTRY: (40, 1, False), HELLS: (30, 1, False)}),
    ]

    root = {
        "Day": day, "Hour": 14, "Minute": 30, "Money": 25000.0 + 80.0 * (day - DAY),
        "SaveGameName": "Payload Co", "characterId": CHARACTER, "buildNumberAtStart": 3671,
        "buildNumberAtLastSave": 3671 if day <= DAY else 3682,
        "Happiness": 60.0,
        "gameVariables": {"daysPerYear": per_year, "difficulty": 2, "startingMoney": 10000.0,
                          "marketPriceMultiplier": 0.7, "employeeHourlySalaryMultiplier": 0.9,
                          "rivalsDifficultyMultiplier": 1.0, "taxPercentage": 5.0,
                          "baseCustomerPromotionMultiplier": 0.55},
        "BuildingRegistrations": [liquor, gifts, hub, brewery, home, rival],
        "VehicleInstances": [{"id": "TRUCKhub", "vehicleTypeName": "ba:vehicletype_freighttruckt1"},
                             {"id": "CARplayer", "vehicleTypeName": "ba:vehicletype_vordtiaravic"}],
        "EmployeeInstances": employees,
        "employeePresets": [{"id": PRESET, "name": "Black"}],
        "financialSummaries": [_summary(d) for d in past],
        "Loans": [{"bankAddress": address(*BANK), "totalAmount": 50000.0,
                   "remainingAmount": 32000.0 - LOAN_PAYMENT * (day - DAY),
                   "dailyPayment": LOAN_PAYMENT, "dailyInterest": 40.0}],
        "logisticsManagerPlans": [
            {"targetAddress": address(*HUB), "destinations": [
                {"deliveryTargetAddress": address(*BREWERY),
                 "stockTargets": [{"itemName": WATER, "targetAmount": 800}]}]},
            {"targetAddress": address(*BREWERY), "isFactory": True, "destinations": [
                {"deliveryTargetAddress": address(*LIQUOR),
                 "stockTargets": [{"itemName": BEER, "targetAmount": 600}]}]},
        ],
        "importPartnerships": [
            {"id": "IMPORTwater", "importAddress": address(*PIER),
             "nextDeliveryDay": day + ((8 - day % 7) % 7 or 7), "isActive": True,
             "isRepeatingOrder": True, "isTarget": False,
             "products": [{"itemName": WATER, "amount": 3000, "amountOrderedLastWeek": 3000,
                           "assignedWarehouse": address(*HUB)}]},
        ],
        "DeliveryContracts": [
            {"enabled": True, "isUrgentOrder": False, "repeatingOrder": True,
             "nextDeliveryDay": day + 3, "wholesaleAddress": address("ba:street_eighthavenue", 10),
             "businessAddress": address(*GIFTS),
             "items": [{"itemName": GIFT, "amount": 450, "amountOrderedLastWeek": 450,
                        "amountOrderedThisWeek": 0}]},
        ],
        "marketEvents": [
            {"type": 2, "itemName": BEER, "neighbourhood": MIDTOWN, "startDay": WAVE[0],
             "durationInDays": WAVE[1] - WAVE[0], "stopped": False},
            {"type": 3, "itemName": UMBRELLA, "neighbourhood": LOWER, "startDay": DAY - 1,
             "durationInDays": 14, "stopped": False},
            {"type": 5, "itemName": WATER, "address": address(*PIER), "startDay": DAY - 1,
             "durationInDays": 14, "stopped": False},
            {"type": 0, "rivalName": "Corner Holdings", "businessName": "Corner Gifts",
             "address": address(*RIVAL), "startDay": 12, "durationInDays": 1},
        ],
        "productMarketEntries": market,
        "rivalStates": [{"rivalId": RIVAL_ID}],
        "specialRivalStates": [{"rivalId": "yXNH9hTIv0KhI5OI8be0A==", "isDefeated": False,
                                "sentMessageKeys": []}],
        "realEstate": _estate(day),
        "buildingsForSale": [{"address": address(*FOR_SALE), "buildingPrice": 410000.0},
                             {"address": address(*SHOP_FOR_SALE), "buildingPrice": 6500.0},
                             {"address": address(*VILLA_FOR_SALE), "buildingPrice": 90000000.0}],
        "currentTaxPeriodDeductibleExpenses": [
            *({"key": k, "amount": -per_day * day} for k, per_day in RECURRING.items()),
            *({"key": k, "amount": -amount} for k, amount in ONCE.items()),
        ],
        "achievementsData": {"goodsProducedInFactories": 1200 * (day - OPENED), "taxesPaid": 5200.0},
        "PlayerDiplomas": [{"completed": True}, {"completed": False}],
        "completedPersonalGoals": ["GOALfirstshop"],
        "playerWeeklyIncomeHistory": [{"m_Item1": d, "m_Item2": 9000.0 + 100 * d}
                                      for d in range(7, day, 7)],
        "playerNumberOfBusinessesHistory": [{"m_Item1": d, "m_Item2": 4} for d in range(7, day, 7)],
    }
    if day <= DAY:
        root["NetWorth"] = 480000.0
    return root


def write_data_save(path: str, day: int = DAY) -> None:
    with open(path, "wb") as fh:
        fh.write(encode(data_company(day)))


if __name__ == "__main__":
    write_data_save(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else DAY)
