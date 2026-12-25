from __future__ import annotations

import codecs
import gc
import gzip
import io
import json
import os
import re
import struct
import sys
import uuid
import warnings
import zlib
import ba_facts

PROP_TAGS = frozenset(
    {0x01, 0x03, 0x09, 0x0B, 0x0D, 0x0F, 0x11, 0x13, 0x15, 0x17,
     0x19, 0x1B, 0x1D, 0x1F, 0x21, 0x23, 0x25, 0x27, 0x29, 0x2B, 0x2D, 0x32}
)

END_OBJECT = 0x05
BEGIN_ITEMS = 0x06
END_ITEMS = 0x07
PACKED_ITEMS = 0x08

_PACKED = {
    ("System.Boolean", 1): lambda raw: [b != 0 for b in raw],
    ("System.Int32", 4): lambda raw: list(struct.unpack(f"<{len(raw) // 4}i", raw)),
    ("System.Int64", 8): lambda raw: list(struct.unpack(f"<{len(raw) // 8}q", raw)),
    ("System.Single", 4): lambda raw: list(struct.unpack(f"<{len(raw) // 4}f", raw)),
    ("System.Double", 8): lambda raw: list(struct.unpack(f"<{len(raw) // 8}d", raw)),
}


class SaveFormatError(Exception):
    pass


_I32 = struct.Struct("<i").unpack_from
_I64 = struct.Struct("<q").unpack_from
_F32 = struct.Struct("<f").unpack_from
_F64 = struct.Struct("<d").unpack_from
STRING_CACHE_CHARS = 64
MAX_DECOMPRESSED_BYTES = 512 * 1024 * 1024
MAX_DEPTH = 128
_DECOMPRESS_CHUNK = 1024 * 1024


def _decompress(raw, limit):
    if type(limit) is not int or limit < 1:
        raise ValueError("max_decompressed_bytes must be a positive integer")
    chunks, total = [], 0
    try:
        with gzip.GzipFile(fileobj=io.BytesIO(raw)) as stream:
            while True:
                chunk = stream.read(min(_DECOMPRESS_CHUNK, limit - total + 1))
                if not chunk:
                    return b"".join(chunks)
                total += len(chunk)
                if total > limit:
                    raise SaveFormatError(
                        f"Save exceeds the {limit:,}-byte decompressed safety limit. "
                        "Try a smaller save, or use the local reader with a higher "
                        "BA_MAX_SAVE_MIB setting if your computer has enough memory.")
                chunks.append(chunk)
    except (OSError, EOFError, zlib.error) as exc:
        raise SaveFormatError(f"Invalid or truncated gzip save: {exc}") from exc


def _save_limit():
    value = os.environ.get("BA_MAX_SAVE_MIB")
    if value is None:
        return MAX_DECOMPRESSED_BYTES
    try:
        mib = int(value)
        if mib > 0:
            return mib * 1024 * 1024
    except ValueError:
        pass
    raise SaveFormatError("BA_MAX_SAVE_MIB must be a positive whole number of MiB")


class _Reader:
    def __init__(self, data: bytes):
        self.d = data
        self.p = 0
        self.type_slots: dict[int, str] = {}
        self.refs: dict[int, dict] = {}
        self.external_refs = 0
        self._strings: dict[bytes, str] = {}

    def u8(self) -> int:
        v = self.d[self.p]
        self.p += 1
        return v

    def i32(self) -> int:
        v = _I32(self.d, self.p)[0]
        self.p += 4
        return v

    def i64(self) -> int:
        v = _I64(self.d, self.p)[0]
        self.p += 8
        return v

    def f32(self) -> float:
        v = _F32(self.d, self.p)[0]
        self.p += 4
        return v

    def f64(self) -> float:
        v = _F64(self.d, self.p)[0]
        self.p += 8
        return v

    def string(self) -> str | None:
        d = self.d
        p = self.p
        if p >= len(d):
            raise SaveFormatError(self._where("missing string marker"))
        marker = d[p]
        if marker == 0:
            self.p = p + 1
            return None
        if marker != 1:
            self.p = p + 1
            raise SaveFormatError(self._where(f"string marker {marker:#04x}"))
        if p + 5 > len(d):
            raise SaveFormatError(self._where("truncated string length"))
        n = _I32(d, p + 1)[0]
        start = p + 5
        end = start + n * 2
        if n < 0 or end > len(d):
            raise SaveFormatError(self._where(f"string length {n} exceeds stream bounds"))
        self.p = end
        if n > STRING_CACHE_CHARS:
            return codecs.decode(memoryview(d)[start:end], "utf-16-le", "replace")
        raw = d[start:end]
        s = self._strings.get(raw)
        if s is None:
            s = raw.decode("utf-16-le", "replace")
            self._strings[raw] = s
        return s

    def _where(self, msg: str) -> str:
        lo = max(0, self.p - 24)
        window = " ".join(f"{b:02x}" for b in self.d[lo : self.p + 40])
        return f"{msg} at offset {self.p:#x}\n  {window}"

    def value(self, tag: int, depth: int = 0):
        if tag == 0x17:
            return self.i32()
        if tag == 0x01:
            return self.instance(True, depth)
        if tag == 0x27:
            return self.string()
        if tag == 0x1F:
            return self.f32()
        if tag == 0x03:
            return self.instance(False, depth)
        if tag == 0x2B:
            return bool(self.u8())
        if tag == 0x2D:
            return None
        if tag == 0x1D:
            return self.i64()
        if tag == 0x11:
            return self.u8()
        if tag == 0x09:
            return {"$ref": self.i32()}
        if tag == 0x21:
            return self.f64()
        if tag in (0x0F, 0x13, 0x15, 0x19, 0x1B):
            fmt, size = {0x0F: ("<b", 1), 0x13: ("<h", 2), 0x15: ("<H", 2),
                         0x19: ("<I", 4), 0x1B: ("<q", 8)}[tag]
            value = struct.unpack_from(fmt, self.d, self.p)[0]
            self.p += size
            return value
        if tag == 0x23:
            flags, hi, lo, mid = struct.unpack_from("<IIII", self.d, self.p)
            self.p += 16
            value = (lo | mid << 32 | hi << 64) / 10 ** ((flags >> 16) & 0xFF)
            return -value if flags & 0x80000000 else value
        if tag == 0x25:
            value = chr(struct.unpack_from("<H", self.d, self.p)[0])
            self.p += 2
            return value
        if tag == 0x29:
            raw = struct.unpack_from("<16s", self.d, self.p)[0]
            self.p += 16
            return str(uuid.UUID(bytes_le=raw))
        if tag in (0x0B, 0x0D, 0x32):
            if tag == 0x0B:
                self.i32()
            elif tag == 0x0D:
                struct.unpack_from("<16s", self.d, self.p)
                self.p += 16
            else:
                self.string()
            self.external_refs += 1
            return None
        raise SaveFormatError(self._where(f"value tag {tag:#04x}"))

    def instance(self, with_ref_id: bool, depth: int = 0):
        depth += 1
        if depth > MAX_DEPTH:
            raise SaveFormatError(self._where(f"nesting deeper than {MAX_DEPTH}"))
        head = self.d[self.p]
        self.p += 1
        type_name = None
        if head in (0x00, 0x2D):
            return None
        if head == 0x2F:
            slot = self.i32()
            type_name = self.string()
            self.type_slots[slot] = type_name
        elif head == 0x30:
            slot = self.i32()
            type_name = self.type_slots.get(slot)
        elif head == 0x2E:
            with_ref_id = False
        else:
            raise SaveFormatError(self._where(f"instance header {head:#04x}"))

        ref_id = self.i32() if with_ref_id else None
        obj = self.body(type_name, ref_id, depth)
        if ref_id is not None:
            self.refs[ref_id] = obj
        return obj

    def body(self, type_name: str | None, ref_id: int | None, depth: int = 0) -> dict:
        depth += 1
        if depth > MAX_DEPTH:
            raise SaveFormatError(self._where(f"nesting deeper than {MAX_DEPTH}"))
        obj: dict = {}
        if type_name:
            obj["$type"] = type_name
        if ref_id is not None:
            obj["$id"] = ref_id
        d, strings = self.d, self._strings
        p = self.p
        while True:
            tag = d[p]
            p += 1
            if tag in PROP_TAGS:
                key = None
                if d[p] == 1:
                    n = _I32(d, p + 1)[0]
                    end = p + 5 + n * 2
                    if n < 0 or end > len(d):
                        self.p = p
                        raise SaveFormatError(self._where(f"string length {n} exceeds stream bounds"))
                    key = strings.get(d[p + 5 : end]) if n <= STRING_CACHE_CHARS else None
                if key is None:
                    self.p = p
                    key = self.string()
                    p = self.p
                else:
                    p = end
                if tag == 0x17:
                    obj[key] = _I32(d, p)[0]
                    p += 4
                elif tag == 0x1F:
                    obj[key] = _F32(d, p)[0]
                    p += 4
                else:
                    self.p = p
                    obj[key] = self.value(tag, depth)
                    p = self.p
                continue
            self.p = p
            if tag == END_OBJECT:
                return obj
            if tag == BEGIN_ITEMS:
                obj["$items"] = self.items(depth)
            elif tag == PACKED_ITEMS:
                obj["$items"] = self.packed(type_name)
            elif tag - 1 in PROP_TAGS:
                obj.setdefault("$vals", []).append(self.value(tag - 1, depth))
            else:
                raise SaveFormatError(self._where(f"body tag {tag:#04x} in {type_name}"))
            p = self.p

    def items(self, depth: int = 0) -> list:
        depth += 1
        if depth > MAX_DEPTH:
            raise SaveFormatError(self._where(f"nesting deeper than {MAX_DEPTH}"))
        self.i64()
        out = []
        d, value = self.d, self.value
        while True:
            mark = d[self.p]
            self.p += 1
            if mark == END_ITEMS:
                return out
            if mark - 1 not in PROP_TAGS:
                raise SaveFormatError(self._where(f"element marker {mark:#04x}"))
            out.append(value(mark - 1, depth))

    def packed(self, type_name: str | None) -> list:
        count = self.i32()
        size = self.i32()
        if count < 0 or size < 1:
            raise SaveFormatError(self._where(f"packed array {count} x {size}"))
        end = self.p + count * size
        if end > len(self.d):
            raise SaveFormatError(self._where(f"packed array {count} x {size} exceeds stream bounds"))
        raw = self.d[self.p : end]
        self.p = end
        elem = (type_name or "").split("[", 1)[0]
        decode = _PACKED.get((elem, size))
        if decode:
            return decode(raw)
        return [raw[i : i + size] for i in range(0, len(raw), size)]


class Save:
    def __init__(self, root: dict, refs: dict[int, dict], path: str):
        self.root = root
        self.refs = refs
        self.path = path
        self.facts = None

    def deref(self, value):
        seen = 0
        while isinstance(value, dict) and len(value) == 1 and "$ref" in value:
            value = self.refs.get(value["$ref"])
            seen += 1
            if seen > 32:
                return None
        return value

    def items(self, value) -> list:
        value = self.deref(value)
        if not isinstance(value, dict):
            return []
        return [self.deref(v) for v in value.get("$items", [])]

    def address(self, value) -> tuple[str, int] | None:
        value = self.deref(value)
        if not isinstance(value, dict) or "streetName" not in value:
            return None
        return (value["streetName"], value.get("streetNumber", 0))


def load_save(path: str, *, facts_path: str | None = None,
              max_decompressed_bytes: int | None = None) -> Save:
    with open(path, "rb") as fh:
        raw = fh.read()
    try:
        raw, facts = ba_facts.unpack(raw)
        if facts_path is not None:
            if facts is not None:
                raise ValueError("Building facts were supplied twice")
            with open(facts_path, "rb") as fh:
                facts_bytes = fh.read(ba_facts.MAX_FACTS + 1)
            if len(facts_bytes) > ba_facts.MAX_FACTS:
                raise ValueError("Building facts are too large")
            facts = ba_facts.validate(json.loads(facts_bytes), raw)
            del facts_bytes
    except ValueError as exc:
        raise SaveFormatError(str(exc)) from exc
    data = _decompress(raw, _save_limit() if max_decompressed_bytes is None else max_decompressed_bytes)
    del raw
    r = _Reader(data)
    if not data or r.u8() != 0x02:
        raise SaveFormatError("not an Easy Save 3 stream")
    collecting = gc.isenabled()
    gc.disable()
    try:
        root = r.instance(with_ref_id=True)
    except RecursionError as exc:
        raise SaveFormatError(f"nesting deeper than {MAX_DEPTH}") from exc
    except (IndexError, struct.error) as exc:
        raise SaveFormatError("truncated Easy Save 3 stream") from exc
    finally:
        if collecting:
            gc.enable()
    if not isinstance(root, dict):
        raise SaveFormatError("Easy Save 3 root is not an object")
    if r.p != len(data):
        raise SaveFormatError(f"stopped at {r.p:#x} of {len(data):#x}")
    save = Save(root, r.refs, path)
    if facts is not None:
        if facts["character"] != root.get("characterId"):
            raise SaveFormatError("Building facts belong to a different character")
        if facts["build"] != root.get("buildNumberAtLastSave"):
            raise SaveFormatError("Building facts belong to a different game build")
        save.facts = facts
    if r.external_refs:
        warnings.warn(f"Skipped {r.external_refs} external references in save", stacklevel=2)
    return save


def newest_save(folder: str) -> str:
    candidates = [
        os.path.join(folder, n) for n in os.listdir(folder) if n.lower().endswith((".hsg", ".bcsave"))
    ]
    if not candidates:
        raise FileNotFoundError(f"no .hsg files in {folder}")
    return max(candidates, key=os.path.getmtime)


DEFAULT_LOCALE = (
    r"C:\Program Files (x86)\Steam\steamapps\common\Big Ambitions"
    r"\Big Ambitions_Data\StreamingAssets\locale\en.json"
)

_LOCALE_CANDIDATES = (
    DEFAULT_LOCALE,
    "~/Library/Application Support/Steam/steamapps/common/Big Ambitions"
    "/Big Ambitions.app/Contents/Resources/Data/StreamingAssets/locale/en.json",
    "~/Library/Application Support/Steam/steamapps/common/Big Ambitions"
    "/Big Ambitions_Data/StreamingAssets/locale/en.json",
    "/Applications/Big Ambitions.app/Contents/Resources/Data"
    "/StreamingAssets/locale/en.json",
    "~/.steam/steam/steamapps/common/Big Ambitions"
    "/Big Ambitions_Data/StreamingAssets/locale/en.json",
    "~/.steam/root/steamapps/common/Big Ambitions"
    "/Big Ambitions_Data/StreamingAssets/locale/en.json",
    "~/.local/share/Steam/steamapps/common/Big Ambitions"
    "/Big Ambitions_Data/StreamingAssets/locale/en.json",
    "~/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/common"
    "/Big Ambitions/Big Ambitions_Data/StreamingAssets/locale/en.json",
)
_HERE = os.path.dirname(os.path.abspath(__file__))


def _bundled_locales(here: str, platform: str) -> tuple[str, ...]:
    beside = (os.path.join(here, "gametext.json"),
              os.path.join(here, "web", "py", "gametext.json"))
    return beside + (("/data/gametext.json",) if platform == "emscripten" else ())


_BUNDLED_LOCALES = _bundled_locales(_HERE, sys.platform)


def _locale_paths() -> tuple[str, ...]:
    override = os.environ.get("BA_LOCALE")
    return (override, *_LOCALE_CANDIDATES) if override else _LOCALE_CANDIDATES


def locale_search_paths() -> tuple[str, ...]:
    return tuple(os.path.expanduser(path) for path in _locale_paths())


def find_game_locale() -> str | None:
    return load_game_locale()[0]


def find_locale() -> str | None:
    return load_best_locale()[0]


def bundled_locale(path: str | None) -> bool:
    if not path:
        return False
    here = os.path.normcase(os.path.realpath(path))
    return any(here == os.path.normcase(os.path.realpath(p)) for p in _BUNDLED_LOCALES)


LANGUAGE_KEY = "menu_options_others_language"
ENGLISH_WORD = "Language"


class NotEnglishText(ValueError):
    pass


def english_text(table: dict[str, str]) -> bool:
    word = table.get(LANGUAGE_KEY)
    return not isinstance(word, str) or word.strip().casefold() == ENGLISH_WORD.casefold()


def not_english_message(path: str, table: dict[str, str]) -> str:
    return (
        f"{path} is the game's text in another language (its menu reads "
        f"{table.get(LANGUAGE_KEY)!r} for {ENGLISH_WORD!r}). The board reads the "
        "English help pages for recipes, station capacities and door caps; point "
        "BA_LOCALE at the game's en.json"
    )


def _first_that_loads(paths) -> tuple[str | None, dict[str, str]]:
    for path in paths:
        candidate = os.path.expanduser(path)
        table = load_locale(candidate) if os.path.isfile(candidate) else {}
        if table:
            if not english_text(table):
                raise NotEnglishText(not_english_message(candidate, table))
            return candidate, table
    return None, {}


def load_game_locale() -> tuple[str | None, dict[str, str]]:
    return _first_that_loads(_locale_paths())


def load_best_locale() -> tuple[str | None, dict[str, str]]:
    source, table = load_game_locale()
    if table:
        return source, table
    return _first_that_loads(_BUNDLED_LOCALES)


_STREET_WORDS = [
    "twentyfirst", "twentysecond", "twentythird", "twentyfourth", "twentyfifth",
    "twentysixth", "eleventh", "twelfth", "thirteenth", "fourteenth",
    "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth",
    "twentieth", "first", "second", "third", "fourth", "fifth", "sixth",
    "seventh", "eighth", "ninth", "tenth", "broadway", "hamptons", "hovgaard",
    "oceancrest", "oldmerchant", "easthamptons", "legacy", "airport", "cottage",
    "harbor", "avenue", "street", "road", "lane", "turnpike", "way", "pier",
]
_STREET_FIX = {
    "Oceancrest": "Ocean Crest",
    "Oldmerchant": "Old Merchant",
    "Easthamptons": "East Hamptons",
    "Twentyfirst": "21st",
    "Twentysecond": "22nd",
    "Twentythird": "23rd",
    "Twentyfourth": "24th",
    "Twentyfifth": "25th",
    "Twentysixth": "26th",
}


def load_locale(path: str | None = None) -> dict[str, str]:
    if path is None:
        return load_best_locale()[1]
    if not path:
        return {}
    try:
        with open(path, encoding="utf-8") as fh:
            table = json.load(fh)
    except (OSError, ValueError):
        return {}
    if not isinstance(table, dict):
        return {}
    return {k: v for k, v in table.items() if isinstance(k, str) and isinstance(v, str)}


class Names:
    def __init__(self, locale: dict[str, str] | None = None):
        self.locale = locale if locale is not None else load_locale()

    def label(self, slug: str | None, default: str = "-") -> str:
        if not slug:
            return default
        text = self.locale.get(slug)
        if text:
            return text
        tail = slug.split("_", 1)[-1] if "_" in slug else slug.replace("ba:", "")
        tail = re.sub(r"(?<=[a-z])(?=\d)", " ", tail.replace("-", " ").replace("_", " "))
        return _plain(tail.title())

    def street(self, slug: str | None) -> str:
        if not slug:
            return "-"
        tail = slug.replace("ba:street_", "")
        parts, rest = [], tail
        while rest:
            for w in _STREET_WORDS:
                if rest.startswith(w):
                    parts.append(w.capitalize())
                    rest = rest[len(w) :]
                    break
            else:
                parts.append(rest.capitalize())
                break
        return _plain(" ".join(_STREET_FIX.get(p, p) for p in parts))

    def addr(self, address: tuple[str, int] | None) -> str:
        if not address:
            return "-"
        return f"{house_number(address[1])} {self.street(address[0])}"


def _plain(text: str) -> str:
    return re.sub(r"[^A-Za-z0-9 '.&-]", "", text)


def house_number(value) -> str:
    if isinstance(value, bool):
        return "-"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float) and value.is_integer():
        return str(int(value))
    return re.sub(r"\D", "", str(value if value is not None else "")) or "-"


if __name__ == "__main__":
    import sys

    save = load_save(sys.argv[1])
    print(f"{save.root['SaveGameName']} - day {save.root['Day']}")
    print(f"cash {save.root['Money']:,.0f}  net worth {save.root['NetWorth']:,.0f}")
