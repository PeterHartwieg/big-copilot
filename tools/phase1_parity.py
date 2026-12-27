from __future__ import annotations

import argparse
from concurrent.futures import ProcessPoolExecutor
import copy
import glob
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

import ba_companion
import ba_dashboard
import ba_economy
import ba_facts
import ba_hart
import ba_mods
import ba_msg
import ba_rlo
import ba_rlo_planning
import ba_save
import ba_street_food
from tests import save_fixtures
from tests.es3_fixture import address as es3_address, encode as es3_encode, link_company
from tests.test_building_facts import facts_for, renovation
from tests.test_es3_tags import every_tag
from tests.test_rlo_planning import sample as rlo_sample

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x00000100000001B3
MASK64 = (1 << 64) - 1


def _fnv_bytes(h: int, b: bytes) -> int:
    for byte in b:
        h = ((h ^ byte) * FNV_PRIME) & MASK64
    return h


def _fnv_u32(h: int, n: int) -> int:
    return _fnv_bytes(h, struct.pack("<I", n & 0xFFFFFFFF))


def _fnv_i64(h: int, n: int) -> int:
    return _fnv_bytes(h, struct.pack("<q", n))


def _fnv_f64(h: int, x: float) -> int:
    if math.isnan(x):
        return _fnv_bytes(h, struct.pack("<Q", 0x7FF8000000000000))
    if x == 0.0:
        x = 0.0
    return _fnv_bytes(h, struct.pack("<d", x))


def _fnv_str(h: int, s: str) -> int:
    b = s.encode("utf-8")
    return _fnv_bytes(_fnv_u32(h, len(b)), b)


def py_es3_summary(save: ba_save.Save, raw_gzip_bytes: bytes, full_walk: bool = True) -> dict:
    checksum = None
    stats = None
    if full_walk:
        stats = {
            "objects": 0, "arrays": 0, "properties": 0, "strings": 0, "ints": 0,
            "floats": 0, "bools": 0, "nulls": 0, "refLinks": 0, "packedBytesChunks": 0,
            "maxDepth": 0,
        }

        def walk(h: int, val, depth: int) -> int:
            if val is None:
                stats["nulls"] += 1
                return _fnv_bytes(h, b"\x00")
            if type(val) is bool:
                stats["bools"] += 1
                return _fnv_bytes(h, b"\x01\x01" if val else b"\x01\x00")
            if type(val) is int:
                stats["ints"] += 1
                return _fnv_i64(_fnv_bytes(h, b"\x02"), val)
            if type(val) is float:
                stats["floats"] += 1
                return _fnv_f64(_fnv_bytes(h, b"\x03"), val)
            if type(val) is str:
                stats["strings"] += 1
                return _fnv_str(_fnv_bytes(h, b"\x04"), val)
            if type(val) is bytes:
                stats["packedBytesChunks"] += 1
                return _fnv_bytes(_fnv_u32(_fnv_bytes(h, b"\x06"), len(val)), val)
            if type(val) is list:
                stats["arrays"] += 1
                if depth > stats["maxDepth"]:
                    stats["maxDepth"] = depth
                h = _fnv_u32(_fnv_bytes(h, b"\x07"), len(val))
                for el in val:
                    h = walk(h, el, depth + 1)
                return h
            if type(val) is dict:
                if len(val) == 1 and "$ref" in val:
                    stats["refLinks"] += 1
                    return _fnv_i64(_fnv_bytes(h, b"\x05"), val["$ref"])
                stats["objects"] += 1
                if depth > stats["maxDepth"]:
                    stats["maxDepth"] = depth
                h = _fnv_bytes(h, b"\x08")
                t = val.get("$type")
                if t:
                    h = _fnv_str(_fnv_bytes(h, b"\x01"), t)
                else:
                    h = _fnv_bytes(h, b"\x00")
                rid = val.get("$id")
                if rid is not None:
                    h = _fnv_i64(_fnv_bytes(h, b"\x01"), rid)
                else:
                    h = _fnv_bytes(h, b"\x00")
                keys = sorted(k for k in val if k not in ("$type", "$id", "$items", "$vals"))
                stats["properties"] += len(keys)
                h = _fnv_u32(h, len(keys))
                for k in keys:
                    h = walk(_fnv_str(h, k), val[k], depth + 1)
                if "$items" in val:
                    h = walk(_fnv_bytes(h, b"\x01"), val["$items"], depth + 1)
                else:
                    h = _fnv_bytes(h, b"\x00")
                if "$vals" in val:
                    h = walk(_fnv_bytes(h, b"\x01"), val["$vals"], depth + 1)
                else:
                    h = _fnv_bytes(h, b"\x00")
                return h
            raise TypeError(f"unexpected {type(val)}")

        checksum = f"{walk(FNV_OFFSET, save.root, 1):016x}"

    bregs = save.items(save.root.get("BuildingRegistrations"))
    rented = 0
    addrs = []
    for b in bregs:
        if isinstance(b, dict) and b.get("RentedByPlayer") is True:
            rented += 1
            a = save.address(b.get("Address"))
            if a and isinstance(a[0], str):
                addrs.append([a[0], a[1]])
    addrs.sort(key=lambda x: (x[0], x[1]))
    fin = save.items(save.root.get("financialSummaries"))
    fin_days = [f["dayNumber"] for f in fin if isinstance(f, dict) and type(f.get("dayNumber")) is int]
    root_keys = sorted(k for k in save.root if k not in ("$type", "$id", "$items", "$vals"))

    def opt_round(v):
        return round(v) if type(v) in (int, float) and math.isfinite(v) else None

    out = {
        "build": save.root.get("buildNumberAtLastSave"),
        "characterId": save.root.get("characterId"),
        "day": save.root.get("Day"),
        "decompressedBytes": len(gzip.decompress(raw_gzip_bytes)),
        "derefCheck": {
            "buildingAddressesSample": addrs[:5],
            "buildingCount": len(bregs),
            "financialDayRange": [min(fin_days), max(fin_days)] if fin_days else None,
            "financialSummaryCount": len(fin_days),
            "rentedBuildings": rented,
            "rootKeys": root_keys,
        },
        "moneyRounded": opt_round(save.root.get("Money")),
        "netWorthRounded": opt_round(save.root.get("NetWorth")),
        "refCount": len(save.refs),
        "saveGameName": save.root.get("SaveGameName"),
    }
    if full_walk:
        out["checksum"] = checksum
        out["stats"] = stats
    return out


def norm_json(val):
    if isinstance(val, str):
        return str(val)
    if isinstance(val, dict):
        return {str(k): norm_json(v) for k, v in sorted(val.items(), key=lambda kv: str(kv[0]))}
    if isinstance(val, (list, tuple)):
        return [norm_json(x) for x in val]
    if isinstance(val, set):
        return sorted(norm_json(x) for x in val)
    if type(val) is float:
        if val == 0.0:
            return 0
        if val.is_integer() and abs(val) < 1e15:
            return int(val)
        return val
    return val


def approx_equal(a, b, tol=1e-12):
    if type(a) is bool or type(b) is bool:
        return type(a) is type(b) and a == b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        if a == b:
            return True
        return abs(a - b) <= tol * max(1.0, abs(a), abs(b))
    if type(a) is not type(b):
        return False
    if isinstance(a, dict):
        if a.keys() != b.keys():
            return False
        return all(approx_equal(a[k], b[k], tol) for k in a)
    if isinstance(a, list):
        if len(a) != len(b):
            return False
        return all(approx_equal(x, y, tol) for x, y in zip(a, b))
    return a == b


def first_diff(a, b, path="$"):
    if approx_equal(a, b):
        return None
    if isinstance(a, dict) and isinstance(b, dict):
        ak, bk = set(a.keys()), set(b.keys())
        if ak != bk:
            return f"{path}: keys python={sorted(ak - bk)} rust={sorted(bk - ak)}"
        for k in sorted(ak):
            d = first_diff(a[k], b[k], f"{path}.{k}")
            if d:
                return d
    if isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            return f"{path}: len python={len(a)} rust={len(b)}"
        for i, (x, y) in enumerate(zip(a, b)):
            d = first_diff(x, y, f"{path}[{i}]")
            if d:
                return d
    return f"{path}: python={a!r} rust={b!r}"


class RustBatch:
    def __init__(self, binary: Path):
        self.proc = subprocess.Popen(
            [str(binary), "--phase1-batch"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )

    def call(self, req: dict) -> dict:
        assert self.proc.stdin is not None and self.proc.stdout is not None
        self.proc.stdin.write(json.dumps(req) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            err = self.proc.stderr.read() if self.proc.stderr else ""
            raise RuntimeError(f"ba-cli closed unexpectedly: {err}")
        return json.loads(line)

    def close(self):
        if self.proc.stdin:
            self.proc.stdin.close()
        self.proc.wait(timeout=10)


def encode_msg_val(v):
    if isinstance(v, ba_msg.Msg):
        return {"$t": "msg", "key": v.key, "en": str(v), "p": {k: encode_msg_val(x) for k, x in v.p.items()}}
    if type(v) is bool:
        return {"$t": "bool", "v": v}
    if v is None:
        return {"$t": "null"}
    if type(v) is int:
        return {"$t": "int", "v": v}
    if type(v) is float:
        return {"$t": "float", "v": v}
    if isinstance(v, str):
        return {"$t": "str", "v": v}
    if isinstance(v, (list, tuple)):
        return {"$t": "list", "v": [encode_msg_val(x) for x in v]}
    return {"$t": "str", "v": str(v)}


def json_tree(root: dict) -> dict:
    out = copy.deepcopy(root)
    if isinstance(out.get("modData"), dict):
        out["modData"] = {"$items": [{"$k": k, "$v": v} for k, v in out["modData"].items()]}
    return out


def py_save_from_tree(root: dict, refs: dict | None = None, facts=None, live_source=False) -> ba_save.Save:
    def wrap(v):
        if isinstance(v, list):
            return {"$items": [wrap(x) for x in v]}
        if isinstance(v, dict):
            return {k: ([wrap(x) for x in val] if k in ("$items", "$vals") and isinstance(val, list) else wrap(val)) for k, val in v.items()}
        return v

    wrapped = wrap(json_tree(root))
    save = ba_save.Save(wrapped, {int(k): v for k, v in (refs or {}).items()}, "synthetic.hsg")
    save.facts = facts
    save.live_source = live_source
    return save


def run_synthetic_suite(rust: RustBatch) -> tuple[int, list[str]]:
    checks = 0
    failures: list[str] = []

    def check(name: str, py_ok: bool, py_val, r_resp: dict):
        nonlocal checks
        checks += 1
        if py_ok != r_resp["ok"]:
            failures.append(f"[{name}] status mismatch: python_ok={py_ok} ({py_val!r}) rust={r_resp!r}")
            return
        if py_ok:
            diff = first_diff(norm_json(py_val), norm_json(r_resp["result"]))
            if diff:
                failures.append(f"[{name}] {diff}")

    for key, en in (
        ("ba:itemname_coffee", "Coffee"),
        ("itemname_coffee", "Coffee"),
        ("ba:bad|key", "Coffee"),
        ("ba:ok", "Bad\u27e7"),
        ("ba:ok", ""),
        ("ba:ok", None),
        (None, "Plain"),
    ):
        r = rust.call({"op": "msg_tok", "key": key, "english": en})
        check(f"msg.tok({key!r},{en!r})", True, ba_msg.tok(key, en), r)

    for text in (
        "Plain",
        ba_msg.tok("ba:itemname_coffee", "Coffee") + " and " + ba_msg.tok("ba:itemname_tea", "Tea"),
        "\u27e6bad|x\u27e7 \u27e6ba:has space|y\u27e7 \u27e6ba:ok|z\u27e7",
        "\u27e6ba:unclosed",
    ):
        r = rust.call({"op": "msg_plain", "text": text})
        check(f"msg.plain({text!r})", True, ba_msg.plain(text), r)

    msg_values = (
        0, 7, -7, 1234, -1234, 1234.5, -1234.5, 0.30000000000000004, 1234.5678, -0.04,
        2.675, 999999.999, 1e21, 1e16, 1e15, 1e-4, 1e-5, 12_345_678.9, 1_125_000,
        3_574_000, 751_400, -2500, 0.0, -0.0, 2.25, -2.25, 0.5, -0.5, 2.5, -2.5, 98.4,
    )
    for x in msg_values:
        for tpl in ("{x}", "{x:,}", "{x:,.0f}", "{x:.1f}", "{x:,.2f}", "{x:.3f}", "{x:$}", "{x:$c}"):
            py_m = ba_msg.msg("f.x", tpl, x=x)
            r = rust.call({"op": "msg_format", "key": "f.x", "en": tpl, "p": {"x": encode_msg_val(x)}})
            check(f"msg({tpl},{x!r})", True, {"text": str(py_m), "plain": ba_msg.plain(py_m), "wire": py_m.wire()}, r)

    for d in (-1, 0, 1, 6, 7, 13):
        py_m = ba_msg.msg("f.d", "{d:day}", d=d)
        r = rust.call({"op": "msg_format", "key": "f.d", "en": "{d:day}", "p": {"d": encode_msg_val(d)}})
        check(f"msg.day({d})", True, {"text": str(py_m), "plain": ba_msg.plain(py_m), "wire": py_m.wire()}, r)

    plural = {"one": "{n} machine runs dry", "other": "{n} machines run dry"}
    for n in (0, 1, 3):
        py_m = ba_msg.msg("f.p", plural, n=n)
        r = rust.call({"op": "msg_format", "key": "f.p", "en": plural, "p": {"n": encode_msg_val(n)}})
        check(f"msg.plural({n})", True, {"text": str(py_m), "plain": ba_msg.plain(py_m), "wire": py_m.wire()}, r)

    coffee = ba_msg.tok("ba:itemname_coffee", "Coffee")
    inner_m = ba_msg.msg("f.inner", "{days:.1f} days early", days=3.5)
    outer_m = ba_msg.msg("f.outer", "{item}: runs dry {when}", item=coffee, when=inner_m)
    r = rust.call({
        "op": "msg_format", "key": "f.outer", "en": "{item}: runs dry {when}",
        "p": {
            "item": {"$t": "str", "v": coffee},
            "when": {"$t": "msg", "key": "f.inner", "en": "{days:.1f} days early", "p": {"days": {"$t": "float", "v": 3.5}}},
        },
    })
    check("msg.nested", True, {"text": str(outer_m), "plain": ba_msg.plain(outer_m), "wire": outer_m.wire()}, r)

    for bad_tpl, bad_p in (("Lost {w:$}", {}), ("{w:%}", {"w": {"$t": "int", "v": 1}})):
        r = rust.call({"op": "msg_format", "key": "f.err", "en": bad_tpl, "p": bad_p})
        check(f"msg.err({bad_tpl})", False, None, r)

    py_wired = ba_msg._wire_msgs({
        "alerts": [
            {"text": ba_msg.msg("f.loss", "Lost {w:$} yesterday", w=40.0), "site": "A"},
            {"text": "Plain", "site": "B"},
        ]
    })
    r = rust.call({
        "op": "msg_wire",
        "payload": {
            "alerts": [
                {"text": {"$t": "msg", "key": "f.loss", "en": "Lost {w:$} yesterday", "p": {"w": {"$t": "float", "v": 40.0}}}, "site": "A"},
                {"text": "Plain", "site": "B"},
            ]
        },
    })
    check("msg.wire_msgs", True, py_wired, r)

    loc = {"ba:itemname_beer": "Beer <b>& Co</b>", "ba:empty": "", "menu_options_others_language": "Language"}
    names = ba_save.Names(loc)
    for slug in ("ba:itemname_beer", "ba:empty", "ba:itemname_smartphone1", "ba:jobdemand_fulltime_description",
                 "ba:businesstype_<img src=x onerror=alert(1)>", 'ba:itemname_"><svg/onload=x>', "", None):
        r = rust.call({"op": "names", "fn": "label", "locale": loc, "slug": slug})
        check(f"names.label({slug!r})", True, names.label(slug), r)
    for st in ("ba:street_fifthavenue", "ba:street_twentyfirststreet", "ba:street_oceancrest",
               "ba:street_oldmerchant", "ba:street_easthamptons", "ba:street_<script>alert(1)</script>", "", None):
        r = rust.call({"op": "names", "fn": "street", "locale": loc, "slug": st})
        check(f"names.street({st!r})", True, names.street(st), r)
    for val in (19, 19.0, 19.5, True, False, None, "19<img src=x>", "<b>"):
        r = rust.call({"op": "names", "fn": "house_number", "value": val})
        check(f"names.house_number({val!r})", True, ba_save.house_number(val), r)
    for ltest in (loc, {"menu_options_others_language": "Sprache"}, {}):
        r = rust.call({"op": "names", "fn": "english_text", "locale": ltest})
        check("names.english_text", True, ba_save.english_text(ltest), r)

    root_data = save_fixtures.data_company()
    raw_data = es3_encode(root_data)
    base_facts = facts_for(raw_data, root_data)
    r = rust.call({"op": "facts_validate", "facts": base_facts, "raw_hex": raw_data.hex()})
    check("facts.validate.base", True, {
        "marketingSupported": ba_facts.marketing_supported(base_facts),
        "vehiclePrices": ba_facts.vehicle_prices(base_facts),
        "nativeItemPrices": ba_facts.native_economy(base_facts, "itemPrices"),
        "nativeBanks": ba_facts.native_economy(base_facts, "banks"),
    }, r)

    bad_fact_muts = [
        ("schema", lambda x: x.update(schemaVersion=2)),
        ("schema_bool", lambda x: x.update(schemaVersion=True)),
        ("model", lambda x: x.update(model="other")),
        ("char", lambda x: x.update(character="")),
        ("stamp", lambda x: x.update(stamp="")),
        ("build_bool", lambda x: x.update(build=True)),
        ("build_neg", lambda x: x.update(build=-1)),
        ("sha", lambda x: x.update(saveSha256="Z" * 64)),
        ("b_dup", lambda x: x["buildings"].append(copy.deepcopy(x["buildings"][0]))),
        ("b_ver", lambda x: x["buildings"][0].update(version=-2)),
        ("b_cap", lambda x: x["buildings"][0].update(capacity=-2)),
        ("b_mkt", lambda x: x["buildings"][0]["marketing"].update(strength=-1)),
        ("mt_empty", lambda x: x.update(marketingTypes=[])),
        ("ag_unk", lambda x: x["agencies"][0]["types"].append("Radio")),
        ("wh_fee", lambda x: x.update(wholesalers=[{"street": "s", "number": 1, "fee": -1, "products": ["a"]}])),
        ("wh_bool", lambda x: x.update(wholesalers=[{"street": "s", "number": 1, "fee": True, "products": ["a"]}])),
        ("vp_bad", lambda x: x.update(vehiclePrices={"schemaVersion": 1, "model": ba_facts.VEHICLE_MODEL, "prices": {"a": -1}})),
        ("ec_bad", lambda x: x.update(economy={"schemaVersion": 1, "model": ba_facts.ECONOMY_MODEL, "providers": [{"id": "x", "version": "1", "status": "active", "rules": {}}]})),
        ("lease_owned", lambda x: x["buildings"][0].update(newLease={"version": 1, "status": "ready", "data": {"rentCents": 1, "depositCents": 0, "basis": "owned-no-lease", "depositBasis": "owned-no-lease"}})),
    ]
    for label, mut in bad_fact_muts:
        bad = copy.deepcopy(base_facts)
        mut(bad)
        r = rust.call({"op": "facts_validate", "facts": bad})
        check(f"facts.validate.bad.{label}", False, None, r)

    for v in ("0", "0.012345679", "1E-05", "100", "1e12", "-1", "1_000", "1e99", "", 1.25, True):
        try:
            pv = ba_facts.catalogue_amount(v)
            pok = True
        except ValueError:
            pv, pok = None, False
        r = rust.call({"op": "facts_catalogue_amount", "value": v})
        check(f"facts.catalogue_amount({v!r})", pok, pv, r)

    for ver in (3, 4, 5):
        ren = renovation(ver, layout=2)
        r = rust.call({"op": "facts_alcware", "value": ren})
        check(f"facts.alcware.v{ver}", True, [list(x) for x in ba_facts._alcware(ren)], r)
    for bad_ren in ("RCR9:abc", "RCR5:not-base64", "garbage", ""):
        r = rust.call({"op": "facts_alcware", "value": bad_ren})
        check(f"facts.alcware.bad({bad_ren!r})", False, None, r)

    base_b = {
        save_fixtures.GIFTS: {"t": "retail", "z": "A", "v": 0, "m": 75},
        ("other", 1): {"t": "retail", "z": "C", "v": 2, "m": 225},
    }
    base_b_json = [[[k[0], k[1]], v] for k, v in base_b.items()]
    for label, root_in, f_in in (
        ("alcware_v5", {"modData": {"RetailCapacityUpgrades.renovations.v2": renovation(5, layout=2)}}, None),
        ("alcware_future", {"modData": {"RetailCapacityUpgrades.renovations.v2": renovation(5, size="FUTURE")}}, None),
        ("alcware_bad", {"modData": {"RetailCapacityUpgrades.renovations.v2": "RCR9:bad"}}, None),
        ("live_facts", {}, base_facts),
        ("zero_cap", {}, {**base_facts, "buildings": [{**base_facts["buildings"][0], "capacity": 0}]}),
    ):
        py_s = py_save_from_tree(root_in, facts=f_in)
        py_res = {f"{k[0]}#{k[1]}": v for k, v in ba_facts.resolve(py_s, base_b).items()}
        r = rust.call({"op": "facts_resolve", "root": json_tree(root_in), "facts": f_in, "baseline": base_b_json})
        check(f"facts.resolve.{label}", True, py_res, r)

    def comp_cap():
        return {
            "schemaVersion": 1, "provider": "fixture", "modVersion": "1",
            "captured": {"character": "fixture-player", "day": 12, "hour": 8, "minute": 30},
            "modules": {
                "first": {"version": 1, "status": "ready", "data": {"value": 4}},
                "second": {"version": 1, "status": "ready", "data": {"value": 5}},
            },
        }

    def py_comp_read(save):
        def val(data):
            if not isinstance(data, dict):
                raise ValueError("Expected an object")
            return {"value": ba_companion.integer(data.get("value"))}
        return ba_companion.read(
            save, provider="fixture", key="fixture:report", marker="fixture:live",
            validators={n: val for n in ("first", "second", "optional")},
            required=("first", "second"), evidence=("fixture:",),
        )

    def comp_case(label, raw_override=None, report=None, live_marker=False, live_source=False, root_over=None):
        root = {
            "characterId": "fixture-player", "Day": 12, "Hour": 8, "Minute": 30.75,
            "modData": {},
            **(root_over or {}),
        }
        raw = raw_override if raw_override is not None else json.dumps(comp_cap() if report is None else report)
        root["modData"]["fixture:report"] = raw
        if live_marker:
            root["modData"]["fixture:live"] = json.dumps({
                "status": "fresh", "sha256": hashlib.sha256(raw.encode()).hexdigest(),
            })
        py_s = py_save_from_tree(root, live_source=live_source)
        r = rust.call({"op": "companion_fixture", "root": json_tree(root), "live_source": live_source})
        check(f"companion.{label}", True, py_comp_read(py_s), r)

    comp_case("ready_save")
    comp_case("ready_live", live_marker=True)
    comp_case("live_no_marker", live_source=True)
    comp_case("bool_day", root_over={"Day": True})
    comp_case("bad_minute", root_over={"Minute": 60})
    comp_case("dup_keys", raw_override='{"schemaVersion":1,"schemaVersion":1}')
    comp_case("nan", raw_override='{"x":NaN}')
    comp_case("deep_brackets", raw_override="[" * 1100 + "]" * 1100)
    bad_scalar = comp_cap()
    bad_scalar["modules"]["first"]["data"]["value"] = True
    comp_case("bool_scalar", report=bad_scalar)
    bad_float = comp_cap()
    bad_float["modules"]["first"]["data"]["value"] = 1.25
    comp_case("float_scalar", report=bad_float)
    deep_cap = comp_cap()
    cur = deep_cap["modules"]["first"]["data"]
    for _ in range(20):
        cur["d"] = {}
        cur = cur["d"]
    comp_case("too_deep", report=deep_cap)

    hart_dir = ROOT / "contracts" / "hart"
    for name in ("ready", "inactive", "blocked", "partial", "missing-building", "refused"):
        p = hart_dir / f"{name}.json"
        if not p.exists():
            continue
        block = json.loads(p.read_text(encoding="utf-8"))
        raw = json.dumps(block, ensure_ascii=False)
        for marker in (False, True):
            root = {
                "characterId": "synthetic-companion", "Day": 9, "Hour": 12, "Minute": 17.75,
                "modData": {ba_hart.KEY: raw},
            }
            if marker:
                root["modData"][ba_hart.MARKER] = json.dumps({
                    "status": "fresh", "sha256": hashlib.sha256(raw.encode()).hexdigest(),
                })
            py_s = py_save_from_tree(root)
            r = rust.call({"op": "hart", "root": json_tree(root)})
            check(f"hart.{name}.m{int(marker)}", True, {"read": ba_hart.read(py_s), "metadata": ba_hart.metadata(py_s)}, r)

    legacy_hart = {"modData": {"hardmodepatch:factory_diplomas_held": "x"}}
    py_s = py_save_from_tree(legacy_hart)
    r = rust.call({"op": "hart", "root": json_tree(legacy_hart)})
    check("hart.legacy", True, {"read": ba_hart.read(py_s), "metadata": ba_hart.metadata(py_s)}, r)

    for mname, shape in ba_rlo_planning.SHAPES.items():
        val = rlo_sample(shape)
        val["futureExtra"] = {"v": 2}
        r = rust.call({"op": "rlo_planning_validate", "name": mname, "data": val})
        check(f"rlo_plan.{mname}.ok", True, ba_rlo_planning.VALIDATORS[mname](val), r)
        for field in list(shape.keys())[:3]:
            missing = copy.deepcopy(val)
            del missing[field]
            r = rust.call({"op": "rlo_planning_validate", "name": mname, "data": missing})
            check(f"rlo_plan.{mname}.missing.{field}", False, None, r)

    for dec_val in ("0", "-0", "0.000125", "9007199254740991", "9007199254740992", "9007199254740991.1",
                    "1e9999", "1e-9999", "-1", "1" * 65, "NaN", "Infinity", 1.2):
        pv = rlo_sample(ba_rlo_planning.SHAPES["prices"])
        row = rlo_sample(ba_rlo_planning.SHAPES["prices"]["items"][1])
        row["ownAmount"] = dec_val
        pv["items"] = [row]
        try:
            py_out = ba_rlo_planning.VALIDATORS["prices"](pv)
            pok = True
        except ValueError:
            py_out, pok = None, False
        r = rust.call({"op": "rlo_planning_validate", "name": "prices", "data": pv})
        check(f"rlo_plan.decimal({dec_val!r})", pok, py_out, r)

    rlo_dir = ROOT / "contracts" / "rlo"
    for name in ("ready", "partial"):
        block = json.loads((rlo_dir / f"{name}.json").read_text(encoding="utf-8"))
        raw = json.dumps(block, ensure_ascii=False)
        root = {
            "characterId": "fixture-player", "Day": 12, "Hour": 8, "Minute": 30,
            "modData": {ba_rlo.KEY: raw},
        }
        py_s = py_save_from_tree(root)
        r = rust.call({"op": "rlo", "root": json_tree(root)})
        check(f"rlo.{name}", True, {"read": ba_rlo.read(py_s), "metadata": ba_rlo.metadata(py_s)}, r)

    vectors = json.loads((rlo_dir / "planning-vectors.json").read_text(encoding="utf-8"))
    for idx, row in enumerate(vectors["cityAdjust"]):
        rep = {"rlo": {"status": "ready", "source": "save", "modules": {
            "prices": {"status": "ready", "data": {
                "costFactorThousandths": row["factor"],
                "adjustmentQuiet": vectors["adjustmentQuiet"],
            }}
        }}}
        py_s = py_save_from_tree({"Day": 12})
        py_s._mod_economy = {"reports": rep, "indexes": {}}
        py_val = ba_economy.city_amount(py_s, float(row["amount"]))
        r = rust.call({"op": "economy", "fn": "city_amount", "root": {"Day": 12}, "reports": rep, "amount": float(row["amount"]), "revenue": False})
        check(f"economy.cityAdjust[{idx}]", True, py_val, r)

    for idx, row in enumerate(vectors["promotions"]):
        current = {
            "address": {"street": "ba:street_synthetic", "number": 1}, "status": "ready",
            "issuePercent": row["issue"], "ambientPercent": row["ambient"],
            "interiorPercent": row["interior"], "baseMultiplier": row["baseMultiplier"],
        }
        values = {"terms": vectors["promotionTerms"]}
        r = rust.call({"op": "economy", "fn": "promotion_vector", "current": current, "values": values, "own": row["own"]})
        check(f"economy.promotions[{idx}]", True, row["expected"], r)

    for hourly_in, factor in ((10.01, 1137), (15.5, 1000), (20.125, 999), (0.0, 1137), (1e100, 1137)):
        rep = {"rlo": {"status": "ready", "source": "save", "modules": {
            "company": {"status": "ready", "data": {"newHireWageFactorThousandths": factor}},
        }}}
        py_s = py_save_from_tree({"Day": 12})
        py_s._mod_economy = {"reports": rep, "indexes": {}}
        py_val = list(ba_economy.candidate_hourly(py_s, hourly_in))
        r = rust.call({"op": "economy", "fn": "candidate_hourly", "root": {"Day": 12}, "reports": rep, "native_hourly": hourly_in})
        check(f"economy.cand({hourly_in},{factor})", True, py_val, r)

    for status, level, factor in (
        ("ready", 1000, 1000), ("ready", 1000, 1001), ("ready", 1000, 1137),
        ("ready", 1137, 1000), ("disabled", 1000, 1000), ("failed", 1000, 1000),
    ):
        rep = {"rlo": {"status": "ready", "source": "save", "modules": {
            "employment": {"status": "disabled", "data": None},
            "prices": {"status": status, "data": {"levelThousandths": level, "costFactorThousandths": factor, "adjustmentQuiet": 2} if status == "ready" else None},
        }}}
        py_s = py_save_from_tree({"Day": 12})
        py_s._mod_economy = {"reports": rep, "indexes": {}}
        r = rust.call({"op": "economy", "fn": "hourly", "root": {"Day": 12}, "reports": rep, "employee_id": "e1", "native_hourly": 20.0})
        check(f"economy.hourly.{status}.{level}.{factor}", True, list(ba_economy.hourly(py_s, "e1", 20.0)), r)

    stf_rep = {"rlo": {"status": "ready", "source": "save", "modules": {
        "ownership": {"status": "ready", "data": {"targets": [{"address": {"street": "ba:street_synthetic", "number": 1}, "operations": {"schedule": {"decision": "conditional", "reasons": ["manager-controls-scheduling"]}}}]}},
        "requirements": {"status": "ready", "data": {"lateOpeningHours": {"before": 6, "after": 22, "permitKind": 3}}},
        "company": {"status": "ready", "data": {"partStates": {"licences": "ready"}, "sites": [{"address": {"street": "ba:street_synthetic", "number": 1}, "licences": []}]}},
        "closures": {"status": "ready", "data": {"rows": []}},
        "outsideStatements": {"status": "ready", "data": {
            "rows": [
                {"address": {"street": "ba:street_synthetic", "number": 1}, "scope": "place", "basis": "paid", "cents": 1200, "category": "utilities.power"},
                {"address": None, "scope": "company", "basis": "paid", "cents": -100, "category": "tax.rebate"},
            ],
            "coverage": "partial", "knownOmittedCategories": ["other"],
            "recurringDeductionLabels": [{"label": "Owner bill", "kind": "recurring"}, {"label": "Shared", "kind": "recurring"}],
            "unclassifiedDeductionLabels": ["Mixed", "Shared"],
        }},
        "prices": {"status": "ready", "data": {"items": [{"itemId": "product", "defaultMarketAmount": "2.125", "effectiveAmount": "0.000125"}]}},
    }}}
    py_es = py_save_from_tree({"Day": 12})
    py_es._mod_economy = {"reports": stf_rep, "indexes": {}}
    r = rust.call({"op": "economy", "fn": "staffing_issues", "root": {"Day": 12}, "reports": stf_rep, "street": "ba:street_synthetic", "number": 1, "opening": [[[5, 10]]]})
    check("economy.staffing_issues", True, ba_economy.staffing_issues(py_es, ("ba:street_synthetic", 1), [[(5, 10)]]), r)
    for lbl in ("Owner bill", "Shared", "Mixed", "Unknown"):
        r = rust.call({"op": "economy", "fn": "deduction", "root": {"Day": 12}, "reports": stf_rep, "label": lbl})
        check(f"economy.deduction.{lbl}", True, ba_economy.deduction(py_es, lbl), r)
    r = rust.call({"op": "economy", "fn": "outside", "root": {"Day": 12}, "reports": stf_rep, "street": "ba:street_synthetic", "number": 1})
    check("economy.outside.place", True, ba_economy.outside(py_es, ("ba:street_synthetic", 1)), r)
    r = rust.call({"op": "economy", "fn": "outside", "root": {"Day": 12}, "reports": stf_rep})
    check("economy.outside.all", True, ba_economy.outside(py_es), r)
    r = rust.call({"op": "economy", "fn": "price_unavailable", "root": {"Day": 12}, "reports": stf_rep, "identifiers": ["product", "unlisted"]})
    check("economy.price_unavailable", True, ba_economy.price_unavailable(py_es, ["product", "unlisted"]), r)
    t_rules = {"products": {"product": {"p": 1, "w": 1}, "unlisted": {"p": 3}}}
    t_prices = {"items": {"product": {"p": 1}}}
    r = rust.call({"op": "economy", "fn": "tables", "root": {"Day": 12}, "reports": stf_rep, "rules": t_rules, "prices": t_prices})
    check("economy.tables", True, list(ba_economy.tables(py_es, t_rules, t_prices)), r)
    r = rust.call({"op": "economy", "fn": "planner", "root": {"Day": 12}, "reports": stf_rep})
    check("economy.planner", True, ba_economy.planner(py_es), r)

    sf_state = {
        "schemaVersion": 2, "writtenByModVersion": "0.10.0",
        "vehicles": [{
            "vehicleId": "cart", "crew": ["crew"],
            "schedule": {
                "stops": [{"day": 1, "spotKey": "lunch", "x": 1, "z": 2, "openAt": 660, "closeAt": 840}],
                "closed": [1],
                "crewShifts": [{"employeeId": "crew", "day": 1, "start": 9, "end": 16}],
            },
        }],
        "dailySales": [{
            "day": 4, "revenueCents": 100000, "costCents": 20000,
            "licenceCents": 1000, "eventPlacesCents": -500, "deliveryFeesCents": 200,
            "inSummary": True, "summaryCents": 75300,
            "byVehicle": [{"vehicleId": "cart", "wagesCents": 12000, "parkingCents": 3000, "commissaryRentCents": 4000}],
        }],
        "commissary": {"spaces": [{"vehicleId": "cart", "commissaryId": "hells-kitchen"}]},
    }
    sf_root = save_fixtures.data_company(day=5)
    sf_root["modData"] = {
        ba_street_food.KEY: json.dumps(sf_state),
        ba_street_food.SNAPSHOT_KEY: json.dumps({"status": "fresh", "gameSpeed": 2, "routeRevisions": {"cart": "rev"}}),
    }
    sf_root["VehicleInstances"].append({"id": "cart", "vehicleTypeName": "foodtrucks:vehicletype_foodcart"})
    sf_root["EmployeeInstances"].append({"id": "crew", "assignedAddress": None, "characterData": {"name": "Cart Crew", "skills": []}})
    comm_addr = (ba_street_food.PARKING_STREET, ba_street_food.address_number("test"))
    sf_root["logisticsManagerPlans"] = [
        {"targetAddress": es3_address(*save_fixtures.HUB), "destinations": [{"deliveryTargetAddress": es3_address(*comm_addr)}]},
        {"targetAddress": es3_address("test-street", 2), "destinations": [{"deliveryTargetAddress": es3_address(*save_fixtures.HUB)}]},
    ]
    py_sf = py_save_from_tree(sf_root)
    r = rust.call({"op": "street_food", "fn": "read_meta", "root": json_tree(sf_root)})
    py_sfr = ba_street_food.read(py_sf)
    py_sfr_norm = {**py_sfr, "crew": sorted(py_sfr["crew"]), "commissaries": {str(k): v for k, v in py_sfr["commissaries"].items()}}
    check("street_food.read_meta", True, {"read": py_sfr_norm, "metadata": ba_street_food.metadata(py_sf)}, r)

    for ident in ("hells-kitchen", "test", "industry-city", "café-🚀"):
        r = rust.call({"op": "street_food", "fn": "address_number", "identity": ident})
        check(f"street_food.addr_num({ident})", True, ba_street_food.address_number(ident), r)

    summary_in = {"dayNumber": 4, "totalUnassignedStaffWages": -120.0, "parkingFees": -30.0}
    r = rust.call({"op": "street_food", "fn": "statement", "root": json_tree(sf_root), "summary": summary_in})
    check("street_food.statement", True, ba_street_food.statement(py_sf, summary_in), r)

    r = rust.call({"op": "street_food", "fn": "protected_sites", "root": json_tree(sf_root)})
    check("street_food.protected", True, sorted([list(x) for x in ba_street_food.protected_sites(py_sf)]), r)

    for eid, assigned in (("crew", False), ("crew", True), ("free", False)):
        r = rust.call({"op": "street_food", "fn": "reserved", "root": json_tree(sf_root), "employee_id": eid, "has_assigned_address": assigned})
        emp = {"id": eid, "assignedAddress": es3_address(*save_fixtures.HUB) if assigned else None}
        check(f"street_food.reserved.{eid}.{int(assigned)}", True, ba_street_food.reserved(py_sf, emp), r)

    businesses = [{"key": f"{k[0]}#{k[1]}"} for k in [save_fixtures.HUB, ("test-street", 2), ("other", 4)]]
    fact = {"st": "surplus", "setTo": 0, "imp": True, "use": 0, "need": 0, "dem": {"setTo": 0}}
    sup_in = {
        "facts": {str(i): {"food": copy.deepcopy(fact)} for i in range(3)},
        "imports": [{"s": 0}, {"s": 2}], "importsDem": [], "idle": [{"s": 0}, {"s": 2}],
        "factories": {"sites": [{"s": 1}, {"s": 2}]},
    }
    py_sup = copy.deepcopy(sup_in)
    ba_street_food.restrict_supply(py_sf, businesses, py_sup)
    r = rust.call({"op": "street_food", "fn": "restrict_supply", "root": json_tree(sf_root), "businesses": businesses, "supply": sup_in})
    check("street_food.restrict_supply", True, py_sup, r)

    r = rust.call({
        "op": "street_food", "fn": "planner", "root": json_tree(sf_root),
        "buildings_path": str(ROOT / "ba_buildings.json"),
        "rules_path": str(ROOT / "ba_street_food_rules.json"),
        "stops_path": str(ROOT / "ba_street_food_stops.json"),
        "locale": save_fixtures.data_names(),
    })
    py_sf_plan = ba_street_food.planner(
        py_sf, ba_save.Names(save_fixtures.data_names()),
        ba_dashboard.load_buildings(py_sf), ba_dashboard._open_hours,
    )
    check("street_food.planner", True, py_sf_plan, r)

    default_cal = "ACS5|15|1|1|1|0|1|1|1|1|1|1|1|1"
    for cal_str in (
        default_cal, "ACS1|7|0|1|20|2.5", "ACS5| 15 |1|1|+1|0|1|1|1|1|2|1|1|0",
        "ACS6|15|1|1|1|0", "ACS5|1_5|1|1|1|0|1|1|1|1|1|1|1|1",
        "ACS5|\u00a015|1|1|1|0|1|1|1|1|1|1|1|1", "ACS5|15|1|1|1|0_5|1|1|1|1|1|1|1|1",
        "ACS5|15|1|1|1|nan|1|1|1|1|1|1|1|1", "ACS5|15|1|1|1|4|1|1|1|1|1|1|1|1",
    ):
        c = ba_mods.calendar(cal_str)
        py_res = {"calendar": c}
        if c:
            py_res.update(
                phase=ba_mods.phase(c, 19),
                season=ba_mods.season_of(c, 19),
                dayOfSeason=ba_mods.day_of_season(c, 19),
                factor=ba_mods.factor("ba:itemname_icecream", c, 19),
                salesRatio=ba_mods.sales_ratio(0.35, "ba:itemname_icecream", c, 19),
            )
        r = rust.call({"op": "mods", "fn": "calendar", "value": cal_str, "day": 19, "item": "ba:itemname_icecream", "base": 0.35})
        check(f"mods.calendar({cal_str[:16]})", True, py_res, r)

    for slug in ("oc:jobdemand_technology_internet_t1", "OC:JOBDEMAND_TECHNOLOGY_SOFTWARE_T3", "oc:jobdemand_technology_internet_t4", "other"):
        r = rust.call({"op": "mods", "fn": "ee_technology", "slug": slug})
        py_t = ba_mods.ee_technology(slug)
        check(f"mods.ee_tech({slug})", True, list(py_t) if py_t else None, r)

    ee_state = {
        "LastSettlementDay": 39,
        "Locations": [{"AddressKey": "ba:street_fifthavenue#1", "InternetPlan": "Fiber", "ConnectivityForcedClosed": False}],
        "SoftwareContracts": [
            {"AddressKey": "ba:street_fifthavenue#1", "ProviderId": "Multisoft", "ActivePlanId": "Enterprise"},
            {"AddressKey": "ba:street_fifthavenue#1", "ProviderId": "Lexi", "ActivePlanId": "Counsel"},
            {"AddressKey": "ba:street_fifthavenue#1", "ProviderId": "CloudHarbor", "ActivePlanId": "resilient"},
        ],
    }
    ee_root = {"Day": 40, "modData": {ba_mods.ECONOMY_KEY: json.dumps(ee_state)}}
    py_ee = py_save_from_tree(ee_root)
    r = rust.call({
        "op": "mods", "fn": "ee_office", "root": json_tree(ee_root),
        "street": "ba:street_fifthavenue", "number": 1, "business_type": "ba:businesstype_lawfirm", "capacity": 50,
    })
    check("mods.ee_office", True, {
        "office": ba_mods.ee_office(py_ee, ("ba:street_fifthavenue", 1), "ba:businesstype_lawfirm"),
        "capacity": ba_mods.ee_office_capacity(py_ee, ("ba:street_fifthavenue", 1), "ba:businesstype_lawfirm", 50),
    }, r)

    for settled in (37, 38, 39, 40, 41):
        mroot = {"Day": 40, "rivalStates": [{}] * 20, "modData": {ba_mods.ECONOMY_KEY: json.dumps({"LastSettlementDay": settled})}}
        py_m = py_save_from_tree(mroot)
        r = rust.call({"op": "mods", "fn": "detect_caps", "root": json_tree(mroot)})
        check(f"mods.detect.ee{settled}", True, {"detect": ba_mods.detect(py_m), "capabilities": ba_mods.capabilities(py_m)}, r)

    for rule in ("equipmentUtilities", "officeIt", "factoryDiplomas", "operatingCosts"):
        pid = "real-life-overhaul" if rule == "operatingCosts" else "hard-mode-patch"
        mf = {
            "economy": {"schemaVersion": 1, "model": ba_mods.ECONOMY_MODEL, "providers": [
                {"id": pid, "version": "1.0", "status": "observed", "rules": {rule: True}}
            ]},
            "marketingTypes": [{"id": i, "name": n} for i, n in enumerate(ba_facts.CAMPAIGNS)],
        }
        py_m = py_save_from_tree({"Day": 40}, facts=mf)
        r = rust.call({"op": "mods", "fn": "detect_caps", "root": {"Day": 40}, "facts": mf})
        check(f"mods.caps.{rule}", True, {"detect": ba_mods.detect(py_m), "capabilities": ba_mods.capabilities(py_m)}, r)

    for owned in (False, True):
        for reb in (False, True):
            row = {"t": "retail", "h": "midtown"}
            inp = {"rent": {"rebalance": reb, "factor": 0.3}}
            r = rust.call({"op": "mods", "fn": "ee_rent", "vanilla": 100.0, "row": row, "inputs": inp, "owned": owned})
            check(f"mods.ee_rent.{int(owned)}.{int(reb)}", True, ba_mods.ee_rent(100.0, row, inp, owned), r)

    vp_root = {"Day": 10}
    py_vp = py_save_from_tree(vp_root)
    r = rust.call({"op": "mods", "fn": "vehicle_prices", "root": vp_root, "baseline": {"motor": 10000}, "non_motor": ["scooter", "handtruck"]})
    check("mods.vehicle_prices", True, list(ba_mods.vehicle_prices(py_vp, {"motor": 10000}, ["scooter", "handtruck"])), r)

    return checks, failures


def _worker_save_chunk(args_tuple):
    binary_str, items, locale_path = args_tuple
    rust = RustBatch(Path(binary_str))
    try:
        return run_save_file_parity(rust, items, locale_path)
    finally:
        rust.close()


def run_save_file_parity(rust: RustBatch, items: list[tuple[Path, bool]], locale_path: str | None) -> tuple[int, int, list[str], float, float]:
    baseline = ba_dashboard.load_buildings()
    names = ba_save.Names(ba_save.load_locale(locale_path) if locale_path else {})
    failures: list[str] = []
    py_time = 0.0
    rust_time = 0.0
    checked = 0
    full_checked = 0

    def vanilla_rent(row):
        m = row.get("m")
        x = row.get("x") or 0.0
        t = row.get("t") or ""
        if not m or m <= 0 or t == "residential":
            return None
        return m * (1.0 + x / 100.0)

    for path, full_walk in items:
        checked += 1
        if full_walk:
            full_checked += 1
        t0 = time.perf_counter()
        raw = path.read_bytes()
        try:
            raw_gz, _ = ba_facts.unpack(raw)
            py_s = ba_save.load_save(str(path))
            py_detect = ba_mods.detect(py_s)
            py_caps = ba_mods.capabilities(py_s)
            py_rlo = ba_rlo.read(py_s)
            py_hart = ba_hart.read(py_s)
            py_econ_plan = ba_economy.planner(py_s)
            py_sf = ba_street_food.read(py_s)
            py_sf_norm = None
            if py_sf is not None:
                py_sf_norm = {
                    **py_sf,
                    "crew": sorted(py_sf["crew"]),
                    "commissaries": {str(k): v for k, v in py_sf["commissaries"].items()},
                }
            py_sf_prot = sorted([list(x) for x in ba_street_food.protected_sites(py_s)])
            py_resolved = ba_facts.resolve(py_s, baseline)
            py_diffs = {f"{k[0]}#{k[1]}": v for k, v in py_resolved.items() if baseline.get(k) != v}
            py_sf_plan = ba_street_food.planner(py_s, names, py_resolved, ba_dashboard._open_hours)
            addr_labels = []
            for reg in py_s.items(py_s.root.get("BuildingRegistrations")):
                if isinstance(reg, dict):
                    a = py_s.address(reg.get("Address"))
                    if a:
                        addr_labels.append([names.addr(a), names.label(reg.get("businessTypeName"))])
            addr_labels.sort()
            py_out = {
                "summary": py_es3_summary(py_s, raw_gz, full_walk=full_walk),
                "detect": py_detect,
                "capabilities": py_caps,
                "rlo": py_rlo,
                "hart": py_hart,
                "economyPlanner": py_econ_plan,
                "streetFood": py_sf_norm,
                "streetFoodProtected": py_sf_prot,
                "resolvedBuildingCount": len(py_resolved),
                "resolvedBuildingDiffs": py_diffs,
                "streetFoodPlanner": py_sf_plan,
                "namesSample": addr_labels[:15],
            }
            if "economyExpansion" in py_detect:
                py_out["eeInputs"] = ba_mods.ee_inputs(py_s, py_resolved, vanilla_rent)
            py_ok = True
        except Exception as exc:
            py_ok = False
            py_out = str(exc)
        py_time += time.perf_counter() - t0

        t1 = time.perf_counter()
        req = {
            "op": "save_file",
            "path": str(path),
            "buildings_path": str(ROOT / "ba_buildings.json"),
            "sf_rules_path": str(ROOT / "ba_street_food_rules.json"),
            "sf_stops_path": str(ROOT / "ba_street_food_stops.json"),
        }
        if locale_path:
            req["locale_path"] = locale_path
        r_resp = rust.call(req)
        rust_time += time.perf_counter() - t1

        if py_ok != r_resp["ok"]:
            failures.append(f"[save:{path.name}] status mismatch: py_ok={py_ok} ({py_out!r}) rust={r_resp!r}")
            continue
        if py_ok:
            r_res = r_resp["result"]
            r_res["summary"].pop("externalRefs", None)
            r_res["summary"].pop("typeSlotCount", None)
            if not full_walk:
                r_res["summary"].pop("checksum", None)
                r_res["summary"].pop("stats", None)
            diff = first_diff(norm_json(py_out), norm_json(r_res))
            if diff:
                failures.append(f"[save:{path.name}] {diff}")

    return checked, full_checked, failures, py_time, rust_time


def run_synthetic_save_files(rust: RustBatch) -> tuple[int, list[str]]:
    with tempfile.TemporaryDirectory() as tmp:
        td = Path(tmp)
        paths: list[tuple[Path, bool]] = []
        for name, root in (
            ("every_tag.hsg", every_tag()),
            ("link_company.hsg", link_company()),
            ("data_company.hsg", save_fixtures.data_company()),
        ):
            p = td / name
            p.write_bytes(es3_encode(root))
            paths.append((p, True))
        dc = save_fixtures.data_company()
        raw = es3_encode(dc)
        p_bc = td / "portable.bcsave"
        p_bc.write_bytes(ba_facts.pack(raw, facts_for(raw, dc)))
        paths.append((p_bc, True))
        p_pad = td / "nul_padded.hsg"
        p_pad.write_bytes(raw + b"\x00" * 8)
        paths.append((p_pad, True))
        p_bad = td / "trailing_garbage.hsg"
        p_bad.write_bytes(raw + b"garbage")
        paths.append((p_bad, True))
        p_trunc = td / "truncated.hsg"
        p_trunc.write_bytes(raw[:-5])
        paths.append((p_trunc, True))
        checked, _, failures, _, _ = run_save_file_parity(rust, paths, None)
        return checked, failures


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True)
    parser.add_argument("--saves-root", default=None)
    parser.add_argument("--locale", default=None)
    parser.add_argument("--workers", type=int, default=min(6, os.cpu_count() or 1))
    parser.add_argument("--checksum-sample", type=int, default=20)
    args = parser.parse_args()

    rust = RustBatch(Path(args.binary))
    try:
        syn_count, syn_fail = run_synthetic_suite(rust)
        sf_count, sf_fail = run_synthetic_save_files(rust)
    finally:
        rust.close()

    real_count, full_count, real_fail, py_s, rs_s = 0, 0, [], 0.0, 0.0
    if args.saves_root:
        paths = sorted(
            (Path(p) for p in glob.glob(os.path.join(args.saves_root, "**", "*.hsg"), recursive=True)),
            key=lambda p: p.stat().st_size,
        )
        n = len(paths)
        if args.checksum_sample <= 0 or args.checksum_sample >= n:
            sample_idx = set(range(n))
        else:
            sample_idx = {round(i * (n - 1) / max(1, args.checksum_sample - 1)) for i in range(args.checksum_sample)}
        work_items = [(p, i in sample_idx) for i, p in enumerate(paths)]
        workers = max(1, min(args.workers, len(work_items)))
        chunks = [work_items[i::workers] for i in range(workers)]
        if workers == 1:
            real_count, full_count, real_fail, py_s, rs_s = _worker_save_chunk((args.binary, work_items, args.locale))
        else:
            with ProcessPoolExecutor(max_workers=workers) as pool:
                for c, fc, fl, ps, rs in pool.map(_worker_save_chunk, [(args.binary, ch, args.locale) for ch in chunks]):
                    real_count += c
                    full_count += fc
                    real_fail.extend(fl)
                    py_s += ps
                    rs_s += rs

    all_fail = syn_fail + sf_fail + real_fail
    print(json.dumps({
        "syntheticChecks": syn_count,
        "syntheticSaveFiles": sf_count,
        "realSaves": real_count,
        "realSavesFullChecksum": full_count,
        "failures": len(all_fail),
        "pythonCpuSeconds": round(py_s, 3),
        "rustCpuSeconds": round(rs_s, 3),
        "speedup": round(py_s / rs_s, 2) if rs_s > 0 else None,
        "sampleFailures": all_fail[:20],
    }, indent=2))
    return 1 if all_fail else 0


if __name__ == "__main__":
    raise SystemExit(main())
