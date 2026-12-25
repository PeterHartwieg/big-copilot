import json
import sys

from tests.test_staffing import (
    CLEAN_STATION,
    CLEANING,
    GUARD,
    LOCKER,
    REGISTER,
    SERVICE,
    employee,
    plan,
)

BUSY = {h: 40 if 8 <= h < 20 else 0 for h in range(24)}


def fragments():
    return [
        {
            "wd": wd,
            "employeeId": "free1",
            "itemInstanceId": 1,
            "startingHour": h,
            "endingHour": h + 2,
            "type": 1,
        }
        for wd in range(7)
        for h in range(8, 20, 2)
    ]


def full_row():
    people = [
        employee("free1", [SERVICE], demands=("ba:jobdemand_freeweekends",)),
        employee("free2", [SERVICE], demands=("ba:jobdemand_freeweekends",)),
        employee("noaft", [SERVICE], demands=("ba:jobdemand_noafternoons",)),
        employee("bench", [CLEANING, GUARD], here=False,
                 demands=("ba:jobdemand_parttime",)),
        employee("benchguard", [GUARD], here=False,
                 demands=("ba:jobdemand_parttime",)),
        employee("clean1", [CLEANING]),
        employee("guard1", [GUARD]),
        employee("part1", [SERVICE], demands=("ba:jobdemand_fourdaysweek",)),
    ] + [
        employee(f"full{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
        for i in range(1, 10)
    ]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)]
    return plan(items, people, BUSY, shifts=fragments())


def pinned_row():
    people = [
        employee("free1", [SERVICE], demands=("ba:jobdemand_freeweekends",)),
        employee("free2", [SERVICE], demands=("ba:jobdemand_freeweekends",)),
        employee("noaft", [SERVICE], demands=("ba:jobdemand_noafternoons",)),
        employee("bench", [CLEANING, GUARD], here=False),
        employee("clean1", [CLEANING]),
        employee("guard1", [GUARD]),
        employee("full1", [SERVICE], demands=("ba:jobdemand_fulltime",)),
        employee("part1", [SERVICE], demands=("ba:jobdemand_fourdaysweek",)),
    ]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)]
    return plan(items, people, BUSY)


def cover_row():
    people = [employee("clean1", [CLEANING]), employee("clean2", [CLEANING])]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
    return plan(items, people, BUSY, weeks=0)


def fresh_row():
    people = [
        employee(f"s{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
        for i in range(3)
    ]
    people += [
        employee("clean1", [CLEANING], demands=("ba:jobdemand_fulltime",)),
        employee("clean2", [CLEANING], demands=("ba:jobdemand_fulltime",)),
        employee("guard1", [GUARD], demands=("ba:jobdemand_fulltime",)),
    ]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION), (9, LOCKER)]
    scraps = [
        {
            "wd": wd,
            "employeeId": "s0" if post == 1 else "clean1",
            "itemInstanceId": post,
            "startingHour": h,
            "endingHour": h + 2,
            "type": 1 if post == 1 else 0,
        }
        for wd in range(7)
        for post in (1, 8)
        for h in range(8, 16, 2)
    ]
    return plan(items, people, BUSY, weeks=0, opens=((8, 16),), shifts=scraps,
                days_open=5)


def halfmop_row():
    scraps = [
        {"wd": wd, "employeeId": "p0", "itemInstanceId": post,
         "startingHour": h, "endingHour": h + 2,
         "type": 1 if post == 1 else 0}
        for wd in range(7)
        for post, hours in ((1, range(8, 16, 2)), (8, range(8, 24, 2)))
        for h in hours
    ]
    return plan(
        [(1, REGISTER), (8, CLEAN_STATION)],
        [employee("p0", [SERVICE])],
        BUSY,
        weeks=0,
        opens=((8, 24),),
        shifts=scraps,
    )


def quiet_row():
    scraps = [
        {"wd": wd, "employeeId": who, "itemInstanceId": post,
         "startingHour": h, "endingHour": h + 2,
         "type": 1 if post == 1 else 0}
        for wd in range(7)
        for who, post in (("p0", 1), ("c0", 8))
        for h in range(8, 20, 2)
    ]
    return plan(
        [(1, REGISTER), (8, CLEAN_STATION)],
        [
            employee("p0", [SERVICE], demands=("ba:jobdemand_fulltime",)),
            employee("c0", [CLEANING]),
        ],
        {h: 3 for h in range(0, 6)},
        shifts=scraps,
        opens=((8, 20),),
        report_opens=((0, 24),),
    )


def uncovered_row():
    scraps = [
        {"wd": wd, "employeeId": "p0", "itemInstanceId": 8,
         "startingHour": h, "endingHour": h + 2, "type": 0}
        for wd in range(7)
        for h in range(8, 24, 2)
    ]
    return plan(
        [(1, REGISTER), (8, CLEAN_STATION)],
        [employee("p0", [SERVICE])],
        BUSY,
        weeks=0,
        opens=((8, 24),),
        shifts=scraps,
    )


def shut_row():
    people = [employee(f"p{i}", [SERVICE]) for i in range(6)]
    people += [employee(f"c{i}", [CLEANING]) for i in range(3)]
    items = [(1, REGISTER), (8, CLEAN_STATION)]
    return plan(
        items,
        people,
        BUSY,
        opens=((8, 12), (14, 20)),
        open_days=(1, 2, 3, 4, 5, 6),
    )


def weekend_row():
    return plan(
        [(1, REGISTER), (8, CLEAN_STATION)],
        [employee("p0", [SERVICE])],
        BUSY,
        weeks=0,
        open_days=(6, 0),
    )


def newshop_row():
    people = [
        employee(f"s{i}", [SERVICE], demands=("ba:jobdemand_fulltime",))
        for i in range(3)
    ]
    people += [employee("clean1", [CLEANING]), employee("bench", [CLEANING], here=False)]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
    return plan(items, people, BUSY, weeks=0, opens=((8, 20),), days_open=5)


def handover_row():
    people = [employee(f"s{i}", [SERVICE]) for i in range(8)]
    people += [employee(f"c{i}", [CLEANING]) for i in range(4)]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
    week = [
        {"wd": wd, "employeeId": f"s{(2 * k + n + wd) % 8}", "itemInstanceId": post,
         "startingHour": start, "endingHour": start + 12, "type": 1}
        for wd in range(7)
        for k, post in enumerate((1, 2))
        for n, start in enumerate((0, 12))
    ]
    return plan(items, people, BUSY, shifts=week)


def partday_row():
    people = [employee(f"s{i}", [SERVICE]) for i in range(8)]
    people += [employee(f"c{i}", [CLEANING]) for i in range(4)]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
    week = [
        {"wd": wd, "employeeId": f"s{(k + wd) % 8}", "itemInstanceId": post,
         "startingHour": 8, "endingHour": 22, "type": 1}
        for wd in range(7)
        for k, post in enumerate((1, 2))
    ]
    return plan(items, people, {h: 40 for h in range(8, 22)}, shifts=week,
                opens=((8, 22),), days=12)


def lunch_row():
    people = [employee(f"s{i}", [SERVICE]) for i in range(8)]
    people += [employee(f"c{i}", [CLEANING]) for i in range(4)]
    items = [(1, REGISTER), (2, REGISTER), (8, CLEAN_STATION)]
    week = [
        {"wd": wd, "employeeId": f"s{(k + wd) % 8}", "itemInstanceId": post,
         "startingHour": 8, "endingHour": 22, "type": 1}
        for wd in range(7)
        for k, post in enumerate((1, 2))
    ]
    busy = {h: 40 if 11 <= h < 14 else 1 for h in range(8, 22)}
    return plan(items, people, busy, shifts=week, opens=((8, 22),), days=12)


def rows():
    return {
        "full": full_row(),
        "pinned": pinned_row(),
        "cover": cover_row(),
        "fresh": fresh_row(),
        "nobody": uncovered_row(),
        "quiet": quiet_row(),
        "halfmop": halfmop_row(),
        "shut": shut_row(),
        "weekend": weekend_row(),
        "newshop": newshop_row(),
        "partday": partday_row(),
        "lunch": lunch_row(),
        "handover": handover_row(),
    }


if __name__ == "__main__":
    sys.stdout.write(json.dumps(rows()))
