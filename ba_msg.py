from __future__ import annotations

import decimal
import math
import numbers
import re

NAME_TOKEN = re.compile("\u27e6(ba:[^\u27e7|\\s]+)\\|([^\u27e7]*)\u27e7")


def tok(key, english) -> str:
    if not english:
        return english or ""
    if not isinstance(key, str) or not key.startswith("ba:") or "\u27e7" in english or "|" in key:
        return english
    return f"\u27e6{key}|{english}\u27e7"


def plain(text):
    return NAME_TOKEN.sub(lambda m: m.group(2), text) if isinstance(text, str) else text


MSG_FIELD = re.compile(r"\{(\w+)(?::([^{}]+))?\}")
MSG_FIXED = re.compile(r"(,)?\.(\d)f")


class Msg(str):
    def __new__(cls, text, key=None, p=None):
        self = super().__new__(cls, text)
        self.key = key
        self.p = dict(p or {})
        return self

    def __reduce__(self):
        return (Msg, (str(self), self.key, self.p))

    def wire(self) -> list:
        return [self.key, {k: _wire_value(v) for k, v in self.p.items()}]


def _wire_value(v):
    if isinstance(v, Msg):
        return {"m": [v.key, {k: _wire_value(x) for k, x in v.p.items()}, str(v)]}
    if isinstance(v, (list, tuple)):
        return [_wire_value(x) for x in v]
    if isinstance(v, bool) or v is None or isinstance(v, (int, float)):
        return v
    if isinstance(v, (numbers.Real, decimal.Decimal)):
        return float(v)
    return str(v)


def _js_round(x: float) -> int:
    return int(math.floor(x + 0.5))


def _half_away(v, places: int = 0) -> decimal.Decimal:
    shown = decimal.Decimal(v if isinstance(v, (int, decimal.Decimal)) else repr(float(v)))
    if not shown.is_finite():
        return shown
    return shown.quantize(decimal.Decimal(1).scaleb(-places), decimal.ROUND_HALF_UP)


def _msg_format(v, spec: str | None) -> str:
    if isinstance(v, Msg) or spec is None:
        return str(v)
    if spec == "day":
        return WEEKDAYS[int(v) % 7]
    if spec == ",":
        return format(v, ",")
    if spec == "$":
        return ("-" if v < 0 else "") + "$" + format(_half_away(abs(v)), ",.0f")
    if spec == "$c":
        a, s = abs(v), "-" if v < 0 else ""
        if a >= 1e6:
            places = "0.1" if a >= 1e7 else "0.01"
            return s + "$" + str(decimal.Decimal(a / 1e6).quantize(decimal.Decimal(places), decimal.ROUND_HALF_UP)) + "M"
        if a >= 1e3:
            return s + "$" + str(_js_round(a / 1e3)) + "k"
        return s + "$" + str(_js_round(a))
    fixed = MSG_FIXED.fullmatch(spec)
    if fixed:
        return format(_half_away(v, int(fixed.group(2))), spec)
    raise ValueError(f"msg(): unknown placeholder spec {spec!r}")


def msg(key: str, en, **p) -> Msg:
    if isinstance(en, dict):
        en = en["one"] if p.get("n") == 1 else en["other"]

    def fill(m):
        if m.group(1) not in p:
            raise KeyError(f"msg({key!r}): no param {m.group(1)!r}")
        return _msg_format(p[m.group(1)], m.group(2))

    return Msg(MSG_FIELD.sub(fill, en), key, p)


def _wire_msgs(payload):
    if isinstance(payload, dict):
        wires = {k: v.wire() for k, v in payload.items() if isinstance(v, Msg) and v.key}
        for v in payload.values():
            if isinstance(v, (dict, list)):
                _wire_msgs(v)
        if wires:
            payload.setdefault("i18n", {}).update(wires)
    elif isinstance(payload, list):
        for v in payload:
            if isinstance(v, (dict, list)):
                _wire_msgs(v)
    return payload


WEEKDAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
