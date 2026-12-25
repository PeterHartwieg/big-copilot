from __future__ import annotations

import gzip
import json
import os
import struct
import sys


class Shared:
    def __init__(self, ref_id: int, type_name: str, fields: dict):
        self.ref_id, self.type_name, self.fields = ref_id, type_name, fields


class Ref:
    def __init__(self, ref_id: int):
        self.ref_id = ref_id


class _Marker:
    tag = 0

    def encode(self) -> bytes:
        raise NotImplementedError


class SByte(_Marker):
    tag = 0x0F

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<b", self.value)


class Short(_Marker):
    tag = 0x13

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<h", self.value)


class UShort(_Marker):
    tag = 0x15

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<H", self.value)


class UInt(_Marker):
    tag = 0x19

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<I", self.value)


class Long(_Marker):
    tag = 0x1B

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<q", self.value)


class Decimal(_Marker):
    tag = 0x23

    def __init__(self, coefficient: int, scale: int = 0):
        self.coefficient, self.scale = coefficient, scale

    def encode(self) -> bytes:
        coefficient = abs(self.coefficient)
        flags = self.scale << 16 | (0x80000000 if self.coefficient < 0 else 0)
        return struct.pack("<IIII", flags, coefficient >> 64, coefficient & 0xFFFFFFFF,
                           (coefficient >> 32) & 0xFFFFFFFF)


class Char(_Marker):
    tag = 0x25

    def __init__(self, value: str):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<H", ord(self.value))


class Guid(_Marker):
    tag = 0x29

    def __init__(self, value: str):
        self.value = value

    def encode(self) -> bytes:
        import uuid
        return uuid.UUID(self.value).bytes_le


class ExternalReferenceByIndex(_Marker):
    tag = 0x0B

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<i", self.value)


class ExternalReferenceByGuid(_Marker):
    tag = 0x0D

    def __init__(self, value: str):
        self.value = value

    def encode(self) -> bytes:
        import uuid
        return uuid.UUID(self.value).bytes_le


class ExternalReferenceByString(_Marker):
    tag = 0x32

    def __init__(self, value: str | None):
        self.value = value

    def encode(self) -> bytes:
        return _string(self.value)


class Byte(_Marker):
    tag = 0x11

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<B", self.value)


class Enum(_Marker):
    tag = 0x1D

    def __init__(self, value: int):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<q", self.value)


class Float32(_Marker):
    tag = 0x1F

    def __init__(self, value: float):
        self.value = value

    def encode(self) -> bytes:
        return struct.pack("<f", self.value)


PACKED_FORMATS = {
    "System.Boolean": ("?", 1),
    "System.Int32": ("i", 4),
    "System.Int64": ("q", 8),
    "System.Single": ("f", 4),
    "System.Double": ("d", 8),
}


def _header(slot: int, type_name: str | None, reuse: bool) -> bytes:
    if reuse:
        return b"\x30" + struct.pack("<i", slot)
    return b"\x2f" + struct.pack("<i", slot) + _string(type_name)


class Instance(_Marker):
    def __init__(self, type_name: str | None, fields, slot: int, ref_id: int | None = None,
                 reuse: bool = False):
        self.type_name, self.fields, self.slot = type_name, fields, slot
        self.ref_id, self.reuse = ref_id, reuse
        self.tag = 0x03 if ref_id is None else 0x01

    def encode(self) -> bytes:
        ref = b"" if self.ref_id is None else struct.pack("<i", self.ref_id)
        return _header(self.slot, self.type_name, self.reuse) + ref + _body(self.fields)


class Packed(_Marker):
    def __init__(self, type_name: str, values=(), slot: int = 0, ref_id: int | None = None,
                 reuse: bool = False, raw: bytes | None = None, size: int | None = None):
        self.type_name, self.values, self.slot = type_name, list(values), slot
        self.ref_id, self.reuse, self.raw, self.size = ref_id, reuse, raw, size
        self.tag = 0x03 if ref_id is None else 0x01

    def encode(self) -> bytes:
        if self.raw is not None:
            size, raw = self.size, self.raw
            count = len(raw) // size
        else:
            fmt, size = PACKED_FORMATS[self.type_name.split("[", 1)[0]]
            count = len(self.values)
            raw = struct.pack(f"<{count}{fmt}", *self.values)
        ref = b"" if self.ref_id is None else struct.pack("<i", self.ref_id)
        return (_header(self.slot, self.type_name, self.reuse) + ref
                + b"\x08" + struct.pack("<ii", count, size) + raw + b"\x05")


class NullInstance(_Marker):
    def __init__(self, head: int = 0x00, ref: bool = True):
        self.head = head
        self.tag = 0x01 if ref else 0x03

    def encode(self) -> bytes:
        return bytes([self.head])


class Unnamed:
    def __init__(self, *values):
        self.values = values


def _string(value: str | None) -> bytes:
    if value is None:
        return b"\x00"
    raw = value.encode("utf-16-le")
    return b"\x01" + struct.pack("<i", len(raw) // 2) + raw


def _value(tag: int, value) -> bytes:
    if isinstance(value, _Marker):
        return value.encode()
    if tag == 0x17:
        return struct.pack("<i", value)
    if tag == 0x21:
        return struct.pack("<d", value)
    if tag == 0x27:
        return _string(value)
    if tag == 0x2B:
        return b"\x01" if value else b"\x00"
    if tag == 0x2D:
        return b""
    if tag == 0x03:
        return b"\x2e" + _body(value)
    if tag == 0x01:
        slot = 1000 + value.ref_id
        return (b"\x2f" + struct.pack("<i", slot) + _string(value.type_name)
                + struct.pack("<i", value.ref_id) + _body(value.fields))
    if tag == 0x09:
        return struct.pack("<i", value.ref_id)
    raise ValueError(tag)


def _tag(value) -> int:
    if isinstance(value, _Marker):
        return value.tag
    if isinstance(value, Shared):
        return 0x01
    if isinstance(value, Ref):
        return 0x09
    if value is None:
        return 0x2D
    if isinstance(value, bool):
        return 0x2B
    if isinstance(value, int):
        return 0x17
    if isinstance(value, float):
        return 0x21
    if isinstance(value, str):
        return 0x27
    if isinstance(value, (dict, list)):
        return 0x03
    raise TypeError(type(value))


def _body(value) -> bytes:
    out = bytearray()
    if isinstance(value, list):
        out += b"\x06" + struct.pack("<q", len(value))
        for item in value:
            tag = _tag(item)
            out += bytes([tag + 1]) + _value(tag, item)
        out += b"\x07"
    else:
        for key, item in value.items():
            if isinstance(item, Unnamed):
                for each in item.values:
                    tag = _tag(each)
                    out += bytes([tag + 1]) + _value(tag, each)
                continue
            tag = _tag(item)
            out += bytes([tag]) + _string(key) + _value(tag, item)
    return bytes(out + b"\x05")


def encode(root: dict) -> bytes:
    return gzip.compress(b"\x02\x2e" + _body(root))


def write_link_save(path: str) -> None:
    with open(path, "wb") as fh:
        fh.write(encode(link_company()))


DEPOT_REF = 7


def address(street: str, number: int) -> dict:
    return {"streetName": street, "streetNumber": number}


def link_company() -> dict:
    preset = "PRESETdefaultAAAAAAAAAA=="

    def shop(street, number, name, uniforms, locker=True):
        items = [{"$k": "REGISTERaaaaaaaaaaaaaa==" + street[-2:], "$v": {"itemName": "ba:itemname_cashregister"}},
                 {"$k": "CLEANcccccccccccccccccc==" + street[-2:], "$v": {"itemName": "ba:itemname_cleaningstation"}}]
        if locker:
            items.append({"$k": "LOCKERllllllllllllllll==" + street[-2:], "$v": {"itemName": "ba:itemname_uniformlocker"}})
        return {
            "StreetName": street, "StreetNumber": number, "RentedByPlayer": True,
            "BusinessName": name, "businessTypeName": "ba:businesstype_giftshop",
            "itemInstances": items,
            "uniformsBySkill": [{"$k": skill, "$v": preset} for skill in uniforms],
            "scheduleDays": [], "orderHistory": [], "retailPrices": [],
        }

    first = shop("ba:street_secondavenue", 10, "HART. Gifts", ["ba:skill_cleaning"])
    first["scheduleDays"] = [
        {"day": 7, "isOpen": True, "workShifts": [
            {"startingHour": 0, "endingHour": 12, "employeeId": "AAAAemployeeAAAAAAAAAAAA",
             "itemInstanceId": "CLEANcccccccccccccccccc==ue"}]},
        {"day": 1, "isOpen": True, "workShifts": [
            {"startingHour": 8, "endingHour": 20, "employeeId": "AAAAemployeeAAAAAAAAAAAA",
             "itemInstanceId": "REGISTERaaaaaaaaaaaaaa==ue", "type": 1}]},
    ]
    second = shop("ba:street_broadway", 2, "HART. Corner", ["ba:skill_cleaning"])
    second["scheduleDays"] = [{"day": 2, "isOpen": True, "workShifts": [
        {"startingHour": 8, "endingHour": 20, "employeeId": "CCCCemployeeCCCCCCCCCCCC",
         "itemInstanceId": "REGISTERaaaaaaaaaaaaaa==ay", "type": 1}]}]
    bare = shop("ba:street_fifthavenue", 4, "HART. Bare", [], locker=False)
    depot = {"StreetName": "ba:street_pier", "StreetNumber": 9, "RentedByPlayer": True,
             "BusinessName": "HART. Depot", "businessTypeName": "ba:businesstype_warehouse",
             "itemInstances": [], "scheduleDays": [], "orderHistory": [], "retailPrices": []}
    served = {"name": "ba:skill_customerservice", "value": 60.0}
    cleans = {"name": "ba:skill_cleaning", "value": 40.0}
    return {
        "Day": 34, "Hour": 14, "Minute": 0, "Money": 10000.0, "SaveGameName": "Link Co",
        "usedHappinessModifiers": ["ba:happinessmodifier_first_employee"],
        "gameVariables": {"daysPerYear": 60},
        **{key: [] for key in ("financialSummaries", "Loans", "logisticsManagerPlans", "marketEvents",
                               "productMarketEntries", "PlayerDiplomas", "completedPersonalGoals",
                               "playerWeeklyIncomeHistory", "playerNumberOfBusinessesHistory")},
        "BuildingRegistrations": [first, second, bare, depot],
        "EmployeeInstances": [
            {"id": "AAAAemployeeAAAAAAAAAAAA", "characterData": {"name": "Ana Silva", "skills": [served, cleans]},
             "assignedAddress": address("ba:street_secondavenue", 10)},
            {"id": "BBBBemployeeBBBBBBBBBBBB", "characterData": {"name": "Ben Ode", "skills": [served]},
             "assignedAddress": address("ba:street_secondavenue", 10)},
            {"id": "CCCCemployeeCCCCCCCCCCCC", "characterData": {"name": "Cy Moss", "skills": [served]},
             "assignedAddress": address("ba:street_broadway", 2)},
        ],
        "CandidateEmployeeInstances": [
            {"id": "IIIIcandidateIIIIIIIIIII",
             "characterData": {"name": "Ida Nord", "ageInDays": 12410,
                               "skills": [{"name": "ba:skill_customerservice", "value": 88.0},
                                          {"name": "ba:skill_cleaning", "value": 31.0}]},
             "hourlyWage": 26.5, "demands": ["ba:jobdemand_noweekends"], "hired": False, "declined": False,
             "candidateInfo": {"hoursUntilExpiring": 71, "sourceHeadhunterId": "HEADHUNTERaaaaaaaaaaaaaa"}},
            {"id": "OOOOcandidateOOOOOOOOOOO", "name": "Oskar Lind", "ageInDays": 9855,
             "skills": [{"name": "ba:skill_customerservice", "value": 70.0}],
             "hourlyWage": 22.0, "demands": [], "hired": False, "declined": False,
             "candidateInfo": {"hoursUntilExpiring": 5, "fromJobBoard": True}},
            {"id": "VVVVcandidateVVVVVVVVVVV",
             "characterData": {"name": "Vera Holt", "ageInDays": 14600,
                               "skills": [{"name": "ba:skill_securityguard", "value": 60.0}]},
             "hourlyWage": 30.0, "demands": [], "hired": False, "declined": False,
             "candidateInfo": {"hoursUntilExpiring": 150, "sourceAddress": address("ba:street_pier", 5)}},
        ],
        "employeePresets": [{"id": preset, "name": "Default"}],
        "importPartnerships": [
            {"id": "CONTRACTone", "importAddress": address("ba:street_pier", 1),
             "employeeInstanceId": "AGENTaaaa", "nextDeliveryDay": 36, "isActive": True,
             "isRepeatingOrder": True, "isTarget": True,
             "products": [{"itemName": "ba:itemname_paperbag", "amount": 3800,
                           "assignedWarehouse": Ref(DEPOT_REF)}]},
            {"id": "CONTRACTtwo", "importAddress": address("ba:street_pier", 2),
             "nextDeliveryDay": 29, "isActive": False,
             "products": [{"itemName": "ba:itemname_paperbag", "amount": 0,
                           "assignedWarehouse": address("ba:street_pier", 9)}]},
            {"id": "CONTRACTthree", "importAddress": address("ba:street_pier", 3),
             "employeeInstanceId": "AGENTcccc", "nextDeliveryDay": 29, "isActive": False,
             "products": [{"itemName": "ba:itemname_candle", "amount": 500,
                           "assignedWarehouse": Shared(DEPOT_REF, "Address", address("ba:street_pier", 9))}]},
        ],
    }


def link_payload(path: str) -> dict:
    sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
    import ba_dashboard
    from ba_save import Names, load_save
    return ba_dashboard.extract(load_save(path), Names({}), None)


if __name__ == "__main__":
    write_link_save(sys.argv[1])
    if len(sys.argv) > 2:
        with open(sys.argv[2], "w", encoding="utf-8") as fh:
            json.dump(link_payload(sys.argv[1]), fh)
