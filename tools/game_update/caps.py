from __future__ import annotations

import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)

import ba_dashboard as d  # noqa: E402
from ba_save import Names, bundled_locale, load_game_locale  # noqa: E402

BOLD_LINE = re.compile(r"^\*\*(.+?)\*\*$")


def main() -> int:
    source, locale = load_game_locale()
    if not source:
        sys.exit("game not found: set BA_LOCALE to the install's StreamingAssets/locale/en.json")
    if bundled_locale(source):
        sys.exit(f"{source} is the text the board ships, not the game's: point BA_LOCALE "
                 "at the install's StreamingAssets/locale/en.json")
    page = locale.get("help_building_types_content") or ""
    if not page:
        sys.exit(f"{source} has no help_building_types_content page")
    rows = {category: 0 for category in d.CAP_CATEGORIES}
    others = []
    section = None
    for line in page.split("\n"):
        line = line.strip()
        bold = BOLD_LINE.match(line)
        if bold:
            name = bold.group(1).strip().lower()
            if name not in rows and name not in others:
                others.append(name)
        head = d._CAP_SECTION_RE.match(line)
        if head:
            section = head.group(1).strip().lower()
            continue
        if section in rows and d._CAP_SIZE_RE.match(line):
            rows[section] += 1
    print("rows:", rows)
    print("other headings:", others)
    missing = [category for category, n in rows.items() if not n]
    if missing:
        sys.exit(f"no size rows parsed for {missing}: see docs/game-update.md")
    same = d._door_caps(Names(locale)) == d.FALLBACK_CAPS
    print("same as FALLBACK_CAPS:", same)
    if not same:
        sys.exit("the table differs from FALLBACK_CAPS: compare the row counts with the "
                 "page; see docs/game-update.md")
    return 0


if __name__ == "__main__":
    sys.exit(main())
