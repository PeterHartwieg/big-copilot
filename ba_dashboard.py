from __future__ import annotations

import collections
import contextlib
import copy
import datetime as dt
import fractions
import functools
import gc
import hashlib
import itertools
import json
import math
import os
import re
import struct
import sys
import time
from html import escape as html_escape

if sys.platform != "emscripten":
    import traceback

if __name__ == "__main__":
    sys.modules.setdefault("ba_dashboard", sys.modules[__name__])

from ba_save import (
    Names, NotEnglishText, Save, _plain, bundled_locale, english_text, house_number, load_best_locale,
    load_locale, load_save,
)
from ba_msg import (
    MSG_FIELD as MSG_FIELD, MSG_FIXED as MSG_FIXED, NAME_TOKEN as NAME_TOKEN, WEEKDAYS as WEEKDAYS,
    Msg as Msg, _half_away as _half_away, _js_round as _js_round, _msg_format as _msg_format,
    _wire_msgs as _wire_msgs, _wire_value as _wire_value, msg as msg, plain as plain, tok as tok,
)
import ba_mods
ba_street_food = ba_mods.ba_street_food
ba_economy = ba_mods.ba_economy


class ModRules:
    def __init__(self, save: Save):
        self.save = save

    @functools.cached_property
    def capabilities(self) -> dict:
        return ba_mods.capabilities(self.save)

    def detect(self) -> dict:
        return ba_mods.detect(self.save)

    @functools.cached_property
    def occupancy(self) -> dict | None:
        if "economyExpansion" not in self.detect():
            return None
        return ba_mods.ee_inputs(self.save, load_buildings(self.save), _rent_estimate)

    @functools.cached_property
    def occupancy_records(self):
        return ba_mods.ee_records(self.save)

    def office_capacity(self, addr, business_type, capacity):
        return ba_mods.ee_office_capacity(self.save, addr, business_type, capacity)

    def vehicle_prices(self, motor: dict, non_motor) -> tuple[dict, bool]:
        return ba_mods.vehicle_prices(self.save, motor, non_motor)

    @functools.cached_property
    def seasons(self) -> dict | None:
        return ba_mods.seasons(self.save)

    def sales_ratio(self, ratio: float, item: str, day: int) -> float:
        return ba_mods.sales_ratio(ratio, item, self.seasons, day) if self.seasons else ratio

    @property
    def street_food(self) -> dict | None:
        return ba_street_food.read(self.save)

    @property
    def street_food_days(self) -> list:
        return ba_street_food.days(self.save)

    def is_commissary_expense(self, key) -> bool:
        return key == ba_street_food.COMMISSARY_EXPENSE

    def report(self, provider: str) -> dict | None:
        return ba_economy.report(self.save, provider)

    def module(self, provider: str, name: str) -> dict:
        return ba_economy.module(self.save, provider, name)

    def data(self, provider: str, name: str):
        return ba_economy.data(self.save, provider, name)

    @property
    def planner(self) -> dict | None:
        return ba_economy.planner(self.save)

    def tables(self, rules: dict, prices: dict) -> tuple[dict, dict]:
        return ba_economy.tables(self.save, rules, prices)

    def price_unavailable(self, identifiers) -> list:
        return ba_economy.price_unavailable(self.save, identifiers)

    @property
    def price_response_unknown(self) -> str | None:
        if any("economyUnknown" in reasons for reasons in self.capabilities.values()):
            return "economyUnknown"
        if self.module("rlo", "footfall")["status"] != "disabled":
            return "footfall"
        return None

    def deduction(self, label):
        return ba_economy.deduction(self.save, label)

    @property
    def footfall(self) -> dict:
        return ba_economy.footfall(self.save)

    def promotion(self, addr, own):
        return ba_economy.promotion(self.save, addr, own)

    def city_amount(self, amount):
        return ba_economy.city_amount(self.save, amount)

    def outside(self, addr):
        return ba_economy.outside(self.save, addr)

    def closures(self, addr):
        return ba_economy.closures(self.save, addr)

    def native_economy(self, name: str):
        import ba_facts
        return ba_facts.native_economy(getattr(self.save, "facts", None), name)

    @staticmethod
    def address(row: dict) -> tuple:
        return ba_economy.address(row)

    @staticmethod
    def amount(value):
        import ba_facts
        return ba_facts.catalogue_amount(value)

SAVE_ROOT = os.path.join(
    os.environ.get("USERPROFILE", ""),
    r"AppData\LocalLow\Hovgaard Games\Big Ambitions\SaveGames\Big Ambitions",
)
VERIFIED_BUILD = 3682
MIN_BUILD = 3540

REPO_URL = "https://github.com/PeterHartwieg/big-copilot"
DONATE_URL = "https://www.paypal.com/donate/?hosted_button_id=Q8KVURCRBFLQN"
YOUTUBE_URL = "https://www.youtube.com/@PeterHartwieg"
SUBREDDIT_URL = "https://www.reddit.com/r/bigambitions/"
DISCORD_URL = "https://discord.gg/TxHaVpSkNg"
FEEDBACK_URL = "https://discord.gg/EdjRzkxQTu"
WORKSHOP_URL = "https://steamcommunity.com/sharedfiles/filedetails/?id=3806322395"
GAME_NAME = "Big Ambitions"
GAME_MAKER = "Hovgaard Games"
GAME_URL = "https://store.steampowered.com/app/1331550/Big_Ambitions/"
GAME_MAKER_URL = "https://hovgaard.com/"
COLOPHON = (
    f"Fan-made companion for {GAME_NAME}. Not affiliated with, endorsed by or "
    f"supported by {GAME_MAKER}."
)

_ARROW = '<svg class="sf-ic sf-ext" viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d="M8 16l8-8M9.5 8H16v6.5"/></svg>'


def _sf_out(href: str, text: str, icon: str = "", title: str = "", feature: str = "",
            key: str = "", attrs: str = "") -> str:
    tip = f' title="{title}"' if title else ""
    if title and key:
        tip = f' data-tt-title="{key}.tip"' + tip
    badge = visit = ""
    if feature:
        visit = f' data-visit-feature="{feature}"'
        badge = f'<span class="feature-new" data-new-feature="{feature}" data-tt="nav.new" hidden>New</span>'
    words = f'<span data-tt="{key}.text">{text}</span>' if key else text
    name = "" if key else ' translate="no"'
    return (f'<a class="sf-link" href="{href}" target="_blank" rel="noopener"{tip}{visit}{name}{attrs}>'
            f"{icon}{words}{badge}{_ARROW}</a>")


def footer_html(landing: bool = False, site: bool = False) -> str:
    supporters = ('\n            <a class="sf-card-more" href="supporters.html" target="_blank" rel="noopener" '
                  'data-tt="foot.support.list">See who keeps Big Copilot running</a>') if site else ""
    legal = ('<a href="impressum.html" target="_blank" rel="noopener" data-tt="foot.impressum">Impressum</a>'
             '<a href="privacy.html" target="_blank" rel="noopener" data-tt="foot.privacy">Privacy</a>') if site else ""
    file_slot = "" if landing or site else '<span class="sf-meta" id="footFile"></span>'
    names = ""
    if site:
        head = f"gnHead{'L' if landing else ''}"
        order = [c for c in GAME_NAME_LANGS if c in UI_LANGS] + [c for c in GAME_NAME_LANGS if c not in UI_LANGS]
        options = "".join(f'<li data-value="{code}" data-group="{"page" if code in UI_LANGS else "names"}" '
                          f'lang="{code}" translate="no">{html_escape(GAME_NAME_LANGS[code])}</li>'
                          for code in order)
        code, word = next(iter(GAME_NAME_LANGS.items()))
        note = ('<a class="gn-note" data-gn-note data-translate-link href="/translate/" target="_blank" rel="noopener" hidden>'
                '<span data-tt="foot.lang.drafted">Machine-translated. Help check it</span></a>')
        note += '<a class="gn-note" data-translate-link href="/translate/" target="_blank" rel="noopener" data-tt="foot.lang.contribute">Help translate</a>'
        names = (f'<div class="sf-col sf-gn">\n        <h2 class="sf-head" id="{head}" data-tt="foot.lang.head">Language</h2>\n'
                 f'        <div class="gn-pick" data-gn-pick data-value="{code}" data-drafted="{" ".join(UI_LANGS_DRAFTED)}">'
                 f'<button type="button" class="gn-btn" id="{head}Btn" aria-haspopup="listbox" aria-expanded="false" '
                 f'aria-labelledby="{head} {head}Btn" data-tt-title="foot.lang.tip" title="Big Copilot&#39;s own '
                 'words and the game&#39;s names for items, business types, neighbourhoods, stations and skills. '
                 'A language under &#34;Game names only&#34; changes the names, and the rest stays English.">'
                 '<span class="gn-glyph" aria-hidden="true"><svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16">'
                 '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.3 3.6 5.1 3.6 8.5s-1.2 6.2-3.6 8.5'
                 'c-2.4-2.3-3.6-5.1-3.6-8.5s1.2-6.2 3.6-8.5z"/></svg></span>'
                 f'<span class="gn-cur" lang="{code}" translate="no">{html_escape(word)}</span>'
                 '<svg class="sf-ic gn-chev" viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d="M7 10l5 5 5-5"/></svg>'
                 f'</button><ul class="gn-opts" hidden>{options}</ul></div>\n        {note}\n      </div>\n      ')
    build = (f'<span class="sf-meta" data-foot-build="{VERIFIED_BUILD}">Game build {VERIFIED_BUILD}</span>' if landing
             else '<span class="sf-meta" id="footBuild"></span>'
                  '<span class="fv-footdiff" id="footDiff"></span>')
    report = ('<button type="button" class="sf-link sf-btn" data-bug-report aria-haspopup="dialog">'
              '<span data-tt="foot.report">Report a bug</span></button>\n        ' if site else "")
    theme = f'''<div class="sf-col sf-theme">
        <h2 class="sf-head" id="themeHead{'L' if landing else ''}" data-tt="foot.theme.head">Theme</h2>
        <div class="sf-seg" role="group" aria-labelledby="themeHead{'L' if landing else ''}">
          <button type="button" class="sf-segbtn" data-theme-set="auto" aria-pressed="false"><span class="sf-sr" data-tt="foot.theme.auto">Match system</span><svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><rect x="3" y="4.5" width="18" height="12" rx="2"/><path d="M9 20.5h6M12 16.5v4"/></svg></button>
          <button type="button" class="sf-segbtn" data-theme-set="light" aria-pressed="false"><span class="sf-sr" data-tt="foot.theme.light">Light</span><svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><circle cx="12" cy="12" r="3.8"/><path d="M12 2.8v2.4M12 18.8v2.4M2.8 12h2.4M18.8 12h2.4M5.5 5.5l1.7 1.7M16.8 16.8l1.7 1.7M5.5 18.5l1.7-1.7M16.8 7.2l1.7-1.7"/></svg></button>
          <button type="button" class="sf-segbtn" data-theme-set="dark" aria-pressed="false"><span class="sf-sr" data-tt="foot.theme.dark">Dark</span><svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M20 14.2A8.2 8.2 0 0 1 9.8 4a8.2 8.2 0 1 0 10.2 10.2z"/></svg></button>
        </div>
      </div>'''
    cards = f'''    <div class="sf-cards">
      <!-- Ships hidden, and only community.js reveals it. The CLI's
           dashboard.html never loads that file, so there the card simply stays
           hidden; a copy served from web/ with no /api/community behind it gets
           it revealed and then hidden again, once heartbeats have failed with
           none ever having answered. Do not make this wait for the API
           before showing: the landing sends no request until the reader asks for
           one, and that silence is a promise the privacy notice makes.
           Marked by attribute, not id: the landing's footer and the board's are
           both in the page until the board replaces the landing. -->
      <div class="sf-card" data-vote-card hidden>
        <div class="sf-card-head">
          <span class="sf-badge"><svg class="sf-ic sf-nudge" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><rect x="3.5" y="3.5" width="17" height="17" rx="4"/><path d="M8 13.5l4-4 4 4"/></svg></span>
          <div class="sf-card-copy">
            <span class="sf-card-title"><span data-tt="foot.vote.title">Vote on what comes next</span><span class="feature-new" data-new-feature="community-voting" data-tt="nav.new" hidden>New</span></span>
            <span class="sf-card-note" data-tt="foot.vote.note">Pick the features Big Copilot gets next.</span>
          </div>
        </div>
        <button type="button" class="sf-cta sf-fill" data-community-open aria-haspopup="dialog" data-tt="foot.vote.cta">Vote on features</button>
      </div>
      <div class="sf-card">
        <div class="sf-card-head">
          <span class="sf-badge"><svg class="sf-ic sf-beat" viewBox="0 0 24 24" width="22" height="22" aria-hidden="true"><path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z"/></svg></span>
          <div class="sf-card-copy">
            <span class="sf-card-title" data-tt="foot.support.title">Support the project</span>
            <span class="sf-card-note" data-tt="foot.support.note">A small thank-you keeps this and future {GAME_NAME} projects going.</span>{supporters}
          </div>
        </div>
        <a class="sf-cta sf-line" href="{DONATE_URL}" target="_blank" rel="noopener"><svg class="sf-ic sf-beat" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20z"/></svg><span data-tt="foot.support.cta">Donate via PayPal</span></a>
      </div>
    </div>
'''
    if not landing:
        return f'''<footer class="sitefoot sf-compact">
  <div class="sf-in">
{cards}
    <div class="sf-compact-top">
      <nav class="sf-compact-nav" aria-label="About Big Copilot" data-tt-aria-label="foot.nav.label">
        <button type="button" class="sf-link sf-btn" data-changelog aria-haspopup="dialog"><span data-tt="foot.changelog">Changelog</span><span class="feature-new" data-new-feature="changelog" data-tt="nav.new" hidden>New</span></button>
        {_sf_out(WORKSHOP_URL, "Game link mod", title="Big Copilot Link on the Steam Workshop: the board reads the game you are playing.", feature="game-link", key="foot.mod")}
        {report}{_sf_out(FEEDBACK_URL, "Bugs and feedback", title="The Discord's support channel: a save that will not build, a wrong number, or something the board should show, all welcome.", key="foot.feedback", attrs=" data-sf-feedback")}
        {_sf_out(REPO_URL, "Source code", title="MIT-licensed", key="foot.source")}
      </nav>
      <div class="sf-compact-settings">{names}{theme}</div>
    </div>
    <details class="sf-support">
      <summary data-tt="foot.follow">Follow</summary>
      <div class="sf-support-links">
        {_sf_out(YOUTUBE_URL, "YouTube")}{_sf_out(SUBREDDIT_URL, "r/bigambitions")}{_sf_out(DISCORD_URL, "Discord")}
        {_sf_out(GAME_URL, "Steam store page", key="foot.steam")}{_sf_out(GAME_MAKER_URL, GAME_MAKER)}
      </div>
    </details>
    <div class="sf-base">
      <div class="sf-who"><span class="sf-mark" translate="no"><span class="sf-dot"></span>Big Copilot</span><span class="sf-said" data-tt="foot.fanmade">{COLOPHON}</span></div>
      <div class="sf-legal">{legal}{file_slot}{build}</div>
    </div>
  </div>
</footer>'''
    return f'''<footer class="sitefoot{" sf-landing rv" if landing else ""}">
  <div class="sf-in">
    <div class="sf-rule"><span class="sf-orb"></span></div>
{cards}
    <div class="sf-cols">
      <nav class="sf-nav" aria-label="About Big Copilot" data-tt-aria-label="foot.nav.label">
      <div class="sf-col">
        <h2 class="sf-head" translate="no">Big Copilot</h2>
        <button type="button" class="sf-link sf-btn" data-changelog aria-haspopup="dialog"><span data-tt="foot.changelog">Changelog</span><span class="feature-new" data-new-feature="changelog" data-tt="nav.new" hidden>New</span></button>
        {_sf_out(WORKSHOP_URL, "Game link mod", title="Big Copilot Link on the Steam Workshop: the board reads the game you are playing.", feature="game-link", key="foot.mod")}
        {report}{_sf_out(FEEDBACK_URL, "Bugs and feedback", title="The Discord's support channel: a save that will not build, a wrong number, or something the board should show, all welcome.", key="foot.feedback", attrs=" data-sf-feedback")}
        {_sf_out(REPO_URL, "Source code", title="MIT-licensed", key="foot.source")}
      </div>
      <div class="sf-col">
        <h2 class="sf-head" data-tt="foot.follow">Follow</h2>
        {_sf_out(YOUTUBE_URL, "YouTube", '<svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><rect x="2.5" y="5.5" width="19" height="13" rx="4"/><path d="M10.2 9.4l4.4 2.6-4.4 2.6z"/></svg>')}
        {_sf_out(SUBREDDIT_URL, "r/bigambitions", '<svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h11A2.5 2.5 0 0 1 20 6.5v7a2.5 2.5 0 0 1-2.5 2.5H11l-4.5 4v-4A2.5 2.5 0 0 1 4 13.5z"/></svg>')}
        {_sf_out(DISCORD_URL, "Discord", '<svg class="sf-ic" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true"><path d="M7.4 18.4 5.6 9.3c-.2-1.2.5-2.3 1.7-2.6A16.4 16.4 0 0 1 12 6.1c1.6 0 3.2.2 4.7.6 1.2.3 1.9 1.4 1.7 2.6l-1.8 9.1a10.6 10.6 0 0 1-2.8 1.3l-.8-1.5c-.7.1-1.3.1-2 0l-.8 1.5a10.6 10.6 0 0 1-2.8-1.3z"/><path d="M9.7 12.4v.5M14.3 12.4v.5"/></svg>')}
      </div>
      <div class="sf-col">
        <h2 class="sf-head" data-tt="foot.official">{GAME_NAME} &middot; official</h2>
        {_sf_out(GAME_URL, "Steam store page", key="foot.steam")}
        {_sf_out(GAME_MAKER_URL, GAME_MAKER)}
      </div>
      </nav>
      <!-- Marked by attribute rather than id, and wired by the board script for
           whichever copies are in the page: the landing's footer and the board's
           are both here until the board replaces the landing. -->
      {names}{theme}
    </div>
    <div class="sf-base">
      <div class="sf-who">
        <span class="sf-mark" translate="no"><span class="sf-dot"></span>Big Copilot</span>
        <span class="sf-said" data-tt="foot.fanmade">{COLOPHON}</span>
      </div>
      <div class="sf-legal">
        {legal}{file_slot}{build}
      </div>
    </div>
  </div>
</footer>'''

HOOD_PREFIX = "ba:neighborhood_"
HOOD_IDS = {
    "MT": "midtown",
    "HK": "hellskitchen",
    "MH": "murrayhill",
    "LM": "lowermanhattan",
    "GD": "garmentdistrict",
    "IC": "industrycity",
    "HA": "thehamptons",
}
NEIGHBOURHOODS = {tag: HOOD_PREFIX + hood for tag, hood in HOOD_IDS.items()}

HOOD_LABEL = {
    NEIGHBOURHOODS["MT"]: "Midtown",
    NEIGHBOURHOODS["HK"]: "Hell's Kitchen",
    NEIGHBOURHOODS["MH"]: "Murray Hill",
    NEIGHBOURHOODS["LM"]: "Lower Manhattan",
    NEIGHBOURHOODS["GD"]: "Garment District",
    NEIGHBOURHOODS["IC"]: "Industry City",
    NEIGHBOURHOODS["HA"]: "The Hamptons",
}

HOOD_TAG = {key: tag for tag, key in NEIGHBOURHOODS.items()}



NAME_PREFIXES = (
    "ba:itemname_",
    "ba:businesstype_",
    "ba:neighborhood_",
    "ba:factoryworkstationtype_",
    "ba:skill_",
    "ba:jobdemand_",
)


IMPORTER_TEXT = "importertypename_"
IMPORTER_HEAD = "ba:" + IMPORTER_TEXT
IMPORTERS = {
    1: ("jetcargo", "Jet Cargo Imports"), 2: ("seaside", "Seaside Internationals"),
    3: ("unitedocean", "United Ocean Import"), 4: ("bluestone", "Bluestone Imports"),
    6: ("lunartide", "Lunar Tide Shipments"), 7: ("maritimefreight", "Maritime Freight Line"),
    8: ("aquaticbay", "Aquatic Bay Cargo"), 9: ("globalharvest", "Global Harvest Traders"),
}
PIER_STREET = "ba:street_pier"


def _name_text(locale: dict) -> dict:
    out = {k: v for k, v in locale.items()
           if isinstance(k, str) and k.startswith(NAME_PREFIXES) and not k.endswith("_description")
           and isinstance(v, str) and v}
    out.update({"ba:" + k: v for k, v in locale.items()
                if isinstance(k, str) and k.startswith(IMPORTER_TEXT) and isinstance(v, str) and v})
    return out


def importer_key(address) -> str | None:
    if not address or address[0] != PIER_STREET:
        return None
    try:
        known = IMPORTERS.get(int(address[1]))
    except (TypeError, ValueError):
        return None
    return IMPORTER_HEAD + known[0] if known else None


def _importer_name(names, address) -> str:
    key = importer_key(address)
    if not key:
        return names.addr(address)
    english = names.locale.get(key[3:]) or IMPORTERS[int(address[1])][1]
    return tok(key, english)


def _game_names(names) -> dict:
    out = dict(sorted(_name_text(names.locale).items()))
    for key, label in HOOD_LABEL.items():
        out.setdefault(key, label)
    for ident, label in IMPORTERS.values():
        out.setdefault(IMPORTER_HEAD + ident, label)
    return out


GAME_NAME_LANGS = {
    "en": "English", "cs": "Čeština", "da": "Dansk", "de": "Deutsch", "es": "Español",
    "fr": "Français", "it": "Italiano", "lt": "Lietuvių", "hu": "Magyar",
    "nl": "Nederlands", "pl": "Polski", "pt": "Português (Brasil)", "ro": "Română",
    "fi": "Suomi", "tr": "Türkçe", "el": "Ελληνικά", "ru": "Русский", "uk": "Українська",
    "ja": "日本語", "ko": "한국어", "zh-cn": "简体中文", "zh-tw": "繁體中文",
}
UI_LANGUAGES = {
    "en": {"locale": "en-US", "plurals": ("one", "other"), "drafted": False},
    "de": {"locale": "de-DE", "plurals": ("one", "other"), "drafted": False},
    "es": {"locale": "es-ES", "plurals": ("one", "many", "other"), "drafted": True},
    "fr": {"locale": "fr-FR", "plurals": ("one", "many", "other"), "drafted": True},
    "it": {"locale": "it-IT", "plurals": ("one", "many", "other"), "drafted": True},
    "pt": {"locale": "pt-BR", "plurals": ("one", "many", "other"), "drafted": True},
    "tr": {"locale": "tr-TR", "plurals": ("one", "other"), "drafted": True},
    "ru": {"locale": "ru-RU", "plurals": ("one", "few", "many", "other"), "drafted": True},
    "ko": {"locale": "ko-KR", "plurals": ("other",), "drafted": True},
}
UI_LANGS = tuple(UI_LANGUAGES)
UI_LANGS_DRAFTED = tuple(code for code, lang in UI_LANGUAGES.items() if lang["drafted"])
NAME_COVERAGE = 0.5


def _name_keys(english: dict[str, str]) -> list[str]:
    return sorted(_name_text(english))


def name_coverage(english: dict[str, str], other: dict[str, str]) -> float:
    keys, theirs = _name_keys(english), _name_text(other)
    named = sum(1 for k in keys if theirs.get(k, "").strip())
    return named / len(keys) if keys else 0.0


def name_table(english: dict[str, str], other: dict[str, str]) -> dict[str, str]:
    ours, theirs = _name_text(english), _name_text(other)
    return {k: theirs[k] for k in sorted(ours)
            if theirs.get(k, "").strip() and theirs[k] != ours[k]}


def hood_key(row: dict | None) -> str | None:
    hood = row.get("h") if row else None
    return HOOD_PREFIX + hood if hood else None


def hood_label(key: str | None, default: str = "") -> str:
    if not key:
        return default
    return HOOD_LABEL.get(key) or _plain(key.removeprefix(HOOD_PREFIX))


def _load_data(name: str, shape, empty, catch: tuple) -> dict:
    for path in (
        os.path.join(os.path.dirname(os.path.abspath(__file__)), name),
        "/data/" + name,
    ):
        try:
            with open(path, encoding="utf-8") as fh:
                loaded = json.load(fh)
            return shape(loaded)
        except catch:
            continue
    return empty()


_buildings = None


def load_buildings(save=None) -> dict:
    if save is not None:
        import ba_facts
        if not hasattr(save, "_resolved_buildings"):
            save._resolved_buildings = ba_facts.resolve(save, load_buildings())
        return save._resolved_buildings
    global _buildings
    if _buildings is None:
        _buildings = _load_data(
            "ba_buildings.json", lambda rows: {(r["s"], r["n"]): r for r in rows}, dict,
            catch=(OSError, ValueError),
        )
    return _buildings


_demand_curves = None


def load_demand_curves() -> dict:
    global _demand_curves
    if _demand_curves is None:
        _demand_curves = _load_data(
            "ba_demand_curves.json",
            lambda loaded: {
                "types": loaded.get("types") or {},
                "items": loaded.get("items") or {},
            },
            lambda: {"types": {}, "items": {}},
            catch=(OSError, ValueError, AttributeError),
        )
    return _demand_curves


_item_prices = None


def load_item_prices() -> dict:
    global _item_prices
    if _item_prices is None:
        _item_prices = _load_data(
            "ba_item_prices.json",
            lambda loaded: {
                "items": loaded.get("items") or {},
                "materials": loaded.get("materials") or {},
                "takeover": loaded.get("takeover") or {},
            },
            lambda: {"items": {}, "materials": {}, "takeover": {}},
            catch=(OSError, ValueError, AttributeError),
        )
    return _item_prices


RETAIL_TYPES = {
    "ba:businesstype_bookstore",
    "ba:businesstype_cinema",
    "ba:businesstype_clothingstore",
    "ba:businesstype_coffeeshop",
    "ba:businesstype_electronicsstore",
    "ba:businesstype_fastfoodrestaurant",
    "ba:businesstype_florist",
    "ba:businesstype_fruitandvegetablestore",
    "ba:businesstype_giftshop",
    "ba:businesstype_gym",
    "ba:businesstype_hairdresser",
    "ba:businesstype_jewelrystore",
    "ba:businesstype_liquorstore",
    "ba:businesstype_nightclub",
    "ba:businesstype_supermarket",
    "ba:businesstype_theater",
}

ISSUED_ITEMS = {"ba:itemname_cinematicket", "ba:itemname_theaterticket"}
PAPER_BAG = "ba:itemname_paperbag"

OFFICE_TYPES = {
    "ba:businesstype_eventplanningagency",
    "ba:businesstype_graphicdesigner",
    "ba:businesstype_lawfirm",
    "ba:businesstype_travelagency",
    "ba:businesstype_webdevelopmentagency",
}

OVERHEAD_TYPES = {
    "ba:businesstype_headquarters",
    "ba:businesstype_warehouse",
    "ba:businesstype_distributioncenter",
}

COST_CENTRE_TYPES = OVERHEAD_TYPES | {
    "ba:businesstype_factory",
    "ba:businesstype_foodfactory",
    "ba:businesstype_electronicsfactory",
}

STOCK_COVER_DAYS = 7

AMENITY_DEMANDS = {
    "ba:customerdemand_toilet": ("bathroom", msg("f.amenity.bathroom", "No customer bathroom here")),
    "ba:customerdemand_toiletprivacy": (
        "toiletprivacy",
        msg("f.amenity.toiletprivacy", "Customer bathroom has no privacy: no stall or door"),
    ),
    "ba:customerdemand_sink": ("sink", msg("f.amenity.sink", "No sink for customers to wash up")),
    "ba:customerdemand_music": ("music", msg("f.amenity.music", "No music playing for customers")),
    "ba:customerdemand_interiordesign": (
        "interior",
        msg("f.amenity.interior", "Interior design falls short of what customers expect here"),
    ),
}

DEMANDS_NOT_MADE = {
    "ba:businesstype_hairdresser": {"ba:customerdemand_employeeuniforms"},
    "ba:businesstype_florist": {"ba:customerdemand_music"},
    "ba:businesstype_theater": {"ba:customerdemand_music"},
}

UNIFORM_DEMAND = "ba:customerdemand_employeeuniforms"

OFFICE_SKILLS = (
    "ba:skill_lawyer",
    "ba:skill_purchasingagent",
    "ba:skill_logisticsmanager",
    "ba:skill_programmer",
    "ba:skill_hrmanager",
    "ba:skill_graphicdesigner",
    "ba:skill_headhunter",
    "ba:skill_travelagent",
    "ba:skill_eventplanner",
    "ba:skill_pricingmanager",
)
STATION_SKILLS = {
    "ba:itemname_automatedbakingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_boothcostume": ("ba:skill_stagecrew",),
    "ba:itemname_boothlighting": ("ba:skill_stagecrew",),
    "ba:itemname_boothprojection": ("ba:skill_projectionist",),
    "ba:itemname_boothsound": ("ba:skill_stagecrew",),
    "ba:itemname_boothticket": ("ba:skill_customerservice",),
    "ba:itemname_bottlingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_cashregister": ("ba:skill_customerservice",),
    "ba:itemname_checkoutcounterleft": ("ba:skill_customerservice",),
    "ba:itemname_checkoutcounterright": ("ba:skill_customerservice",),
    "ba:itemname_cleaningstation": ("ba:skill_cleaning",),
    "ba:itemname_coatcheckleft": ("ba:skill_customerservice",),
    "ba:itemname_coatcheckright": ("ba:skill_customerservice",),
    "ba:itemname_computer": OFFICE_SKILLS,
    "ba:itemname_concessionsstandregister": ("ba:skill_customerservice",),
    "ba:itemname_consumergoodsassemblymachine": ("ba:skill_factoryworker",),
    "ba:itemname_desktopcomputer": OFFICE_SKILLS,
    "ba:itemname_djbooth": ("ba:skill_dj",),
    "ba:itemname_dressingroom": ("ba:skill_actor",),
    "ba:itemname_fitnessplanningboard": ("ba:skill_gymtrainer",),
    "ba:itemname_foodassemblymachine": ("ba:skill_factoryworker",),
    "ba:itemname_gamingcomputer": OFFICE_SKILLS,
    "ba:itemname_hairdresserchair": ("ba:skill_hairstylist",),
    "ba:itemname_hairdresserchairmodern": ("ba:skill_hairstylist",),
    "ba:itemname_hairdresserheadwash": ("ba:skill_hairstylist",),
    "ba:itemname_hydroponicplanter": ("ba:skill_factoryworker",),
    "ba:itemname_industrialblendingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_industrialsewingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_kilnmachine": ("ba:skill_factoryworker",),
    "ba:itemname_laptop": OFFICE_SKILLS,
    "ba:itemname_lasercuttingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_polishingmachine": ("ba:skill_factoryworker",),
    "ba:itemname_securityguardlocker": ("ba:skill_securityguard",),
}

JOB_DEMANDS = {
    "ba:jobdemand_fulltime": ("hours", (30, 50), 2),
    "ba:jobdemand_parttime": ("hours", (10, 30), 2),
    "ba:jobdemand_fourdaysweek": ("days", 4, 1),
    "ba:jobdemand_fivedaysweek": ("days", 5, 1),
    "ba:jobdemand_freeweekends": ("daysoff", (6, 7), 1),
    "ba:jobdemand_nomornings": ("noshift", ((6, 10),), 0),
    "ba:jobdemand_noafternoons": ("noshift", ((14, 16),), 0),
    "ba:jobdemand_noevenings": ("noshift", ((18, 22),), 0),
    "ba:jobdemand_nonights": ("noshift", ((22, 24), (0, 4)), 0),
    "ba:jobdemand_nocleaning": ("nocleaning", None, 0),
    "ba:jobdemand_hascalculator": ("desk", ("calculator",), 0),
    "ba:jobdemand_hascomputermonitor": ("desk", ("computermonitor",), 1),
    "ba:jobdemand_hasdeskcalendar": ("desk", ("deskcalendar",), 1),
    "ba:jobdemand_hasdeskglobe": ("desk", ("deskglobe",), 1),
    "ba:jobdemand_hasgraphictablet": ("desk", ("graphictablet", "graphictabletwithscreen"), 1),
    "ba:jobdemand_hasgraphictabletwithscreen": ("desk", ("graphictabletwithscreen",), 1),
    "ba:jobdemand_hasmousepad": ("desk", ("mousepad",), 0),
    "ba:jobdemand_hasofficephone": ("desk", ("officephone",), 1),
    "ba:jobdemand_hasphone": ("desk", ("officephone", "classicphone"), 1),
    "ba:jobdemand_seatedatmultipurposechair": (
        "desk", ("multipurposechair", "officechair2", "eameschair"), 1),
    "ba:jobdemand_seatedatofficechair": (
        "desk", ("officechair", "multipurposechair", "officechair2", "eameschair"), 1),
    "ba:jobdemand_seatedatofficechair2": ("desk", ("officechair2", "eameschair"), 1),
    "ba:jobdemand_seatedatofficedesk1": (
        "desk", ("officedesk1", "officedesk2left", "officedesk2right"), 1),
    "ba:jobdemand_seatedatofficedesk2": ("desk", ("officedesk2left", "officedesk2right"), 1),
    "ba:jobdemand_coffeemachine": ("building", ("cheapcoffeemachine", "industrialcoffeemachine"), 1),
    "ba:jobdemand_hasprinter": ("building", ("printer", "printertable"), 2),
    "ba:jobdemand_largemeetingtable": ("building", ("largemeetingtable",), 1),
    "ba:jobdemand_sofa": ("building", (
        "modularsofa1l", "modularsofa1r", "modularsofa1m", "cornersofa01", "cornersofa02right",
        "cornersofa02left", "sofaluxury", "sofaluxurymodular", "sofaluxurymodularcornerleft",
        "sofaluxurymodularcornerleftpillow", "sofaluxurymodularcornerright",
        "sofaluxurymodularcornerrightpillow", "sofaluxurymodularpillow", "sofawithblanket"), 1),
    "ba:jobdemand_standardfridge": ("building", ("standardfridge", "luxuryfridge"), 1),
    "ba:jobdemand_watercooler": ("building", ("watercooler", "waterfountain"), 0),
    "ba:jobdemand_bronzehealthinsurance": ("insurance", 0, 1),
    "ba:jobdemand_silverhealthinsurance": ("insurance", 1, 1),
    "ba:jobdemand_goldhealthinsurance": ("insurance", 2, 1),
    "ba:jobdemand_peacefulworkenvironment": ("happiness", 50, 0),
    "ba:jobdemand_cleanworkplace": ("clean", 80, 1),
}
COMPANY_DEMAND_KINDS = {"insurance", "happiness"}
DISPLAY_ITEMS = {"ba:itemname_industrialcoffeemachine"}

IDLE_WEEKS = 4.0
IDLE_UNITS = 500
DEAD_UNITS = 1000

MATERIAL_SHARE = 0.005
MATERIAL_FLOOR = 500.0

NEW_SITE_DAYS = 7
MIN_TRADE_DAYS = 5
GRAPH_MIN_STOCK = 100
HYPE_BASELINE_DAYS = 3
TREND_MIN_DAYS = 14
TREND_MOVE = 0.15
PROMOTION_CAP = 100
PROMOTION_GAP = 10

MARKETING_TYPES = (
    ("SmallInternet", 100, 20),
    ("MediumInternet", 250, 40),
    ("LargeInternet", 500, 60),
    ("SmallBillboard", 500, 100),
    ("MediumBillboard", 2500, 250),
    ("LargeBillboard", 6000, 600),
)
MARKETING_IDS = {name: i for i, (name, _price, _reach) in enumerate(MARKETING_TYPES)}
MARKETING_STRENGTH = {
    HOOD_PREFIX + "midtown": 0.5,
    HOOD_PREFIX + "hellskitchen": 0.7,
    HOOD_PREFIX + "murrayhill": 0.8,
    HOOD_PREFIX + "garmentdistrict": 0.9,
    HOOD_PREFIX + "industrycity": 1.0,
    HOOD_PREFIX + "lowermanhattan": 1.0,
    HOOD_PREFIX + "thehamptons": 1.0,
}
MARKETING_REACH = {"retail": 1.0, "office": 1.0, "cinema": 2.0, "theater": 2.0}
MARKETING_ALL = frozenset(range(len(MARKETING_TYPES)))
MARKETING_AGENCIES = {
    ("ba:street_thirdavenue", 17): ("McCain's eMarketing", (0, 1, 2)),
    ("ba:street_secondavenue", 5): ("CityAds", (3, 4, 5)),
}


def _marketing_building(type_slug: str) -> str | None:
    if type_slug in MARKETING_REACH:
        return type_slug
    if type_slug in ("ba:businesstype_cinema", "ba:businesstype_theater"):
        return type_slug.removeprefix("ba:businesstype_")
    if type_slug in RETAIL_TYPES:
        return "retail"
    if type_slug in OFFICE_TYPES or type_slug == "ba:businesstype_headquarters":
        return "office"
    return None


def _f32(x: float) -> float:
    return struct.unpack("f", struct.pack("f", x))[0]


def marketing_score(traffic, on_ids, sqm, type_slug, neighbourhood, rules=None) -> tuple[int, int]:
    building = _marketing_building(type_slug)
    if building is None and rules is None:
        raise KeyError(type_slug)
    strength = _f32(rules["strength"] if rules else MARKETING_STRENGTH[neighbourhood])
    types = [(r["name"], r["price"], r["reach"]) for r in rules["types"]] if rules else MARKETING_TYPES
    reach = sum(types[i][2] for i in set(on_ids))
    multiplier = rules["reachMultiplier"] if rules else MARKETING_REACH[building]
    share = _f32(_f32(reach * _f32(multiplier)) / sqm) if sqm else 0.0
    marketing = round(_f32(min(1.0, share) * 100))
    total = min(PROMOTION_CAP, round(_f32(traffic + _f32(marketing * strength))))
    return marketing, total


def marketing_plan(traffic, was_ids, sqm, type_slug, neighbourhood, free_ids=None, rules=None, *, promotion_fn=None, cost_fn=None) -> dict:
    types = [(r["name"], r["price"], r["reach"]) for r in rules["types"]] if rules else MARKETING_TYPES
    was = frozenset(was_ids)
    free = MARKETING_ALL if free_ids is None else frozenset(free_ids)
    fixed = was - free
    mixes = []
    for mask in range(1 << len(MARKETING_TYPES)):
        on = frozenset(i for i in MARKETING_ALL if mask >> i & 1)
        if on - free != fixed:
            continue
        marketing, total = marketing_score(traffic, on, sqm, type_slug, neighbourhood, rules)
        total = promotion_fn(total) if promotion_fn else total
        cost = sum(types[i][1] for i in on)
        cost = cost_fn(cost) if cost_fn else cost
        mixes.append((on, cost, marketing, total, mask))
    full = [m for m in mixes if m[3] >= PROMOTION_CAP]
    if not full:
        metric = 3 if promotion_fn else 2
        best = max(m[metric] for m in mixes)
        full = [m for m in mixes if m[metric] >= best]
    on, cost, marketing, total, _mask = min(full, key=lambda m: (m[1], len(m[0]), m[0] != was, m[4]))
    now_marketing, now_total = marketing_score(traffic, was, sqm, type_slug, neighbourhood, rules)
    now_total = promotion_fn(now_total) if promotion_fn else now_total
    cost_now = sum(types[i][1] for i in was)
    return {
        "on": sorted(on),
        "cost": cost,
        "marketing": marketing,
        "promotion": total,
        "target": "promotion" if total >= PROMOTION_CAP else "marketing",
        "costNow": cost_fn(cost_now) if cost_fn else cost_now,
        "modelNow": [now_marketing, now_total],
    }


def weekday(day: int) -> str:
    return WEEKDAYS[day % 7]


RECIPE_ITEMS = {
    'Vqbpzomo9k67pEjqY+aXag==': 'ba:itemname_apple',
    'AKSV3auI1UySifPRajzUhQ==': 'ba:itemname_banana',
    'LScSWfyqVU+2BYQazKeF6g==': 'ba:itemname_beer',
    'N70Uz8bJ+0aByOA4lGaf6w==': 'ba:itemname_bottleofwine',
    'sicETTel+UWhOqmjeOsvg==': 'ba:itemname_burger',
    'GlhBaNljg0Oq4xtZhGXgWw==': 'ba:itemname_carrot',
    'zaHExU1rEqMKnESC27yhw==': 'ba:itemname_cheapflower',
    'w5GONqSNk63hwRC+mcKKw==': 'ba:itemname_cheapgift',
    'HwB9e2WlA0C40se8zQehSw==': 'ba:itemname_cheapjewelry',
    '2ovCFgDUpUaXYWlwGNBA9w==': 'ba:itemname_cheeseplatter',
    'spcAv9c2SU2D88vyBHT0iA==': 'ba:itemname_cigar',
    'SAgLVvhYkUaeLryoFEtneQ==': 'ba:itemname_cigarette',
    'vVvk67SwE0uGGv5fIFdfwQ==': 'ba:itemname_classiccheapfemaleclothing',
    'adOIn3ReSUaZtmeMVOJg1A==': 'ba:itemname_classiccheapmaleclothing',
    'xKnvtsotTE6OgAYki+7pKA==': 'ba:itemname_classicexpensivefemaleclothing',
    'dUXBvSJiU0KNFDdrLVMpg==': 'ba:itemname_classicexpensivemaleclothing',
    'UnFkOENySk2hnZTdhlEPpg==': 'ba:itemname_cottoncandy',
    'P+91dxSpz0OKelineyYEuA==': 'ba:itemname_croissant',
    'Rvh1C8xMXESQqWKUQSCWOQ==': 'ba:itemname_cupcake',
    '3yNOkxHO9E27pHTF0YMy8g==': 'ba:itemname_cupofcoffee',
    'W9bsOTPSikSpfETFfpNH0A==': 'ba:itemname_cupoftea',
    'vgwf6RZdUkW9MLRrCJ2hkA==': 'ba:itemname_donut',
    'IQ4tC7CP9k+Wopyn0nbSA==': 'ba:itemname_earbuds01',
    '+jtEirIs2kOlRwbuagYx8A==': 'ba:itemname_energydrink',
    '0qFyC0Rp1U60SX2LwuGkPg==': 'ba:itemname_expensiveflower',
    'YgXlaycnnUSE4szw6I9qiA==': 'ba:itemname_expensivegift',
    'RioodCXVJ0uweKLPcaRqCg==': 'ba:itemname_expensivejewelry',
    'nhhtNIgicEqvIvXIhAQrRA==': 'ba:itemname_frenchfries',
    '5l2skel6LEiY8GGwB3of5Q==': 'ba:itemname_freshfood',
    'LoeDjBhY9UuQEPZMEV6Kg==': 'ba:itemname_frozenfood',
    'tF96CwCLMUSHXzvmsiQfKA==': 'ba:itemname_haircareproduct',
    'buvcJRWqukKvDtwZVXyR6g==': 'ba:itemname_headphones01',
    '74dgjcxcn0OR0ow3QJK17g==': 'ba:itemname_hotdog',
    'tKUNVlztSEKQc9xc8sAB2Q==': 'ba:itemname_icecream',
    'La6MjfmikuX09StO8lrJA==': 'ba:itemname_kabob',
    '7+PPDCxINEWrWZm45OX14w==': 'ba:itemname_lettuce',
    'iCfnLPkwnkiYKcatlxDfw==': 'ba:itemname_limitededitionbook',
    'teJUZQgihU2Lw5eFGL8bYQ==': 'ba:itemname_margarita',
    'XMndnWD5o0SgWbgdUecVw==': 'ba:itemname_martini',
    'i7Bt1uozD0KhiKPIVvYYJw==': 'ba:itemname_moderncheapfemaleclothing',
    'PqztEZTuVEyfrK5vDJJJ1w==': 'ba:itemname_moderncheapmaleclothing',
    'GITZ2ncOGUaNEesypJrLcA==': 'ba:itemname_modernexpensivefemaleclothing',
    '+YCYRm8Ct0eqxFBFD1+2g==': 'ba:itemname_modernexpensivemaleclothing',
    'T4wN5+QR6ESpDVZRWvHdBg==': 'ba:itemname_motivationalbook',
    '3ItGMbz99kiYApVBzNOx5Q==': 'ba:itemname_novel',
    'bP2tJxM8mkO+wCyz0qvJQ==': 'ba:itemname_paperbag',
    '1gihrgudU2ONQuPlFWdiw==': 'ba:itemname_pear',
    'JRzqjt5DnE6AqblYhUZs+g==': 'ba:itemname_picturebook',
    'W7mF6tcfU28s1cul1SyQA==': 'ba:itemname_pizza',
    '6YfCHfTegUOawi8oiLevkw==': 'ba:itemname_popcorn',
    'cz8s5vseE+IgGDln04aA==': 'ba:itemname_salad',
    'Rp2iltH7ykyu6MuGVL1sEw==': 'ba:itemname_slushi',
    'D6O7ZfRxEalvxUZn9oRKg==': 'ba:itemname_smartphone1',
    'Ed0LZCclVUuWAFXFCbHPww==': 'ba:itemname_smartphone2',
    'GDEE2bJ1wUW1bjVasjoUqA==': 'ba:itemname_smartwatch1',
    'mFpiOPcgFUKtjFu2TYBUCg==': 'ba:itemname_smartwatch2',
    '0VvgxdL5d0u9CVp4UM9S8g==': 'ba:itemname_sodacan',
    'bUTw1MMrkkGI+pMiomsfWw==': 'ba:itemname_technicalmanual',
    'qBJy9M6lzUOH1e5CE9F9oA==': 'ba:itemname_tomato',
    '19B3VRBISkCOnEKtMQf7w==': 'ba:itemname_umbrella',
    '6FwXLAY4S0qEWikfkkX5iQ==': 'ba:itemname_whisky',
    'kg12iT+IjUKGsAvUFMFlCg==': 'ba:itemname_youngnovel',
}


_STATION_RE = re.compile(
    r"special \*employee station\* that requires employees with"
    r" \[([^\]]+)\]\(skill-([a-z0-9_]+)\)"
)
_CAPACITY_RE = re.compile(r"\*\*Customer Capacity:\*\*\s*([\d,]+)")
_ITEM_HELP_RE = re.compile(r"^help_(ba:itemname_[a-z0-9_]+)_content$")

_INGREDIENT_RE = re.compile(
    r"^\*\s*([\d,]+)\s*[Xx]\s*\[([^\]]+)\]\(products-([a-z0-9_]+)\)", re.M
)
_OUTPUT_RE = re.compile(r"^\*\s*([\d,]+)\s*\[([^\]]+)\]\(products-([a-z0-9_]+)\)", re.M)
_WORKSTATION_RE = re.compile(r"\[([^\]]+)\]\(furniture-([a-z0-9_]+)workstation\)")
_FURNITURE_RE = re.compile(r"\[([^\]]+)\]\(furniture-([a-z0-9_]+)\)")
_RECIPE_LINK_RE = re.compile(r"\[([^\]]+)\]\(recipes-([a-z0-9_]+)\)")

_BUSINESS_HELP_RE = re.compile(r"^help_(ba:businesstype_[a-z0-9_]+)_content$")
_SELLS_HEADER_RE = re.compile(r"Businesses of this type (?:primarily sell|can sell):")
_EXTRAS_HEADER_RE = re.compile(r"can additionally sell:")
_SOLD_ITEM_RE = re.compile(r"\[([^\]]+)\]\((?:products|fees)-([a-z0-9_]+)\)")

SERVICE_SKILL = "ba:skill_customerservice"
CLEANING_SKILL = "ba:skill_cleaning"
CLEANING_SHIFT = 0
STATION_SHIFT = 1

OFFICE_POST_RATE = 1

COMPUTER_GROUP_HELP = "help_ba:itemname_computergroup_content"


def _int(text: str) -> int:
    return int(text.replace(",", ""))


def _service_stations(names: Names) -> dict:
    out = {}
    for key, text in names.locale.items():
        match = _ITEM_HELP_RE.match(key)
        if not match:
            continue
        station = _STATION_RE.search(text)
        capacity = _CAPACITY_RE.search(text)
        if station and capacity:
            out[match.group(1)] = ("ba:skill_" + station.group(2), _int(capacity.group(1)))
    return out


_STATION_FEE_RE = re.compile(r"\]\(fees-([a-z0-9_]+)\)")


def _station_roles(stations: dict, names: Names | None) -> dict:
    if names is None:
        return {slug: skill for slug, (skill, _rate) in stations.items()}
    work = collections.defaultdict(lambda: collections.defaultdict(list))
    for slug, (skill, _rate) in stations.items():
        text = names.locale.get(f"help_{slug}_content", "")
        fees = frozenset(_STATION_FEE_RE.findall(text.split("purchased from")[0]))
        work[skill][fees].append(slug)
    out = {}
    for skill, groups in work.items():
        for rank, slugs in enumerate(sorted(groups.values(), key=min)):
            for slug in slugs:
                out[slug] = skill if rank == 0 else f"{skill}|{min(slugs)}"
    return out


def _requirement_roles(type_slug: str | None, stations: dict) -> dict:
    if type_slug not in VENUE_TYPES:
        return {}
    rules = ((load_store_rules().get("types") or {}).get(type_slug) or {}).get("rq") or ()
    groups = collections.defaultdict(set)
    for requirement in rules:
        by_skill = collections.defaultdict(list)
        for slug in requirement.get("i") or ():
            if slug in stations:
                by_skill[stations[slug][0]].append(slug)
        for skill, slugs in by_skill.items():
            groups[skill].add(tuple(sorted(slugs)))
    out = {}
    for skill, sets in groups.items():
        for rank, slugs in enumerate(sorted(sets)):
            for slug in slugs:
                out.setdefault(slug, skill if rank == 0 else f"{skill}|{slugs[0]}")
    return out


def _role_key(role: dict):
    return role.get("key", role["skill"])


def _station_role(station: dict):
    return station.get("role", station["skill"])


def _office_posts(names: Names) -> set:
    _head, _, options = names.locale.get(COMPUTER_GROUP_HELP, "").partition("Options include:")
    return {"ba:itemname_" + slug for _label, slug in _FURNITURE_RE.findall(options)}


def _recipes(names: Names) -> dict:
    out = {}
    for key, text in names.locale.items():
        if not (key.startswith("help_recipes_") and key.endswith("_content")):
            continue
        head, _, tail = text.partition("**Max Production Rate Per Hour:**")
        made = _OUTPUT_RE.findall(tail)
        if not made:
            continue
        rate, label, slug = made[0]
        station = _WORKSTATION_RE.search(head)
        out["ba:itemname_" + slug] = {
            "slug": "ba:itemname_" + slug,
            "item": label,
            "out": _int(rate),
            "workstation": station.group(2) if station else None,
            "ingredients": [
                {
                    "slug": "ba:itemname_" + ing,
                    "item": name,
                    "per": _int(amount),
                }
                for amount, name, ing in _INGREDIENT_RE.findall(head)
            ],
        }
    return out


def _type_catalogue_from_help(names: Names) -> dict:
    out = {}
    for key, text in names.locale.items():
        match = _BUSINESS_HELP_RE.match(key)
        if not match:
            continue
        header = _SELLS_HEADER_RE.search(text)
        if not header:
            continue
        block = text[header.end() :].lstrip("\n").split("\n\n", 1)[0]
        items = {"ba:itemname_" + slug for _, slug in _SOLD_ITEM_RE.findall(block)}
        if items:
            out[match.group(1)] = items
    return out


def _type_ranges(names: Names) -> tuple:
    ranges, goods = {}, set()
    for key, text in names.locale.items():
        match = _BUSINESS_HELP_RE.match(key)
        if not match:
            continue
        header = _SELLS_HEADER_RE.search(text)
        if not header:
            continue
        found = set()
        block = text[header.end():].lstrip("\n").split("\n\n", 1)[0]
        extra = _EXTRAS_HEADER_RE.search(text, header.end())
        if extra:
            block += "\n" + text[extra.end():].lstrip("\n").split("\n\n", 1)[0]
        for kind, slug in re.findall(r"\]\((products|fees)-([a-z0-9_]+)\)", block):
            found.add("ba:itemname_" + slug)
            if kind == "products":
                goods.add("ba:itemname_" + slug)
        if found:
            ranges[match.group(1)] = found
    return ranges, goods


def _workstations(names: Names) -> dict:
    out = {}
    for key, text in names.locale.items():
        match = re.match(r"^help_factory_workstation_([a-z0-9]+)_content$", key)
        if not match:
            continue
        machines, _, rest = text.partition("To an Assembly Machine")
        assembly, _, makes = rest.partition("can be used to create")
        out[match.group(1)] = {
            "slug": match.group(1),
            "name": f"{match.group(1).title()} Workstation",
            "machines": [n for n, _s in _FURNITURE_RE.findall(machines)],
            "assembly": [n for n, _s in _FURNITURE_RE.findall(assembly)],
            "makes": [n for n, _s in _RECIPE_LINK_RE.findall(makes)],
        }
    return out


def site_key(address) -> str:
    return f"{address[0]}#{address[1]}" if address else ""


RHYTHM_MIN_DAYS = 10
RHYTHM_MIN_WEEKS = 2
RHYTHM_MAX_STEP = 1.6
T_95 = {2: 12.71, 3: 4.30, 4: 3.18, 5: 2.78, 6: 2.57, 7: 2.45, 8: 2.36, 9: 2.31}
RHYTHM_RECENT_DAYS = 28


FIT_NOISE = 0.01
FIT_TIGHT = 0.05
FIT_ORDER = ["ok", "tight", "short"]
FIT_FLOOR = 5
COVER_NOISE_DAYS = 0.5
SHIPPED_WINDOW = 7
DELIVERY_LOG_SIZE = 60
PRICE_DAYS = 7
SHIPPED_MIN_DAYS = 3
LINE_STARVED = 0.75
FEED_SETTLED = 0.7
FEED_SLACK = 0.02
LIMIT_SLACK = 0.25
PILE_DAYS = 3
STAFF_HOURS = 168
STAFF_CRITICAL = 0.5
WS_PREFIX = "ba:factoryworkstationtype_"
FLAT_WEEK = {wd: 1.0 for wd in range(7)}
SUPPLY_MARGIN = 0.15
SUPPLY_ROUND_TO = 10
WHOLESALE_HOUR = 8
LASTS_WEEK = 7
LASTS_CAP = 60
SIZING_MODES = ("cap", "dem")
NODE_FIT = {"short": "short", "paused": "short", "noplan": "short",
            "tight": "tight", "stalled": "tight"}


def _fit(need: float, provision: float) -> str:
    if not need or not provision:
        return "ok"
    gap = need - provision
    if gap <= max(need * FIT_NOISE, FIT_FLOOR):
        return "ok"
    return "tight" if gap <= need * FIT_TIGHT else "short"


def _weekday_profile(points: list, last: int | None = None, end: int | None = None) -> list | None:
    values = {day: float(value) for day, value in points}
    if len(values) < RHYTHM_MIN_DAYS:
        return None

    baselines = {}
    for day, value in values.items():
        window = [values[d] for d in range(day - 3, day + 4) if d in values]
        if len(window) >= 5:
            baseline = sum(window) / len(window)
            if baseline > 0:
                baselines[day] = baseline

    ordered = sorted(baselines)
    if last:
        anchor = end if end is not None else max(values)
        ordered = [day for day in ordered if anchor - last <= day < anchor]
        baselines = {day: baselines[day] for day in ordered}
    for earlier, later in zip(ordered, ordered[1:]):
        step = baselines[later] / baselines[earlier]
        if step > RHYTHM_MAX_STEP or step < 1 / RHYTHM_MAX_STEP:
            return None

    indexed = collections.defaultdict(list)
    for day, baseline in baselines.items():
        indexed[day % 7].append(values[day] / baseline)

    if len(indexed) < 7 or sum(len(v) for v in indexed.values()) < RHYTHM_MIN_DAYS:
        return None
    if min(len(v) for v in indexed.values()) < RHYTHM_MIN_WEEKS:
        return None

    means = {wd: sum(v) / len(v) for wd, v in indexed.items()}
    signal = max(means.values()) - min(means.values())
    errors = [
        math.sqrt(sum((x - means[wd]) ** 2 for x in v) / (len(v) - 1)) / math.sqrt(len(v))
        for wd, v in indexed.items()
        if len(v) > 1
    ]
    noise = sum(errors) / len(errors) if errors else 0.0
    thinnest = min(len(v) for v in indexed.values())
    if signal <= T_95.get(thinnest, 2.26) * noise:
        return None
    return [
        {
            "day": WEEKDAYS[wd],
            "short": WEEKDAYS[wd][:3],
            "index": round(sum(indexed[wd]) / len(indexed[wd]) * 100),
            "n": len(indexed[wd]),
        }
        for wd in (1, 2, 3, 4, 5, 6, 0)
    ]


def _weeks(profile: list | None) -> int:
    return min((p["n"] for p in profile), default=0) if profile else 0


def _swing(profile: list | None) -> int:
    if not profile:
        return 0
    return max(p["index"] for p in profile) - min(p["index"] for p in profile)


def _peak_day(profile: list | None) -> str | None:
    return max(profile, key=lambda p: p["index"])["day"] if profile else None


def money(x: float) -> float:
    return round(float(x or 0), 2)


def _configured_price(value):
    return (round(value, 2) if type(value) in (int, float)
            and math.isfinite(value) and value >= 0 else None)


def _in_order(keys) -> list:
    return sorted(keys, key=lambda k: (k is None, str(k)))


def _frozen(table):
    if isinstance(table, dict):
        return {key: _frozen(value) for key, value in table.items()}
    return table


EMPTY_TYPE = "ba:businesstype_empty"
UNRENTABLE_BUILDINGS = ("residential", "special")

RENT_TRAFFIC_OFFSET = 30
RENT_RATES = {
    "Midtown": 0.02482,
    "Hell's Kitchen": 0.01468,
    "Murray Hill": 0.01020,
    "Garment District": 0.00734,
    "Lower Manhattan": 0.00621,
    "The Hamptons": 0.00568,
    "Industry City": 0.00566,
}
RENT_OFFICE_FACTOR = 1.033

DEPOSIT_FACTORS = {"lease": 62.84, "warehouse": 93.61}
DEPOSIT_ROUNDING = 10
DEPOSIT_MIN_FACTOR = 30
DEPOSIT_MAX_FACTOR = 300
DEPOSIT_TRANSACTION = "ba:transaction_deposit"

CAP_CATEGORIES = ("retail", "office", "cinema", "theater")
FALLBACK_CAPS = {
    "retail": {"A": 15, "C": 30, "D": 40, "M": 75},
    "office": {"A": 4, "C": 8, "D": 10, "J": 10, "K": 50},
    "cinema": {"S1": 150, "S2": 125, "S3": 100},
    "theater": {"R1": 200, "R2": 175, "R3": 150},
}
_CAP_SECTION_RE = re.compile(r"^\*\*([A-Za-z][A-Za-z /]*)\*\*$")
_CAP_SIZE_RE = re.compile(
    r"^\*\s*\*\*([A-Z]+)(\d+)\*\*:.*?/\s*([\d,]+)\s*customer capacity", re.I
)
VENUE_TYPES = {
    "ba:businesstype_cinema": "cinema",
    "ba:businesstype_theater": "theater",
}


def _cap_rows(names: Names):
    section = None
    for line in (names.locale.get("help_building_types_content") or "").split("\n"):
        line = line.strip()
        head = _CAP_SECTION_RE.match(line)
        if head:
            section = head.group(1).strip().lower()
            continue
        size = _CAP_SIZE_RE.match(line)
        if size and section in CAP_CATEGORIES:
            letter = size.group(1).upper()
            yield section, letter, letter + size.group(2), int(size.group(3).replace(",", ""))


def _door_caps(names: Names) -> dict:
    found: dict[str, dict[str, dict[str, int]]] = {}
    for section, letter, code, cap in _cap_rows(names):
        found.setdefault(section, {}).setdefault(letter, {})[code] = cap
    caps = {kind: dict(sizes) for kind, sizes in FALLBACK_CAPS.items()}
    for kind, letters in found.items():
        sizes = {}
        for letter, codes in sorted(letters.items()):
            if len(set(codes.values())) == 1:
                sizes[letter] = next(iter(codes.values()))
            else:
                sizes.update(sorted(codes.items()))
        caps[kind] = sizes
    return caps


def _size_cap(row: dict, caps: dict):
    if "layoutCapacity" in row:
        return row["layoutCapacity"]
    kind = caps.get(row.get("t"), {})
    if row.get("z") and row.get("v") is not None:
        exact = kind.get(f"{row['z']}{row['v']}")
        if exact is not None:
            return exact
    return kind.get(row.get("z"))


def _rent_estimate(row: dict, occupancy: dict | None = None, owned: bool = False) -> int | None:
    if occupancy and owned:
        return 0
    rate = RENT_RATES.get(HOOD_LABEL.get(hood_key(row)))
    if rate is None or not row.get("m") or row.get("t") == "residential":
        return None
    rent = row["m"] * (RENT_TRAFFIC_OFFSET + row["x"]) * rate
    if row.get("t") == "office":
        rent *= RENT_OFFICE_FACTOR
    vanilla = int(round(rent))
    return ba_mods.ee_rent(vanilla, row, occupancy, owned) if occupancy else vanilla


def _deposit_estimate(row: dict, rent: int | None, occupancy: dict | None = None,
                      owned: bool = False) -> int | None:
    if occupancy and owned:
        return 0
    if occupancy and rent is not None and occupancy["rent"]["rebalance"]:
        return rent * occupancy["depositDays"]
    if not rent:
        return None
    factor = DEPOSIT_FACTORS["warehouse" if row.get("t") == "warehouse" else "lease"]
    return int(round(rent * factor / DEPOSIT_ROUNDING)) * DEPOSIT_ROUNDING


def _deposit_check(save: Save, table: dict, occupancy: dict | None = None) -> dict:
    worst, paid_count = 0.0, 0
    owned = set()
    if occupancy:
        owned = {save.address(e.get("address")) for e in save.items(save.root.get("realEstate"))}
        owned.update(_address_of(r) for r in save.items(save.root.get("BuildingRegistrations"))
                     if r.get("BuildingOwnedByPlayer"))
    for tx in save.items(save.root.get("Transactions")):
        if tx.get("transactionType") != DEPOSIT_TRANSACTION:
            continue
        addr = save.address(tx.get("address"))
        if occupancy and addr in owned:
            continue
        row = table.get(addr) if addr else None
        if not row:
            continue
        rent = _rent_estimate(row, occupancy)
        estimate = _deposit_estimate(row, rent, occupancy)
        paid = abs(tx.get("amount") or 0)
        if not estimate or not paid:
            continue
        low, high = (10, 20) if occupancy and occupancy["rent"]["rebalance"] else (DEPOSIT_MIN_FACTOR, DEPOSIT_MAX_FACTOR)
        if not low <= paid / rent <= high:
            continue
        paid_count += 1
        worst = max(worst, abs(estimate - paid) / paid)
    return {"deposits": paid_count, "worst": round(worst, 4)}


def _rival_numbers(save: Save) -> dict:
    return {
        state["rivalId"]: number
        for number, state in enumerate(save.items(save.root.get("rivalStates")), 1)
        if state.get("rivalId")
    }


SPECIAL_RIVAL_NAMES = {
    "yXNH9hTIv0KhI5OI8be0A==": "Huang Guo",
    "jTnQhoNwhkuGDTnL6K0Sxw==": "Ingrid Schneider",
    "HJFtA8Jq+kOZ6KHWfS8PQ==": "Jessica Johnson",
    "ju1yVbREcE2B5ymg6q5tyA==": "Thierry Laurent Moreau",
}
_RIVAL_MESSAGE_RE = re.compile(r"^rivals_(.+)_[a-z0-9]+$")
OPENING_EVENT = 0


def _rival_names(save: Save, numbers: dict) -> dict:
    found = {}
    for state in save.items(save.root.get("specialRivalStates")):
        rival = state.get("rivalId")
        if not rival:
            continue
        if rival in SPECIAL_RIVAL_NAMES:
            found[rival] = SPECIAL_RIVAL_NAMES[rival]
            continue
        for key in save.items(state.get("sentMessageKeys")):
            match = _RIVAL_MESSAGE_RE.match(key or "")
            if match:
                found[rival] = match.group(1).replace("_", " ").title()
                break
        else:
            found[rival] = SPECIAL_RIVAL_NAMES.get(rival)

    registrations = {
        _address_of(reg): reg
        for reg in save.items(save.root.get("BuildingRegistrations"))
    }
    claimed = collections.defaultdict(set)
    for event in save.items(save.root.get("marketEvents")):
        if event.get("type") != OPENING_EVENT or not event.get("rivalName"):
            continue
        reg = registrations.get(save.address(event.get("address")))
        if not reg or not reg.get("businessOwnerRivalId"):
            continue
        if reg.get("creationDay") != event.get("startDay"):
            continue
        if reg.get("BusinessName") != event.get("businessName"):
            continue
        claimed[reg["businessOwnerRivalId"]].add(event["rivalName"])
    for rival, names_seen in claimed.items():
        if len(names_seen) == 1:
            found.setdefault(rival, next(iter(names_seen)))

    return {
        numbers[rival]: name
        for rival, name in found.items()
        if name and rival in numbers
    }


def _premises_status(reg: dict, row: dict) -> str:
    if reg.get("RentedByPlayer"):
        return "mine"
    kind = reg.get("businessTypeName")
    if kind and kind != EMPTY_TYPE and row.get("t") != "residential":
        return "rival" if reg.get("businessOwnerRivalId") else "service"
    if row.get("t") in UNRENTABLE_BUILDINGS:
        return "unavailable"
    return "vacant" if reg.get("AvailableForRent") else "unavailable"


def _premises_demand(market: dict) -> dict:
    hoods = market.get("hoods") or []
    out: dict[str, list] = {hood: [] for hood in hoods}
    for band in (market.get("types") or [], market.get("offices") or []):
        for row in band:
            slug = row["slug"]
            category = (
                "office" if slug in OFFICE_TYPES else VENUE_TYPES.get(slug, "retail")
            )
            for hood, cell in zip(hoods, row["cells"]):
                if not cell:
                    continue
                out[hood].append(
                    {
                        "slug": slug,
                        "type": row["type"],
                        "demand": cell["demand"],
                        "providers": cell["providers"],
                        "mine": bool(cell.get("here")),
                        "category": category,
                    }
                )
    return {hood: rows for hood, rows in out.items() if rows}


FLOOR_PLAN_KINDS = ("retail", "office", "warehouse", "cinema", "theater")


def _layout(row: dict) -> str | None:
    if row.get("layoutKnown") is False or row.get("t") not in FLOOR_PLAN_KINDS or row.get("v") is None:
        return None
    return f"{row['z']}{row['v']}"


def _takeover_estimate(save: Save, reg: dict, row: dict) -> float | None:
    if _premises_status(reg, row) != "rival":
        return None
    facts = load_item_prices().get("takeover") or {}
    if row.get("t") not in facts.get("types", []):
        return None
    layout = _layout(row)
    interior = reg.get("Layout")
    if not layout or not isinstance(interior, str) or not interior:
        return None
    key = f"{reg.get('businessTypeName')}|{layout}|{interior.lower()}"
    furniture = facts.get("layouts", {}).get(key)
    incomes = save.items(reg.get("dailyIncomes"))
    days = (save.deref(save.root.get("gameVariables")) or {}).get("daysPerYear")
    finite = lambda n: type(n) in (int, float) and math.isfinite(n)
    if not finite(furniture) or furniture < 0 or not incomes or not all(map(finite, incomes)):
        return None
    if not finite(days) or days <= 0:
        return None
    try:
        earnings = _f32(_f32(_f32(sum(incomes) / len(incomes)) * _f32(days)) * 3)
        value = _f32(max(earnings, 0) + furniture)
    except OverflowError:
        return None
    return round(value, 2) if math.isfinite(value) else None


def _premises(save: Save, names: Names, market: dict, estate: dict | None = None,
              mod_rules: ModRules | None = None) -> dict:
    """Every building in the city, with what it would cost and what it holds.

    One row per registration the static table places. A couple of addresses in
    some saves are registered but missing from the table; they are dropped
    rather than guessed at. A listing's `payback` is the days its rent at the
    best price, full, plus any rent the purchase ends, takes to repay the asking
    price (Real estate's rule, at `estate`'s rent multiplier; 1 without one).
    """
    import ba_facts
    mult = estate["mult"]["value"] if estate else 1
    per_year = estate["perYear"] if estate else _days_per_year(save.deref(save.root.get("gameVariables")))
    rent_paid = _rent_paid(save)
    table = load_buildings(save)
    occupancy = (mod_rules or ModRules(save)).occupancy
    ee_leases = {tuple(a) for a in occupancy["rent"]["leaseKeys"]} if occupancy else set()
    ee_deposits = collections.defaultdict(list)
    if occupancy:
        for tx in save.items(save.root.get("Transactions")):
            if tx.get("transactionType") == DEPOSIT_TRANSACTION:
                ee_deposits[save.address(tx.get("address"))].append(abs(tx.get("amount") or 0))
    caps = _door_caps(names)
    rivals = _rival_numbers(save)
    bought = {
        addr
        for addr in (save.address(e.get("address")) for e in save.items(save.root.get("realEstate")))
        if addr
    }
    buildings, deviations = [], []
    for reg in save.items(save.root.get("BuildingRegistrations")):
        addr = _address_of(reg)
        row = table.get(addr)
        if not row:
            continue
        quote = ba_facts.lease_quote(row) if "newLease" in row else None
        rent = (quote["rentCents"] / 100 if quote else None) if "newLease" in row else _rent_estimate(row)
        deposit = (quote["depositCents"] / 100 if quote else None) if "newLease" in row else _deposit_estimate(row, rent)
        if occupancy:
            rent = _rent_estimate(row, occupancy, addr in bought or reg.get("BuildingOwnedByPlayer", False))
            deposit = _deposit_estimate(row, rent, occupancy, addr in bought or reg.get("BuildingOwnedByPlayer", False))
        if "newLease" not in row and ba_economy.report(save, "hart") is not None:
            rent_module = ba_economy.module(save, "hart", "rent")
            if rent_module["status"] != "disabled" and not (rent_module["status"] == "ready" and rent_module["data"]["state"]["effective"] is False):
                rent, deposit = None, None
        status = _premises_status(reg, row)
        kind = reg.get("businessTypeName")
        occupant = None
        if kind and kind != EMPTY_TYPE:
            occupant = {
                "name": reg.get("BusinessName") or "",
                "type": names.label(kind, ""),
                "typeSlug": kind,
            }
        landlord = reg.get("buildingOwnerRivalId")
        owner = "you" if addr in bought else ("rival" if landlord else "city")
        buildings.append(
            {
                "key": site_key(addr),
                "address": f"{addr[1]} {names.street(addr[0])}",
                "hood": hood_key(row),
                "type": row["t"],
                "size": row["z"],
                "layout": _layout(row),
                **({"layoutKnown": row["layoutKnown"]} if "layoutKnown" in row else {}),
                "m2": row["m"],
                **({"factsSource": row["factsSource"]} if "factsSource" in row else {}),
                **({"factsUnavailable": True} if row.get("factsUnavailable") else {}),
                **({"marketingUnavailable": True} if row.get("marketingUnavailable") else {}),
                **({"marketingRules": {k: row["marketingRules"][k] for k in ("reachMultiplier", "strength")}}
                   if row.get("marketingRules") else {}),
                "traffic": row["x"],
                "cap": _size_cap(row, caps),
                "rent": rent,
                "deposit": deposit,
                **({"ee": {"vanillaRent": _rent_estimate(row) if rent is not None else None,
                            "multiplier": ba_mods.ee_multiplier(row),
                            "owned": addr in bought or bool(reg.get("BuildingOwnedByPlayer")),
                            "checkLease": addr in ee_leases,
                            "deposits": ee_deposits.get(addr, []) if addr not in bought and not reg.get("BuildingOwnedByPlayer") else [],
                            "paidRent": reg.get("RentPerDay") if reg.get("RentedByPlayer") else None}}
                   if occupancy else {}),
                **({"leaseBasis": quote["basis"] if quote else "unavailable"} if "newLease" in row else {}),
                **({"signedDeposit": row["signedDepositCents"] / 100} if "signedDepositCents" in row else {}),
                "takeoverPrice": _takeover_estimate(save, reg, row),
                "status": status,
                "occupant": occupant,
                "owner": owner,
                "ownerRival": rivals.get(landlord) if owner == "rival" else None,
                "occupantRival": rivals.get(reg.get("businessOwnerRivalId")),
            }
        )
        paid = reg.get("RentPerDay") or 0
        if reg.get("RentedByPlayer") and rent and paid > 0 and (not occupancy or addr in ee_leases):
            deviations.append(abs(rent - paid) / paid)
    buildings.sort(key=lambda b: b["key"])

    for_sale = []
    for entry in save.items(save.root.get("buildingsForSale")):
        addr = save.address(entry.get("address"))
        row = table.get(addr) if addr else None
        if not row:
            continue
        for_sale.append(
            {
                "key": site_key(addr),
                "address": f"{addr[1]} {names.street(addr[0])}",
                "hood": hood_key(row),
                "type": row["t"],
                "size": row["z"],
                "layout": _layout(row),
                **({"layoutKnown": row["layoutKnown"]} if "layoutKnown" in row else {}),
                "m2": row["m"],
                **({"factsSource": row["factsSource"]} if "factsSource" in row else {}),
                **({"factsUnavailable": True} if row.get("factsUnavailable") else {}),
                **({"marketingUnavailable": True} if row.get("marketingUnavailable") else {}),
                **({"marketingRules": {k: row["marketingRules"][k] for k in ("reachMultiplier", "strength")}}
                   if row.get("marketingRules") else {}),
                "price": int(round(entry.get("buildingPrice") or 0)),
                "payback": None if _is_villa(row) or not row.get("q") else _estate_payback(
                    entry.get("buildingPrice") or 0, _listing_income(row, mult), rent_paid.get(addr, 0),
                    _property_tax_day(row, row["q"], per_year)),
            }
        )
    for_sale.sort(key=lambda b: b["key"])

    return {
        "buildings": buildings,
        "rivals": len(rivals),
        "rivalNames": _rival_names(save, rivals),
        "forSale": for_sale,
        "demand": _premises_demand(market),
        "rent": {
            **({"economyExpansion": occupancy} if occupancy else {}),
            "constant": RENT_TRAFFIC_OFFSET,
            "rates": {key: RENT_RATES[label] for key, label in HOOD_LABEL.items() if label in RENT_RATES},
            "officeFactor": RENT_OFFICE_FACTOR,
            "check": {
                "leases": len(deviations),
                "worst": round(max(deviations), 4) if deviations else 0,
            },
            "deposit": {
                "factors": dict(DEPOSIT_FACTORS),
                "check": _deposit_check(save, table, occupancy),
            },
        },
        "caps": caps,
    }


REAL_ESTATE_BASE = 20554
REAL_ESTATE_RENT = 0.00056
REAL_ESTATE_HOODS = {
    "midtown": 2.2, "hellskitchen": 1.3, "murrayhill": 0.9, "garmentdistrict": 0.65,
    "lowermanhattan": 0.55, "industrycity": 0.5, "thehamptons": 0.5,
}
REAL_ESTATE_TYPES = {
    "retail": 1.0, "office": 0.75, "residential": 1.5, "warehouse": 0.5,
    "cinema": 1.0, "theater": 1.0, "special": 0.0,
}
VILLA_SIZE = "T"
PROPERTY_TAX_PER_SQM = 3.5
UNLISTED_OFFER = 1.01
FILL_STEP = 0.21 * 4.5
GAIN_SHARE, GAIN_FLOOR = 0.05, 100
TAX_DEDUCTIBLE_TYPES = frozenset({"retail", "office", "cinema", "theater", "warehouse"})
TAX_THRESHOLD = 150_000
TAX_RECURRING_PREFIXES = ("tax_", "econoview_", "ba:transaction_", "oc:tax_expense_")
TAX_ONCE_KEYS = ("tax_vehicle",)


def _recurring_deduction(key) -> bool:
    key = str(key or "")
    return key.startswith(TAX_RECURRING_PREFIXES) and not key.startswith(TAX_ONCE_KEYS)


TAX_PICK_SLACK = 0.002
TAX_EVE_SHARE, TAX_EVE_FLOOR = 0.01, 10_000


_F32 = struct.Struct("<f")


def _f32(value: float) -> float:
    return _F32.unpack(_F32.pack(value))[0]


def _estate_market(row: dict) -> float | None:
    kind = REAL_ESTATE_TYPES.get(row.get("t"))
    hood = REAL_ESTATE_HOODS.get(row.get("h"))
    traffic = row.get("x")
    if not kind or hood is None or traffic is None:
        return None
    price = _f32(_f32(REAL_ESTATE_BASE) * _f32(kind))
    price = _f32(price * _f32(hood))
    if row.get("t") == "residential":
        return _f32(price - _f32(price * min(traffic - 30, 0) / 100.0))
    return _f32(price * (_f32(1.3) - (100 - traffic) / 100.0))


def _market_rent(row: dict) -> float | None:
    price = _estate_market(row)
    return _f32(price * _f32(REAL_ESTATE_RENT)) if price else None


def _below_market(price: float, market_rent: float) -> bool:
    return _f32(price) < market_rent


def _best_price(market_rent: float) -> float:
    cents = math.floor(market_rent * 100) + 1
    while cents > 0 and not _below_market(cents / 100, market_rent):
        cents -= 1
    return cents / 100


def _property_tax_day(row: dict, sqm: float, per_year: int) -> float:
    return (sqm * REAL_ESTATE_TYPES.get(row.get("t"), 0) * REAL_ESTATE_HOODS.get(row.get("h"), 0)
            * PROPERTY_TAX_PER_SQM / (per_year or DAYS_PER_YEAR))


def _is_villa(row: dict) -> bool:
    return row.get("h") == "thehamptons" and row.get("z") == VILLA_SIZE


def _fill_days(occupancy: float, ceiling: int = 100) -> int:
    if occupancy >= ceiling:
        return 0
    return int(5 * round((ceiling - occupancy) / FILL_STEP / 5))


def _listing_income(row: dict, mult: float) -> float:
    rent = _market_rent(row)
    if _is_villa(row) or not rent or not row.get("q"):
        return 0.0
    return _best_price(rent) * row["q"] * mult


def _estate_payback(price, income: float, saves: float, tax: float) -> int | None:
    net = income + saves - tax
    return round(price / net) if price and net > 0 else None


def _rent_multiplier(save: Save, owned: list, last: dict | None, mods: dict) -> dict:
    ratios = []
    for entry, _row, sqm, occ, _ceiling in owned:
        paid = (last or {}).get(save.address(entry.get("address")))
        formula = (entry.get("pricePerSqm") or 0) * sqm * occ / 100
        if paid and formula > 0:
            ratios.append(paid / formula)
    if ratios:
        ratios.sort()
        mid = len(ratios) // 2
        value = ratios[mid] if len(ratios) % 2 else (ratios[mid - 1] + ratios[mid]) / 2
        return {"value": round(value, 3), "source": "measured", "buildings": len(ratios)}
    if mods.get("economyExpansion"):
        return {"value": float(ba_mods.ECONOMY_RENT_FACTOR), "source": "mod", "buildings": 0}
    return {"value": 1.0, "source": "game", "buildings": 0}


def _estate_owned(save: Save, names: Names, mods: dict) -> dict:
    root = save.root
    table = load_buildings(save)
    per_year = _days_per_year(save.deref(root.get("gameVariables")))
    rented = {_address_of(r): r for r in save.items(root.get("BuildingRegistrations")) if r.get("RentedByPlayer")}
    summaries = sorted(save.items(root.get("financialSummaries")), key=lambda s: s.get("dayNumber") or 0)
    paid_by_day = []
    for summary in summaries:
        day_paid = {}
        for st in save.items(summary.get("realEstateStatements")):
            addr = save.address(st.get("Address"))
            if addr:
                day_paid[addr] = (day_paid.get(addr) or 0) + (st.get("Amount") or 0)
        paid_by_day.append((summary.get("dayNumber"), day_paid))
    owned, villas = [], 0
    for entry in save.items(root.get("realEstate")):
        addr = save.address(entry.get("address"))
        row = table.get(addr) if addr else None
        if not row:
            continue
        if _is_villa(row):
            villas += 1
            continue
        sqm = entry.get("totalSqm") or row.get("q") or 0
        unit = row.get("m") or 0
        ceiling = 100 - (round(unit / sqm) if addr in rented and sqm else 0)
        occ = min(round(entry.get("occupancy") or 0), ceiling)
        owned.append((entry, row, sqm, occ, ceiling))
    last = paid_by_day[-1][1] if paid_by_day else None
    mult = _rent_multiplier(save, owned, last, mods)
    k = mult["value"]
    rows = []
    for entry, row, sqm, occ, ceiling in owned:
        addr = save.address(entry.get("address"))
        price = entry.get("pricePerSqm") or 0
        days = entry.get("daysUntilUpdatingPricePerSqm") or 0
        pending = entry.get("pendingPricePerSqm") if days > 0 else None
        holds = pending if pending is not None else price
        market = _market_rent(row)
        best = _best_price(market)
        now = price * sqm * occ / 100 * k
        at_holds = holds * sqm * occ / 100 * k
        full = best * sqm * ceiling / 100 * k
        over = not _below_market(holds, market)
        gain = full - at_holds if over else (best - holds) * sqm * ceiling / 100 * k
        tax = _property_tax_day(row, sqm, per_year)
        paid = entry.get("purchasePrice")
        risk = over and occ >= ceiling
        flag = risk or (gain >= GAIN_FLOOR and gain >= GAIN_SHARE * now)
        hist = []
        for _day, day_paid in paid_by_day:
            amount = day_paid.get(addr)
            value = None
            if amount is not None and price > 0 and sqm:
                share = amount / (price * sqm * k) * 100
                if abs(share - round(share)) < 0.01 and 0 <= round(share) <= 100:
                    value = int(round(share))
            hist.append(value)
        rows.append({
            "key": site_key(addr), "address": names.addr(addr), "hood": hood_key(row),
            "type": row.get("t"), "size": row.get("z"), "sqm": sqm,
            "occ": occ, "max": ceiling,
            "price": round(price, 2), "pending": round(pending, 2) if pending is not None else None,
            "pendingRaw": round(entry.get("pendingPricePerSqm") or 0, 2),
            "under": not over,
            "days": days if pending is not None else 0,
            "market": round(market, 4), "best": best,
            "now": money(now), "full": money(full), "gain": money(gain),
            "payback": _estate_payback(paid, full, 0, tax),
            "paid": money(paid) if paid is not None else None, "bought": entry.get("purchaseDay"),
            "tax": money(tax), "fill": _fill_days(occ, ceiling),
            "rented": addr in rented, "flag": flag, "risk": risk,
            "hist": hist,
        })
    rows.sort(key=lambda r: (not r["flag"], r["risk"], -r["gain"], r["key"]))
    return {
        "rows": rows, "villas": villas, "mult": mult, "perYear": per_year,
        "histFrom": paid_by_day[0][0] if paid_by_day else None,
    }


def _tax_period(save: Save, mod_rules: ModRules | None = None) -> dict:
    mod_rules = mod_rules or ModRules(save)
    root = save.root
    gv = save.deref(root.get("gameVariables")) or {}
    per_year = _days_per_year(gv)
    if not isinstance(per_year, int) or per_year < 1:
        per_year = DAYS_PER_YEAR
    day = root.get("Day") or 0
    if not isinstance(day, int) or day < 0:
        day = 0
    tax_day = (day // per_year + 1) * per_year
    start = tax_day - per_year + 1
    sales, held, trading = 0.0, set(), set()
    for summary in save.items(root.get("financialSummaries")):
        number = (summary or {}).get("dayNumber")
        if not isinstance(number, int) or not start <= number <= tax_day:
            continue
        held.add(number)
        statements = save.items(summary.get("businessIncomeStatements"))
        if statements:
            trading.add(number)
        for st in statements:
            sales += (st or {}).get("TotalSales") or 0
    gambling = max((root.get("CurrentTaxPeriodGamblingWinnings") or 0)
                   - (root.get("CurrentTaxPeriodGamblingLosses") or 0), 0)
    street_food = mod_rules.street_food
    food_days = mod_rules.street_food_days
    food_today = 0.0
    for entry in food_days:
        if start <= entry["day"] <= tax_day:
            sales += entry.get("revenueCents", 0) / 100
            if entry["day"] == day:
                food_today += entry.get("revenueCents", 0) / 100
            if entry["day"] < day:
                held.add(entry["day"])
                trading.add(entry["day"])
    food_rent = sum(v.get("commissaryRentCents", 0) for entry in food_days
                    if start <= entry["day"] <= tax_day for v in entry.get("byVehicle", [])) / 100
    recurring = once = 0.0
    unclassified_mod_deductions = []
    for row in save.items(root.get("currentTaxPeriodDeductibleExpenses")):
        amount = abs((row or {}).get("amount") or 0)
        label = (row or {}).get("key")
        semantic = mod_rules.deduction(label)
        if mod_rules.is_commissary_expense((row or {}).get("key")):
            rent = min(amount, food_rent)
            recurring += rent
            once += amount - rent
            food_rent -= rent
        elif semantic == "recurring" or (semantic is None and _recurring_deduction(label)):
            recurring += amount
        else:
            once += amount
            if (mod_rules.report("rlo") is not None and amount
                    and (semantic == "unknown" or (semantic is None
                                                   and not str(label or "").startswith(TAX_ONCE_KEYS)))):
                unclassified_mod_deductions.append(str(label or ""))
    fresh = day < start
    midnights = day - start + 1
    if fresh:
        sales_end, deduct_end = sales, recurring + once
    else:
        days = sum(1 for n in held if trading and n >= min(trading))
        finished_sales = sales - food_today
        sales_end = finished_sales + (finished_sales / days * (tax_day - day) if days else 0.0)
        deduct_end = once + recurring * per_year / midnights
    result = {
        "day": day, "taxDay": tax_day, "start": start, "left": tax_day - day, "perYear": per_year,
        "rate": gv.get("taxPercentage") or 0, "sales": sales, "salesEnd": sales_end,
        "gambling": gambling, "deductions": recurring + once, "deductionsEnd": deduct_end,
        "fresh": fresh,
    }
    if street_food and street_food["status"] != "ready":
        result["unavailable"] = "streetFood"
    if mod_rules.report("rlo") is not None:
        outside = mod_rules.data("rlo", "outsideStatements")
        reasons = (["unclassified-mod-deductions"] if unclassified_mod_deductions else [])
        if outside is None and mod_rules.module("rlo", "outsideStatements")["status"] != "disabled":
            reasons.append("mod-tax-observations-unavailable")
        elif outside is not None and outside["taxEffectsOutsideNativeForecast"]:
            result["taxEffects"] = outside["taxEffectsOutsideNativeForecast"]
            reasons.append("mod-tax-effects-outside-native-forecast")
        if reasons:
            result["projectionIncomplete"] = reasons
        if unclassified_mod_deductions:
            result["unclassifiedDeductions"] = sorted(set(unclassified_mod_deductions))
    return result


TAX_PICK_NODES = 20_000


def _tax_pick(items, target, slack):
    if target == 0 or not items or slack >= target:
        return [], 0
    ordered = sorted((item for item in items if item[1] <= target),
                     key=lambda item: (-item[1], item[0]))
    n = len(ordered)
    if not n:
        return [], 0
    prices = [price for _, price in ordered]
    suffix = [0] * (n + 1)
    for i in range(n - 1, -1, -1):
        suffix[i] = suffix[i + 1] + prices[i]

    if suffix[0] <= target:
        threshold = suffix[0] - slack
        total = 0
        keys = []
        for key, price in ordered:
            if total >= threshold:
                break
            keys.append(key)
            total += price
        return keys, total

    totals = [-1] * (n + 1)
    paths = [None] * (n + 1)
    totals[0] = 0
    totals[1] = prices[0]
    paths[1] = (0, None)
    best = prices[0]

    left, right = 0, n - 1
    while left < right:
        total = prices[left] + prices[right]
        if total > target:
            left += 1
        else:
            if total > totals[2]:
                totals[2] = total
                paths[2] = (right, (left, None))
                best = max(best, total)
            right -= 1

    total = count = 0
    path = None
    for i, price in enumerate(prices):
        if total + price <= target:
            total += price
            count += 1
            path = (i, path)
            if total > totals[count]:
                totals[count], paths[count] = total, path
                best = max(best, total)

    stack = [(0, 0, 0, None)]
    remaining = min(1 << (n + 1), TAX_PICK_NODES * 4) if n <= 16 else TAX_PICK_NODES
    while stack and remaining:
        i, total, count, path = stack.pop()
        remaining -= 1
        if i == n or total + suffix[i] < best - slack:
            continue
        stack.append((i + 1, total, count, path))
        added = total + prices[i]
        if added <= target:
            next_count = count + 1
            next_path = (i, path)
            if added > totals[next_count]:
                totals[next_count], paths[next_count] = added, next_path
                best = max(best, added)
            stack.append((i + 1, added, next_count, next_path))

    threshold = best - slack
    count = next(i for i, total in enumerate(totals) if total >= threshold)
    indices = []
    path = paths[count]
    while path is not None:
        i, path = path
        indices.append(i)
    indices.sort()
    return [ordered[i][0] for i in indices], totals[count]


def _tax_shelter(save: Save, period: dict, candidates: list) -> dict:
    cash = save.root.get("Money") or 0
    base_now = max(0.0, period["sales"] + period["gambling"] - period["deductions"])
    base = max(0.0, period["salesEnd"] + period["gambling"] - period["deductionsEnd"])
    assessed = not period.get("unavailable") and not period.get("projectionIncomplete") and not period["fresh"] and period["salesEnd"] + period["gambling"] >= TAX_THRESHOLD
    target = int(max(0.0, min(cash, base))) if assessed else 0
    pick, spend = _tax_pick(candidates, target, int(target * TAX_PICK_SLACK)) if target else ([], 0)
    rate = period["rate"]
    result = {
        "rate": rate, "taxDay": period["taxDay"], "left": period["left"], "perYear": period["perYear"],
        "cash": money(cash),
        "sales": money(period["sales"]), "salesEnd": money(period["salesEnd"]),
        "gambling": money(period["gambling"]),
        "deductions": money(period["deductions"]), "deductionsEnd": money(period["deductionsEnd"]),
        "base": money(base_now), "baseEnd": money(base),
        "threshold": TAX_THRESHOLD, "assessed": assessed,
        "target": target, "bound": "cash" if cash <= base else "base",
        "pick": pick, "spend": spend, "saves": money(spend * rate / 100),
        "after": money(cash - spend),
    }
    if period.get("unavailable"):
        result["unavailable"] = period["unavailable"]
    for field in ("projectionIncomplete", "taxEffects", "unclassifiedDeductions"):
        if field in period:
            result[field] = period[field]
    return result


def _rent_paid(save: Save) -> dict:
    rent = {}
    for reg in save.items(save.root.get("BuildingRegistrations")):
        if reg.get("RentedByPlayer") and (reg.get("RentPerDay") or 0) > 0:
            rent[_address_of(reg)] = reg.get("RentPerDay")
    return rent


def _estate_buy(save: Save, names: Names, estate: dict) -> list:
    root = save.root
    table = load_buildings(save)
    k, per_year = estate["mult"]["value"], estate["perYear"]
    own = {save.address(e.get("address")) for e in save.items(root.get("realEstate"))}
    rent = _rent_paid(save)
    listed = {}
    for entry in save.items(root.get("buildingsForSale")):
        addr = save.address(entry.get("address"))
        if addr and addr not in own:
            listed[addr] = entry.get("buildingPrice") or 0
    rows = []
    for addr in _in_order(set(listed) | (set(rent) - own)):
        row = table.get(addr)
        price_sqm = _estate_market(row) if row else None
        if not price_sqm or not row.get("q"):
            continue
        sqm = row["q"]
        villa = _is_villa(row)
        price = listed[addr] if addr in listed else sqm * price_sqm * UNLISTED_OFFER
        income = _listing_income(row, k)
        saves = rent.get(addr, 0)
        tax = _property_tax_day(row, sqm, per_year)
        rows.append({
            "key": site_key(addr), "address": names.addr(addr), "hood": hood_key(row),
            "type": row["t"], "size": row.get("z"), "sqm": sqm,
            "price": int(round(price)), "listed": addr in listed,
            "income": money(income), "saves": money(saves), "tax": money(tax),
            "payback": None if villa else _estate_payback(price, income, saves, tax),
            "deductible": row["t"] in TAX_DEDUCTIBLE_TYPES and not villa, "villa": villa,
        })
    return rows


def _tax_eve(tax: dict | None) -> bool:
    if not tax or tax["left"] != 1 or tax["spend"] <= 0:
        return False
    return tax["saves"] >= min(TAX_EVE_SHARE * max(tax["cash"], 0), TAX_EVE_FLOOR)


def _estate_counts(estate: dict) -> dict:
    rows = [r for r in estate["rows"] if r["flag"]]
    return {
        "owned": len(estate["rows"]),
        "flagged": len(rows),
        "gain": money(sum(r["gain"] for r in rows)),
        "taxEve": _tax_eve(estate.get("tax")),
    }


def _estate_notes(estate: dict | None) -> list:
    if not estate:
        return []
    out = []
    rows = estate["rows"]
    flagged = [r for r in rows if r["flag"]]
    if flagged:
        gain = sum(r["gain"] for r in flagged)
        top = sorted(flagged, key=lambda r: (-r["gain"], r["key"]))[:3]
        text = (msg("f.rentprice", {"one": "{n} building priced off its best rent · +{w:$}/day",
                                    "other": "{n} buildings priced off their best rent · +{w:$}/day"},
                    n=len(flagged), w=gain) if gain > 0 else
                msg("f.rentprice.risk", {"one": "{n} building priced off its best rent · {w:$}/day",
                                         "other": "{n} buildings priced off their best rent · {w:$}/day"},
                    n=len(flagged), w=gain))
        out.append(_finding(
            "info", msg("f.site.estate", "Real estate"), "rentprice", text,
            worth=gain,
            ev={"now": money(sum(r["now"] for r in rows)), "full": money(sum(r["full"] for r in rows)),
                "n": len(flagged),
                "top": [{"key": r["key"], "address": r["address"], "hood": r["hood"],
                         "price": r["pending"] if r["pending"] is not None else r["price"],
                         "best": r["best"], "gain": r["gain"]} for r in top]},
        ))
    tax = estate.get("tax")
    if _tax_eve(tax):
        n = len(tax["pick"])
        out.append(_finding(
            "warn", msg("f.site.buy", "Buy a building"), "taxeve",
            msg("f.taxeve", {"one": "Tax day tomorrow: buy {n} building for {spend:$}, tax −{saves:$}. "
                                    "Cash {cash:$}, {after:$} left after",
                             "other": "Tax day tomorrow: buy {n} buildings for {spend:$}, tax −{saves:$}. "
                                      "Cash {cash:$}, {after:$} left after"},
                n=n, spend=tax["spend"], saves=tax["saves"], cash=tax["cash"], after=tax["after"]),
            always=True,
            ev={"bound": tax["bound"], "day": tax["taxDay"]},
        ))
    return out


def _real_estate(save: Save, names: Names, estate: dict, mod_rules: ModRules | None = None) -> dict:
    buy = estate.get("buy")
    if buy is None:
        buy = estate["buy"] = _estate_buy(save, names, estate)
    tax = estate.get("tax")
    if tax is None:
        candidates = [(b["key"], b["price"]) for b in buy if b["listed"] and b["deductible"]]
        tax = estate["tax"] = _tax_shelter(save, _tax_period(save, mod_rules), candidates)
    return {
        "owned": estate["rows"], "villas": estate["villas"], "mult": estate["mult"],
        "histFrom": estate["histFrom"], "buy": buy, "tax": tax,
    }


RIVAL_BUILDING_TYPES = frozenset({"retail", "office", "cinema", "theater"})
RIVAL_NULL_TYPES = frozenset({"retail", "office"})
RIVAL_WINDOW = 7
RIVALRY_TIE = 1.0
RIVALRY_STRIP = 15


def _rival_building_type(reg: dict, table: dict) -> str | None:
    row = table.get(_address_of(reg))
    if row:
        return row.get("t")
    kind = reg.get("businessTypeName")
    if kind in OFFICE_TYPES:
        return "office"
    if kind in VENUE_TYPES:
        return VENUE_TYPES[kind]
    return "retail" if kind in RETAIL_TYPES else None


def _rival_weekly_incomes(save: Save) -> dict:
    table = load_buildings(save)
    owned = collections.defaultdict(list)
    for reg in save.items(save.root.get("BuildingRegistrations")):
        rival = reg.get("businessOwnerRivalId")
        if not rival or reg.get("RentedByPlayer"):
            continue
        kind = _rival_building_type(reg, table)
        if kind in RIVAL_BUILDING_TYPES:
            owned[rival].append((kind, reg.get("dailyIncomes")))
    weekly = {}
    for state in save.items(save.root.get("rivalStates")):
        rival = state.get("rivalId")
        if not rival:
            continue
        sites = owned.get(rival, [])
        if any(kind in RIVAL_NULL_TYPES and incomes is None for kind, incomes in sites):
            weekly[rival] = 0.0
            continue
        weekly[rival] = float(sum(
            sum(v or 0 for v in save.items(incomes)[-RIVAL_WINDOW:]) for _kind, incomes in sites
        ))
    return weekly


def _player_weekly_income(profits: dict, day: int) -> float:
    return float(sum(profits.get(day - back, 0) for back in range(1, RIVAL_WINDOW + 1)))


def _trusted_rival_history(save: Save, state: dict) -> tuple[dict, bool]:
    entries = []
    for entry in save.items(state.get("weeklyIncomeHistory")):
        day, value = entry.get("m_Item1"), entry.get("m_Item2")
        if isinstance(day, int) and isinstance(value, (int, float)):
            entries.append((day, float(value)))
    filled = 0
    while filled + 1 < len(entries) and entries[filled + 1][0] < entries[filled][0]:
        filled += 1
    trusted = entries[:1] + entries[filled + 1:] if filled else entries
    return dict(trusted), bool(filled)


def _rival_standing(you: float, rivals: dict, numbers: dict) -> dict:
    above = sum(1 for v in rivals.values() if v - you >= RIVALRY_TIE)
    tied = sum(1 for v in rivals.values() if abs(v - you) < RIVALRY_TIE)
    best = min(rivals, key=lambda r: (-rivals[r], numbers.get(r, 0), r)) if rivals else None
    top = rivals[best] if best else 0.0
    return {
        "rank": 1 + above,
        "tied": tied,
        "first": above == 0 and tied == 0,
        "you": money(you),
        "top": money(top),
        "gap": money(you - top),
        "best": best,
    }


def _rivalry_backfill(save: Save, profits: dict, day: int, numbers: dict) -> dict:
    rivals_seen = [(state["rivalId"], _trusted_rival_history(save, state))
                   for state in save.items(save.root.get("rivalStates")) if state.get("rivalId")]
    out = {}
    for past in range(max(2, day - RIVAL_WINDOW + 1), day):
        rivals, known = {}, True
        for rival, (trusted, filled) in rivals_seen:
            if past in trusted:
                rivals[rival] = trusted[past]
            elif filled or (trusted and min(trusted) < past):
                known = False
                break
        if known and rivals:
            out[past] = _rival_standing(_player_weekly_income(profits, past), rivals, numbers)
    return out


def _rivalry_record(standing: dict, source: str) -> dict:
    return {"rank": standing["rank"], "tied": standing["tied"], "first": standing["first"],
            "gap": standing["gap"], "src": source}


def _rivalry(save: Save, summaries: list, history, character: str, day: int) -> dict | None:
    weekly = _rival_weekly_incomes(save)
    if not weekly:
        return None
    numbers = _rival_numbers(save)
    profits = {s["dayNumber"]: s.get("totalProfit") or 0 for s in summaries}
    today = _rival_standing(_player_weekly_income(profits, day), weekly, numbers)
    earlier = {d: _rivalry_record(s, "save")
               for d, s in _rivalry_backfill(save, profits, day, numbers).items()}
    record = {r["day"]: r for r in history.rivalry(character, day, _rivalry_record(today, "live"), earlier)}
    streak, at_least = 0, False
    while True:
        rec = record.get(day - streak)
        if rec is None:
            at_least = streak > 0 and day - streak >= 2
            break
        if not rec.get("first"):
            break
        streak += 1
    best = today.pop("best")
    number = numbers.get(best)
    return {
        **today,
        "of": len(weekly) + 1,
        "rival": {"number": number, "name": _rival_names(save, numbers).get(number)},
        "streak": streak,
        "streakAtLeast": at_least,
        "days": [{"day": d, **({k: record[d][k] for k in ("rank", "tied", "first", "gap")} if d in record else {})}
                 for d in range(max(1, day - RIVALRY_STRIP + 1), day + 1)],
    }


def _rival_intel_layout(reg: dict, building: dict, rules: dict) -> dict | None:
    size, version = building.get("z"), building.get("v")
    if not size or version is None or not reg.get("Layout"):
        return None
    key = "|".join((reg.get("businessTypeName") or "", "ba:buildingsize_" + size.lower(),
                    str(version), reg["Layout"].lower()))
    return rules.get("layouts", {}).get(key)


def _rival_intel_costs(save: Save, reg: dict, building: dict, layout: dict,
                       rules: dict) -> tuple | None:
    rent_rule = rules.get("buildings", {}).get(building.get("t"), {})
    sqm = rules.get("sizes", {}).get("ba:buildingsize_" + str(building.get("z") or "").lower())
    per_sqm = _market_rent(building)
    if sqm is None or per_sqm is None or "rent" not in rent_rule:
        return None
    rent = math.ceil(_f32(sqm * per_sqm * _f32(rent_rule["rent"])))
    hours = sum((slot.get("endingHour") or 0) - (slot.get("startingHour") or 0)
                for day in save.items(reg.get("scheduleDays")) if day.get("isOpen")
                for slot in save.items(day.get("openingHourSlots")))
    employees = [(e.get("primarySkillName"), e.get("primarySkillValue"))
                 for e in save.items(reg.get("aiEmployees"))]
    if not employees and hours and layout.get("sk"):
        return None
    for person in save.items(reg.get("poachedEmployees")):
        character = save.deref(person.get("characterData")) or {}
        skills = save.items(character.get("skills"))
        if not skills:
            return None
        employees.append((skills[0].get("name"), skills[0].get("value")))
    wages = collections.defaultdict(list)
    variables = save.deref(save.root.get("gameVariables")) or {}
    multiplier = _f32(variables.get("employeeHourlySalaryMultiplier", 1))
    for skill, value in employees:
        base = load_store_rules().get("skills", {}).get(skill)
        if base is None or value is None or value < 0:
            return None
        boost = _f32(_f32(math.pow(_f32(value), _f32(1.05))) / 100 + 1)
        wages[skill].append(_f32(_f32(base) * boost * multiplier))
    average = {}
    for skill, values in wages.items():
        total = 0.0
        for value in values:
            total = _f32(total + value)
        average[skill] = _f32(total / len(values))
    weekly = 0.0
    for skill in layout.get("sk", []):
        weekly = _f32(weekly + average.get(skill, 0) * hours)
    return rent, weekly


def _rival_intel_available(save: Save, reg: dict, item: str, hood: str,
                          day: int, rules: dict) -> float | None:
    special = {s.get("rivalId") for s in save.items(save.root.get("specialRivalStates")) if s.get("rivalId")}
    if reg.get("buildingOwnerRivalId") in special or reg.get("buildingOwnerRivalId") in SPECIAL_RIVAL_NAMES:
        return 1.0
    events = [e for e in save.items(save.root.get("marketEvents"))
              if e.get("itemName") == item and e.get("type") in (3, 4)]
    if not events:
        return 1.0
    source = rules.get("sources", {}).get(reg.get("BusinessName"))
    if source is None:
        return None
    days = 0
    for event in events:
        where = event.get("neighbourhood") or ""
        if (source == 1 and where) or (source == 0 and where != hood):
            continue
        start = event.get("startDay") or 0
        delay = 1 if event["type"] == 4 else rules.get("shortageDelay")
        if delay is None:
            return None
        first = start + delay
        last = start + (event.get("durationInDays") or 0) - 1
        if event.get("stopped"):
            last = min(last, event.get("dayStopped") or 0)
        if day - 6 <= last:
            days += last + 1 - max(day - 6, first)
            if day < last:
                days = max(days - (last - day), 0)
    return 1 - days / 7


def _rival_intel_shares(products: list) -> list:
    revenue = sum(p["_revenue"] for p in products)
    margin = sum(p["_margin"] for p in products)
    products.sort(key=lambda p: (-p["_revenue"], p["item"]))
    for product in products:
        value = product.pop("_revenue")
        product["revenueShare"] = 100 * value / revenue if revenue else 0.0
        value = product.pop("_margin")
        product["marginShare"] = 100 * value / margin if margin else 0.0
    return products


def _rival_intel_site(save: Save, reg: dict, building: dict, day: int,
                     defended: set, demand: dict, indices: dict, calendar: dict | None = None) -> dict:
    incomes = save.items(reg.get("dailyIncomes"))
    daily = float(incomes[-1] or 0) if incomes else 0.0
    hood = hood_key(building) or ""
    site = {"address": Names({}).addr(_address_of(reg)), "hood": hood,
            "type": reg.get("businessTypeName") or "", "name": reg.get("BusinessName") or "",
            "opened": reg.get("creationDay") or 0, "daily": daily, "products": []}
    all_rules = load_store_rules()
    rules = all_rules.get("rival", {})
    layout = _rival_intel_layout(reg, building, rules)
    kind = all_rules.get("types", {}).get(site["type"])
    if layout is None or kind is None:
        return site
    impacts = dict(kind.get("i") or [])
    primary = kind.get("p", [item for item, impact in impacts.items() if impact >= 1])
    maximum = kind.get("a", 1)
    variables = save.deref(save.root.get("gameVariables")) or {}
    multiplier = variables.get("marketPriceMultiplier", 1)
    physical = rules.get("buildings", {}).get(building.get("t"), {}).get("physical")
    listed, first = collections.Counter(), {}
    for price in save.items(reg.get("retailPrices")):
        item = price.get("itemName")
        listed[item] += 1
        first.setdefault(item, price)
    rows = []
    for item, price in first.items():
        product = all_rules.get("products", {}).get(item)
        if not product:
            return site
        if not (product.get("s") or item in layout.get("p", [])):
            continue
        available = 1.0 if product.get("s") else _rival_intel_available(save, reg, item, hood, day, rules)
        if available is None or (product.get("d") and physical is None):
            return site
        quantity = maximum if maximum <= 1 else (1 + maximum) / 2 if item in primary else 1
        ratio = product.get("r", 0)
        if calendar and ba_mods:
            ratio = ba_mods.sales_ratio(ratio, item, calendar, day)
        factor = impacts.get(item, 0.025) * quantity * ratio * available * listed[item]
        if product.get("d") and physical:
            factor *= demand.get((item, hood), 50) / 100
        retail = float(price.get("price") or 0)
        wholesale = product.get("w", 0) * indices.get(item, 1) * multiplier
        rows.append({"item": item, "price": retail, "defended": item in defended,
                     "revenue": None, "margin": None,
                     "_revenue": retail * factor, "_margin": (retail - wholesale) * factor})
    costs = _rival_intel_costs(save, reg, building, layout, rules)
    benefit = sum(p["_margin"] for p in rows)
    if costs is not None and incomes and benefit:
        rent, wages = costs
        customers = (daily * 7 + rent * 7 + wages) / benefit
        if customers >= 0:
            for row in rows:
                row["revenue"] = row["_revenue"] * customers / 7
                row["margin"] = row["_margin"] * customers / 7
    site["products"] = _rival_intel_shares(rows)
    return site


def _rival_intel_median(values: list) -> float:
    ordered = sorted(values)
    middle = len(ordered) // 2
    return (ordered[middle] + ordered[~middle]) / 2


def _rival_intel(save: Save) -> dict:
    day = int(save.root.get("Day") or 0)
    numbers = _rival_numbers(save)
    names = _rival_names(save, numbers)
    weekly = _rival_weekly_incomes(save)
    table = load_buildings(save)
    regs = save.items(save.root.get("BuildingRegistrations"))
    calendar = ba_mods.seasons(save)
    defenses = collections.defaultdict(set)
    for state in save.items(save.root.get("specialRivalStates")):
        for defense in save.items(state.get("defenseStates")):
            if defense.get("defensiveMechanic") == 3:
                defenses[state.get("rivalId")].update(save.items(defense.get("affectedItems")))
    demand, indices = {}, {}
    for entry in save.items(save.root.get("productMarketEntries")):
        item = entry.get("itemName")
        indices[item] = entry.get("importPriceIndex", 1)
        for value in save.items(entry.get("demandValues")):
            demand[item, value.get("neighborhood")] = value.get("demand", 50)
    own = collections.defaultdict(list)
    for reg in regs:
        if reg.get("RentedByPlayer") and reg.get("businessTypeName") != EMPTY_TYPE:
            offered = set(save.items(reg.get("cachedAvailableProducts")))
            if offered:
                offered |= {PAPER_BAG} | ISSUED_ITEMS
            for price in save.items(reg.get("retailPrices")):
                if (price.get("itemName") and (not offered or price["itemName"] in offered)
                        and isinstance(price.get("price"), (int, float))):
                    own[price["itemName"]].append(price["price"])
    rivals = []
    for rival in sorted(numbers, key=lambda r: (-weekly.get(r, 0), numbers[r], r)):
        sites = [_rival_intel_site(save, reg, table.get(_address_of(reg), {}), day,
                                  defenses.get(rival, set()), demand, indices, calendar)
                 for reg in regs if reg.get("businessOwnerRivalId") == rival
                 and not reg.get("RentedByPlayer") and reg.get("businessTypeName")
                 and reg.get("businessTypeName") != EMPTY_TYPE
                 and _rival_building_type(reg, table) in RIVAL_BUILDING_TYPES]
        sites.sort(key=lambda site: (-site["daily"], site["address"], site["name"]))
        for site in sites:
            for product in site["products"]:
                product["yourPrice"] = _rival_intel_median(own[product["item"]]) if product["item"] in own else None
        groups = collections.defaultdict(list)
        for site in sites:
            for product in site["products"]:
                groups[product["item"]].append(product)
        known = all(site["products"] and all(p["revenue"] is not None for p in site["products"])
                    for site in sites)
        products = []
        if known or len(sites) == 1:
            for item in _in_order(groups):
                sold = groups[item]
                revenue = sum(p["revenue"] for p in sold) if known else None
                margin = sum(p["margin"] for p in sold) if known else None
                products.append({"item": item, "revenue": revenue, "margin": margin,
                                 "_revenue": revenue if known else sold[0]["revenueShare"],
                                 "_margin": margin if known else sold[0]["marginShare"],
                                 "shops": len(sold), "price": _rival_intel_median([p["price"] for p in sold]),
                                 "yourPrice": _rival_intel_median(own[item]) if item in own else None,
                                 "defended": any(p["defended"] for p in sold)})
        products = _rival_intel_shares(products)
        rivals.append({"number": numbers[rival], "name": names.get(numbers[rival]),
                       "weekly": float(weekly.get(rival, 0)), "shops": len(sites),
                       "buildings": sum(reg.get("buildingOwnerRivalId") == rival for reg in regs),
                       "top": products[0]["item"] if products else None,
                       "products": products, "sites": sites})
    by_name = collections.defaultdict(list)
    for number, name in names.items():
        by_name[name].append(number)
    events = []
    for event in save.items(save.root.get("marketEvents")):
        if event.get("type") not in (0, 1):
            continue
        address = save.address(event.get("address"))
        if address and not isinstance(address[0], str):
            address = None
        name = event.get("rivalName") or None
        matches = by_name.get(name, [])
        events.append({"day": int(event.get("startDay") or 0),
                       "kind": "opened" if event["type"] == 0 else "closed",
                       "rival": matches[0] if len(matches) == 1 else None, "rivalName": name,
                       "business": event.get("businessName") or "",
                       "type": event.get("businessTypeName") or "", "address": Names({}).addr(address) if address else "",
                       "hood": hood_key(table.get(address)) or event.get("neighbourhood") or ""})
    events.sort(key=lambda e: (-e["day"], e["address"], e["kind"], e["business"],
                               e["rivalName"] or "", e["type"]))
    return {"day": day, "rivals": rivals, "events": events[:60]}


PAYLOAD_KEYS = (
    "meta", "mods", "kpi", "daily", "businesses", "ownedBuildings", "homes", "products", "staff",
    "loans", "supply", "rhythm", "market", "pricing", "premises", "chains", "payback", "openStore",
    "openFactory", "trends", "hypeExposure", "hours", "hourFindings", "staffing",
    "factoryStaffing", "officeStaffing", "candidates", "hiring", "plan", "names",
    "skillNames", "marketingAgencies", "cashFlow", "ledgerDays", "alerts", "minor",
    "alertsDemand", "goals", "rivalry", "rivalIntel", "realEstateCounts", "realEstate", "sitesGone", "wholesale", "streetFood",
)
OPTIONAL_KEYS = frozenset({"mods"})



PLANNING_CACHE_VERSION = 4
_PLANNING_CACHE_RULES = (
    "ALL_DAY_OPEN", "ASSIGN_SKILLS", "AT_CAP", "CAPPED_INITIAL_BUILD",
    "CAP_CATEGORIES", "CLEANING_SHIFT", "COVER_STATIONS", "DEMAND_RUN_DAYS",
    "DEMAND_SCOPE", "FACTORY_RUN_START", "FACTORY_SKILL", "FALLBACK_CAPS",
    "FULL_TIME", "HIRE_ID", "HIRE_ORDERS", "HIRE_PACKINGS", "HOUR_WEEKS_THIN",
    "JOB_DEMANDS", "MIN_SPLIT", "OFFICE_ALWAYS_ON", "OFFICE_DAY",
    "OFFICE_FULL_DOOR", "OFFICE_POST_RATE", "OFFICE_WEEKEND", "PART_TIME_FLOOR",
    "SERVICE_SKILL", "SHIFT_CAP", "SIZING_MODES", "SLACK_SHARE",
    "STEP_DOWN_MISSES", "WEEKDAYS", "WEEKEND_FIRST", "WEEKEND_WEEKDAYS",
)


def _planning_typed(value):
    if isinstance(value, Msg):
        return ["msg", str(value), _planning_typed(value.key), _planning_typed(value.p)]
    if value is None:
        return ["none"]
    if isinstance(value, bool):
        return ["bool", value]
    if isinstance(value, int):
        return ["int", str(value)]
    if isinstance(value, float):
        return ["float", value.hex()]
    if isinstance(value, str):
        return ["str", value]
    if isinstance(value, (list, tuple)):
        return ["tuple" if isinstance(value, tuple) else "list", [_planning_typed(x) for x in value]]
    if isinstance(value, (set, frozenset)):
        return ["frozenset" if isinstance(value, frozenset) else "set",
                sorted((_planning_typed(x) for x in value), key=_planning_encoded)]
    if isinstance(value, dict):
        if all(type(k) is str for k in value):
            return ["strdict", {k: _planning_typed(value[k]) for k in sorted(value)}]
        pairs = [[_planning_typed(k), _planning_typed(v)] for k, v in value.items()]
        return ["dict", sorted(pairs, key=lambda pair: _planning_encoded(pair[0]))]
    raise TypeError(f"unsupported planning cache input: {type(value).__name__}")


def _planning_encoded(value):
    return json.dumps(value, ensure_ascii=True, separators=(",", ":"))


def _planning_bytes(value):
    return _planning_encoded(_planning_typed(value)).encode("ascii")


def _planning_size(value):
    total = 0
    seen = set()
    stack = [value]
    while stack:
        value = stack.pop()
        marker = id(value)
        if marker in seen:
            continue
        seen.add(marker)
        total += sys.getsizeof(value)
        if isinstance(value, Msg):
            stack.append(value.__dict__)
        elif isinstance(value, dict):
            stack.extend(value.keys())
            stack.extend(value.values())
        elif isinstance(value, (list, tuple, set, frozenset)):
            stack.extend(value)
        elif value is not None and not isinstance(value, (str, int, float, bool)):
            raise TypeError(f"unsupported planning capsule: {type(value).__name__}")
    return total


class PlanningCache:
    def __init__(self, max_entries=6, max_bytes=16 * 1024 * 1024, min_compute_seconds=0.25):
        self.max_entries = max(0, max_entries)
        self.max_bytes = max(0, max_bytes)
        self.min_compute_seconds = max(0, min_compute_seconds)
        self.entries = collections.OrderedDict()
        self.bytes = 0

    def get(self, key):
        if key not in self.entries:
            return None
        capsule, _ = self.entries[key]
        self.entries.move_to_end(key)
        return copy.deepcopy(capsule)

    def has_stage(self, stage, namespace):
        return any(len(key) == 3 and key[:2] == (stage, namespace) for key in self.entries)

    def put(self, key, capsule, *, owned=False):
        try:
            if not self.max_entries or not self.max_bytes:
                return
            stored = capsule if owned else copy.deepcopy(capsule)
            size = _planning_size(stored)
            if size > self.max_bytes:
                return
            if key in self.entries:
                remaining = self.bytes - self.entries[key][1]
                del self.entries[key]
                self.bytes = remaining
            while self.entries and (len(self.entries) >= self.max_entries or self.bytes + size > self.max_bytes):
                old_key = next(iter(self.entries))
                old_size = self.entries[old_key][1]
                remaining = self.bytes - old_size
                del self.entries[old_key]
                self.bytes = remaining
            resulting_bytes = self.bytes + size
            self.entries[key] = (stored, size)
            self.bytes = resulting_bytes
        except (TypeError, MemoryError):
            return



def _planning_raw_inputs(save):
    roots = {k: save.root.get(k) for k in
             ("BuildingRegistrations", "EmployeeInstances", "Day", "buildNumberAtStart")}
    refs = {}
    def visit(value):
        if isinstance(value, dict):
            if len(value) == 1 and "$ref" in value:
                rid = value["$ref"]
                if rid not in refs:
                    refs[rid] = save.refs.get(rid)
                    visit(refs[rid])
            else:
                for item in value.values():
                    visit(item)
        elif isinstance(value, (list, tuple)):
            for item in value:
                visit(item)
    visit(roots)
    return {"roots": roots, "refs": refs}


def _planning_rule(value):
    if callable(value):
        code = value.__code__
        return {"ruleCode": code.co_code.hex(), "constants": code.co_consts,
                "names": code.co_names}
    if isinstance(value, tuple):
        return tuple(_planning_rule(x) for x in value)
    if isinstance(value, list):
        return [_planning_rule(x) for x in value]
    if isinstance(value, dict):
        return {k: _planning_rule(v) for k, v in value.items()}
    return value


def _planning_namespace(build):
    return hashlib.sha256(_planning_bytes(
        [PLANNING_CACHE_VERSION, build.save.root.get("characterId")])).hexdigest()


def _planning_invariant(build):
    if build._planning_invariant is None:
        shared = build.shared
        pieces = (
            _planning_raw_inputs(build.save), build.names.locale,
            load_buildings(build.save), load_demand_curves(),
            {k: _planning_rule(globals()[k]) for k in _PLANNING_CACHE_RULES},
            {k: shared[k] for k in ("businesses", "all_grids", "staff")},
        )
        digest = hashlib.sha256()
        for piece in pieces:
            encoded = _planning_bytes(piece)
            digest.update(len(encoded).to_bytes(8, "big"))
            digest.update(encoded)
        build._planning_invariant = digest.hexdigest()
    return build._planning_invariant


def _planning_key(build, stage, world):
    shared = build.shared
    inputs = {}
    if stage == "staffing":
        inputs["base_promotion"] = shared["base_promotion"]
    if stage == "factoryStaffing":
        inputs.update(factories=shared["factories"], posts=build.private["posts"])
    value = {"version": PLANNING_CACHE_VERSION, "stage": stage,
             "character": build.save.root.get("characterId"),
             "build": build.save.root.get("buildNumberAtLastSave"),
             "invariant": _planning_invariant(build), "inputs": inputs, "world": world}
    return stage, _planning_namespace(build), hashlib.sha256(_planning_bytes(value)).hexdigest()


def _planning_failed(value):
    if isinstance(value, dict):
        return value.get("failed") is True or any(_planning_failed(x) for x in value.values())
    if isinstance(value, (list, tuple)):
        return any(_planning_failed(x) for x in value)
    return False


def _cached_planning(build, stage, world, produce):
    cache = build.planning_cache
    if cache is None or not cache.max_entries or not cache.max_bytes:
        return produce(world), world
    namespace = _planning_namespace(build)
    if cache.min_compute_seconds and not cache.has_stage(stage, namespace):
        started = time.perf_counter()
        rows = produce(world)
        elapsed = time.perf_counter() - started
        if elapsed < cache.min_compute_seconds or _planning_failed(rows):
            return rows, world
        previous = {"staffing": None, "officeStaffing": "staffing",
                    "factoryStaffing": "officeStaffing"}[stage]
        try:
            key = _planning_key(build, stage, _planning_world(build, previous))
        except (TypeError, MemoryError):
            return rows, world
    else:
        try:
            key = _planning_key(build, stage, world)
            capsule = cache.get(key)
        except (TypeError, MemoryError):
            return produce(world), world
        if capsule is not None:
            return capsule["rows"], capsule["world"]
        try:
            world = copy.deepcopy(world)
        except MemoryError:
            return produce(world), world
        started = time.perf_counter()
        rows = produce(world)
        if time.perf_counter() - started < cache.min_compute_seconds or _planning_failed(rows):
            return rows, world
    try:
        build._planning_pending[stage] = (key, copy.deepcopy({"rows": rows, "world": world}))
    except MemoryError:
        pass  # Cache allocation must not fail a successfully computed stage.
    return rows, world


class Build:
    def __init__(self, save: Save, names: Names, generation=None, planning_cache=None):
        self.save = save
        self.names = names
        self.generation = generation
        self.planning_cache = planning_cache
        self._planning_pending = {}
        self._planning_invariant = None
        self.core: dict = {}
        self.shared: dict = {}
        self.private: dict = {}
        self.sections: dict = {}
        self.mod_rules = ModRules(save)


def extract(save: Save, names: Names, history_path: str | None = None, *, planning_cache=None) -> dict:
    return materialize_all(build_core(save, names, history_path, planning_cache=planning_cache))


def materialize_all(build: Build) -> dict:
    for name in SECTIONS:
        section(build, name)
    values = dict(build.core)
    for name in SECTIONS:
        values.update(build.sections[name])
    return {key: values[key] for key in PAYLOAD_KEYS if key in values or key not in OPTIONAL_KEYS}


def section(build: Build, name: str) -> dict:
    if name not in build.sections:
        spec = SECTIONS[name]
        for need in spec["needs"]:
            section(build, need)
        _progress(name, force=True)
        try:
            values = spec["produce"](build)
            wired = _wire_msgs({key: values[key] for key in spec["keys"]})
        except Exception:
            build._planning_pending.pop(name, None)
            raise
        build.sections[name] = wired
        pending = build._planning_pending.pop(name, None)
        if pending is not None:
            try:
                build.planning_cache.put(*pending, owned=True)
            except MemoryError:
                pass  # An optimization cannot fail a section already computed.
    return build.sections[name]


def _take_posts(factories: dict) -> dict:
    posts = {}
    for site in factories.get("sites", []):
        for i, line in enumerate(site["lines"]):
            posts[("line", site["s"], i)] = line.pop("_posts", [])
        for i, line in enumerate(site.get("unnamed", [])):
            posts[("unnamed", site["s"], i)] = line.pop("_posts", [])
        posts[("off", site["s"])] = site.pop("_offPosts", [])
    return posts


def _take_hires(rows) -> dict:
    out = {}
    for row in rows:
        for part in (row, (row or {}).get("fullCover"), (row or {}).get("openCover")):
            if isinstance(part, dict) and "_hire" in part:
                out[id(part)] = part.pop("_hire")
    return out


def _planning_world(build: Build, previous: str | None = None) -> dict:
    with _collector_paused():
        if previous is None:
            if "world" not in build.shared:
                build.shared["world"] = _plan_world(build.save, build.shared["staff"])
            world = build.shared["world"]
        else:
            world = build.shared["planning"][previous]
        return {"people": world["people"], "bench": list(world["bench"]),
                "state": {pid: _copy_state(week) for pid, week in world["state"].items()}}


def _staffing_section(build: Build) -> dict:
    shared = build.shared
    world = _planning_world(build)
    with _collector_paused():
        rows, world = _cached_planning(build, "staffing", world, lambda current:
            _staffing(build.save, build.names, shared["businesses"], shared["all_grids"],
                      shared["staff"], shared["base_promotion"], current))
    build.private["hires"].update(_take_hires(rows))
    shared["planning"]["staffing"] = world
    return {"staffing": rows}


def _office_staffing_section(build: Build) -> dict:
    shared = build.shared
    world = _planning_world(build, "staffing")
    with _collector_paused():
        rows, world = _cached_planning(build, "officeStaffing", world, lambda current:
            _office_staffing(build.save, build.names, shared["businesses"],
                             shared["all_grids"], shared["staff"], current))
    build.private["hires"].update(_take_hires(rows))
    shared["planning"]["officeStaffing"] = world
    return {"officeStaffing": rows}


def _factory_staffing_section(build: Build) -> dict:
    shared = build.shared
    world = _planning_world(build, "officeStaffing")
    with _collector_paused():
        factory, world = _cached_planning(build, "factoryStaffing", world, lambda current:
            _factory_staffing(build.save, build.names, shared["businesses"], shared["factories"], shared["staff"],
                              world=current, posts=build.private["posts"]))
    build.private["hires"].update(_take_hires(
        row for mode in SIZING_MODES for row in factory.get(mode, [])))
    shared["planning"]["factoryStaffing"] = world
    return {"factoryStaffing": factory}


def _hiring_section(build: Build) -> dict:
    with _collector_paused():
        hiring = _hiring(build.save, build.shared["businesses"],
                         build.sections["staffing"]["staffing"],
                         build.sections["factoryStaffing"]["factoryStaffing"],
                         build.sections["officeStaffing"]["officeStaffing"],
                         hires=build.private["hires"])
    return {"candidates": _candidates(build.save), "hiring": hiring}


def _products_section(build: Build) -> dict:
    products = _products(build.private["product_businesses"])
    rhythm = _product_rhythm(build.save, build.shared["buildings"])
    for entry in products:
        beat = rhythm.get(entry["slug"])
        entry["peak"] = beat["peak"] if beat else None
        entry["swing"] = beat["swing"] if beat else 0
        entry["weeks"] = beat["weeks"] if beat else 0
    return {"products": products}


def _wholesale_section(build: Build) -> dict:
    return {"wholesale": _wholesale_shopping(build.save, build.names, build.shared["businesses"])}


def _premises_section(build: Build) -> dict:
    return {"premises": _premises(build.save, build.names, build.shared["market"], build.shared["estate"], build.mod_rules)}


def _real_estate_section(build: Build) -> dict:
    estate = build.shared["estate"]
    if estate is None:
        estate = build.shared["estate"] = _estate_owned(build.save, build.names, build.mod_rules.detect())
    return {"realEstate": _real_estate(build.save, build.names, estate, build.mod_rules)}


def _open_store_section(build: Build) -> dict:
    s = build.shared
    return {"openStore": _open_store(build.save, build.names, s["buildings"], s["businesses"],
                                    build.sections["premises"]["premises"], s["all_grids"],
                                    s["stmt_history"], s["daily"], s["staff"], build.mod_rules)}


def _open_factory_section(build: Build) -> dict:
    s = build.shared
    return {"openFactory": _open_factory(build.save, build.names, s["buildings"],
                                        s["businesses"], s["recipes"], s["staff"], build.mod_rules)}


SECTIONS = {
    "streetFood": {"keys": ("streetFood",), "needs": (),
                   "produce": lambda b: {"streetFood": ba_street_food.planner(b.save, b.names, load_buildings(b.save), _open_hours)}},
    "staffing": {"keys": ("staffing",), "needs": (),
                 "produce": _staffing_section},
    "officeStaffing": {"keys": ("officeStaffing",), "needs": ("staffing",),
                       "produce": _office_staffing_section},
    "factoryStaffing": {"keys": ("factoryStaffing",), "needs": ("officeStaffing",),
                        "produce": _factory_staffing_section},
    "hiring": {"keys": ("hiring", "candidates"), "needs": ("factoryStaffing",),
               "produce": _hiring_section},
    "premises": {"keys": ("premises",), "needs": (),
                 "produce": _premises_section},
    "products": {"keys": ("products",), "needs": (),
                 "produce": _products_section},
    "wholesale": {"keys": ("wholesale",), "needs": (),
                  "produce": _wholesale_section},
    "openStore": {"keys": ("openStore",), "needs": ("premises",),
                  "produce": _open_store_section},
    "openFactory": {"keys": ("openFactory",), "needs": (),
                    "produce": _open_factory_section},
    "realEstate": {"keys": ("realEstate",), "needs": (),
                   "produce": _real_estate_section},
    "goals": {"keys": ("goals",), "needs": (),
              "produce": lambda b: {"goals": _goals(b.save, b.names, b.shared["businesses"])}},
    "rivalIntel": {"keys": ("rivalIntel",), "needs": (),
                   "produce": lambda b: {"rivalIntel": _rival_intel(b.save)}},
}


def section_metadata() -> dict:
    return {name: {"keys": list(spec["keys"]), "needs": list(spec["needs"])}
            for name, spec in SECTIONS.items()}


_PROGRESS = {"say": None, "at": 0.0}
PROGRESS_EVERY_S = 2.0


def set_progress(say) -> None:
    _PROGRESS["say"] = say
    _PROGRESS["at"] = 0.0


def _progress(detail: str = "", force: bool = False) -> None:
    say = _PROGRESS["say"]
    if say is None:
        return
    now = time.monotonic()
    if not force and now - _PROGRESS["at"] < PROGRESS_EVERY_S:
        return
    _PROGRESS["at"] = now
    say("build", detail)


def build_core(save: Save, names: Names, history_path: str | None = None,
               generation=None, *, planning_cache=None) -> Build:
    build = Build(save, names, generation, planning_cache)
    root = save.root
    day = root["Day"]

    buildings = [
        b for b in save.items(root["BuildingRegistrations"]) if b.get("RentedByPlayer")
    ]
    summaries = sorted(
        save.items(root["financialSummaries"]), key=lambda s: s["dayNumber"]
    )

    stations = _service_stations(names)
    recipes = _recipes(names)
    staff_by_addr, staff = _staff(save, names)
    crew_skill = {p["id"]: [p["skill"], *(s for s in p.get("skills", ()) if s != p["skill"])]
                  for p in staff}
    residential = _residential_addresses(save, summaries, buildings)
    stmt_history = _statement_history(save, summaries)
    latest = stmt_history[-1][1] if stmt_history else {}

    agencies = _marketing_agencies(save, names)
    businesses = []
    for b in buildings:
        addr = _address_of(b, strict=True)
        if addr in residential:
            continue
        row = _business(save, names, b, addr, latest, stmt_history, staff_by_addr, day, agencies,
                        build.mod_rules)
        row["closed"] = bool(b.get("temporarilyClosed"))
        if build.mod_rules.report("rlo") is not None:
            accounting = build.mod_rules.outside(addr)
            row["modAccounting"] = accounting if accounting is not None else {
                "coverage": "unavailable", "knownOmittedCategories": [], "rows": [],
                "statementAdjustment": "none", "balancesAreSeparate": True}
            closure = build.mod_rules.closures(addr)
            if closure:
                row["modClosures"] = closure
        businesses.append(row)
    businesses.sort(key=lambda x: -x["profit"])
    sites_gone = _sites_gone(save, names, latest, {_address_of(b, strict=True) for b in buildings}, residential)
    unmet_by_id = _job_demands(save, names, businesses)
    by_key = {b["key"]: b for b in businesses}
    for addr, crew in staff_by_addr.items():
        if site_key(addr) in by_key:
            by_key[site_key(addr)]["people"] = _people(crew, unmet_by_id)

    daily = _daily_series(save, summaries)
    loans = _loans(save, names)
    build.private["product_businesses"] = [{"lines": [dict(line) for line in b["lines"]]}
                                            for b in businesses]
    pricing = _pricing(save, names, businesses, staff, day, build.mod_rules)
    for b in businesses:
        for line in b["lines"]:
            line.pop("_sold", None)
            line.pop("_takings", None)
            line.pop("_paid", None)
    history = History(history_path)
    character = root.get("characterId") or "default"
    rhythm = _chain_rhythm(save, buildings, daily, day)
    supply = _supply(save, names, businesses, day, rhythm, recipes, history, character)
    supply["roles"] = _supply_roles(save, names, businesses, supply.get("factories"))
    _order_says(businesses, supply)
    market = _market(save, names, businesses, day, history, character)

    profits = [d["profit"] for d in daily]
    last7 = profits[-7:] or [0]
    prev7 = profits[-14:-7] or last7
    profit_avg7 = sum(last7) / len(last7)

    active = [b for b in businesses if b["status"] != "vacant"]
    rent_total = sum(b["rent"] for b in businesses)
    wage_total = sum(b["wages"] for b in businesses)

    for i, row in enumerate(daily):
        window = [d["profit"] for d in daily[max(0, i - 6) : i + 1]]
        row["profit7"] = money(sum(window) / len(window))

    trends = _site_trends(businesses, day)
    chains = _chains(save, businesses, trends)
    payback = _payback(save, names, buildings, businesses, chains, stmt_history, history, character)
    hype = _hype_exposure(businesses, market)

    all_grids = _hourly(
        save, buildings, businesses, stations, _office_posts(names), crew_skill, names
    )
    _counts_only(all_grids)
    grids = [{k: v for k, v in grid.items() if k != "countsOnly"}
             for grid in all_grids if grid["reported"]]
    service_wage = _service_wages(staff, {b["key"]: b["status"] for b in businesses})
    hour_findings = _hour_findings([g for g in all_grids if g["reported"]], businesses, service_wage)
    build.private["catalogue"] = market.pop("catalogue")
    plan = _plan(
        save,
        names,
        businesses,
        build.private["catalogue"],
        recipes,
        stations,
        _ingredient_prices(save, names, supply, businesses),
        rhythm,
    )
    net_worth = _net_worth(root, history, character, day)
    entry = {
        "hour": root["Hour"],
        "cash": money(root["Money"]),
        "profit": profits[-1] if profits else 0,
    }
    if root.get("NetWorth") is not None:
        entry["netWorth"] = money(root["NetWorth"])
    ledger = history.ledger(character, day, entry)
    rivalry = _rivalry(save, summaries, history, character, day)
    history.write()
    gate = max(profit_avg7 * MATERIAL_SHARE, MATERIAL_FLOOR)
    factories = supply.get("factories", {})
    build.private["posts"] = _take_posts(factories)
    build.private["hires"] = {}
    mods = build.mod_rules.detect()
    try:
        estate = _estate_owned(save, names, mods)
    except Exception:
        estate = None
    try:
        if estate is not None and _tax_period(save, build.mod_rules)["left"] == 1:
            _real_estate(save, names, estate, build.mod_rules)
    except Exception:
        estate.pop("buy", None)
        estate.pop("tax", None)
    estate_counts = (_estate_counts(estate) if estate is not None
                     else {"owned": 0, "flagged": 0, "gain": 0.0, "taxEve": False})
    build.shared.update(businesses=businesses, factories=factories, staff=staff,
                        buildings=buildings, all_grids=all_grids,
                        stmt_history=stmt_history, daily=daily, market=market,
                        recipes=recipes, planning={}, estate=estate,
                        base_promotion=(save.deref(root.get("gameVariables")) or {}).get(
                            "baseCustomerPromotionMultiplier", HOUSE_RULE_NORMAL["baseCustomerPromotionMultiplier"]))
    alerts, alerts_demand = _alerts(
        businesses, supply, chains, trends, hype, hour_findings, grids, day, gate, ("cap", "dem"),
        agencies=agencies, estate=estate, pricing=pricing,
    )

    core = _wire_msgs({
        "meta": {
            "character": character,
            "save": root.get("SaveGameName") or "Save",
            "day": day,
            "hour": root["Hour"],
            "minute": int(root["Minute"]),
            "cityDate": _city_date(save, day),
            "build": root.get("buildNumberAtLastSave"),
            "verifiedBuild": VERIFIED_BUILD,
            "locale": any(k.startswith("help_") for k in names.locale),
            "difficulty": _difficulty(save)["label"],
            "houseRules": _difficulty(save),
            "generated": dt.datetime.now().strftime("%d %b %Y, %H:%M"),
            "source": os.path.basename(save.path),
            "saved": dt.datetime.fromtimestamp(os.path.getmtime(save.path)).strftime(
                "%d %b %Y, %H:%M"
            ),
        },
        "kpi": {
            "cash": money(root["Money"]),
            "netWorth": net_worth["value"],
            "netWorthAsOf": net_worth["asOf"],
            "debt": sum(l["remaining"] for l in loans),
            "profitYesterday": profits[-1] if profits else 0,
            "profitAvg7": profit_avg7,
            "profitPrev7": sum(prev7) / len(prev7),
            "profitSum7": sum(last7),
            "materiality": round(gate, 2),
            "revenue": daily[-1]["revenue"] if daily else 0,
            "businesses": len(active),
            "vacant": len(businesses) - len(active),
            "employees": len(staff),
            "wageBill": wage_total,
            "rentBill": rent_total,
            **({"economyExpansionBill": money(sum(b["economyExpansion"]["cost"] for b in businesses))}
               if build.mod_rules.occupancy_records is not None else {}),
            "customers": sum(b["customers"] for b in businesses),
        },
        "daily": daily,
        "businesses": businesses,
        "sitesGone": sites_gone,
        "ownedBuildings": _owned_buildings(save, names),
        "homes": _homes(buildings, residential, names, save),
        "staff": _staff_summary(staff, businesses),
        "loans": loans,
        "supply": supply,
        "rhythm": rhythm,
        "market": market,
        "pricing": pricing,
        "chains": chains,
        "payback": payback,
        "trends": trends,
        "hypeExposure": hype,
        "hours": grids,
        "hourFindings": hour_findings,
        "plan": plan,
        "names": _game_names(names),
        "skillNames": {skill: names.label(skill) for skill in sorted({s for v in STATION_SKILLS.values() for s in v})},
        "marketingAgencies": agencies,
        "cashFlow": _cash_flow(ledger, daily, day),
        "ledgerDays": len(ledger),
        "rivalry": rivalry,
        "alerts": alerts["lines"],
        "minor": alerts["minor"],
        "alertsDemand": {"lines": alerts_demand["lines"], "minor": alerts_demand["minor"]},
        "realEstateCounts": estate_counts,
    })
    if mods:
        core["mods"] = mods
    build.core = {key: core[key] for key in PAYLOAD_KEYS if key in core}
    return build


def _net_worth(root: dict, history, character: str, day: int) -> dict:
    live = root.get("NetWorth")
    if live is not None:
        return {"value": money(live), "asOf": None}
    for entry in reversed(history.ledger_entries(character)):
        if entry["day"] <= day and entry.get("netWorth"):
            return {"value": money(entry["netWorth"]), "asOf": entry["day"]}
    return {"value": None, "asOf": None}


def _city_date(save: Save, day: int) -> str:
    per_year = _days_per_year(save.deref(save.root.get("gameVariables")))
    year = (day - 1) // per_year + 1
    return f"Year {year}, day {(day - 1) % per_year + 1} of {per_year}"


HOUSE_RULES = [
    ("marketPriceMultiplier", "Public prices", "×", 0.7, "up",
     "cost of wholesale and imported goods, hospital fees and the like"),
    ("employeeHourlySalaryMultiplier", "Employee hourly salary", "×", 0.7, "up",
     "what staff cost an hour"),
    ("bankInterestMultiplier", "Bank interest", "×", 0.7, "up",
     "interest on loans and investments"),
    ("rivalsDifficultyMultiplier", "Rival attacks", "×", 1.0, "up",
     "severity of rival attacks; 0 switches them off entirely"),
    ("baseCustomerPromotionMultiplier", "Base customer promotion", "×", 0.55, "down",
     "base level of customers without traffic or marketing"),
    ("exportMultiplier", "Export price", "×", 0.65, "down",
     "what exporters pay for factory-made goods"),
    ("sellingMultiplier", "Resale value", "×", 0.75, "down",
     "share of an item's or vehicle's value received when selling it"),
    ("wholesaleUrgentFeeMultiplier", "Wholesale urgent fee", "×", 0.2, "up",
     "surcharge for rushing a wholesale order"),
    ("importerUrgentFeeMultiplier", "Importer urgent fee", "×", 0.75, "up",
     "surcharge for rushing an import"),
    ("taxPercentage", "Tax rate", "%", 5, "up", "annual rate from the IRS"),
]

HOUSE_RULE_NORMAL = {key: normal for key, _name, _unit, normal, _harder, _what in HOUSE_RULES}
DAYS_PER_YEAR = 60


def _house_rule(gv: dict, key: str) -> float:
    return (gv or {}).get(key) or HOUSE_RULE_NORMAL[key]


def _days_per_year(gv: dict) -> int:
    return (gv or {}).get("daysPerYear") or DAYS_PER_YEAR


DIFFICULTY_SLOTS = {0: "Custom", 1: "Easy", 2: "Normal", 3: "Hard"}


def _difficulty(save: Save) -> dict:
    gv = save.deref(save.root.get("gameVariables")) or {}
    rules = []
    for key, name, unit, normal, harder, what in HOUSE_RULES:
        value = gv.get(key)
        if value is None:
            continue
        value = round(value, 3)
        if not value and key not in ("rivalsDifficultyMultiplier", "taxPercentage"):
            continue
        if value == normal:
            lean = "level"
        else:
            up = value > normal
            lean = "harder" if (up == (harder == "up")) else "easier"
        rules.append({"name": name, "value": value, "normal": normal, "unit": unit,
                      "lean": lean, "what": what})

    slot = gv.get("difficulty")
    return {
        "label": DIFFICULTY_SLOTS.get(slot, "Unknown"),
        "slot": slot,
        "harder": sum(1 for r in rules if r["lean"] == "harder"),
        "easier": sum(1 for r in rules if r["lean"] == "easier"),
        "startingMoney": gv.get("startingMoney"),
        "rules": rules,
    }


def _residential_addresses(save: Save, summaries: list, buildings: list = ()) -> set:
    table = load_buildings(save) if buildings else {}
    out = {
        _address_of(b, strict=True) for b in buildings
        if (table.get(_address_of(b, strict=True)) or {}).get("t") == "residential"
    }
    for s in summaries[-5:]:
        for r in save.items(s.get("residentialStatements")):
            addr = save.address(r.get("Address"))
            if addr:
                out.add(addr)
    return out


def _statement_history(save: Save, summaries: list) -> list:
    history = []
    for s in summaries:
        by_addr = {}
        for st in save.items(s["businessIncomeStatements"]):
            addr = save.address(st.get("Address"))
            if addr:
                by_addr[addr] = st
        history.append((s["dayNumber"], by_addr))
    return history


def _character(save: Save, instance: dict) -> dict:
    char = save.deref(instance.get("characterData"))
    source = char if isinstance(char, dict) else instance
    return {
        "name": source.get("name"),
        "ageDays": source.get("ageInDays"),
        "skills": [
            {"skill": s.get("name"), "level": s.get("value") or 0}
            for s in save.items(source.get("skills"))
            if isinstance(s, dict)
        ],
    }


def _wage_basis(save, complete=True):
    if not complete:
        return {"wageUnavailable": True, "wageBasis": "native-base-only"}
    return {"wageBasis": "ordinary-hourly"} if ba_economy.report(save, "rlo") is not None else {}


def _staff(save: Save, names: Names):
    by_addr = collections.defaultdict(list)
    staff = []
    for e in save.items(save.root["EmployeeInstances"]):
        char = _character(save, e)
        skills = [{"name": s["skill"], "value": s["level"]} for s in char["skills"]]
        top = max(skills, key=lambda s: s["value"], default=None)
        hourly, wage_complete = ba_economy.hourly(save, e.get("id"), e.get("hourlyWage", 0))
        rec = {
            "id": e.get("id"),
            "name": char["name"] if char["name"] is not None else "?",
            "role": names.label(top["name"]) if top else "-",
            "skill": top["name"] if top else None,
            "skills": [s["name"] for s in skills],
            "level": round(top["value"], 0) if top else 0,
            "wage": money(hourly),
            **_wage_basis(save, wage_complete),
            "hours": e.get("assignedWeeklyHours", 0),
            "satisfaction": round(e.get("satisfaction", 0)),
            "hired": e.get("dayHired", 0),
            "addr": save.address(e.get("assignedAddress")),
            "absent": bool(e.get("isAbsent")),
            "complaining": bool(
                (save.deref(e.get("complaintData")) or {}).get("isComplaining")
            ),
        }
        rec["daily"] = rec["wage"] * rec["hours"] / 7
        if ba_street_food.reserved(save, e):
            rec["streetFood"] = True
        staff.append(rec)
        by_addr[rec["addr"]].append(rec)
    return by_addr, staff


def _skill_rows(char: dict) -> list:
    ordered = sorted(enumerate(char["skills"]), key=lambda e: (-e[1]["level"], e[0]))
    return [{"skill": s["skill"], "level": int(round(s["level"]))} for _i, s in ordered]


def _candidate_source(save: Save, info: dict) -> str:
    if info.get("sourceHeadhunterId"):
        return "headhunter"
    if info.get("fromJobBoard"):
        return "jobboard"
    if save.address(info.get("sourceAddress")):
        return "agency"
    return "other"


def _candidates(save: Save) -> list:
    root = save.root
    per_year = (save.deref(root.get("gameVariables")) or {}).get("daysPerYear")
    rows = []
    for c in save.items(root.get("CandidateEmployeeInstances")):
        if not isinstance(c, dict) or c.get("hired") or c.get("declined"):
            continue
        char = _character(save, c)
        skills = _skill_rows(char)
        info = save.deref(c.get("candidateInfo")) or {}
        age = char["ageDays"]
        hourly, wage_complete = ba_economy.candidate_hourly(save, c.get("hourlyWage") or 0)
        rows.append({
            "id": c.get("id"),
            "name": char["name"],
            "age": int(age // per_year) if age is not None and per_year else None,
            "skill": skills[0]["skill"] if skills else None,
            "level": skills[0]["level"] if skills else 0,
            "skills": skills,
            "wage": money(hourly),
            **_wage_basis(save, wage_complete),
            "demands": _in_order(
                {d for d in save.items(c.get("demands")) if isinstance(d, str)}),
            "hoursLeft": info.get("hoursUntilExpiring"),
            "source": _candidate_source(save, info),
        })
    rows.sort(key=lambda r: (-r["level"], r["wage"], str(r["id"])))
    return rows


def _cleanliness(save: Save, building: dict) -> float:
    dirt = [spot.get("dirtiness") or 0 for spot in save.items(building.get("dirtSpots"))]
    visible = sum(x for x in dirt if x >= 5)
    if not dirt or not visible:
        return 100.0
    return float(max(0, int(100 - sum(dirt) / len(dirt) - visible / len(dirt))))


def _item_instances(save: Save, instances):
    for holder in save.items(instances):
        item = save.deref(holder.get("$v")) if isinstance(holder, dict) else None
        if item:
            yield item


def _items_by_name(save: Save, registration: dict) -> dict:
    held = collections.defaultdict(list)
    for item in _item_instances(save, registration.get("itemInstances")):
        if item.get("itemName"):
            held[item["itemName"]].append(item)
    return held


def _holds_demanded_item(save: Save, here: dict, setting) -> bool:
    for slug in setting:
        for item in here.get("ba:itemname_" + slug, ()):
            if item["itemName"] not in DISPLAY_ITEMS or any(
                c.get("itemName") and (c.get("amount") or 0) > 0
                for c in save.items(item.get("cargoInstances"))
            ):
                return True
    return False


def _ee_demand_label(slug):
    category, tier = ba_mods.ee_technology(slug)
    if category == "internet":
        return msg("co.ee.demand.internet", "Internet plan, tier {tier}", tier=tier)
    if category == "workspace":
        return msg("co.ee.demand.workspace", "Workspace software, tier {tier}", tier=tier)
    return msg("co.ee.demand.software", "Specialist software, tier {tier}", tier=tier)


def _job_demands(save: Save, names: Names, businesses: list) -> dict:
    root = save.root
    by_key = {b["key"]: b for b in businesses}
    regs = {
        site_key(_address_of(r, strict=True)): r
        for r in save.items(root["BuildingRegistrations"])
        if r.get("RentedByPlayer")
    }
    employees = save.items(root["EmployeeInstances"])
    by_id = {e.get("id"): e for e in employees}
    plans = {p.get("id"): p for p in save.items(root.get("hrManagerPlans"))}
    happiness = root.get("Happiness") or 0
    held, clean = {}, {}
    rules = JOB_DEMANDS
    if ba_mods.ee_records(save) is not None:
        rules = dict(JOB_DEMANDS)
        for e in employees:
            for slug in save.items(e.get("demands")):
                tech = ba_mods.ee_technology(slug)
                if tech:
                    rules[slug] = ("technology", tech, tech[1] - 1)

    def items_at(key):
        if key not in held:
            held[key] = _items_by_name(save, regs[key])
        return held[key]

    def shifts(key, employee_id):
        for day in save.items(regs[key].get("scheduleDays")):
            if day.get("isOpen"):
                for shift in save.items(day.get("workShifts")):
                    if shift.get("employeeId") == employee_id:
                        yield shift

    def rostered(e, kind, setting):
        if kind == "hours":
            low, high = setting
            return low <= (e.get("assignedWeeklyHours") or 0) <= high
        return len(save.items(e.get("assignedWeeklyDays"))) == setting

    def worked_over(e, kind, setting):
        if kind == "hours":
            return (e.get("workedHoursThisWeek") or 0) > setting[1]
        return (e.get("workedDays") or 0) > setting

    def met(e, key, kind, setting):
        if kind in ("hours", "days"):
            return rostered(e, kind, setting) and not worked_over(e, kind, setting)
        if kind == "daysoff":
            return not set(save.items(e.get("assignedWeeklyDays"))) & set(setting)
        if kind == "noshift":
            return not any(
                low < (s.get("endingHour") or 0) and (s.get("startingHour") or 0) < high
                for s in shifts(key, e.get("id")) for low, high in setting
            )
        if kind == "nocleaning":
            return bool(regs[key].get("temporarilyClosed")) or not any(
                s.get("type") == CLEANING_SHIFT for s in shifts(key, e.get("id"))
            )
        if kind == "desk":
            desk = set(save.items(e.get("assignedWorkStationItems")))
            return any("ba:itemname_" + slug in desk for slug in setting)
        if kind == "building":
            return _holds_demanded_item(save, items_at(key), setting)
        if kind == "insurance":
            plan = plans.get(e.get("assignedHrManagerPlanId")) or {}
            cover = save.deref(plan.get("healthInsurancePlan")) or {}
            manager = by_id.get(plan.get("assignedEmployeeId")) or {}
            return (bool(cover) and (cover.get("planType") or 0) >= setting
                    and bool(manager) and not manager.get("isBeingReplaced"))
        if kind == "happiness":
            return happiness >= setting
        if kind == "clean":
            if key not in clean:
                clean[key] = _cleanliness(save, regs[key])
            return clean[key] >= setting
        if kind == "technology":
            if by_key[key]["status"] != "office" and by_key[key].get("typeSlug") != "ba:businesstype_headquarters":
                return True
            office = ba_mods.ee_office(save, _address_of(regs[key]), regs[key].get("businessTypeName", ""))
            if office is None:
                return True
            category, tier = setting
            return (category == "software" and not office["required"]) or office[category] >= tier
        raise ValueError(kind)

    unmet = collections.defaultdict(collections.Counter)
    worked = collections.defaultdict(collections.Counter)
    people = collections.defaultdict(collections.Counter)
    idle = collections.defaultdict(list)
    unmet_by_id = collections.defaultdict(list)
    for e in employees:
        key = site_key(save.address(e.get("assignedAddress")))
        if key not in by_key or key not in regs:
            continue
        if not (e.get("assignedWeeklyHours") or 0) > 0:
            idle[key].append(e.get("id"))
            continue
        lacks = set()
        for slug in dict.fromkeys(save.items(e.get("demands"))):
            rule = rules.get(slug)
            if rule and not met(e, key, rule[0], rule[1]):
                unmet[key][slug] += 1
                demand = {
                    "slug": slug,
                    "demand": _ee_demand_label(slug) if rule[0] == "technology" else names.label(slug),
                    "scope": DEMAND_SCOPE.get(rule[0], "site"),
                }
                unmet_by_id[e.get("id")].append(demand)
                if rule[0] in ("hours", "days") and rostered(e, rule[0], rule[1]):
                    worked[key][slug] += 1
                    demand["workedOver"] = {
                        "count": 1, "max": rule[1][1] if rule[0] == "hours" else rule[1],
                        "unit": rule[0],
                    }
                lacks.add("company" if rule[0] in COMPANY_DEMAND_KINDS else "site")
        for scope in lacks:
            people[key][scope] += 1
        if lacks:
            people[key]["any"] += 1
            if e.get("hasSendQuitWarning"):
                people[key]["quitting"] += 1
    for b in businesses:
        rows = [
            {
                "slug": slug,
                "demand": _ee_demand_label(slug) if rules[slug][0] == "technology" else names.label(slug),
                "count": count,
                "priority": rules[slug][2],
                "company": rules[slug][0] in COMPANY_DEMAND_KINDS,
            }
            for slug, count in unmet[b["key"]].items()
        ]
        for row in rows:
            if worked[b["key"]][row["slug"]]:
                kind, setting, _ = rules[row["slug"]]
                row["workedOver"] = {
                    "count": worked[b["key"]][row["slug"]],
                    "max": setting[1] if kind == "hours" else setting,
                    "unit": kind,
                }
        rows.sort(key=lambda r: (-r["priority"], -r["count"], r["demand"]))
        b["staffDemands"] = rows
        b["staffLacking"] = people[b["key"]]["site"]
        b["staffLackingCompany"] = people[b["key"]]["company"]
        b["staffLackingAny"] = people[b["key"]]["any"]
        b["quitWarnings"] = people[b["key"]]["quitting"]
        b["staffIdle"] = sorted(idle[b["key"]], key=str)
    return dict(unmet_by_id)


def _station_shifts(save: Save, b: dict, crew: list):
    by_id = {p["id"]: p for p in crew if p.get("id") is not None}
    for schedule_day in save.items(b.get("scheduleDays")):
        if not schedule_day.get("isOpen"):
            continue
        for shift in save.items(schedule_day.get("workShifts")):
            if shift.get("type") != STATION_SHIFT:
                continue
            person = by_id.get(shift.get("employeeId"))
            if person:
                yield shift, person


def _uniform_gaps(save: Save, b: dict, crew: list, names: Names) -> list:
    if not crew:
        return []
    uniforms = {entry.get("$k") for entry in save.items(b.get("uniformsBySkill"))}
    stations = {}
    for holder in save.items(b.get("itemInstances")):
        item = save.deref(holder.get("$v")) if isinstance(holder, dict) else None
        if item:
            stations[holder.get("$k")] = item.get("itemName")
    gaps = set()
    for shift, person in _station_shifts(save, b, crew):
        held = set(person.get("skills") or ())
        for skill in STATION_SKILLS.get(stations.get(shift.get("itemInstanceId")), ()):
            if skill in held:
                if skill not in uniforms:
                    gaps.add(skill)
                break
    return sorted(gaps)


def schedule_entries(save: Save, registration: dict) -> list:
    return [
        (
            (scheduled.get("day") or 0) % 7,
            shift.get("startingHour") or 0,
            shift.get("endingHour") or 0,
            shift.get("employeeId") or "",
            shift.get("itemInstanceId") or "",
            shift.get("type") or 0,
        )
        for scheduled in save.items(registration.get("scheduleDays"))
        for shift in save.items(scheduled.get("workShifts"))
    ]


def shift_print(entries) -> str:
    lines = sorted(
        "|".join((str(int(d)), str(int(f)), str(int(t)), e, s, str(int(k))))
        for d, f, t, e, s, k in entries
    )
    value = 0x811C9DC5
    for byte in "\n".join(lines).encode("utf-8"):
        value = ((value ^ byte) * 0x01000193) & 0xFFFFFFFF
    return f"{value:08x}"


def _business(save, names, b, addr, latest, history, staff_by_addr, day, agencies=None,
              mod_rules: ModRules | None = None) -> dict:
    since = b.get("creationDay", 0)
    booked = latest.get(addr, {})
    st = booked if not history or history[-1][0] >= since else {}
    name = b.get("BusinessName")
    tag = ""
    if name and name.startswith("[") and "]" in name:
        tag = name[1 : name.index("]")]

    building = load_buildings(save).get(addr)
    neighbourhood = hood_key(building) if building else NEIGHBOURHOODS.get(tag, "")

    orders = save.items(b["orderHistory"])
    customer_by_day = {e["dayNumber"]: e.get("totalCustomers", 0) for e in orders}
    customer_days = [(day, seen) for day, seen in customer_by_day.items() if seen]
    revenue_days = [
        (dayno, by_addr[addr]["TotalSales"])
        for dayno, by_addr in history
        if addr in by_addr and by_addr[addr]["TotalSales"] > 0
    ]
    rhythm = _weekday_profile(revenue_days)
    customer_rhythm = _weekday_profile(customer_days)
    recent = orders[-STOCK_COVER_DAYS:]
    customers = recent[-1]["totalCustomers"] if recent else 0

    units_sold = collections.Counter()
    revenue_by_item = collections.Counter()
    free = lambda sale: sum(p.get("amount", 0) for p in save.items(sale.get("itemSoldBreakdownEntries"))
                            if isinstance(p, dict) and not p.get("price"))
    free_sold = collections.Counter()
    for entry in recent:
        for sale in save.items(entry.get("itemSales")):
            units_sold[sale["itemName"]] += sale.get("amountSold", 0)
            revenue_by_item[sale["itemName"]] += sale.get("totalPrice", 0)
            free_sold[sale["itemName"]] += free(sale)
    span = max(len(recent), 1)

    opened = b.get("creationDay", 0)
    trading = [e for e in orders
               if opened < e.get("dayNumber", 0) < day and e.get("totalCustomers", 0) >= 1]
    trade_window = trading[-STOCK_COVER_DAYS:]
    week_trading = sum(1 for e in trading if e.get("dayNumber", 0) >= day - 7)
    first_trade = trading[0].get("dayNumber", day - 7) if trading else day - 7
    open_days = min(7, max(1, day - first_trade))
    trade_sold, trade_free = collections.Counter(), collections.Counter()
    for entry in trade_window:
        for sale in save.items(entry.get("itemSales")):
            trade_sold[sale["itemName"]] += sale.get("amountSold", 0)
            trade_free[sale["itemName"]] += free(sale)
    young = day - opened < NEW_SITE_DAYS
    sold_days = collections.defaultdict(list)
    if young:
        for entry in trading:
            by_item = collections.Counter()
            for sale in save.items(entry.get("itemSales")):
                by_item[sale["itemName"]] += sale.get("amountSold", 0)
            for item, units in by_item.items():
                sold_days[item].append([entry["dayNumber"], units])

    stock = collections.Counter()
    has_uniform_locker = False
    for item in _item_instances(save, b["itemInstances"]):
        if item.get("itemName") == "ba:itemname_uniformlocker":
            has_uniform_locker = True
        for cargo in save.items(item.get("cargoInstances")):
            stock[cargo["itemName"]] += cargo.get("amount", 0)

    prices = {
        p["itemName"]: p["price"] for p in save.items(b["retailPrices"]) if p
    }
    offered = {i for i in save.items(b.get("cachedAvailableProducts")) if isinstance(i, str)}
    if offered:
        offered |= {PAPER_BAG} | ISSUED_ITEMS

    lines = []
    for item in _in_order(set(stock) | set(units_sold) | set(prices)):
        rate = units_sold[item] / span
        trade_rate = trade_sold[item] / len(trade_window) if trade_window else rate
        week_sold = (trade_rate * week_trading * 7 / open_days) if trade_window else rate * 7
        week_free = (trade_free[item] / len(trade_window) * week_trading * 7 / open_days) if trade_window \
            else free_sold[item] / span * 7
        lines.append(
            {
                "item": names.label(item),
                "slug": item,
                "units": int(stock[item]),
                "rate": round(rate, 1),
                "tradeRate": round(trade_rate, 1),
                "weekSold": round(week_sold, 1),
                **({"weekFree": round(week_free, 1)} if week_free else {}),
                **({"soldDays": sold_days[item]} if sold_days.get(item) else {}),
                "cover": round(stock[item] / rate, 1) if rate > 0.5 else None,
                "price": money(prices.get(item, 0)),
                "configuredPrice": _configured_price(prices.get(item)),
                "revenue": money(revenue_by_item[item] / span),
                "soldPrice": (round(revenue_by_item[item] / units_sold[item], 2)
                              if units_sold[item] > 0 else None),
                "soldPerDay": round(units_sold[item] / span),
                "soldPerWeek": round(units_sold[item] / span * 7),
                **({"issued": True} if item in ISSUED_ITEMS else {}),
                **({"retired": True} if offered and item not in offered else {}),
                "_sold": units_sold[item] / span,
                "_takings": revenue_by_item[item] / span,
                "_paid": (units_sold[item] - free_sold[item]) / span,
            }
        )
    lines.sort(key=lambda x: (x["cover"] is None, x["cover"] if x["cover"] else 0))

    series = []
    for dayno, by_addr in history[-30:]:
        s = by_addr.get(addr)
        if s:
            series.append(
                {
                    "day": dayno,
                    "profit": money(s["TotalProfit"]),
                    "revenue": money(s["TotalSales"]),
                    "customers": customer_by_day.get(dayno),
                }
            )

    crew = staff_by_addr.get(addr, [])
    sat = save.deref(b.get("satisfaction")) or {}
    promo = save.deref(b.get("promotion")) or {}
    mod_rules = mod_rules or ModRules(save)
    reported_promotion = mod_rules.footfall.get(addr)
    if reported_promotion and reported_promotion["status"] == "ready":
        promo = {**promo, "total": reported_promotion["writtenPromotion"]}
    btype = b.get("businessTypeName", "")
    revenue = money(st.get("TotalSales", 0))
    profit = money(st.get("TotalProfit", 0))

    if not name:
        status = "vacant"
    elif btype in RETAIL_TYPES:
        status = "retail"
    elif btype in OFFICE_TYPES:
        status = "office"
    elif btype in OVERHEAD_TYPES:
        status = "overhead"
    else:
        status = "support"

    demands = set(save.items(b.get("cachedFulfilledCustomerDemands")))
    not_made = DEMANDS_NOT_MADE.get(btype, ())
    missing_amenities = (
        [
            slug
            for slug in AMENITY_DEMANDS
            if slug not in demands and slug not in not_made
        ]
        if status == "retail"
        else []
    )
    wants_uniforms = status == "retail" and UNIFORM_DEMAND not in not_made
    uniform_gaps = _uniform_gaps(save, b, crew, names) if wants_uniforms else []
    campaigns, marketing = _marketing(save, b, building, status, neighbourhood, promo, agencies, mod_rules)
    occupancy = (mod_rules or ModRules(save)).occupancy_records
    ee = {}
    if occupancy is not None:
        recorded_day = history[-1][0] if history else day - 1
        components = occupancy["charges"].get((addr, recorded_day), {}) if st is booked else {}
        office = ba_mods.ee_office(save, addr, btype) if status == "office" or btype == "ba:businesstype_headquarters" else None
        ee = {"economyExpansion": {
            "cost": money(sum(components.values())),
            "components": {k: money(components[k]) for k in ba_mods.EE_COMPONENTS if k in components},
            "installation": money(sum(amount for stamp, amount, deducted in occupancy["setup"].get(addr, ())
                                      if deducted and stamp == recorded_day)) if st is booked else 0,
            "connectivityForcedClosed": bool(office and office["forcedClosed"]),
        }}

    return {
        "name": name or "Vacant lease",
        "tag": tag,
        "neighbourhood": neighbourhood,
        "code": tag or HOOD_TAG.get(neighbourhood, ""),
        "type": names.label(btype, "Empty"),
        "typeSlug": btype,
        "status": status,
        "costCentre": btype in COST_CENTRE_TYPES,
        "key": site_key(addr),
        "address": f"{house_number(b['StreetNumber'])} {names.street(b['StreetName'])}",
        "opened": b.get("creationDay", 0),
        "rent": money(b.get("RentPerDay", 0)),
        "capacity": b.get("customerCapacity", 0),
        "revenue": revenue,
        "cogs": money(st.get("TotalResources", 0)),
        "wages": money(st.get("SalaryExpenses", 0)),
        "marketing": money(st.get("MarketingExpenses", 0)),
        "theft": money(st.get("Theft", 0)),
        "licensing": money(st.get("LicensingFees", 0)),
        **ee,
        "profit": profit,
        "profitBefore": money(0 if st is booked else booked.get("TotalProfit", 0)),
        "margin": round(profit / revenue * 100, 1) if revenue else None,
        "satisfaction": {
            "overall": sat.get("overall", 0) if status in ("retail", "office") else None,
            "service": sat.get("customerService", 0),
            "pricing": sat.get("pricing", 0),
            "cleanliness": sat.get("cleanliness", 0),
            "facility": sat.get("facility", 0),
        },
        "promotion": promo.get("total", 0),
        **({"promotionUnavailable": True} if mod_rules.report("rlo") is not None
           and mod_rules.module("rlo", "footfall")["status"] != "disabled"
           and (not reported_promotion or reported_promotion["status"] != "ready") else {}),
        "traffic": promo.get("trafficIndex", 0),
        "marketingIndex": promo.get("marketing", 0),
        "campaigns": campaigns,
        "marketingPlan": marketing,
        "missingAmenities": missing_amenities,
        "amenities": (
            {
                group: slug in demands
                for slug, (group, _text) in AMENITY_DEMANDS.items()
                if slug not in not_made
            }
            if status == "retail"
            else None
        ),
        "uniformGaps": [names.label(skill) for skill in uniform_gaps],
        "uniformGapSkills": uniform_gaps,
        "shiftPrint": shift_print(schedule_entries(save, b)),
        "missingUniformLocker": wants_uniforms and not has_uniform_locker,
        "stationShifts": sum(1 for _ in _station_shifts(save, b, crew)),
        "hasTraded": revenue > 0
        or any(dayno >= since and by_addr.get(addr, {}).get("TotalSales", 0) > 0 for dayno, by_addr in history),
        "staff": len(crew),
        "staffCost": sum(c["daily"] for c in crew),
        **({"wageBasis": "ordinary-hourly"} if any(c.get("wageBasis") == "ordinary-hourly" for c in crew) else {}),
        **({"wageUnavailable": True, "staffCostUnavailable": True} if any(c.get("wageUnavailable") for c in crew) else {}),
        "crew": _crew(crew),
        "people": _people(crew),
        "rhythm": rhythm,
        "customerRhythm": customer_rhythm,
        "swing": _swing(rhythm or customer_rhythm),
        "peakDay": _peak_day(rhythm or customer_rhythm),
        "customers": customers,
        "basket": round(revenue / customers, 2) if customers else None,
        "security": round(b.get("securityLevelPercentage", 0)),
        "lines": lines,
        "series": series,
        "daysOpen": max(day - b.get("creationDay", day), 1),
        "tradeDays": len(trading),
    }


def _open_hours(save, reg) -> list:
    hours = [[] for _ in range(7)]
    for scheduled in save.items(reg.get("scheduleDays")):
        if not scheduled.get("isOpen") or not isinstance(scheduled.get("day"), int):
            continue
        hours[scheduled["day"] % 7] = sorted(
            [max(0, slot.get("startingHour") or 0), min(24, slot.get("endingHour") or 0)]
            for slot in save.items(scheduled.get("openingHourSlots"))
            if (slot.get("endingHour") or 0) > (slot.get("startingHour") or 0))
    return hours


def open_at(hours, closed, day, hour) -> bool:
    return not closed and any(start <= hour < end for start, end in hours[day % 7])


def next_open(hours, closed, day, hour) -> dict | None:
    if closed:
        return None
    for step in range(8 * 24):
        d, h = day + (hour + step) // 24, (hour + step) % 24
        if open_at(hours, False, d, h):
            return {"day": d, "hour": h}
    return None


def _marketing_agencies(save, names=None) -> list:
    root = save.root
    contacts = {(c.get("streetName"), c.get("streetNumber"))
                for c in save.items(root.get("Contacts")) if isinstance(c, dict)}
    regs = {_address_of(r): r
            for r in save.items(root.get("BuildingRegistrations")) if isinstance(r, dict)}
    day, hour = root.get("Day") or 0, int(root.get("Hour") or 0)
    out = []
    sources = [(addr, name, [MARKETING_TYPES[k][0] for k in kinds])
               for addr, (name, kinds) in MARKETING_AGENCIES.items()]
    facts = getattr(save, "facts", None)
    if facts:
        sources = [((a["street"], a["number"]), "", a["types"]) for a in facts["agencies"]]
    for addr, name, kinds in sources:
        reg = regs.get(addr) or {}
        hours, closed = _open_hours(save, reg), bool(reg.get("temporarilyClosed"))
        out.append({
            "key": site_key(addr),
            "name": reg.get("BusinessName") or name or f"{house_number(addr[1])} {_plain(addr[0].removeprefix('ba:street_'))}",
            "address": f"{house_number(addr[1])} {names.street(addr[0]) if names else _plain(addr[0].removeprefix('ba:street_'))}",
            "contact": addr in contacts,
            "types": kinds,
            "hours": hours,
            "closed": closed,
            "open": open_at(hours, closed, day, hour),
            "opens": next_open(hours, closed, day, hour),
        })
    return out


def _marketing(save, b, building, status, neighbourhood, promo, agencies=None,
               mod_rules: ModRules | None = None) -> tuple[list, dict | None]:
    mod_rules = mod_rules or ModRules(save)
    campaigns = []
    unknown_campaign = False
    types = (getattr(save, "facts", None) or {}).get("marketingTypes")
    campaign_names = {row["id"]: row["name"] for row in types} if types is not None else dict(enumerate(t[0] for t in MARKETING_TYPES))
    for c in save.items(b.get("marketingCampaigns")):
        kind = c.get("marketingTypeName")
        if type(kind) is not int or kind not in campaign_names:
            unknown_campaign = True
            continue
        unknown_campaign |= campaign_names[kind] not in MARKETING_IDS
        campaigns.append({"type": campaign_names[kind],
                          "agency": site_key(save.address(c.get("agencyAddress"))),
                          "enabled": bool(c.get("enabled"))})
    if status not in ("retail", "office") or not building:
        return campaigns, None
    if unknown_campaign or building.get("marketingUnavailable") or mod_rules.capabilities.get("marketing"):
        return campaigns, {"unavailable": True, "on": None, "needsSetup": False, "visit": [],
                           "costPlan": None, "costNow": None}
    sqm, kind = building.get("m"), building.get("t")
    rules = building.get("marketingRules")
    if not sqm or (not rules and (kind not in MARKETING_REACH or neighbourhood not in MARKETING_STRENGTH)):
        return campaigns, ({"unavailable": True, "on": None, "needsSetup": False, "visit": [],
                            "costPlan": None, "costNow": None} if building.get("factsUnavailable") else None)
    if agencies is None:
        agencies = _marketing_agencies(save)
    was = {MARKETING_IDS[c["type"]] for c in campaigns if c["enabled"]}
    entered = {MARKETING_IDS[c["type"]] for c in campaigns}
    contact = {a["key"] for a in agencies if a["contact"]}
    seller = {}
    for a in agencies:
        for t in a["types"]:
            seller.setdefault(MARKETING_IDS[t], a["key"])
    new_ok = {t for t, a in seller.items() if a in contact}
    free = entered | new_ok
    traffic = promo.get("trafficIndex", 0) or 0
    adjustments = {}
    if mod_rules.report("rlo") is not None:
        addr = _address_of(b)
        module = mod_rules.module("rlo", "footfall")
        if module["status"] != "disabled":
            current = mod_rules.footfall.get(addr)
            if not current or current["status"] != "ready" or mod_rules.promotion(addr, 0) is None:
                return campaigns, {"unavailable": True, "on": None, "needsSetup": False, "visit": [],
                                   "costPlan": None, "costNow": None}
            native_own = marketing_score(traffic, was, sqm, kind, neighbourhood, rules)[1]
            if current["ownPromotion"] != native_own:
                return campaigns, {"unavailable": True, "on": None, "needsSetup": False, "visit": [],
                                   "costPlan": None, "costNow": None}
            adjustments["promotion_fn"] = lambda own: mod_rules.promotion(addr, own)
        price_module = mod_rules.module("rlo", "prices")
        if price_module["status"] not in ("disabled", "ready"):
            return campaigns, {"unavailable": True, "on": None, "needsSetup": False, "visit": [],
                               "costPlan": None, "costNow": None}
        if price_module["status"] == "ready" and "ba:transaction_marketing" in price_module["data"]["livingTransactionTypes"]:
            adjustments["cost_fn"] = lambda cost: mod_rules.city_amount(cost)
    best = marketing_plan(traffic, was, sqm, kind, neighbourhood, rules=rules, **adjustments)
    plan = marketing_plan(traffic, was, sqm, kind, neighbourhood, free, rules, **adjustments)
    unavailable = bool(unknown_campaign or building.get("factsUnavailable") or
        best["modelNow"] != [promo.get("marketing", 0), promo.get("total", 0)] or
        (rules and [r["name"] for r in rules["types"]] != [r[0] for r in MARKETING_TYPES]))
    if not free and set(best["on"]) != was:
        plan = None
    better = plan is None or (best["promotion"], -best["cost"]) > (plan["promotion"], -plan["cost"])
    visit = sorted({seller[t] for t in set(best["on"]) - free if t in seller}) if better else []
    setup = new_ok - entered
    if unavailable:
        plan, visit, setup = None, [], set()
    fresh = set(plan["on"]) - entered if plan else set()
    name = lambda ids: [MARKETING_TYPES[i][0] for i in sorted(ids)]  # noqa: E731
    return campaigns, {
        **({"unavailable": True} if unavailable else {}),
        "on": name(plan["on"]) if plan else None,
        "was": name(was),
        "costNow": best["costNow"],
        "costPlan": plan["cost"] if plan else None,
        "marketingNow": promo.get("marketing", 0),
        "marketingPlan": plan["marketing"] if plan else None,
        "promotionNow": promo.get("total", 0),
        "promotionPlan": plan["promotion"] if plan else None,
        "target": plan["target"] if plan else None,
        "needsSetup": bool(setup),
        "setupTypes": name(setup),
        "setupAgencies": sorted({seller[t] for t in setup}),
        "agencies": sorted({seller[t] for t in fresh}),
        "visit": visit,
        "visitRaises": bool(visit) and (plan is None or best["promotion"] > plan["promotion"]),
    }


def _crew(crew: list) -> list:
    roles = collections.OrderedDict()
    for person in sorted(crew, key=lambda c: (c["role"], -c["level"])):
        entry = roles.setdefault(
            person["role"],
            {"role": person["role"], "count": 0, "daily": 0.0, "skill": 0, "absent": 0},
        )
        entry["count"] += 1
        entry["absent"] += 1 if person.get("absent") else 0
        entry["daily"] += person["daily"]
        if person.get("wageUnavailable"):
            entry["wageUnavailable"] = True
        if person.get("wageBasis"):
            entry["wageBasis"] = person["wageBasis"]
        entry["skill"] = max(entry["skill"], person["level"])
    for entry in roles.values():
        entry["daily"] = money(entry["daily"])
    return sorted(roles.values(), key=lambda r: -r["count"])


def _people(crew: list, unmet_by_id: dict | None = None) -> list:
    seen = collections.Counter()
    out = []
    for person in sorted(crew, key=lambda c: (c["role"], c["name"])):
        seen[person["role"]] += 1
        name = person["name"]
        if name == "?":
            name = f"{person['role']} {seen[person['role']]}"
        out.append(
            {
                "name": name,
                "role": person["role"],
                "absent": bool(person["absent"]),
                "daily": money(person["daily"]),
                **({"wageBasis": person["wageBasis"]} if person.get("wageBasis") else {}),
                **({"wageUnavailable": True} if person.get("wageUnavailable") else {}),
                **({"unmetDemands": unmet_by_id[person.get("id")]}
                   if unmet_by_id and unmet_by_id.get(person.get("id")) else {}),
            }
        )
    return out


def _chain_rhythm(save: Save, buildings: list, daily: list, day: int) -> dict:
    customers = collections.Counter()
    for b in buildings:
        for entry in save.items(b["orderHistory"]):
            customers[entry["dayNumber"]] += entry.get("totalCustomers", 0)
    profiles = {
        "revenue": _weekday_profile([(d["day"], d["revenue"]) for d in daily]),
        "profit": _weekday_profile(
            [(d["day"], d["profit"]) for d in daily if d["profit"] > 0]
        ),
        "customers": _weekday_profile(sorted(customers.items())),
    }
    reference = profiles["customers"] or profiles["revenue"]
    by_name = {p["day"]: p["index"] for p in reference} if reference else {}
    today = WEEKDAYS[day % 7]
    yesterday = WEEKDAYS[(day - 1) % 7]
    profiles["today"] = {"day": today, "index": by_name.get(today)}
    profiles["yesterday"] = {"day": yesterday, "index": by_name.get(yesterday)}
    profiles["basis"] = "customers" if profiles["customers"] else "revenue"
    end = daily[-1]["day"] if daily else None
    profiles["recent"] = {
        "days": RHYTHM_RECENT_DAYS,
        "revenue": _weekday_profile(
            [(d["day"], d["revenue"]) for d in daily], RHYTHM_RECENT_DAYS, end),
        "profit": _weekday_profile(
            [(d["day"], d["profit"]) for d in daily if d["profit"] > 0], RHYTHM_RECENT_DAYS, end),
        "customers": _weekday_profile(sorted(customers.items()), RHYTHM_RECENT_DAYS, end),
    }
    return profiles


def _product_rhythm(save: Save, buildings: list) -> dict:
    units = collections.defaultdict(collections.Counter)
    for b in buildings:
        for entry in save.items(b["orderHistory"]):
            for sale in save.items(entry.get("itemSales")):
                units[sale["itemName"]][entry["dayNumber"]] += sale.get("amountSold", 0)
    out = {}
    for item, by_day in units.items():
        profile = _weekday_profile(sorted(by_day.items()))
        if profile:
            out[item] = {
                "profile": profile,
                "peak": _peak_day(profile),
                "swing": _swing(profile),
                "weeks": _weeks(profile),
            }
    return out


def _sites_gone(save: Save, names: Names, latest: dict, rented: set, residential: set) -> list:
    regs = {}
    for b in save.items(save.root.get("BuildingRegistrations")):
        addr = _address_of(b)
        if all(addr):
            regs[addr] = b
    out = []
    for addr in _in_order(set(latest) - rented - residential):
        name = (regs.get(addr) or {}).get("BusinessName")
        out.append({"name": name or names.addr(addr),
                    "profit": money(latest[addr].get("TotalProfit", 0))})
    return [g for g in out if g["profit"]]


def _daily_series(save: Save, summaries: list) -> list:
    occupancy = ba_mods.ee_records(save)
    out = []
    for s in summaries:
        revenue = cogs = wages = rent = marketing = theft = 0.0
        business_addresses = set()
        for st in save.items(s["businessIncomeStatements"]):
            business_addresses.add(save.address(st.get("Address")))
            revenue += st.get("TotalSales", 0)
            cogs += st.get("TotalResources", 0)
            wages += st.get("SalaryExpenses", 0)
            rent += st.get("RentExpenses", 0)
            marketing += st.get("MarketingExpenses", 0)
            theft += st.get("Theft", 0)
        out.append(
            {
                "day": s["dayNumber"],
                "profit": money(s.get("totalProfit", 0)),
                "business": money(s.get("totalBusinessProfit", 0)),
                "revenue": money(revenue),
                "cogs": money(cogs),
                "wages": money(wages),
                "rent": money(rent),
                "marketing": money(marketing),
                "theft": money(theft),
                "loans": money(-s.get("totalLoanExpenses", 0)),
                "insurance": money(-s.get("totalHealthInsuranceExpenses", 0)),
                "homes": money(s.get("totalResidentialExpenses", 0)),
                "parking": money(-s.get("parkingFees", 0)),
                "realEstate": money(s.get("totalRealEstate", 0)),
                "salary": money(s.get("salaryIncome", 0)),
            }
        )
        food = ba_street_food.statement(save, s)
        if occupancy is not None:
            out[-1]["economyExpansionBill"] = money(sum(
                sum(occupancy["charges"].get((addr, s["dayNumber"]), {}).values())
                for addr in _in_order(business_addresses)))
        if food is not None:
            row = out[-1]
            row["streetFood"] = food
            for key in ("revenue", "cogs", "wages"):
                row[key] = money(row[key] + food[key])
            row["parking"] = money(row["parking"] - food["parking"])
    return out


def _loans(save: Save, names: Names) -> list:
    out = []
    for l in save.items(save.root["Loans"]):
        remaining = money(l.get("remainingAmount", 0))
        total = money(l.get("totalAmount", 0))
        bank = save.address(l.get("bankAddress"))
        out.append(
            {
                "bank": names.addr(bank),
                "key": site_key(bank),
                "total": total,
                "remaining": remaining,
                "repaid": round((1 - remaining / total) * 100, 1) if total else 0,
                "dailyPayment": money(l.get("dailyPayment", 0)),
                "dailyInterest": money(l.get("dailyInterest", 0)),
            }
        )
    return sorted(out, key=lambda x: -x["remaining"])


def _products(businesses: list) -> list:
    agg = collections.defaultdict(
        lambda: {"revenue": 0.0, "units": 0.0, "week": 0, "stock": 0, "stores": 0}
    )
    for b in businesses:
        for line in b["lines"]:
            sold, takings = line.get("_sold"), line.get("_takings")
            if not line["revenue"] and not line["units"]:
                continue
            rec = agg[line["slug"]]
            rec["item"] = line["item"]
            rec["revenue"] += line["revenue"] if takings is None else takings
            rec["units"] += line.get("rate", line["soldPerDay"]) if sold is None else sold
            rec["week"] += line["soldPerWeek"]
            rec["stock"] += line["units"]
            rec["stores"] += 1 if line["revenue"] else 0
    out = [{"item": v.pop("item"), "slug": k, **v} for k, v in agg.items()]
    for rec in out:
        rec["price"] = round(rec["revenue"] / rec["units"], 2) if rec["units"] else 0
        rec["revenue"] = money(rec["revenue"])
        rec["units"] = round(rec["units"])
    return sorted(out, key=lambda x: -x["revenue"])


def _staff_summary(staff: list, businesses: list) -> dict:
    by_role = collections.Counter(s["role"] for s in staff)
    cost_by_role = collections.Counter()
    for s in staff:
        cost_by_role[s["role"]] += s["daily"]
    by_site = collections.Counter()
    site_name = {}
    for b in businesses:
        by_site[b["key"]] += b["staff"]
        site_name[b["key"]] = b["name"]
    return {
        "total": len(staff),
        "dailyCost": sum(s["daily"] for s in staff),
        **({"wageBasis": "ordinary-hourly"} if any(s.get("wageBasis") == "ordinary-hourly" for s in staff) else {}),
        **({"wageUnavailable": True} if any(s.get("wageUnavailable") for s in staff) else {}),
        "avgSatisfaction": round(sum(s["satisfaction"] for s in staff) / len(staff), 1)
        if staff
        else 0,
        "unhappy": sum(1 for s in staff if s["satisfaction"] < 70),
        "absent": sum(1 for s in staff if s["absent"]),
        "complaining": sum(1 for s in staff if s["complaining"]),
        "roles": sorted(
            ({"role": r, "count": c, "cost": round(cost_by_role[r]),
              **({"wageUnavailable": True} if any(p.get("wageUnavailable") and p["role"] == r for p in staff) else {})}
              for r, c in by_role.items()),
            key=lambda x: -x["count"],
        ),
        "sites": sorted(
            ({"site": site_name[k], "key": k, "count": c} for k, c in by_site.items() if c),
            key=lambda x: -x["count"],
        ),
    }


def _openable_types(names: Names) -> list[str]:
    found = set()
    for key in names.locale:
        match = _BUSINESS_HELP_RE.match(key)
        if match:
            found.add(match.group(1))
    return sorted(found)


def _owned_buildings(save: Save, names: Names) -> list[dict]:
    result = []
    for entry in save.items(save.root.get("realEstate")):
        address = save.address(entry.get("address"))
        if address:
            result.append({
                "key": site_key(address), "address": names.addr(address),
                "purchaseDay": entry.get("purchaseDay"),
                "purchasePrice": money(entry["purchasePrice"]) if entry.get("purchasePrice") is not None else None,
            })
    return result


def _homes(buildings: list, residential: set, names: Names, save=None) -> list[dict]:
    table = load_buildings(save)
    result = []
    for b in buildings:
        addr = _address_of(b, strict=True)
        if addr in residential:
            row = table.get(addr) or {}
            result.append({
                "key": site_key(addr),
                "address": f"{house_number(b['StreetNumber'])} {names.street(b['StreetName'])}",
                "rent": money(b.get("RentPerDay") or 0),
                "m": row.get("m") or None,
                "hood": hood_key(row),
            })
    return result


def _goals(save: Save, names: Names, businesses: list) -> dict:
    ach = save.deref(save.root.get("achievementsData")) or {}
    diplomas = save.items(save.root["PlayerDiplomas"])
    rivals = save.items(save.root.get("specialRivalStates"))
    goals_done = save.items(save.root["completedPersonalGoals"])
    return {
        "completed": len(goals_done),
        "diplomas": sum(1 for d in diplomas if d.get("completed")),
        "diplomasTotal": len(diplomas),
        "rivalsDefeated": sum(1 for r in rivals if r.get("isDefeated")),
        "rivalsTotal": len(rivals),
        "goodsProduced": ach.get("goodsProducedInFactories", 0),
        "taxesPaid": money(ach.get("taxesPaid", 0)),
        "typesRun": len({b["typeSlug"] for b in businesses if b["status"] in ("retail", "office")}),
        "typesTotal": len(_openable_types(names)),
        "buildingsOwned": len(save.items(save.root.get("realEstate"))),
        "buildingsTotal": len(load_buildings(save)),
        "goalsDone": len(goals_done),
        "goalsTotal": None,
    }


def _deepest_use(per_day, weekly, day, until, left_today, rounds=False, extra=None, steady=None, drop=True):
    extra = extra or {}
    used = deepest = 0.0
    for ahead in range(max(0, until - day + (1 if rounds else 0))):
        share = left_today if ahead == 0 else 1
        used += (per_day * weekly[(day + ahead) % 7] + extra.get(day + ahead, 0.0)) * share
        used += _steady_on(steady, ahead, day + ahead < until or not drop)
        deepest = max(deepest, used)
    return deepest


def _steady_on(steady, ahead, before_drop=True):
    if not steady or not before_drop:
        return 0.0
    return steady[0] * (steady[1] if ahead == 0 else 1.0)


def _import_catch_up(stock, per_day, weekly, day, arrives, left_today, rounds=False, extra=None, steady=None,
                     drop=True):
    return max(0, math.ceil(
        _deepest_use(per_day, weekly, day, arrives, left_today, rounds, extra, steady, drop) - stock))


def _import_setting(supply: dict) -> dict:
    return {
        "smart": supply.get("smart", False),
        "target": supply.get("target"),
        "plain": supply.get("plain", supply.get("weekly", 0)),
        "plainAfter": supply.get("plainAfter", 0),
        "plainBefore": supply.get("plainBefore", 0),
        "levelImporter": supply.get("levelImporter"),
        "levelName": supply.get("levelName", supply.get("levelImporter")),
        "levelId": supply.get("levelId"),
        "levelAt": supply.get("levelAt"),
        "pass": [{"amount": d["amount"], "smart": d["smart"]} for d in supply.get("pass", [])],
        "arrivedLastWeek": supply.get("arrived", supply.get("lastWeek", 0)),
        "contracts": supply.get("contracts", []),
    }


def _import_ranks(save: Save, partnerships: list) -> list:
    first_of = {}
    for order, partnership in enumerate(partnerships):
        first_of.setdefault(save.address(partnership.get("importAddress")), order)
    return [
        (first_of[save.address(partnership.get("importAddress"))], order)
        for order, partnership in enumerate(partnerships)
    ]


def _contract_list(contracts: list) -> list:
    return [
        {k: v for k, v in c.items() if k != "rank"}
        for c in sorted(contracts, key=lambda c: c["rank"])
    ]


def _import_level(drops: list) -> dict:
    stock, holds, last = 0, None, None
    for i, drop in enumerate(drops):
        if drop["smart"]:
            last = i
            brought = max(0, drop["amount"] - max(stock, 0))
            if brought > 0:
                holds = i
        else:
            brought = drop["amount"]
        stock += brought
    if last is None:
        return {"smart": False, "level": None, "at": None, "plainBefore": 0, "plainAfter": 0}
    at = holds if holds is not None else last
    plain = lambda part: sum(d["amount"] for d in part if not d["smart"])
    return {"smart": True, "level": drops[at]["amount"], "at": at,
            "plainBefore": plain(drops[:at]), "plainAfter": plain(drops[at + 1:])}


def _import_pass(drops: list, at: int, level) -> float:
    return _import_drop(0, [dict(d, amount=level) if i == at else d for i, d in enumerate(drops)])


def _level_for(drops: list, at: int, need) -> int:
    step = SUPPLY_ROUND_TO
    lo, hi = 0, math.ceil(max(need, 0) / step)
    while lo < hi:
        mid = (lo + hi) // 2
        if _import_pass(drops, at, mid * step) >= need:
            hi = mid
        else:
            lo = mid + 1
    return lo * step


def _raise_import(supply: dict, need) -> int:
    if supply.get("smart") and supply.get("pass") and supply.get("levelAt") is not None:
        return _level_for(supply["pass"], supply["levelAt"], need)
    if supply.get("smart"):
        return _ceil_ten(max(0, need - supply.get("plainAfter", 0)))
    return _ceil_ten(need)


def _level_name(contracts: list, importer, order):
    if importer is None:
        return None
    own = [c["order"] for c in contracts if c["importer"] == importer]
    if len(own) < 2 or order not in own:
        return importer
    return msg("sb.py.levelName", "{importer}, its {nth} of {n} contracts here",
               importer=importer, nth=_ordinal_msg(own.index(order) + 1), n=len(own))


def _ordinal_msg(n: int) -> Msg:
    if 10 <= n % 100 <= 20:
        return msg("sb.py.ord.th", "{n}th", n=n)
    last = n % 10
    if last == 1:
        return msg("sb.py.ord.st", "{n}st", n=n)
    if last == 2:
        return msg("sb.py.ord.nd", "{n}nd", n=n)
    if last == 3:
        return msg("sb.py.ord.rd", "{n}rd", n=n)
    return msg("sb.py.ord.th", "{n}th", n=n)


def _smart_words(level, plain_after, plain_before=0):
    said = dict(level=level, before=plain_before, after=plain_after)
    if plain_before and plain_before > level:
        if plain_after:
            return msg("f.smart.passes.plus", "Smart Delivery keeps {level:,} in stock, but the {before:,} a week "
                       "delivered before it already passes the {level:,} level, plus {after:,} a week on top", **said)
        return msg("f.smart.passes", "Smart Delivery keeps {level:,} in stock, but the {before:,} a week "
                   "delivered before it already passes the {level:,} level", **said)
    if plain_before and plain_before == level:
        if plain_after:
            return msg("f.smart.reaches.plus", "Smart Delivery keeps {level:,} in stock, but the {before:,} a week "
                       "delivered before it already reaches the {level:,} level, plus {after:,} a week on top", **said)
        return msg("f.smart.reaches", "Smart Delivery keeps {level:,} in stock, but the {before:,} a week "
                   "delivered before it already reaches the {level:,} level", **said)
    if plain_before:
        if plain_after:
            return msg("f.smart.counting.plus", "Smart Delivery keeps {level:,} in stock, counting the {before:,} a "
                       "week delivered before it, plus {after:,} a week on top", **said)
        return msg("f.smart.counting", "Smart Delivery keeps {level:,} in stock, counting the {before:,} a week "
                   "delivered before it", **said)
    if plain_after:
        return msg("f.smart.plus", "Smart Delivery keeps {level:,} in stock, plus {after:,} a week on top", **said)
    return msg("f.smart", "Smart Delivery keeps {level:,} in stock", **said)


def _import_drop(stock, drops):
    brought = 0
    for drop in drops:
        if drop.get("smart"):
            brought += max(0, drop["amount"] - max(stock + brought, 0))
        else:
            brought += drop["amount"]
    return brought


def _scheduled_import_gap(stock, per_day, weekly, day, deliveries, left_today, rounds=False, added=None,
                          steady=None):
    added = added or {}
    drops = collections.defaultdict(list)
    for delivery in deliveries:
        if delivery["day"] >= day:
            drops[delivery["day"]].append(delivery)
    if len(drops) < 2:
        return None
    for same_day in drops.values():
        same_day.sort(key=lambda d: d.get("rank", 0))
    until = max(drops)
    last = until + 1 if rounds else until

    def walk(extra):
        remaining, elapsed, low = stock + extra, 0.0, 0.0
        cover = runs_out = None
        for when in range(day, last):
            if when in drops and not rounds:
                remaining += _import_drop(remaining, drops[when])
            share = left_today if when == day else 1.0
            use = (per_day * weekly[when % 7] + added.get(when, 0.0)) * share
            eat = _steady_on(steady, when - day, when < until)
            if not rounds:
                use, eat = use + eat, 0.0
            if use > remaining and cover is None:
                cover = elapsed + share * max(remaining, 0) / use if use else elapsed
                runs_out = when
            remaining -= use
            low = min(low, remaining)
            if when in drops and rounds:
                remaining += _import_drop(remaining, drops[when])
            if eat:
                if eat > remaining and cover is None:
                    cover = elapsed + share * max(remaining, 0) / eat
                    runs_out = when
                remaining -= eat
                low = min(low, remaining)
            elapsed += share
        return (cover if cover is not None else elapsed), runs_out, -low

    cover, runs_out, deficit = walk(0)
    catch_up = math.ceil(deficit)
    if deficit > 0 and any(d.get("smart") for same_day in drops.values() for d in same_day):
        lo, hi = 0, math.ceil(sum(
            max(0.0, (per_day * weekly[when % 7] + added.get(when, 0.0)) * (left_today if when == day else 1.0))
            + _steady_on(steady, when - day, when < until)
            for when in range(day, last)
        ))
        while lo < hi:
            mid = (lo + hi) // 2
            if walk(mid)[1] is None:
                hi = mid
            else:
                lo = mid + 1
        catch_up = lo
    return {"until": until, "cover": cover,
            "runsOut": runs_out, "catchUp": catch_up}


def _coming_week(points: list, day: int) -> float | None:
    if len(points) < 2:
        return None
    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    mx, my = sum(xs) / len(xs), sum(ys) / len(ys)
    spread = sum((x - mx) ** 2 for x in xs)
    slope = sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / spread if spread else 0.0
    return max(0.0, my + slope * (day + 3 - mx))


def _plan_dag(edges: dict, index: dict, supplied, uses=lambda _site, _item: False,
              surplus=lambda _site, _item: 0.0) -> dict:
    by_item = collections.defaultdict(lambda: collections.defaultdict(set))
    for source, legs in edges.items():
        if source not in index:
            continue
        for dest, item, _target in legs:
            if dest in index and dest != source:
                by_item[item][source].add(dest)
    dropped = set()
    for item in _in_order(by_item):
        graph = by_item[item]
        order, low, on, stack, comps, counter = {}, {}, set(), [], [], [0]
        nodes = _in_order(set(graph) | {d for ds in graph.values() for d in ds})
        for root in nodes:
            if root in order:
                continue
            work = [(root, iter(_in_order(graph.get(root, ()))))]
            order[root] = low[root] = counter[0]
            counter[0] += 1
            stack.append(root)
            on.add(root)
            while work:
                node, it = work[-1]
                advanced = False
                for nxt in it:
                    if nxt not in order:
                        order[nxt] = low[nxt] = counter[0]
                        counter[0] += 1
                        stack.append(nxt)
                        on.add(nxt)
                        work.append((nxt, iter(_in_order(graph.get(nxt, ())))))
                        advanced = True
                        break
                    if nxt in on:
                        low[node] = min(low[node], order[nxt])
                if advanced:
                    continue
                work.pop()
                if work:
                    low[work[-1][0]] = min(low[work[-1][0]], low[node])
                if low[node] == order[node]:
                    comp = []
                    while True:
                        top = stack.pop()
                        on.discard(top)
                        comp.append(top)
                        if top == node:
                            break
                    comps.append(comp)
        for comp in comps:
            if len(comp) < 2:
                continue
            members = set(comp)
            hops = {m: 0 for m in members if supplied(m, item)}
            frontier = list(_in_order(hops))
            while frontier:
                nxt_frontier = []
                for m in frontier:
                    for d in _in_order(graph.get(m, ())):
                        if d in members and d not in hops:
                            hops[d] = hops[m] + 1
                            nxt_frontier.append(d)
                frontier = nxt_frontier
            back = collections.defaultdict(set)
            for m in members:
                for d in graph.get(m, ()):
                    if d in members:
                        back[d].add(m)
            dist = {m: 0 for m in members
                    if uses(m, item) or any(d not in members for d in graph.get(m, ()))}
            frontier = list(_in_order(dist))
            while frontier:
                nxt_frontier = []
                for m in frontier:
                    for b in _in_order(back.get(m, ())):
                        if b not in dist:
                            dist[b] = dist[m] + 1
                            nxt_frontier.append(b)
                frontier = nxt_frontier
            rank = {m: (0 if supplied(m, item) else 1, -round(surplus(m, item), 6),
                        hops.get(m, len(members)), -dist.get(m, -1), m) for m in members}
            for m in members:
                for d in graph.get(m, ()):
                    if d in members and not rank[m] < rank[d]:
                        dropped.add((m, d, item))
    if not dropped:
        return edges
    return {source: [(d, i, t) for d, i, t in legs if (source, d, i) not in dropped]
            for source, legs in edges.items()}


def _share_out(total: float, weights: dict, caps: dict) -> dict:
    parts, left, active = {}, total, {s: w for s, w in weights.items() if w > 0}
    while active and left > 1e-9:
        whole = sum(active.values())
        over = {s for s, w in active.items()
                if caps.get(s) is not None and left * w / whole > caps[s] - parts.get(s, 0.0)}
        if not over:
            for s, w in active.items():
                parts[s] = parts.get(s, 0.0) + left * w / whole
            break
        for s in over:
            room = max(0.0, caps[s] - parts.get(s, 0.0))
            parts[s] = parts.get(s, 0.0) + room
            left -= room
            del active[s]
    return parts


def _share_with_room(total: float, weights: dict, caps: dict, own: float = 0.0) -> dict:
    parts = _share_out(total, weights, caps)
    left = max(0.0, total - sum(parts.values()) - own)
    whole = sum(w for w in weights.values() if w > 0)
    if left > 1e-9 and whole:
        for sender, w in weights.items():
            if w > 0:
                parts[sender] = parts.get(sender, 0.0) + left * w / whole
    return parts


HAND_ON_PASSES = 50


def _pooled_level(room: float, wants: list) -> float | None:
    if sum(desired for _share, desired in wants) <= room:
        return None
    room = max(0.0, room)
    left, level = room, 0.0
    open_sites = sorted((desired / share, share, desired) for share, desired in wants if share > 0)
    weight = sum(share for _stop, share, _desired in open_sites)
    for stop, share, desired in open_sites:
        if weight <= 0 or left <= stop * weight - level * weight:
            break
        left -= (stop - level) * weight
        level = stop
        weight -= share
    return level + (left / weight if weight > 0 else 0.0)


def _held_levels(sites: dict, limits: dict, fixed: dict, route_caps: dict | None = None) -> dict:
    route_caps = route_caps or {}
    shared = {site: (residual, {s: w for s, w in weights.items() if w > 0})
              for site, (residual, weights, own) in sites.items()
              if residual > 0 and (own > 0 or sum(1 for w in weights.values() if w > 0) > 1)}
    by_sender = collections.defaultdict(list)
    for site, (_residual, weights) in shared.items():
        for sender in weights:
            if limits.get(sender) is not None:
                by_sender[sender].append(site)
    levels = {}
    for _pass in range(HAND_ON_PASSES):
        moved = False
        for sender in _in_order(by_sender):
            wants = []
            for site in by_sender[sender]:
                residual, weights = shared[site]
                whole = sum(weights.values())
                caps = {s: levels[s] * residual * w / whole for s, w in weights.items()
                        if s != sender and s in levels}
                desired = _share_with_room(residual, weights, caps).get(sender, 0.0)
                if (sender, site) in route_caps:
                    desired = min(desired, route_caps[(sender, site)])
                wants.append((residual * weights[sender] / whole, desired))
            level = _pooled_level(limits[sender] - fixed.get(sender, 0.0), wants)
            was = levels.get(sender)
            if level is None:
                if was is not None:
                    del levels[sender]
                    moved = True
            elif was is None or abs(level - was) > 1e-6 * max(1.0, was):
                levels[sender] = level
                moved = True
        if not moved:
            break
    return levels



def _solve_linear(rows: list, rhs: list) -> list:
    n = len(rhs)
    rhs = list(rhs)
    for col in range(n):
        pivot = max(range(col, n), key=lambda r: abs(rows[r][col]))
        if pivot != col:
            rows[col], rows[pivot] = rows[pivot], rows[col]
            rhs[col], rhs[pivot] = rhs[pivot], rhs[col]
        head = rows[col][col]
        if head == 0:
            continue
        for r in range(col + 1, n):
            factor = rows[r][col] / head
            if factor:
                row, top = rows[r], rows[col]
                for c in range(col, n):
                    row[c] -= factor * top[c]
                rhs[r] -= factor * rhs[col]
    out = [0.0] * n
    for col in range(n - 1, -1, -1):
        head = rows[col][col]
        if head:
            out[col] = (rhs[col] - sum(rows[col][c] * out[c] for c in range(col + 1, n))) / head
    return out


LEAST_LOAD_STEPS = 200
# The most times _splits() solves a chain on its own hold-down's draws, and
# the most for a chain past ROUTE_POLISH_SITES sites. Raising the large cap
# from 50 to 150 added ~0.14-0.29 s native / ~0.4 s Pyodide at 31-32 sites,
# and ~0.5 s native / ~1.5 s Pyodide at 60 sites (the drifting-pair probe).
# Each pass solves on the last pass's asks; they stop where two
# passes agree to 1e-7. Fuzzed chains of up to ten sites: of 12,000 shapes
# with two shops, the slowest settled within 254 solves; of 8,000 denser ones
# with three shops, 40 were still moving at 300 passes and 6 at 3,000. At the
# cap the last split stands as approximate, and stderr and the board are told.
CHAIN_DRAW_PASSES = 300
CHAIN_DRAW_PASSES_LARGE = 150
LINE_FULL_SLACK = 1e-6
MERGE_SHARE_SLACK = 1e-9
ROUTE_POLISH_SITES = 30

_SAID_ONCE: set = set()


def _agree(new, old, rel: float = 1e-7) -> bool:
    pairs = ((new[k], old[k]) for k in old) if isinstance(old, dict) else zip(new, old)
    return all(abs(a - b) <= rel * max(1.0, abs(b)) for a, b in pairs)


def _said_once(text: str) -> None:
    if text not in _SAID_ONCE:
        _SAID_ONCE.add(text)
        print(text, file=sys.stderr, flush=True)


def _least_load_flow(draws: dict, producers: list, routes: list, reach: dict) -> tuple | None:
    total = sum(draws.values())
    if total <= 0 or not producers:
        return ([0.0] * len(producers), [0.0] * len(routes)) if total <= 0 else None
    at = {site: i for i, site in enumerate(draws)}
    count = len(at)
    inner = {}
    for site in reach:
        inner[site] = count
        count += 1
    least = min(c for _s, c in producers) / total
    tie = 1e-5 * total / max(c for _s, c in producers)
    penalty = 4.0 / least + 1.0
    edges, owner, routes_at = [], [], set()
    for k, (site, capacity) in enumerate(producers):
        edges.append((-1, at[site], total / capacity, 0.0, math.inf))
        owner.append(("made", k))
    for r, (sender, site, most, weight) in enumerate(routes):
        head = inner.get(site, at[site])
        curve = tie / max(weight, 1e-3)
        routes_at.add(len(edges))
        edges.append((at[sender], head, curve, 0.0, math.inf if most is None else most / total))
        owner.append(("route", r))
        if most is not None:
            routes_at.add(len(edges))
            edges.append((at[sender], head, curve, penalty, math.inf))
            owner.append(("route", r))
    for site, most in reach.items():
        routes_at |= {len(edges), len(edges) + 1}
        edges.append((inner[site], at[site], tie, 0.0, most / total))
        edges.append((inner[site], at[site], tie, penalty, math.inf))
        owner += [None, None]
    need = [0.0] * count
    for site, drawn in draws.items():
        need[at[site]] = drawn / total
    whole = sum(c for _s, c in producers) / total
    price = [2.0 / whole] * count

    def point(price, step=None, t=0.0):
        out = []
        for a, b, curve, cost, _up in edges:
            pa = 0.0 if a < 0 else price[a] + (t * step[a] if step else 0.0)
            pb = price[b] + (t * step[b] if step else 0.0)
            out.append((pb - pa - cost) / (2 * curve))
        return out

    def flow_at(z):
        return [min(max(v, 0.0), e[4]) for v, e in zip(z, edges)]

    def balance(x):
        gap = list(need)
        for (a, b, *_rest), f in zip(edges, x):
            gap[b] -= f
            if a >= 0:
                gap[a] += f
        return gap

    for _step in range(LEAST_LOAD_STEPS):
        z = point(price)
        x = flow_at(z)
        gap = balance(x)
        if max(abs(g) for g in gap) <= 1e-8:
            break
        rows = [[0.0] * count for _ in range(count)]
        for (a, b, curve, _cost, up), v in zip(edges, z):
            if 0.0 <= v <= up:
                k = 1.0 / (2 * curve)
                rows[b][b] += k
                if a >= 0:
                    rows[a][a] += k
                    rows[a][b] -= k
                    rows[b][a] -= k
        ridge = 1e-12 * max(rows[i][i] for i in range(count)) or 1e-12
        for i in range(count):
            rows[i][i] += ridge
        step = _solve_linear(rows, gap)
        rate = [((step[b]) - (0.0 if a < 0 else step[a])) / (2 * curve)
                for a, b, curve, _cost, _up in edges]
        through = [(step[b]) - (0.0 if a < 0 else step[a]) for a, b, *_rest in edges]
        base = sum(n * s for n, s in zip(need, step))

        def slope(t):
            return base - sum(s * min(max(v + t * r, 0.0), e[4])
                              for s, v, r, e in zip(through, z, rate, edges))

        stops = sorted({t for v, r, e in zip(z, rate, edges) if r
                        for t in ((-v / r), ((e[4] - v) / r) if e[4] < math.inf else -1.0)
                        if t > 1e-15})
        last_t, last = 0.0, slope(0.0)
        t_best = None
        for t in stops:
            now = slope(t)
            if now <= 0:
                t_best = last_t + last * (t - last_t) / (last - now) if last > now else t
                break
            last_t, last = t, now
        if t_best is None:
            fall = sum(s * r for s, v, r, e in zip(through, z, rate, edges)
                       if 0.0 < v + (last_t + 1.0) * r < e[4])
            t_best = last_t + last / fall if fall > 0 else max(last_t, 1.0)
        price = [p + t_best * s for p, s in zip(price, step)]
    else:
        return None
    x = _polished(edges, need, count, point(price), routes_at)
    if x is None:
        return None
    if len(draws) <= ROUTE_POLISH_SITES:
        made_at = {e: x[e] for e, tag in enumerate(owner) if tag and tag[0] == "made"}
        on_bounds = [-1.0 if f <= 0.0 else e[4] + 1.0 if f >= e[4] else f for f, e in zip(x, edges)]
        routed = _polished(edges, need, count, on_bounds, set(), made_at)
        if routed is not None and max(abs(g) for g in balance(routed)) <= 1e-9:
            x = routed
    made, routed = [0.0] * len(producers), [0.0] * len(routes)
    for tag, f in zip(owner, x):
        if tag and tag[0] == "made":
            made[tag[1]] += f * total
        elif tag:
            routed[tag[1]] += f * total
    return made, routed


POLISH_ROUNDS = 50


def _polished(edges: list, need: list, count: int, z: list, weak: set, pinned: dict | None = None) -> list | None:
    fixed = dict(pinned or {})
    for e, ((_a, _b, _c, _cost, up), v) in enumerate(zip(edges, z)):
        if e in fixed:
            continue
        if v < 0:
            fixed[e] = 0.0
        elif v > up:
            fixed[e] = up
    give = 0.0
    if pinned:
        give = 1e-9 / max((2 * edges[e][2] for e in range(len(edges)) if e not in pinned), default=1.0)
    for _round in range(POLISH_ROUNDS):
        free = [e for e in range(len(edges)) if e not in fixed]
        at = {e: i for i, e in enumerate(free)}
        size = len(free) + count
        rows = [[0.0] * size for _ in range(size)]
        rhs = [0.0] * size
        for e in free:
            a, b, curve, cost, _up = edges[e]
            i = at[e]
            rows[i][i] = 2 * curve * (1e-7 if e in weak else 1.0)
            rows[i][len(free) + b] -= 1.0
            if a >= 0:
                rows[i][len(free) + a] += 1.0
            rhs[i] = -cost
        for n in range(count):
            rhs[len(free) + n] = need[n]
        for e in free:
            a, b, *_rest = edges[e]
            rows[len(free) + b][at[e]] += 1.0
            if a >= 0:
                rows[len(free) + a][at[e]] -= 1.0
        for e, f in fixed.items():
            a, b, *_rest = edges[e]
            rhs[len(free) + b] -= f
            if a >= 0:
                rhs[len(free) + a] += f
        for n in range(count):
            rows[len(free) + n][len(free) + n] -= give
        out = _solve_linear([row[:] for row in rows], rhs)
        if give:
            for _refine in range(3):
                left = [r - sum(c * v for c, v in zip(row, out)) for row, r in zip(rows, rhs)]
                for n in range(count):
                    left[len(free) + n] -= give * out[len(free) + n]
                out = [v + d for v, d in zip(out, _solve_linear([row[:] for row in rows], left))]
        price = out[len(free):]
        worst, move = 1e-9, None
        for e in free:
            f, up = out[at[e]], edges[e][4]
            if -f > worst:
                worst, move = -f, (e, 0.0)
            if f - up > worst:
                worst, move = f - up, (e, up)
        for e, f in fixed.items():
            if pinned and e in pinned:
                continue
            a, b, curve, cost, _up = edges[e]
            curve *= 1e-7 if e in weak else 1.0
            gain = price[b] - (price[a] if a >= 0 else 0.0) - cost - 2 * curve * f
            if pinned:
                gain /= 2 * curve
            if (gain if f == 0.0 else -gain) > worst:
                worst, move = abs(gain), (e, None)
        if move is None:
            flows = [0.0] * len(edges)
            for e in free:
                flows[e] = min(max(out[at[e]], 0.0), edges[e][4])
            for e, f in fixed.items():
                flows[e] = f
            return flows
        e, bound = move
        if bound is None:
            del fixed[e]
        else:
            fixed[e] = bound
    return None


def _max_flow(caps: dict, source, sink) -> float:
    left = collections.defaultdict(lambda: collections.defaultdict(float))
    for (a, b), most in caps.items():
        left[a][b] += most
        left[b][a] += 0.0
    total = 0.0
    while True:
        back, queue = {source: None}, collections.deque([source])
        while queue and sink not in back:
            here = queue.popleft()
            for there, room in left[here].items():
                if room > 1e-9 and there not in back:
                    back[there] = here
                    queue.append(there)
        if sink not in back:
            return total
        path, node = [], sink
        while back[node] is not None:
            path.append((back[node], node))
            node = back[node]
        push = min(left[a][b] for a, b in path)
        if push == math.inf:
            return math.inf
        for a, b in path:
            left[a][b] -= push
            left[b][a] += push
        total += push


def _supply_walk(index: dict, edges: dict, leaves: dict, eats: dict, steady: dict,
                 drops: dict, unknown: set, routed=None) -> dict:
    def supplied(site, item):
        n = (site, item)
        return bool(drops.get(n) or steady.get(n) or n in unknown)

    def surplus(site, item):
        n = (site, item)
        brought = _import_drop(0, drops[n]) / 7 if drops.get(n) else 0.0
        return brought + steady.get(n, 0.0) - eats.get(n, (0.0, 0.0))[1] - leaves.get(n, (0.0, 0.0))[1]

    edges = _plan_dag(edges, index, supplied,
                      lambda site, item: (site, item) in leaves or (site, item) in eats, surplus)
    senders = collections.defaultdict(list)
    for source, legs in edges.items():
        if source not in index:
            continue
        for dest, item, target in legs:
            if dest in index and dest != source:
                senders[(dest, item)].append((source, target or 0))
    senders = dict(senders)
    nodes = set(leaves) | set(eats) | set(steady) | set(drops) | set(senders)
    nodes |= {(s, item) for (_d, item), legs in senders.items() for s, _t in legs}

    def capable(sender, item):
        return bool(supplied(sender, item) or senders.get((sender, item)))

    def reach(n):
        return max((t for s, t in senders.get(n, ()) if capable(s, n[1])), default=0)

    def own(n):
        brought = _import_drop(reach(n), drops[n]) / 7 if drops.get(n) else 0.0
        return brought + steady.get(n, 0.0)

    def shares(n):
        legs = senders.get(n, ())
        able = [(s, t) for s, t in legs if capable(s, n[1])] or legs
        total = sum(t for _s, t in able)
        weight = collections.defaultdict(float)
        for s, t in able:
            weight[s] += t / total if total else 1 / len(able)
        return dict(weight)

    need_memo, asked = {}, {}
    asked_raw = {}
    route_cap = {}
    for source, legs in edges.items():
        for dest, item, target in legs:
            route_cap[(source, dest, item)] = max(route_cap.get((source, dest, item), 0), target or 0)

    scale = {}

    def portion(d, need):
        solved = routed(*d) if routed else None
        if solved is not None:
            return solved
        weights = shares(d)
        caps = {s: scale[(s, d[1])] * need * w for s, w in weights.items()
                if (s, d[1]) in scale}
        if need <= 0:
            return weights
        parts = _share_with_room(need, weights, caps, own(d))
        return {s: part / need for s, part in parts.items()}

    portions, residual_at = {}, {}
    solved_at = set()

    def total(n, seen=frozenset()):
        if n in need_memo:
            return need_memo[n]
        if n in seen:
            return (0.0, 0.0, 0.0, 0.0)
        key, item = n
        lu, ln = eats.get(n, (0.0, 0.0))
        su, sn = leaves.get(n, (0.0, 0.0))
        for dest in _in_order({d for d, it, _t in edges.get(key, ()) if it == item}):
            d = (dest, item)
            if dest == key or dest not in index or key not in index:
                continue
            dlu, dln, dsu, dsn = total(d, seen | {n})
            dneed = dln + dsn
            if dneed <= 0:
                continue
            if d not in portions:
                residual_at[d] = dneed
                portions[d] = portion(d, dneed)
                if routed and routed(*d) is not None:
                    solved_at.add(d)
            f = portions[d].get(key, 0.0)
            asked_raw.setdefault(n, {})[dest] = dneed * f
            cap = route_cap.get((key, dest, item), 0)
            if dneed * f > cap > 0 and supplied(dest, item):
                f *= cap / (dneed * f)
            asked.setdefault(n, {})[dest] = ((dlu + dsu) * f, dneed * f)
            lu, ln, su, sn = lu + dlu * f, ln + dln * f, su + dsu * f, sn + dsn * f
        need_memo[n] = (lu, ln, su, sn)
        return need_memo[n]

    def alone(d):
        return own(d) <= 0 and sum(1 for w in shares(d).values() if w > 0) <= 1

    def has(sender_node, memo=None, seen=frozenset()):
        memo = {} if memo is None else memo
        if sender_node in memo:
            return memo[sender_node]
        if sender_node in unknown or sender_node in seen:
            return None
        key, item = sender_node
        own_need = eats.get(sender_node, (0.0, 0.0))[1] + leaves.get(sender_node, (0.0, 0.0))[1]
        inbound = 0.0
        for source in _in_order({s for s, _t in senders.get(sender_node, ())}):
            if not capable(source, item):
                continue
            there = has((source, item), memo, seen | {sender_node})
            if there is None:
                memo[sender_node] = None
                return None
            first = {dest: a[1] for dest, a in asked.get((source, item), {}).items() if alone((dest, item))}
            other = sum(need for dest, need in first.items() if dest != key)
            mine = first.get(key, 0.0)
            if key in first and other + mine > there > 0:
                bring = there * mine / (other + mine)
            else:
                bring = max(0.0, there - other)
                if (key, item) in solved_at:
                    bring = min(bring, asked.get((source, item), {}).get(key, (0.0, 0.0))[1])
                elif key not in first and (source, item) in scale and (key, item) in residual_at:
                    bring = min(bring, scale[(source, item)] * residual_at[(key, item)]
                                * shares((key, item)).get(source, 0.0))
            target = route_cap.get((source, key, item), 0)
            inbound += min(bring, target) if target > 0 else bring
        if senders.get(sender_node):
            inbound = min(inbound, reach(sender_node))
        memo[sender_node] = max(0.0, own(sender_node) + inbound - own_need)
        return memo[sender_node]

    last_limits = {}
    for _pass in range(HAND_ON_PASSES):
        for n in _in_order(nodes):
            total(n)
        sites, limits, fixed, caps_at = {}, {}, collections.defaultdict(float), {}
        through = {}
        for d, need in residual_at.items():
            if d not in solved_at:
                sites[d] = (need, {(s, d[1]): w for s, w in shares(d).items()}, own(d))
        for n in _in_order(asked):
            limits[n] = has(n, through)
            if senders.get(n) and limits[n] is not None and n in last_limits:
                limits[n] = (limits[n] + last_limits[n]) / 2
            for dest, (_use, need) in asked[n].items():
                d = (dest, n[1])
                if d in solved_at:
                    fixed[n] += need
                elif own(d) > 0 or sum(1 for w in shares(d).values() if w > 0) > 1:
                    cap = route_cap.get((n[0], dest, n[1]), 0)
                    if cap > 0 and supplied(dest, n[1]):
                        caps_at[(n, d)] = cap
                else:
                    fixed[n] += need
        levels = _held_levels(sites, limits, fixed, caps_at)
        moved = any(n in last_limits and abs(v - last_limits[n]) > 1e-6 * max(1.0, v)
                    for n, v in limits.items() if v is not None and senders.get(n))
        last_limits = {n: v for n, v in limits.items() if v is not None}
        changed = moved or levels.keys() != scale.keys() or any(
            abs(levels[n] - scale[n]) > 1e-6 * max(1.0, scale[n]) for n in levels)
        scale.clear()
        scale.update(levels)
        if not changed:
            break
        need_memo.clear()
        asked.clear()
        asked_raw.clear()
        portions.clear()
    _supply_walk.passes = _pass + 1
    _supply_walk.capped = _pass + 1 == HAND_ON_PASSES and changed
    for n in _in_order(nodes):
        total(n)

    spare_memo, out_memo = {}, {}

    def spare(n, seen=frozenset()):
        if n in spare_memo:
            return spare_memo[n]
        if n in seen:
            return 0.0
        key, item = n
        inbound = min(reach(n), sum(sends(s, item, seen | {n}).get(key, (0.0, 0.0, 0.0))[0]
                                    for s in {s for s, _t in senders.get(n, ())}))
        _lu, ln = eats.get(n, (0.0, 0.0))
        _su, sn = leaves.get(n, (0.0, 0.0))
        if n in unknown and not own(n) and not inbound:
            spare_memo[n] = None
        else:
            spare_memo[n] = own(n) + inbound - ln - sn
        return spare_memo[n]

    def sends(source, item, seen=frozenset()):
        s_node = (source, item)
        if s_node in out_memo:
            return out_memo[s_node]
        legs = collections.defaultdict(int)
        for dest, it, target in edges.get(source, ()):
            if it == item and dest in index and dest != source:
                legs[dest] = max(legs[dest], target or 0)
        want = {d: asked.get(s_node, {}).get(d, (0.0, 0.0))[1] for d in legs}
        raw = {d: asked_raw.get(s_node, {}).get(d, 0.0) for d in legs}
        whole = {d: (total((d, item))[1] + total((d, item))[3])
                    * portions.get((d, item), shares((d, item))).get(source, 0.0)
                 for d in legs}
        have = spare(s_node, seen)
        result = {}
        if have is None:
            for d, target in legs.items():
                result[d] = (min(target, want[d]), raw[d], min(target, whole[d]))
        else:
            have = max(0.0, have)
            asks = sum(want.values())
            ratio = 1.0 if asks <= 0 else min(1.0, have / asks)
            credit = {d: min(target, want[d] * ratio) for d, target in legs.items()}
            left = max(0.0, have - sum(credit.values()))
            lack = {d: max(0.0, min(legs[d], whole[d]) - credit[d]) for d in legs}
            lacking = sum(lack.values())
            extra = 1.0 if lacking <= 0 else min(1.0, left / lacking)
            raws = sum(raw.values())
            could = 1.0 if raws <= 0 else min(1.0, have / raws)
            for d in legs:
                result[d] = (credit[d], raw[d] * could, credit[d] + lack[d] * extra)
        if not seen or s_node not in seen:
            out_memo[s_node] = result
        return result

    out = {}
    for n in _in_order(nodes):
        lu, ln, su, sn = total(n)
        legs = senders.get(n, ())
        from_each = {s: sends(s, n[1]).get(n[0], (0.0, 0.0, 0.0)) for s in _in_order({s for s, _t in legs})}
        got = list(from_each.values())
        use = lu + su
        top = reach(n)
        potential = min(top, sum(g[2] for g in got))
        covered = bool(legs) and use > 0 and potential >= use * (1 - FIT_TIGHT)
        brings = min(top, sum(g[0] for g in got))
        if covered:
            brings = max(brings, min(potential, ln + sn))
        out[n] = {
            "use": use, "need": ln + sn, "lines": (lu, ln), "sites": (su, sn),
            "own": own(n),
            "credit": brings,
            "supplied": sum(g[1] for g in got),
            "room": {s: (None if spare((s, n[1])) is None else max(0.0, spare((s, n[1])) - sum(
                         a[1] for d, a in asked.get((s, n[1]), {}).items() if d != n[0])))
                     for s in _in_order({s for s, _t in legs})},
            "potential": potential,
            "covered": covered,
            "inbound": bool(legs),
            "targets": top,
            "reach": max((t for _s, t in legs), default=0),
            "routeTargets": {s: max(t for s2, t in legs if s2 == s) for s, _t in legs},
            "senders": _in_order({s for s, _t in legs}),
            "passing": _in_order({s for s, _t in legs if not capable(s, n[1])}),
            "demand": {s: asked.get((s, n[1]), {}).get(n[0], (0.0, 0.0)) for s, _t in legs},
            "brings": {s: g[0] for s, g in from_each.items()},
            "asked": dict(asked.get(n, {})),
        }
    return out


def _supply_plans(save: Save, businesses: list) -> tuple:
    edges = collections.defaultdict(list)
    target_at = {}
    for plan in save.items(save.root["logisticsManagerPlans"]):
        source = site_key(save.address(plan["targetAddress"]))
        for dest in save.items(plan["destinations"]):
            dest_key = site_key(save.address(dest["deliveryTargetAddress"]))
            for target in save.items(dest["stockTargets"]):
                item, amount = target["itemName"], target["targetAmount"]
                edges[source].append((dest_key, item, amount))
                target_at.setdefault((dest_key, item), []).append((amount, source))
    edges = dict(edges)
    imported = {(site_key(save.address(product.get("assignedWarehouse"))), product.get("itemName"))
                for partnership in save.items(save.root["importPartnerships"])
                if partnership.get("isActive")
                for product in save.items(partnership.get("products")) if product.get("amount")}
    routed_to = {(d, i) for legs in edges.values() for d, i, _a in legs}
    held_here = {(b["key"], line["slug"]) for b in businesses for line in b["lines"] if line["units"] > 0}
    makes_here = set()
    for building in save.items(save.root["BuildingRegistrations"]):
        if not building.get("RentedByPlayer"):
            continue
        for machine in _item_instances(save, building.get("itemInstances")):
            if (machine.get("workstationType") and RECIPE_ITEMS.get(machine.get("selectedRecipeId"))
                    and not _switched_off(machine)):
                makes_here.add((site_key(_address_of(building, strict=True)),
                                RECIPE_ITEMS[machine["selectedRecipeId"]]))

    def has_it(source, item):
        return ((source, item) in imported or (source, item) in routed_to
                or (source, item) in held_here or (source, item) in makes_here)

    for line, offers in list(target_at.items()):
        able = [o for o in offers if has_it(o[1], line[1])] or offers
        target_at[line] = max(able, key=lambda o: (o[0] or 0, str(o[1])))
    return edges, target_at


def _supply_wholesale(save: Save, index: dict, day: int, spent_today: float) -> dict:
    wholesale = {}
    for contract in save.items(save.root.get("DeliveryContracts")):
        if not contract.get("enabled") or not contract.get("repeatingOrder") or contract.get("isUrgentOrder"):
            continue
        shop = site_key(save.address(contract.get("businessAddress")))
        if shop not in index:
            continue
        due = contract.get("nextDeliveryDay")
        for entry in save.items(contract.get("items")):
            item, amount = entry.get("itemName"), entry.get("amount") or 0
            if not item or amount <= 0:
                continue
            deal = wholesale.setdefault((shop, item), {"weekly": 0, "day": None, "days": None})
            deal["weekly"] += amount
            if isinstance(due, int) and (deal["days"] is None or due - day - spent_today < deal["days"]):
                deal["day"] = WEEKDAYS[due % 7]
                deal["days"] = round(max(0.0, due - day - spent_today), 2)
    return wholesale


def _wholesale_buy(need: float, stock: float, deliveries: list) -> float:
    received, extra = 0.0, 0.0
    for days, amount in sorted(deliveries):
        extra = max(extra, need * days / 7 - stock - received)
        received += amount
    return max(extra, need - stock - received, 0.0)


def _wholesale_shopping(save: Save, names: Names, businesses: list) -> dict:
    products = load_store_rules().get("products") or {}
    contacts = {(c.get("streetName"), c.get("streetNumber")) for c in save.items(save.root.get("Contacts"))}
    live_suppliers = {(s["street"], s["number"]): s for s in (getattr(save, "facts", None) or {}).get("wholesalers", [])}
    suppliers = []
    for reg in save.items(save.root.get("BuildingRegistrations")):
        if reg.get("businessTypeName") != "ba:businesstype_wholesalestore":
            continue
        address = _address_of(reg)
        suppliers.append({"key": site_key(address), "name": reg.get("BusinessName") or names.street(address[0]),
                          "contact": address in contacts, "hours": _open_hours(save, reg),
                          "closed": bool(reg.get("temporarilyClosed")),
                          "products": sorted(live_suppliers.get(address, {}).get("products", [])),
                          "fee": live_suppliers.get(address, {}).get("fee")})
    result = {"rows": [], "margin": SUPPLY_MARGIN, "available": bool(products), "suppliers": suppliers}
    if not products:
        return result
    _edges, targets = _supply_plans(save, businesses)
    now = save.root["Day"] + (save.root["Hour"] + int(save.root["Minute"]) / 60) / 24
    contracts = collections.defaultdict(list)
    for contract in save.items(save.root.get("DeliveryContracts")):
        if not contract.get("enabled"):
            continue
        key = site_key(save.address(contract.get("businessAddress")))
        due = contract.get("nextDeliveryDay")
        recurring = bool(contract.get("repeatingOrder"))
        days = due + WHOLESALE_HOUR / 24 - now if isinstance(due, (int, float)) and math.isfinite(due) else None
        for entry in save.items(contract.get("items")):
            slug, amount = entry.get("itemName"), entry.get("amount") or 0
            if slug and amount > 0:
                contracts[(key, slug)].append((days, amount, recurring))
    imports, _configured, _next = _supply_imports(save, names, save.root["Day"])
    for s, business in enumerate(businesses):
        if business.get("status") != "retail" or business.get("closed"):
            continue
        lines = {line["slug"]: line for line in business["lines"] if line.get("slug")}
        care = "ba:itemname_haircareproduct"
        service_use = sum(_week_sold(business, line) for slug, line in lines.items()
                          if products.get(slug, {}).get("s") and not line.get("retired")) \
            if business.get("typeSlug") == "ba:businesstype_hairdresser" else 0
        if service_use and care not in lines:
            lines[care] = {"slug": care, "item": names.label(care), "units": 0, "rate": 0}
        for slug in _in_order(lines):
            line, product = lines[slug], products.get(slug)
            if not product or product.get("s") or product.get("k") or line.get("issued") or line.get("retired"):
                continue
            stock = max(0, line["units"])
            week = max(0.0, _week_sold(business, line))
            if slug == care and service_use:
                week = max(0.0, week - min(line.get("weekFree", 0), service_use)) + service_use
            deals = contracts.get((business["key"], slug), [])
            managed = "route" if (targets.get((business["key"], slug), (0,))[0] or 0) > 0 else \
                "import" if imports.get((business["key"], slug), {}).get("active") else None
            unknown = any(days is None or days <= 0 for days, _amount, _recurring in deals)
            arrivals = [[days, amount] for days, amount, _recurring in deals if days is not None and 0 < days < 7]
            young = business.get("tradeDays", 0) < MIN_TRADE_DAYS
            reason = managed or ("new" if young else "no-sales" if not week else None)
            need = week * (1 + SUPPLY_MARGIN)
            weekly = _ceil_ten(need) if not reason else None
            buy = _wholesale_buy(need, stock, arrivals) if not reason and not unknown else None
            box = product.get("bx") or None
            boxes = math.ceil(round(buy / box, 9)) if buy is not None and box else None
            result["rows"].append({
                "s": s, "slug": slug, "item": line["item"], "stock": stock,
                "week": round(week, 1), "box": box, "weekly": weekly,
                "buy": boxes * box if boxes is not None else math.ceil(buy) if buy is not None else None,
                "boxes": boxes, "scheduled": sum(amount for _days, amount in arrivals),
                "deliveries": [[round(days, 3), amount] for days, amount in sorted(arrivals)],
                "current": sum(amount for _days, amount, recurring in deals if recurring),
                "reason": reason, "deliveryUnknown": unknown,
            })
    return result


def _supply_imports(save: Save, names: Names, day: int) -> tuple:
    imports = {}
    contracts_at = collections.defaultdict(list)
    next_day = None
    partnerships = save.items(save.root["importPartnerships"])
    ranks = _import_ranks(save, partnerships)
    for order, partnership in enumerate(partnerships):
        arrives = partnership.get("nextDeliveryDay") or 0
        active = bool(partnership.get("isActive"))
        smart = bool(partnership.get("isTarget"))
        importer = save.address(partnership.get("importAddress"))
        rank = ranks[order]
        who = _importer_name(names, importer)
        if active and arrives >= day:
            next_day = arrives if next_day is None else min(next_day, arrives)
        for place, product in enumerate(save.items(partnership["products"])):
            warehouse = site_key(save.address(product["assignedWarehouse"]))
            ordered = product.get("amountOrderedLastWeek", 0)
            amount = product.get("amount", 0)
            if not warehouse:
                continue
            contracts_at[(warehouse, product["itemName"])].append({
                "order": order, "group": rank[0], "product": place, "rank": rank,
                "id": partnership.get("id"), "importer": who,
                "smart": smart, "amount": amount, "lastWeek": ordered, "active": active,
                "repeating": bool(partnership.get("isRepeatingOrder")),
                "agent": partnership.get("employeeInstanceId") is not None,
            })
            if not (amount or ordered):
                continue
            supply = imports.setdefault((warehouse, product["itemName"]), {
                "weekly": 0, "lastWeek": 0, "arrived": 0, "arrives": arrives,
                "active": False, "from": "",
                "suppliers": {"active": [], "paused": [], "zero": []},
                "history": {"active": 0, "paused": 0, "zero": 0},
                "pausedWeekly": 0, "deliveries": [],
                "drops": {"active": [], "paused": [], "zero": []},
            })
            supplying = active and amount > 0
            group = "active" if supplying else "paused" if not active else "zero"
            drop = {"day": arrives, "amount": amount, "smart": smart, "rank": rank,
                    "importer": who, "id": partnership.get("id")}
            if supplying:
                supply["arrives"] = min(supply["arrives"], arrives) if supply["deliveries"] else arrives
                supply["deliveries"].append(drop)
            supply["drops"][group].append(drop)
            supply["active"] = supply["active"] or active
            supply["history"][group] += ordered
            supply["arrived"] += ordered
            if who not in supply["suppliers"][group]:
                supply["suppliers"][group].append(who)

    for line, supply in imports.items():
        for drops in supply["drops"].values():
            drops.sort(key=lambda d: d["rank"])
        supply["deliveries"].sort(key=lambda d: d["rank"])
        supply["weekly"] = _import_drop(0, supply["drops"]["active"])
        supply["pausedWeekly"] = _import_drop(0, supply["drops"]["paused"])
        group = "active" if supply["weekly"] else "paused" if supply["pausedWeekly"] else "zero"
        supply["lastWeek"] = supply["history"][group]
        supply["from"] = ", ".join(supply["suppliers"][group])
        if group == "paused":
            supply["active"] = False
        lead = supply["drops"][group]
        holds = _import_level(lead)
        supply["smart"], supply["target"] = holds["smart"], holds["level"]
        supply["plainAfter"], supply["plainBefore"] = holds["plainAfter"], holds["plainBefore"]
        supply["pass"], supply["levelAt"] = lead, holds["at"]
        named = lead[holds["at"]] if holds["smart"] else {}
        supply["levelImporter"], supply["levelId"] = named.get("importer"), named.get("id")
        supply["plain"] = sum(d["amount"] for d in lead if not d["smart"])
        supply["contracts"] = _contract_list(contracts_at[line])
        supply["levelName"] = _level_name(
            supply["contracts"], named.get("importer"), named["rank"][1] if named else None)

    configured = {
        line: _contract_list(contracts)
        for line, contracts in contracts_at.items() if line not in imports
    }
    return imports, configured, next_day


VEHICLE_DESTINATIONS = {
    "ba:vehicletype_freighttruckt1": 4, "ba:vehicletype_deliverytruck": 3, "ba:vehicletype_vordv150": 2,
    "ba:vehicletype_mersaididash": 2, "ba:vehicletype_umcnunavut": 2, "ba:vehicletype_umcdesert": 2,
    "ba:vehicletype_umcdesertdeliveryjob": 2, "ba:vehicletype_anselmoaf90": 1, "ba:vehicletype_vordpony": 1,
    "ba:vehicletype_bima320": 1, "ba:vehicletype_vordtiaravic": 1, "ba:vehicletype_mersaidis500": 1,
    "ba:vehicletype_missamvillian": 1, "ba:vehicletype_honzamimic": 1, "ba:vehicletype_ferdinand112": 1,
    "ba:vehicletype_limo": 0, "ba:vehicletype_petrollsfanton": 0, "ba:vehicletype_mersaidimgagt": 0,
    "ba:vehicletype_electricscooter": 0, "ba:vehicletype_handtruck": 0, "ba:vehicletype_flatbed": 0,
}
LOGISTICS_SKILL = "ba:skill_logisticsmanager"
PURCHASING_SKILL = "ba:skill_purchasingagent"


def _supply_roles(save: Save, names: Names, businesses: list, factories: dict) -> dict:
    root = save.root
    index = {b["key"]: s for s, b in enumerate(businesses)}
    people = {}
    for e in save.items(root.get("EmployeeInstances")):
        if not isinstance(e, dict) or not isinstance(e.get("id"), str):
            continue
        char = _character(save, e)
        people[e["id"]] = {
            "name": char["name"] if char["name"] is not None else "?",
            "skills": {sk["skill"]: sk["level"] for sk in char["skills"]},
            "top": max(char["skills"], key=lambda sk: sk["level"], default={}).get("skill"),
            "gone": bool(e.get("isBeingReplaced") or e.get("isReplaced")),
        }

    def person(pid, skill, replaced_counts=False):
        p = people.get(pid) if isinstance(pid, str) else None
        if not p or (replaced_counts and p["gone"]):
            return None, None, None
        level = p["skills"].get(skill)
        return p["name"], pid, int(round(level)) if level is not None else None

    regs = {}
    for reg in save.items(root.get("BuildingRegistrations")):
        if isinstance(reg, dict) and reg.get("RentedByPlayer"):
            regs[site_key(_address_of(reg, strict=True))] = reg
    instances = {v.get("id"): v for v in save.items(root.get("VehicleInstances")) if isinstance(v, dict)}

    def vehicles_at(key):
        out = []
        for slot in save.items((regs.get(key) or {}).get("vehicleSlots")):
            vid = slot.get("vehicleInstanceId") if isinstance(slot, dict) else None
            if not vid or vid not in instances:
                continue
            kind = _vehicle_type(instances[vid])
            did = slot.get("employeeDriverId")
            driver = people.get(did) if isinstance(did, str) else None
            out.append({"type": kind, "name": names.label(kind) if kind else "?",
                        "driver": driver["name"] if driver else None,
                        "reach": VEHICLE_DESTINATIONS.get(kind, 0) if driver else 0})
        return out

    def kind_of(address, key):
        if ba_street_food.is_commissary(address):
            return "commissary"
        if key in index:
            slug = businesses[index[key]].get("typeSlug")
            return {"ba:businesstype_warehouse": "wh", "ba:businesstype_factory": "fac"}.get(slug, "shop")
        return "pier" if address and address[0] == PIER_STREET else "other"

    managers, planned, sources = [], set(), set()
    for plan in save.items(root.get("logisticsManagerPlans")):
        if not isinstance(plan, dict):
            continue
        who, pid, skill = person(plan.get("assignedEmployeeId"), LOGISTICS_SKILL)
        if pid:
            planned.add(pid)
        src = save.address(plan.get("targetAddress"))
        if not src and not save.items(plan.get("destinations")):
            if pid:
                managers.append({"plan": plan.get("id"), "who": who, "id": pid, "skill": skill, "idle": True})
            continue
        key = site_key(src)
        sources.add(key)
        dests = []
        for dest in save.items(plan.get("destinations")):
            if not isinstance(dest, dict):
                continue
            where = save.address(dest.get("deliveryTargetAddress"))
            dkey = site_key(where)
            kind = kind_of(where, dkey)
            if kind == "pier":
                name = _importer_name(names, where)
            elif kind == "commissary":
                identity = ba_street_food.commissary_name(save, where)
                name = (msg("sb.roles.commissary.name", "Commissary: {name}", name=identity)
                        if identity else msg("sb.roles.commissary.unknown", "Street Food commissary"))
            elif dkey in index:
                name = businesses[index[dkey]]["name"]
            else:
                name = names.addr(where)
            row = {"s": index.get(dkey), "key": dkey, "kind": kind, "name": name,
                   "targets": [{"slug": t.get("itemName"), "item": names.label(t.get("itemName")),
                                "amount": t.get("targetAmount") or 0}
                               for t in save.items(dest.get("stockTargets")) if isinstance(t, dict)]}
            if kind == "pier":
                row["pier"] = names.addr(where)
            dests.append(row)
        vehicles = vehicles_at(key)
        managers.append({"plan": plan.get("id"), "who": who, "id": pid, "skill": skill, "s": index.get(key), "key": key,
                         "where": names.addr(src) if src else None, "factory": bool(plan.get("isFactory")), "vehicles": vehicles,
                         "reach": 2 * sum(v["reach"] for v in vehicles), "dests": dests})

    held = collections.defaultdict(set)
    for s, b in enumerate(businesses):
        for line in b.get("lines") or ():
            if line.get("slug"):
                held[line["slug"]].add(s)
    makes = collections.defaultdict(set)
    for site in (factories or {}).get("sites") or ():
        for line in site.get("lines") or ():
            if line.get("slug") and site.get("s") is not None:
                makes[site["s"]].add(line["slug"])
    for s, b in enumerate(businesses):
        if b["key"] in sources:
            continue
        if b.get("typeSlug") == "ba:businesstype_factory":
            wanted = [slug for slug in _in_order(makes.get(s, ())) if held.get(slug, set()) - {s}]
            if wanted:
                managers.append({"who": None, "id": None, "skill": None, "s": s, "key": b["key"],
                                 "factory": True, "gap": "factory", "needed": wanted})
        elif b.get("typeSlug") == "ba:businesstype_warehouse":
            units = sum(line.get("units") or 0 for line in b.get("lines") or ())
            if units > 0:
                managers.append({"who": None, "id": None, "skill": None, "s": s, "key": b["key"],
                                 "factory": False, "gap": "warehouse", "holds": units})

    agents, contracted = [], set()
    for partnership in save.items(root.get("importPartnerships")):
        if not isinstance(partnership, dict):
            continue
        who, pid, skill = person(partnership.get("employeeInstanceId"), PURCHASING_SKILL, replaced_counts=True)
        if pid:
            contracted.add(pid)
        pier = save.address(partnership.get("importAddress"))
        products = []
        for product in save.items(partnership.get("products")):
            if not isinstance(product, dict):
                continue
            where = save.address(product.get("assignedWarehouse"))
            wkey = site_key(where)
            products.append({"slug": product.get("itemName"), "item": names.label(product.get("itemName")),
                             "s": index.get(wkey) if wkey else None, "key": wkey or None,
                             "where": names.addr(where) if wkey else None,
                             "amount": product.get("amount") or 0,
                             "last": product.get("amountOrderedLastWeek") or 0})
        due = partnership.get("nextDeliveryDay")
        agents.append({"contract": partnership.get("id"), "who": who, "id": pid, "skill": skill,
                       "importer": _importer_name(names, pier), "importerKey": importer_key(pier),
                       "pier": names.addr(pier), "pierKey": site_key(pier),
                       "smart": bool(partnership.get("isTarget")),
                       "repeating": bool(partnership.get("isRepeatingOrder")),
                       "urgent": bool(partnership.get("isUrgentOrder")),
                       "active": bool(partnership.get("isActive")),
                       "next": due if isinstance(due, int) and not isinstance(due, bool) else None,
                       "products": products})

    for pid, p in people.items():
        if p["gone"]:
            continue
        if p["top"] == LOGISTICS_SKILL and pid not in planned:
            managers.append({"who": p["name"], "id": pid, "skill": int(round(p["skills"][LOGISTICS_SKILL])),
                             "idle": True})
        if p["top"] == PURCHASING_SKILL and pid not in contracted:
            agents.append({"who": p["name"], "id": pid, "skill": int(round(p["skills"][PURCHASING_SKILL])),
                           "idle": True})
    return {"managers": managers, "agents": agents}


class _DeliveryLog:
    def __init__(self, save: Save, day: int):
        self.day = day
        shipped = collections.defaultdict(lambda: collections.defaultdict(float))
        received = collections.defaultdict(lambda: collections.defaultdict(float))
        by_day = collections.defaultdict(lambda: collections.defaultdict(lambda: collections.defaultdict(float)))
        out_by_day = collections.defaultdict(lambda: collections.defaultdict(lambda: collections.defaultdict(float)))
        in_by_day = collections.defaultdict(lambda: collections.defaultdict(lambda: collections.defaultdict(float)))
        round_days = collections.defaultdict(set)
        inbound_days = collections.defaultdict(set)
        first_logged = {}
        first_seen = {}
        log_full = set()
        rounds_today = set()
        for building in save.items(save.root["BuildingRegistrations"]):
            if not building.get("RentedByPlayer"):
                continue
            key = site_key(_address_of(building, strict=True))
            if len(save.items(building.get("deliveryTransactions"))) >= DELIVERY_LOG_SIZE:
                log_full.add(key)
            for transaction in save.items(building.get("deliveryTransactions")):
                when = transaction.get("dayOfDelivery")
                if when is not None:
                    first_logged[key] = min(first_logged.get(key, when), when)
                    for entry in save.items(transaction.get("deliveryItems")):
                        if entry.get("itemName") and entry.get("amountDelivered", 0):
                            seen_at = (key, entry["itemName"])
                            first_seen[seen_at] = min(first_seen.get(seen_at, when), when)
                if when == day:
                    rounds_today.update(
                        (key, entry["itemName"])
                        for entry in save.items(transaction.get("deliveryItems"))
                        if entry.get("itemName") and entry.get("amountDelivered", 0) < 0
                    )
                if when is None or when >= day or when < day - SHIPPED_WINDOW:
                    continue
                for entry in save.items(transaction.get("deliveryItems")):
                    amount = entry.get("amountDelivered", 0)
                    if not entry.get("itemName"):
                        continue
                    if amount < 0:
                        shipped[key][entry["itemName"]] -= amount
                        out_by_day[key][entry["itemName"]][when] -= amount
                        round_days[key].add(when)
                    elif amount > 0:
                        received[key][entry["itemName"]] += amount
                        in_by_day[key][entry["itemName"]][when] += amount
                        inbound_days[key].add(when)
                    by_day[key][entry["itemName"]][when] += amount
        self.shipped, self.received, self.by_day = _frozen(shipped), _frozen(received), _frozen(by_day)
        self.out_by_day, self.in_by_day = _frozen(out_by_day), _frozen(in_by_day)
        self.round_days, self.inbound_days = _frozen(round_days), _frozen(inbound_days)
        self.first_logged, self.first_seen = first_logged, first_seen
        self.log_full, self.rounds_today = log_full, rounds_today

    def first_fill(self, dest: str, item: str) -> tuple:
        first = self.first_seen.get((dest, item))
        if first is None or first < self.day - SHIPPED_WINDOW or first >= self.day:
            return None, 0.0
        if dest in self.log_full and self.first_logged.get(dest, first) >= first:
            return None, 0.0
        arrived = self.in_by_day.get(dest, {}).get(item, {})
        later = max((units for d, units in arrived.items() if d > first), default=0.0)
        return first, max(0.0, arrived.get(first, 0.0) - later)

    def shipped_per_day(self, key: str, item: str, edges: dict) -> float | None:
        days = self.round_days.get(key, ())
        if len(days) < SHIPPED_MIN_DAYS:
            return None
        total = self.shipped.get(key, {}).get(item, 0.0)
        for dest in {d for d, i, _a in edges.get(key, []) if i == item and d != key}:
            when, units = self.first_fill(dest, item)
            if when is not None:
                total -= min(units, self.out_by_day.get(key, {}).get(item, {}).get(when, 0.0))
        return max(0.0, total) / len(days)

    def received_per_day(self, key: str, item: str) -> float | None:
        days = self.inbound_days.get(key, ())
        if len(days) < SHIPPED_MIN_DAYS:
            return None
        return self.received.get(key, {}).get(item, 0.0) / len(days)

    def forwarded_per_day(self, key: str, item: str) -> float:
        days = self.inbound_days.get(key, ())
        return self.shipped.get(key, {}).get(item, 0.0) / len(days) if days else 0.0

    def round_gap(self, key: str) -> int:
        weekdays = sorted({d % 7 for d in self.round_days.get(key, ())})
        if len(weekdays) < SHIPPED_MIN_DAYS:
            return 1
        return max((b - a) % 7 or 7 for a, b in zip(weekdays, weekdays[1:] + weekdays[:1]))


def _supply_leaves(businesses: list, index: dict, sold_week: dict, target_at: dict) -> dict:
    leaves = {}
    for business in businesses:
        if business["status"] != "retail" or business.get("closed"):
            continue
        key = business["key"]
        for slug, per_day in sold_week.get(key, {}).items():
            if per_day > 0:
                leaves[(key, slug)] = (per_day, per_day * (1 + SUPPLY_MARGIN))
    stocked = {(b["key"], line["slug"]) for b in businesses for line in b["lines"]
               if line["units"] > 0 or line.get("weekSold", 0) > 0}
    retired = {(b["key"], line["slug"]) for b in businesses for line in b["lines"] if line.get("retired")}
    for (dest, item), (amount, _source) in target_at.items():
        if not (dest in index and (amount or 0) > 0 and (dest, item) not in leaves) or (dest, item) in retired:
            continue
        shop = businesses[index[dest]]
        if shop["status"] != "retail" or shop.get("closed"):
            continue
        if shop.get("tradeDays", 0) < NEW_SITE_DAYS or (dest, item) not in stocked:
            leaves[(dest, item)] = (float(amount), float(amount))
    return leaves


def _customer_driven(businesses: list, index: dict, edges: dict, key: str, item: str,
                     seen: frozenset = frozenset()) -> bool:
    if key not in index or key in seen:
        return False
    if businesses[index[key]]["status"] == "retail":
        return True
    return any(
        _customer_driven(businesses, index, edges, dest_key, item, seen | {key})
        for dest_key, dest_item, _ in edges.get(key, [])
        if dest_item == item
    )


def _demand_ends(businesses: list, day: int, sold: dict, sold_week: dict, leaves: dict) -> tuple:
    sold_dem, ramping = {}, set()
    sold_measured, sold_sales = {}, {}
    for business in businesses:
        key = business["key"]
        if business["status"] != "retail" or business.get("closed"):
            continue
        young = (business["status"] == "retail"
                 and day - business.get("opened", day) < NEW_SITE_DAYS)
        rates = dict((sold if young else sold_week).get(key, {}))
        sold_measured[key] = dict(rates)
        for line in business["lines"]:
            if young and rates.get(line["slug"], 0) > 0:
                ramping.add(key)
                ahead = _coming_week(line.get("soldDays") or [], day)
                if ahead is not None:
                    rates[line["slug"]] = ahead
        sold_sales[key] = dict(rates)
        if business["status"] == "retail":
            for (dest, item), (use, _need) in leaves.items():
                if dest == key and not rates.get(item):
                    rates[item] = use
        sold_dem[key] = rates
    return sold_dem, sold_measured, ramping, sold_sales


class _DemandSizing:
    def __init__(self, index: dict, edges: dict, leaves: dict, imports: dict, wholesale: dict,
                 drops: dict, ends: tuple):
        self.index, self.edges, self.leaves = index, edges, leaves
        self.imports, self.wholesale, self.drops = imports, wholesale, drops
        self.sold_dem, self.sold_measured, self.ramping, self.sold_sales = ends
        self.drawn, self.levels_at, self.split_at, self.chain_at = {}, {}, {}, {}
        self.group_at, self.routed_at, self.sent_at = {}, {}, {}
        self.unsettled = set()
        self.graph = {}
        self.set_made(lambda _site, _item: False)

    def set_made(self, made, made_amount=lambda _site, _item: 0.0, looped=frozenset()) -> None:
        def supplied(site, item):
            return bool((site, item) in self.drops or (site, item) in self.wholesale or made(site, item))
        def surplus(site, item):
            n = (site, item)
            own = (self.imports[n]["weekly"] / 7 if n in self.imports else 0.0) + (
                self.wholesale[n]["weekly"] / 7 if n in self.wholesale else 0.0) + made_amount(site, item)
            return own - self.leaves.get(n, (0.0, 0.0))[1]
        self.graph["edges"] = cut = _plan_dag(self.edges, self.index, supplied,
                                              lambda site, item: (site, item) in self.leaves,
                                             surplus)
        senders = collections.defaultdict(list)
        for source, legs in cut.items():
            if source not in self.index:
                continue
            for dest, item, amount in legs:
                if dest in self.index and dest != source:
                    senders[(dest, item)].append((source, amount or 0))
        share = collections.defaultdict(lambda: collections.defaultdict(float))
        for line, legs in senders.items():
            able = [(s, t) for s, t in legs if supplied(s, line[1]) or senders.get((s, line[1]))] or legs
            whole = sum(t for _s, t in able)
            for s, t in able:
                share[line][s] += t / whole if whole else 1 / len(able)
        self.graph["share"] = _frozen(share)
        def own_supply(site, item):
            n = (site, item)
            brought = ((self.imports[n]["weekly"] / 7 if n in self.imports else 0.0)
                       + (self.wholesale[n]["weekly"] / 7 if n in self.wholesale else 0.0))
            if made(site, item):
                making = made_amount(site, item)
                return (making + brought) if making else None
            return brought if (n in self.imports or n in self.wholesale) else None
        self.graph["cap"] = own_supply
        self.graph["made"] = made
        self.graph["makes"] = made_amount
        self.graph["looped"] = frozenset(looped)
        self.drawn.clear()
        self.levels_at.clear()
        self.split_at.clear()
        self.chain_at.clear()
        self.group_at.clear()
        self.routed_at.clear()
        self.sent_at.clear()
        self.unsettled.clear()

    def brought(self, site: str, item: str) -> float:
        n = (site, item)
        able = self.graph["share"].get(n) or {}
        reach = max((a or 0 for source, legs in self.graph["edges"].items() if source in able
                     for d, i, a in legs if d == site and i == item), default=0)
        return ((_import_drop(reach, self.drops[n]) / 7 if self.drops.get(n) else 0.0)
                + (self.wholesale[n]["weekly"] / 7 if n in self.wholesale else 0.0))

    def own(self, site: str, item: str) -> float:
        return self.brought(site, item) / (1 + SUPPLY_MARGIN)

    def has_own(self, site: str, item: str) -> bool:
        n = (site, item)
        return bool(self.drops.get(n) or n in self.wholesale or self.graph["made"](site, item))

    def levels(self, item: str, eats) -> dict:
        memo = (item, eats is not None)
        if memo in self.levels_at:
            return self.levels_at[memo]
        self.levels_at[memo] = {}
        sites, limits, fixed, caps_at = {}, {}, collections.defaultdict(float), {}
        solved = {}
        for (dest, it), weights in list(self.graph["share"].items()):
            if it != item or dest not in self.index:
                continue
            flows = self.sent_at.get((dest, item, eats is not None)) if self.routed_split(dest, item, eats) else None
            if flows is not None:
                solved[dest] = flows
                continue
            more, _behind = self.demand(dest, item, eats=eats, held_down=False)
            sites[dest] = (more * self.routed_share(dest, item, eats), dict(weights), self.own(dest, item))
        own_use = {}

        def used(site):
            if site not in own_use:
                own_use[site] = self.sold_dem.get(site, {}).get(item, 0.0) + (
                    eats(site, item) if eats is not None else 0.0)
            return own_use[site]

        through_at = {}

        def through(site, seen=frozenset()):
            if site in through_at:
                return through_at[site]
            if site in seen:
                return None
            own_here = self.graph["cap"](site, item)
            legs = {s: w for s, w in (self.graph["share"].get((site, item)) or {}).items() if w > 0}
            if not legs:
                through_at[site] = own_here
                return own_here
            if own_here is None and self.graph["made"](site, item):
                through_at[site] = None
                return None
            inbound, reach = 0.0, 0
            for source in _in_order(legs):
                there = through(source, seen | {site})
                if there is None:
                    through_at[site] = None
                    return None
                first = {dest: more for dest, (more, weights, own_d) in sites.items()
                         if weights.get(source) and own_d <= 0
                         and sum(1 for w in weights.values() if w > 0) <= 1}
                other = (used(source) + sum(v for d, v in first.items() if d != site)) * (1 + SUPPLY_MARGIN)
                mine = first.get(site, 0.0) * (1 + SUPPLY_MARGIN)
                target = max((a or 0 for d, i, a in self.graph["edges"].get(source, []) if d == site and i == item),
                             default=0)
                reach = max(reach, target)
                if site in first and other + mine > there > 0:
                    bring = there * mine / (other + mine)
                else:
                    bring = max(0.0, there - other)
                    if site in solved:
                        bring = min(bring, solved[site].get(source, 0.0) * (1 + SUPPLY_MARGIN))
                    elif site not in first and (site, source) in allotted:
                        bring = min(bring, allotted[(site, source)] * (1 + SUPPLY_MARGIN))
                inbound += min(bring, target) if target else bring
            through_at[site] = (own_here or 0.0) + (min(inbound, reach) if reach else inbound)
            return through_at[site]

        allotted, levels, last_levels, last_limits = {}, {}, {}, {}
        for _pass in range(HAND_ON_PASSES):
            through_at.clear()
            limits, fixed, caps_at = {}, collections.defaultdict(float), {}
            for dest, flows in solved.items():
                for sender, part in flows.items():
                    if sender not in limits:
                        cap = through(sender)
                        limits[sender] = None if cap is None else cap / (1 + SUPPLY_MARGIN)
                        fixed[sender] += used(sender)
                    fixed[sender] += part
            for dest, (residual, weights, own_here) in sites.items():
                whole = sum(weights.values())
                several = own_here > 0 or sum(1 for w in weights.values() if w > 0) > 1
                for sender, w in weights.items():
                    if sender not in limits:
                        cap = through(sender)
                        limits[sender] = None if cap is None else cap / (1 + SUPPLY_MARGIN)
                        fixed[sender] += used(sender)
                    if not several:
                        fixed[sender] += residual * w / whole if whole else 0.0
                    elif self.has_own(dest, item):
                        target = max((a or 0 for d, i, a in self.graph["edges"].get(sender, [])
                                      if d == dest and i == item), default=0)
                        if target:
                            caps_at[(sender, dest)] = target / (1 + SUPPLY_MARGIN)
            levels = _held_levels(sites, limits, fixed, caps_at)
            parts = {}
            for dest, (residual, weights, own_here) in sites.items():
                whole = sum(weights.values())
                caps = {sender: levels[sender] * residual * w / whole
                        for sender, w in weights.items() if sender in levels}
                for sender, part in _share_with_room(residual, weights, caps, own_here).items():
                    parts[(dest, sender)] = min(part, caps[sender]) if sender in caps else part
            same = (levels.keys() == last_levels.keys()
                    and all(abs(levels[k] - last_levels[k]) <= 1e-6 * max(1.0, levels[k]) for k in levels)
                    and all(abs((limits[k] or 0.0) - (last_limits.get(k) or 0.0)) <= 1e-6 * max(1.0, limits[k] or 0.0)
                            for k in limits))
            if _pass and same:
                break
            last_levels, last_limits = levels, dict(limits)
            allotted = parts
        self.levels_at[memo] = levels
        return self.levels_at[memo]

    def made_share(self, site: str, item: str, eats=None) -> float | None:
        if not self.graph["made"](site, item):
            return 0.0
        weights = self.graph["share"].get((site, item)) or {}
        routed_in = any(w > 0 for w in weights.values())
        n = (site, item)
        if not routed_in and n not in self.imports and n not in self.wholesale:
            return 1.0
        splits = None if item in self.graph["looped"] else self._splits(item, eats)
        if splits is None:
            return None if routed_in else 1.0
        return splits.get(site, 1.0)

    def group(self, site: str, item: str, eats=None) -> frozenset | None:
        self.made_share(site, item, eats)
        return self.group_at.get((site, item, eats is not None))

    def _splits(self, item: str, eats=None) -> dict | None:
        memo = (item, eats is not None)
        if memo in self.split_at:
            return self.split_at[memo]
        self.split_at[memo] = None
        senders, sends, target, reach = {}, collections.defaultdict(dict), {}, {}
        for dest, it in _in_order(self.graph["share"]):
            weights = self.graph["share"][(dest, it)]
            if it != item or dest not in self.index:
                continue
            whole = sum(w for w in weights.values() if w > 0)
            legs = {s: weights[s] / whole for s in _in_order(weights)
                    if weights[s] > 0 and s in self.index and s != dest}
            if not legs:
                continue
            senders[dest] = legs
            for s, w in legs.items():
                sends[s][dest] = w
                target[(s, dest)] = max((a or 0 for d, i, a in self.graph["edges"].get(s, [])
                                         if d == dest and i == item), default=0)
            reach[dest] = max(target[(s, dest)] for s in legs)
        made, makes, cap = self.graph["made"], self.graph["makes"], self.graph["cap"]
        use_at, ext = {}, {}

        def use(site):
            if site not in use_at:
                use_at[site] = self.sold_dem.get(site, {}).get(item, 0.0) + (
                    eats(site, item) if eats is not None else 0.0)
            return use_at[site]

        def brought(site):
            return self.brought(site, item)

        def behind(site, seen=frozenset()):
            out = set()
            for up in senders[site]:
                if up in seen:
                    continue
                if up in senders:
                    if made(up, item) and not makes(up, item):
                        return None
                    further = behind(up, seen | {site})
                    if further is None:
                        return None
                    out |= further | {up}
                elif not cap(up, item):
                    return None
                else:
                    out.add(up)
            return out

        shares, chain = {}, set()
        for site in _in_order(senders):
            if made(site, item):
                ups = behind(site) if makes(site, item) else None
                shares[site] = None if ups is None else 1.0
                if ups is not None:
                    chain |= ups | {site}
        if not chain:
            self.split_at[memo] = shares
            return shares

        def drawn(site, seen=frozenset()):
            if site not in ext:
                ext[site] = use(site) + sum(w * drawn(dest, seen | {site})
                                            for dest, w in sends.get(site, {}).items() if dest not in seen)
            return ext[site]

        order = _in_order(chain)
        draws = {site: use(site) + sum(w * drawn(dest, frozenset({site}))
                                       for dest, w in sends.get(site, {}).items() if dest not in chain)
                 for site in order}
        producers = []
        for site in order:
            if made(site, item):
                producers.append((site, makes(site, item), True))
            if brought(site) > 0:
                producers.append((site, brought(site), False))
        routes = [(up, site, target[(up, site)] / (1 + SUPPLY_MARGIN) if target[(up, site)] else None, w)
                  for site in order if site in senders for up, w in senders[site].items()]
        most = {site: reach[site] / (1 + SUPPLY_MARGIN) for site in order
                if site in senders and len(senders[site]) > 1 and reach[site]}
        part_of = {site: {site} for site in order}
        for site in order:
            for up in senders.get(site, ()):
                if up in part_of and part_of[up] is not part_of[site]:
                    joined = part_of[up] | part_of[site]
                    for member in joined:
                        part_of[member] = joined
        flag = eats is not None
        before = self.levels_at.get(memo)
        start = dict(shares)
        last = None
        cap_passes = CHAIN_DRAW_PASSES if len(order) <= ROUTE_POLISH_SITES else CHAIN_DRAW_PASSES_LARGE
        for _pass in range(cap_passes):
            self._forget(item, flag)
            solved = _least_load_flow(draws, [(site, c) for site, c, _line in producers], routes, most)
            if solved is None:
                self.unsettled.add(memo)
                _said_once(f"could not split {item} between the factories of a chain of {len(order)} sites: "
                           "the solve did not settle, so each line is asked for all it sends, as before")
                self._forget(item, flag)
                self.split_at[memo] = None
                self._restore_levels(memo, before)
                return None
            shares = dict(start)
            self._publish(item, flag, order, senders, target, reach, producers, routes, solved, draws,
                          part_of, shares)
            self.split_at[memo] = shares
            self.levels_at.pop(memo, None)
            asked = {site: use(site) + sum(self._sent(site, dest, item, frozenset({site}), eats, True, "dem")[0]
                                           for dest in _in_order(sends.get(site, {})) if dest not in chain)
                     for site in order}
            loads = {site: self.demand(site, item, eats=eats)[0] * shares[site]
                     for site, _c, line in producers if line and shares.get(site) is not None}
            made_here = {site: f for (site, _c, line), f in zip(producers, solved[0]) if line}
            now = (asked, solved[1], loads)
            if (_agree(asked, draws) and _agree(made_here, loads)
                    and (last is None or all(_agree(n, l) for n, l in zip(now, last)))):
                break
            last, draws = now, asked
        else:
            self.unsettled.add(memo)
            _said_once(f"the draw on a chain of {len(order)} sites making {item} did not settle "
                       f"in {cap_passes} passes: the last split stands")
        for key in [k for k in self.drawn if k[1] == item and k[2] == flag]:
            del self.drawn[key]
        self._restore_levels(memo, before)
        return shares

    def _forget(self, item: str, flag: bool) -> None:
        for memo in (self.routed_at, self.sent_at, self.group_at, self.chain_at, self.drawn):
            for key in [k for k in memo if k[1] == item and k[2] == flag]:
                del memo[key]

    def _restore_levels(self, memo: tuple, before) -> None:
        if before is None:
            self.levels_at.pop(memo, None)
        else:
            self.levels_at[memo] = before

    def _publish(self, item, flag, order, senders, target, reach, producers, routes, solved, draws,
                 part_of, shares) -> None:
        made, makes = self.graph["made"], self.graph["makes"]
        output, flow = [round(f, 9) for f in solved[0]], [round(f, 9) for f in solved[1]]
        lines_make = {site: f for (site, _c, line), f in zip(producers, output) if line}
        handed = dict(draws)
        inflow, imported = collections.defaultdict(float), collections.defaultdict(float)
        for (up, there, _most, _w), f in zip(routes, flow):
            handed[up] += f
            inflow[there] += f
        for (site, _c, line), f in zip(producers, output):
            if not line:
                imported[site] += f
        for site in order:
            if shares.get(site) is not None or (site not in senders and made(site, item)
                                                and self.brought(site, item) > 0):
                shares[site] = round(lines_make[site] / handed[site], 12) if handed[site] > 1e-9 else 1.0
            if made(site, item):
                self.group_at[(site, item, flag)] = frozenset(part_of[site])
            whole = inflow[site] + imported[site]
            if site in senders:
                self.routed_at[(site, item, flag)] = {
                    up: f / whole if whole > 1e-9 else 0.0
                    for (up, there, _most, _w), f in zip(routes, flow) if there == site}
                self.sent_at[(site, item, flag)] = {
                    up: f for (up, there, _most, _w), f in zip(routes, flow) if there == site}
        for site in order:
            if site in senders and made(site, item):
                self.chain_at[(site, item, flag)] = (
                    _in_order(senders[site]),
                    round(makes(site, item)
                          + self._carried(site, senders, producers, routes, flow, handed, target, reach), 6))

    @staticmethod
    def _carried(site, senders, producers, routes, flow, handed, target, reach) -> float:
        out = collections.defaultdict(list)
        for (up, there, _most, _w), f in zip(routes, flow):
            out[up].append((there, f))
        toward = {site: 1.0}

        def part(here):
            if here not in toward:
                toward[here] = 0.0
                if handed[here] > 1e-9:
                    toward[here] = sum(f / handed[here] * part(there) for there, f in out[here])
            return toward[here]

        def joint(there):
            return there in senders and len(senders[there]) > 1 and reach[there]

        start, own, caps = object(), 0.0, collections.defaultdict(float)
        for here, capacity, line in producers:
            if here == site:
                own += 0.0 if line else capacity
            elif part(here) > 0:
                caps[(start, here)] += capacity * part(here)
        for up, there, _most, _w in routes:
            if part(there) > 0:
                into = ("in", there) if joint(there) else there
                caps[(up, into)] += target[(up, there)] * part(there) if target[(up, there)] else math.inf
                if joint(there):
                    caps[(into, there)] = reach[there] * part(there)
        return own + _max_flow(caps, start, site)

    def merges(self, site: str, item: str, eats=None) -> list:
        seen, ring = {site}, [site]
        while ring:
            out = []
            for here in ring:
                share = self.made_share(here, item, eats)
                if (share is not None and MERGE_SHARE_SLACK < share < 1 - MERGE_SHARE_SLACK
                        and (here, item, eats is not None) in self.chain_at):
                    out.append((here, *self.chain_at[(here, item, eats is not None)]))
            if out:
                return out
            ahead = set()
            for here in ring:
                ahead |= {d for d, i, _a in self.graph["edges"].get(here, [])
                          if i == item and d != here and d not in seen
                          and (self.graph["share"].get((d, item)) or {}).get(here)}
            seen |= ahead
            ring = _in_order(ahead)
        return []

    def routed_split(self, site: str, item: str, eats=None) -> dict | None:
        if item in self.graph["looped"]:
            return None
        self._splits(item, eats)
        return self.routed_at.get((site, item, eats is not None))

    def walk_split(self, site: str, item: str) -> dict | None:
        if item in self.graph["looped"]:
            return None
        split, shares = self.routed_at.get((site, item, True)), self.split_at.get((item, True))
        if split is None or shares is None:
            return None
        made = shares.get(site) if self.graph["made"](site, item) else 0.0
        if made is None:
            return None
        return {sender: (1.0 - made) * part for sender, part in split.items()}

    def routed_share(self, site: str, item: str, eats=None) -> float:
        made = self.made_share(site, item, eats)
        return 1.0 - (made or 0.0)

    def demand(self, key: str, item: str, seen: frozenset = frozenset(), eats=None,
               held_down: bool = True, shelves: str = "dem") -> tuple:
        if key not in self.index or key in seen:
            return 0.0, frozenset()
        memo = (key, item, eats is not None, held_down, shelves)
        if memo in self.drawn:
            return self.drawn[memo]
        drawn = {"dem": self.sold_dem, "measured": self.sold_measured, "sales": self.sold_sales}[shelves]
        total = drawn.get(key, {}).get(item, 0.0)
        ramp = {self.index[key]} if key in self.ramping and total > 0 else set()
        if eats is not None and shelves != "measured":
            total += eats(key, item, selling=True) if shelves == "sales" else eats(key, item)
        for dest_key in _in_order({d for d, i, _a in self.graph["edges"].get(key, []) if i == item and d != key}):
            part, behind = self._sent(key, dest_key, item, seen, eats, held_down, shelves)
            total += part
            ramp |= behind
        self.drawn[memo] = (total, frozenset(ramp))
        return self.drawn[memo]

    def _sent(self, key: str, dest_key: str, item: str, seen: frozenset, eats, held_down: bool,
              shelves: str) -> tuple:
        weights = self.graph["share"].get((dest_key, item)) or {}
        if not weights.get(key):
            return 0.0, frozenset()
        more, behind = self.demand(dest_key, item, seen | {key}, eats, held_down, shelves)
        residual = more * self.routed_share(dest_key, item, eats)
        solved = self.routed_split(dest_key, item, eats)
        if solved is not None:
            part = residual * solved.get(key, 0.0)
            if self.has_own(dest_key, item):
                target = max((a or 0 for d, i, a in self.graph["edges"].get(key, [])
                              if d == dest_key and i == item), default=0)
                if target:
                    part = min(part, target / (1 + SUPPLY_MARGIN))
            return part, behind
        if held_down:
            levels = self.levels(item, eats)
            caps = {sender: levels[sender] * residual * w / sum(weights.values())
                    for sender, w in weights.items() if sender in levels}
            own_here = self.own(dest_key, item)
            targets = {}
            if self.has_own(dest_key, item):
                for sender in weights:
                    target = max((a or 0 for d, i, a in self.graph["edges"].get(sender, [])
                                  if d == dest_key and i == item), default=0)
                    if target:
                        targets[sender] = target / (1 + SUPPLY_MARGIN)
                        caps[sender] = min(caps.get(sender, targets[sender]), targets[sender])
            part = _share_with_room(residual, weights, caps, own_here).get(key, 0.0)
            return (min(part, targets[key]) if key in targets else part), behind
        return residual * weights[key] / sum(weights.values()), behind


def _supply_depot_rows(walked: dict, eats: dict, made: dict, *, businesses: list, index: dict,
                       edges: dict, held: dict, imports: dict, drops: dict, rounds_today: set,
                       day: int, left_today: float, beat, peak_of) -> tuple:
    rows, weekly_use = [], {}
    for business in businesses:
        if business["status"] not in ("overhead", "support"):
            continue
        for line in business["lines"]:
            item = line["slug"]
            supply = imports.get((business["key"], item))
            if not supply:
                continue
            node = walked.get((business["key"], item)) or {}
            per_day = node.get("use", 0.0)
            eaten = min(eats.get((business["key"], item), (0.0, 0.0))[0], per_day)
            onward = per_day - eaten
            if per_day <= 0:
                continue
            driven = _customer_driven(businesses, index, edges, business["key"], item)
            off, before, replayed = 0.0, collections.defaultdict(float), []
            for dest, (asked_use, _asked_need) in node.get("asked", {}).items():
                dnode = walked.get((dest, item)) or {}
                plain = sum(d["amount"] for d in drops.get((dest, item), ()) if not d.get("smart")) / 7
                routes_use = sum(u for u, _n in dnode.get("demand", {}).values())
                there = imports.get((dest, item))
                if plain <= 0 or routes_use <= 0 or not there or not there.get("active"):
                    continue
                left = max(0.0, dnode.get("use", 0.0) - plain)
                reduced = asked_use * max(0.0, 1 - left / routes_use)
                off += reduced
                replayed.append((dest, asked_use, reduced, routes_use, dnode.get("use", 0.0), there["arrives"]))
            serves_more = per_day - sum(r[1] for r in replayed) > 0.5
            tops_up = {}
            for dest, asked_use, reduced, routes_use, dest_use, arrives in replayed:
                dest_stock = held.get(dest, {}).get(item, 0)
                dest_week = (beat(businesses[index[dest]])
                             if _customer_driven(businesses, index, edges, dest, item)
                             else FLAT_WEEK)
                target = max((a or 0 for d, i, a in edges.get(business["key"], ())
                              if d == dest and i == item), default=0)
                charged = 0.0
                last = arrives + 1 if serves_more else arrives
                for when in range(day, max(day, last)):
                    draw = dest_use * dest_week[when % 7]
                    if serves_more:
                        fill = (max(0.0, target - dest_stock) if target
                                else max(0.0, draw - dest_stock))
                        dest_stock = max(dest_stock + fill - draw, 0.0)
                    else:
                        fill = max(0.0, draw - dest_stock)
                        dest_stock = max(dest_stock - draw, 0.0)
                    part = fill * asked_use / routes_use
                    charged += part
                    before[when] += part - (asked_use - reduced)
                if charged > 0:
                    tops_up[dest] = (charged, target)
            physical = max(0.0, 1 - off / onward) if onward > 0 else 1.0

            weekly = beat(business) if driven else FLAT_WEEK
            factor, peak_day = peak_of(business) if driven else (1.0, None)

            gross = per_day
            routed = min(node.get("credit", 0.0) + made.get((business["key"], item), 0.0),
                         gross)
            week_draw = sum(onward * weekly[wd] for wd in range(7)) + 7 * eaten
            covered = bool(node.get("covered"))
            import_avg = gross
            if routed:
                import_avg = 0.0 if covered else max(0.0, week_draw / 7 - routed)
            weekly_use[(business["key"], item)] = import_avg * 7
            to_drop = max(1, supply["arrives"] - day) if supply["active"] else 7
            held_behind = sum(held.get(sender, {}).get(item, 0) for sender in node.get("senders", ()))
            walk_routed = min(gross, node.get("reach", 0),
                              node.get("potential", 0.0) + held_behind / to_drop) if node.get("inbound") else 0.0
            walk_routed = max(walk_routed, routed)
            walk_weekly, walk_per_day = weekly, onward * physical
            if walk_routed:
                walk_weekly = {wd: onward * physical * weekly[wd] - walk_routed for wd in range(7)}
                walk_per_day = 1.0
                weekly = {wd: onward * weekly[wd] - walk_routed for wd in range(7)}
                per_day = 1.0
            else:
                per_day = onward
            rounds = any(
                i == item and d != business["key"] for d, i, _a in edges.get(business["key"], ()))
            today = ((0.0 if (business["key"], item) in rounds_today else 1.0)
                     if rounds else left_today)
            steady = (eaten, left_today) if eaten else None
            landing = supply["arrives"] if supply["active"] and rounds else None
            def cover_walk(extra):
                remaining, cover, runs_out = line["units"], 0.0, None
                for ahead in range(LASTS_CAP):
                    share = today if ahead == 0 else 1.0
                    today_use = ((walk_per_day * walk_weekly[(day + ahead) % 7]
                                  + extra.get(day + ahead, 0.0)) * share
                                 + _steady_on(steady, ahead, day + ahead != landing))
                    if today_use <= 0:
                        remaining -= today_use
                        cover += share
                        continue
                    if remaining <= today_use:
                        cover += share * remaining / today_use
                        runs_out = day + ahead
                        break
                    remaining -= today_use
                    cover += share
                else:
                    cover = float(LASTS_CAP)
                return cover, runs_out

            cover, runs_out = cover_walk(before)

            def until_drop(when):
                return max(when - day - 1 + today + (1 if rounds else 0), 0.0)

            start = supply["arrives"] if supply["active"] else day
            week_need = (
                import_avg * 7 if routed
                else week_draw if walk_routed
                else sum(per_day * weekly[(start + ahead) % 7] for ahead in range(7)) + 7 * eaten
            )
            due = until_drop(supply["arrives"]) if supply["active"] else None
            horizon = covered and due is None
            week_on = day + (6 if rounds else 7)
            if horizon:
                due = until_drop(week_on)

            order_fit = (
                "short" if week_need and not supply["weekly"] else _fit(week_need, supply["weekly"])
            )

            slack = max(COVER_NOISE_DAYS, FIT_TIGHT * week_need / import_avg if import_avg else 0.0)
            short_by = max(due - cover, 0.0) if due is not None else 0.0
            cover_fit = (
                "short" if short_by > slack else "tight" if short_by > 0 else "ok"
            )
            catch_up = _import_catch_up(
                line["units"], walk_per_day, walk_weekly, day,
                week_on if horizon else supply["arrives"], today, rounds, before, steady, supply["active"]
            ) if supply["active"] or horizon else None
            schedule = _scheduled_import_gap(
                line["units"], walk_per_day, walk_weekly, day, supply["deliveries"], today, rounds, before,
                steady)
            stock_cover = cover
            if schedule:
                cover, runs_out = schedule["cover"], schedule["runsOut"]
                due = until_drop(schedule["until"])
                short_by = max(due - cover, 0.0)
                cover_fit = "short" if short_by > slack else "tight" if short_by > 0 else "ok"
                catch_up = schedule["catchUp"]
            until = (schedule["until"] if schedule
                     else week_on if horizon else supply["arrives"])

            if covered and cover_fit == "ok":
                level, reason = "ok", None
            elif covered:
                level = "critical" if cover_fit == "short" else "warn"
                reason = "shortfall"
            elif not supply["active"]:
                level, reason = ("critical" if cover < 7 else "warn"), "paused"
            elif order_fit == "short":
                level, reason = "critical", "order"
            elif cover_fit == "short":
                level, reason = "critical", "shortfall"
            elif order_fit == "tight":
                level, reason = "warn", "order"
            elif cover_fit == "tight":
                level, reason = "warn", "shortfall"
            else:
                level, reason = "ok", None
            tops = None
            if reason == "shortfall" and tops_up and due is not None and cover_walk({})[0] >= due:
                dest = max(tops_up, key=lambda d: (tops_up[d][0], d))
                tops = [index[dest], tops_up[dest][1]]
            rows.append(
                {
                    "s": index[business["key"]],
                    "item": line["item"],
                    "slug": item,
                    "stock": line["units"],
                    **({"topsUp": tops} if tops else {}),
                    "perDay": round(gross),
                    **({"eats": round(eaten)} if eaten else {}),
                    "routed": round(routed),
                    "importPerDay": round(import_avg),
                    "covered": covered,
                    "basis": "sales",
                    "peakDay": peak_day,
                    "peakPerDay": round(onward * factor + eaten),
                    "cover": round(cover, 1),
                    "stockCover": round(stock_cover, 1),
                    "daysOnHand": round(line["units"] / gross, 1),
                    "runsOut": WEEKDAYS[runs_out % 7] if runs_out is not None else None,
                    "weekly": supply["weekly"],
                    "lastWeek": supply["lastWeek"],
                    **_import_setting(supply),
                    "weekNeed": round(week_need),
                    "dueNeed": round(_deepest_use(
                        walk_per_day, walk_weekly, day,
                        supply["arrives"] if supply["active"] else week_on, today, rounds, before, steady,
                        supply["active"])),
                    "rounds": rounds,
                    "orderFit": order_fit,
                    "coverFit": cover_fit,
                    "due": round(due, 2) if due is not None else None,
                    "shortBy": round(short_by, 2),
                    "catchUp": catch_up,
                    "coverageUntil": until,
                    "carry": round(max(
                        _deepest_use(
                            walk_per_day, walk_weekly, day,
                            week_on if horizon else supply["arrives"] if supply["active"] else until,
                            today, rounds, before, steady, supply["active"]),
                        line["units"] + catch_up if catch_up else 0,
                    )) if walk_routed else None,
                    "paused": not supply["active"],
                    "arrives": supply["arrives"],
                    "from": supply["from"],
                    "level": level,
                    "reason": reason,
                }
            )
    rows.sort(key=lambda r: r["stockCover"])
    return rows, weekly_use


def _supply_shop_rows(businesses: list, index: dict, target_at: dict, wholesale: dict, peak_of) -> list:
    shop_rows = []
    for business in businesses:
        if business["status"] != "retail" or business.get("closed"):
            continue
        for line in business["lines"]:
            item, rate = line["slug"], line.get("tradeRate", line["rate"])
            if rate <= 0 or line.get("retired"):
                continue
            target, source = target_at.get((business["key"], item), (0, None))
            factor, peak_day = peak_of(business)
            peak_rate = rate * factor
            if target:
                pressure = peak_rate / target
                fit = _fit(peak_rate, target)
                level = (
                    "critical" if fit == "short"
                    else "warn" if fit == "tight" or pressure >= 0.85
                    else "ok"
                )
            elif (business["key"], item) in wholesale:
                deal = wholesale[(business["key"], item)]
                pressure = None
                level = ("critical" if deal["days"] is not None and line["units"] < rate * deal["days"]
                         else "ok")
            elif not line["units"]:
                continue
            else:
                cover = line["units"] / peak_rate
                pressure = None
                level = "critical" if cover < 1 else "warn" if cover < 2 else "ok"
            shop_rows.append(
                {
                    "s": index[business["key"]],
                    "item": line["item"],
                    "slug": item,
                    "sold": round(rate),
                    "peakSold": round(peak_rate),
                    "peakDay": peak_day,
                    "target": target,
                    "pressure": round(pressure * 100) if pressure is not None else None,
                    "stock": line["units"],
                    "from": index.get(source) if source else None,
                    "level": level,
                    **({"wholesale": wholesale[(business["key"], item)]["weekly"],
                        "wholesaleDay": wholesale[(business["key"], item)]["day"]}
                       if (business["key"], item) in wholesale else {}),
                }
            )
    shop_rows.sort(
        key=lambda r: -(r["pressure"] if r["pressure"] is not None else 999)
    )
    return shop_rows


def _supply_graph(save: Save, names: Names, businesses: list, index: dict, *, edges: dict,
                  target_at: dict, imports: dict, wholesale: dict, walked: dict, weekly_use: dict,
                  shop_rows: list, import_rows: list, import_rows_dem: list, factories: dict,
                  facts: dict, day: int, spent_today: float, peak_of, draw) -> dict:
    COLUMN = {"import": 0, "factory": 1, "depot": 2, "shop": 3}
    nodes, links = {}, []

    def node(key, name, kind, tag="", hood="", sub=""):
        if key not in nodes:
            nodes[key] = {
                "id": key,
                "name": name,
                "kind": kind,
                "col": COLUMN[kind],
                "tag": tag,
                "hood": hood,
                "sub": sub,
                "items": [],
                "site": index.get(key),
            }
        return nodes[key]

    def kind_of(business):
        if business["status"] == "retail":
            return "shop"
        if "factory" in (business["typeSlug"] or ""):
            return "factory"
        return "depot"

    for business in businesses:
        if business["status"] == "vacant":
            continue
        node(
            business["key"],
            business["name"],
            kind_of(business),
            business["code"],
            business["neighbourhood"],
            business["type"],
        )

    expected = {}
    for line, supply in imports.items():
        use = weekly_use.get(line, supply["arrived"])
        for group in ("active", "paused"):
            drops = supply["drops"][group]
            stock = max(0, _import_drop(0, drops) - use)
            for drop in drops:
                brought = _import_drop(stock, [drop])
                expected[(drop["rank"][1], line)] = brought
                stock += brought

    for order, partnership in enumerate(save.items(save.root["importPartnerships"])):
        source = save.address(partnership.get("importAddress"))
        if not source:
            continue
        source_key = "import:" + site_key(source)
        arrives = partnership.get("nextDeliveryDay") or 0
        node(
            source_key,
            _importer_name(names, source),
            "import",
            "",
            "",
            "Weekly import" if partnership.get("isActive") else "Import paused",
        )
        moved = collections.defaultdict(lambda: [0, 0, set()])
        for product in save.items(partnership["products"]):
            warehouse = site_key(save.address(product["assignedWarehouse"]))
            amount = product.get("amount", 0)
            if warehouse not in nodes or not amount:
                continue
            entry = moved[warehouse]
            entry[0] += expected.get((order, (warehouse, product["itemName"])), amount)
            entry[1] += 1
            entry[2].add(product["itemName"])
        for warehouse, (amount, count, slugs) in moved.items():
            links.append(
                {
                    "from": source_key,
                    "to": warehouse,
                    "perDay": round(amount / 7),
                    "items": count,
                    "slugs": _in_order(slugs),
                    "cadence": "weekly",
                    "paused": not partnership.get("isActive"),
                    "arrives": arrives,
                }
            )

    for source, destinations in edges.items():
        if source not in nodes:
            continue
        moved = collections.defaultdict(lambda: [0.0, 0, set()])
        for dest_key, item, _target in destinations:
            if dest_key not in nodes:
                continue
            entry = moved[dest_key]
            entry[0] += draw(dest_key, item)
            entry[1] += 1
            entry[2].add(item)
        for dest_key, (per_day, count, slugs) in moved.items():
            links.append(
                {
                    "from": source,
                    "to": dest_key,
                    "perDay": round(per_day),
                    "items": count,
                    "slugs": _in_order(slugs),
                    "cadence": "daily",
                    "paused": False,
                    "arrives": None,
                }
            )

    shop_need = collections.defaultdict(dict)
    for row in shop_rows:
        shop_need[businesses[row["s"]]["key"]][row["item"]] = row
    depot_need, depot_need_dem = collections.defaultdict(dict), collections.defaultdict(dict)
    for row in import_rows:
        depot_need[businesses[row["s"]]["key"]][row["item"]] = row
    for row in import_rows_dem:
        depot_need_dem[businesses[row["s"]]["key"]][row["item"]] = row
    feed_need, made_here = {}, set()
    for site in factories.get("sites", []):
        key = businesses[site["s"]]["key"]
        made_here |= {(key, line["slug"]) for line in site["lines"]}
        for row in site["needs"]:
            feed_need[(key, row["slug"])] = row

    for business in businesses:
        entry = nodes.get(business["key"])
        if not entry:
            continue
        factor, _peak_day = peak_of(business)
        for line in business["lines"]:
            if line.get("issued"):
                continue
            shop = shop_need[business["key"]].get(line["item"])
            depot = depot_need[business["key"]].get(line["item"])
            depot_dem = depot_need_dem[business["key"]].get(line["item"])
            own = (business["key"], line["slug"])
            feed = feed_need.get(own)
            if (feed and not feed["target"] and not feed["directImport"]
                    and index[business["key"]] in feed["madeAt"]):
                feed = None
            ordered = (imports.get(own) or {}).get("weekly", 0)
            if own in made_here and not ordered and not feed:
                depot = depot_dem = None
            made = not (feed or shop or depot or ordered) and own in made_here

            def sized(depot, mode):
                fit = why = None
                backed = keeps = False
                machines = (feed["perDay"] if mode == "cap" else feed.get("demDay", feed["perDay"])) if feed else 0
                if shop and shop.get("wholesale") and not shop["target"]:
                    deal = wholesale[(business["key"], line["slug"])]
                    need = round(shop["sold"] * (deal["days"] or 0))
                    provision = deal["weekly"]
                    cycle_need, cadence = round(shop["sold"] * 7), "weekly"
                elif shop:
                    need = shop["peakSold"]
                    provision = shop["target"]
                    cycle_need, cadence = need, "daily"
                elif feed and feed["target"] and not feed["directImport"]:
                    day_need = feed["dailyNeed"] if mode == "cap" else machines
                    need, provision = machines, feed["target"]
                    cycle_need, cadence = need, "daily"
                    fit = "short" if provision < day_need * (1 - FEED_SLACK) else "ok"
                elif feed and feed["directImport"]:
                    supply = imports.get(own)
                    due = (
                        max(supply["arrives"] - day - spent_today, 0.0)
                        if supply and supply["weekly"] else 0.0
                    ) or 7.0
                    onward = depot["perDay"] - depot.get("eats", 0) if depot else 0
                    per_day = (max(feed["depotNeed"] / 7, machines + onward) if mode == "cap"
                               else machines + onward)
                    need = round(per_day * due)
                    provision = feed["directWeekly"] or 0
                    cycle_need, cadence = round(per_day * 7), "weekly"
                    backed = bool(
                        feed["target"] and feed["target"] >= per_day * (1 - FEED_SLACK)
                    )
                    if feed["importPaused"]:
                        fit, why = "short", "paused"
                    else:
                        fit = max((feed["importFit"] if mode == "cap" else None) or "ok",
                                  _fit(cycle_need, provision), key=FIT_ORDER.index)
                elif feed:
                    need, provision = machines, 0
                    cycle_need, cadence = need, "daily"
                    fit, why = "short", "unplanned"
                elif depot:
                    if depot["routed"]:
                        need = depot["carry"]
                    else:
                        need = depot["dueNeed"]
                    provision = depot["weekly"]
                    keeps = bool(depot.get("smart"))
                    cycle_need, cadence = round(depot["importPerDay"] * 7), "weekly"
                elif made:
                    need = provision = cycle_need = 0
                    cadence = "made"
                elif ordered and own in made_here:
                    need = cycle_need = 0
                    provision, cadence = ordered, "weekly"
                else:
                    walk_node = walked.get(mode, {}).get(own)
                    out = walk_node.get("use", 0.0) if walk_node else draw(business["key"], line["slug"])
                    if out <= 0 and line["units"] <= 0 and mode == "cap":
                        return None
                    target = next(
                        (
                            amount
                            for (dest, item), (amount, _src) in target_at.items()
                            if dest == business["key"] and item == line["slug"]
                        ),
                        0,
                    )
                    need = round(out * factor)
                    provision, cycle_need, cadence = target, need, "daily"
                if fit is None:
                    fit = depot["orderFit"] if depot else _fit(cycle_need, provision)
                fact = _supply_fact(facts, index[business["key"]], line["slug"], mode)
                if fact:
                    fit = NODE_FIT.get(fact["st"], "ok")
                return {
                    "st": fact["st"] if fact else None,
                    **({"demandApproximate": True} if fact and fact.get("demandApproximate") else {}),
                    "need": need,
                    "cycleNeed": cycle_need,
                    "provision": provision,
                    "cadence": cadence,
                    "keeps": keeps,
                    "why": why,
                    "fit": fit,
                    "short": fit == "short",
                    "low": bool(
                        cadence == "weekly" and need and line["units"] < need and not backed
                    ),
                }

            figures = sized(depot, "cap")
            if figures is None or not (figures["need"] or line["units"] or figures["provision"]):
                continue
            item = {"item": line["item"], "slug": line["slug"], "stock": line["units"], "made": made, **figures}
            if depot and not depot_dem:
                depot_dem = {**depot, "dueNeed": 0, "carry": 0, "importPerDay": 0,
                             "perDay": 0, "eats": 0, "orderFit": "ok"}
            elif not depot:
                depot_dem = None
            dem = sized(depot_dem, "dem")
            changed = _mode_changes(figures, dem) if dem else {}
            if changed:
                item["dem"] = changed
            entry["items"].append(item)
        rank = {"short": 0, "tight": 1, "ok": 2}
        entry["items"].sort(
            key=lambda i: (rank[i["fit"]], not i["low"], -i["need"])
        )
        entry["short"] = sum(1 for i in entry["items"] if i["fit"] == "short")
        entry["tight"] = sum(1 for i in entry["items"] if i["fit"] == "tight")
        entry["low"] = sum(1 for i in entry["items"] if i["low"])
        entry["stock"] = sum(i["stock"] for i in entry["items"])

    for entry in nodes.values():
        entry.setdefault("tight", 0)
        entry.setdefault("short", 0)
        entry.setdefault("low", 0)
        entry.setdefault("stock", 0)

    reached = {l["from"] for l in links} | {l["to"] for l in links}
    graph = {
        "nodes": [
            n
            for n in nodes.values()
            if n["id"] in reached or n["stock"] >= GRAPH_MIN_STOCK
        ],
        "links": links,
    }
    return graph


def _supply_draw(index: dict, edges: dict, leaves: dict):
    drawn = {}

    def draw(key: str, item: str, seen: frozenset = frozenset()) -> float:
        if key not in index or key in seen:
            return 0.0
        if (key, item) in drawn:
            return drawn[(key, item)]
        total = leaves.get((key, item), (0.0, 0.0))[0]
        for dest_key, dest_item, _ in edges.get(key, []):
            if dest_item == item:
                total += draw(dest_key, item, seen | {key})
        drawn[(key, item)] = total
        return total

    return draw


def _supply_factory_flow(save: Save, names: Names, businesses: list, *, index: dict,
                         edges: dict, leaves: dict, held: dict, sold: dict, sold_week: dict,
                         target_at: dict, imports: dict, configured: dict, wholesale: dict,
                         log, day: int, left_today: float, beat, peak_of,
                         recipes: dict, history, character: str) -> dict:
    import_rows, import_rows_dem = [], []
    weekly_use = {}
    walked = {}
    made_day = {}
    unread = set()
    eats_now = {}
    made_now = {}
    steady = collections.defaultdict(float)
    for line, deal in wholesale.items():
        steady[line] += deal["weekly"] / 7
    drops = {line: supply["drops"]["active"] for line, supply in imports.items() if supply["weekly"]}

    def depot_rows(mode):
        return _supply_depot_rows(
            walked[mode], eats_now.get(mode, {}), made_now.get(mode, {}), businesses=businesses,
            index=index, edges=edges, held=held, imports=imports, drops=drops,
            rounds_today=log.rounds_today, day=day, left_today=left_today, beat=beat, peak_of=peak_of)

    def walk(makes: dict, eats: dict, unknown: set) -> dict:
        made_day.update(makes.get("cap", {}))
        made_now.update(makes)
        unread.update(unknown)
        eats_now.update(eats)
        for mode in SIZING_MODES:
            grown = collections.defaultdict(float, steady)
            for line, per_day in makes.get(mode, {}).items():
                grown[line] += per_day
            walked[mode] = _supply_walk(index, sizing.graph.get("edges", edges), leaves, eats.get(mode, {}),
                                        dict(grown), drops, unknown,
                                        sizing.walk_split if mode == "dem" else None)
        import_rows[:], use = depot_rows("cap")
        weekly_use.update(use)
        import_rows_dem[:], _use = depot_rows("dem")
        routed_in, route_only = {}, {}
        for (key, item), node in walked["cap"].items():
            if (key not in index or businesses[index[key]]["status"] not in ("overhead", "support")
                    or (key, item) in eats.get("cap", {})):
                continue
            figures = (node["credit"] * 7, node["covered"], node["use"] * 7)
            if (key, item) in imports:
                if node["credit"]:
                    routed_in[(key, item)] = figures
            elif node["inbound"] and node["use"]:
                route_only[(key, item)] = figures
        return {"routed": routed_in, "routeOnly": route_only}

    sizing = _DemandSizing(index, edges, leaves, imports, wholesale, drops,
                           _demand_ends(businesses, day, sold, sold_week, leaves))

    flow = {
        "day": day,
        "demand": sizing.demand,
        "madeShare": sizing.made_share,
        "merges": sizing.merges,
        "group": sizing.group,
        "unsettled": sizing.unsettled,
        "demandMade": sizing.set_made,
        "index": index,
        "held": held,
        "targets": target_at,
        "imports": imports,
        "configured": configured,
        "edges": edges,
        "shipped": lambda key, item: log.shipped_per_day(key, item, edges),
        "received": log.received_per_day,
        "forwarded": log.forwarded_per_day,
        "byDay": lambda key, item: log.by_day.get(key, {}).get(item, {}),
        "outByDay": lambda key, item: log.out_by_day.get(key, {}).get(item, {}),
        "inByDay": lambda key, item: log.in_by_day.get(key, {}).get(item, {}),
        "firstFill": log.first_fill,
        "sells": lambda key, item: key in index and (
            sold.get(key, {}).get(item, 0) > 0
            or (businesses[index[key]]["status"] == "retail" and item in sold.get(key, {}))),
        "roundDays": lambda key: log.round_days.get(key, set()),
        "walk": walk,
    }
    factories = _factories(save, names, businesses, recipes or {}, flow, history, character)

    return {"factories": factories, "walked": walked, "made_day": made_day,
            "unread": unread, "made_now": made_now, "weekly_use": weekly_use,
            "import_rows": import_rows, "import_rows_dem": import_rows_dem}


def _supply_idle(businesses: list, *, index: dict, factories: dict, edges: dict,
                 target_at: dict, wholesale: dict, imports: dict, held: dict,
                 sold: dict, sold_week: dict, log, peak_of) -> dict:
    need_rows, made_at = {}, set()
    for site in factories.get("sites", []):
        key = businesses[site["s"]]["key"]
        made_at |= {(key, line["slug"]) for line in site["lines"]}
        for row in site["needs"]:
            need_rows[(key, row["slug"])] = row
    unread_sites = {businesses[site["s"]]["key"] for site in factories.get("sites", [])
                    if site.get("unnamed")}

    def line_need(row, mode):
        return row["perDay"] if mode == "cap" else row.get("demDay", row["perDay"])

    def young_shop(key):
        b = businesses[index[key]]
        return b["status"] == "retail" and b.get("tradeDays", MIN_TRADE_DAYS) < MIN_TRADE_DAYS

    def plan_draw(key, item, mode, seen=frozenset()):
        total, waits = 0.0, False
        for dest, dest_item, _amount in edges.get(key, []):
            if dest_item != item or dest not in index or dest in seen or dest == key:
                continue
            if businesses[index[dest]]["status"] == "retail":
                young = young_shop(dest)
                total += (sold if young else sold_week).get(dest, {}).get(item, 0.0)
                waits = waits or young
                continue
            row = need_rows.get((dest, item))
            if row:
                total += line_need(row, mode)
                if row.get("firstFill"):
                    waits = "fresh"
            onward, later = plan_draw(dest, item, mode, seen | {key})
            total += onward
            waits = "fresh" if "fresh" in (waits, later) else waits or later
        return total, waits

    unfed_by_item = collections.defaultdict(list)
    for business in businesses:
        key = business["key"]
        for line in business["lines"]:
            item = line["slug"]
            if (key, item) in target_at or (key, item) in wholesale or line.get("retired"):
                continue
            if business["status"] == "retail":
                rate = sold.get(key, {}).get(item, 0.0)
                if rate > 0 and line["units"]:
                    unfed_by_item[item].append(
                        [index[key], round(rate), round(line["units"] / rate, 1)])
    for (key, item), row in need_rows.items():
        if (row["target"] or (key, item) in imports or index[key] in row["madeAt"]
                or (key, item) in wholesale or not row["perDay"]):
            continue
        units = held.get(key, {}).get(item, 0)
        unfed_by_item[item].append([index[key], round(row["perDay"]), round(units / row["perDay"], 1)])
    for key, outs in edges.items():
        if (key not in index or key in unread_sites
                or businesses[index[key]]["status"] in ("vacant", "retail")):
            continue
        for item in _in_order({i for _d, i, _a in outs}):
            if ((key, item) in target_at or (key, item) in imports or (key, item) in made_at
                    or (key, item) in wholesale):
                continue
            per_day, _waits = plan_draw(key, item, "cap")
            if per_day <= 0:
                continue
            units = held.get(key, {}).get(item, 0)
            unfed_by_item[item].append([index[key], round(per_day), round(units / per_day, 1)])

    all_eaten = set(need_rows)
    idle_by = collections.defaultdict(dict)
    for business in businesses:
        if business["status"] == "vacant":
            continue
        key = business["key"]
        factor, _peak = peak_of(business)
        for line in business["lines"]:
            item, units = line["slug"], line["units"]
            if (units < IDLE_UNITS or line.get("retired")
                    or (key, item) in made_at and (key, item) not in need_rows):
                continue
            target, source = target_at.get((key, item), (0, None))
            supply = imports.get((key, item))
            for mode in SIZING_MODES:
                if mode == "dem" and (key, item) in factories.get("_approximate", ()):
                    continue
                row = need_rows.get((key, item))
                if business["status"] == "retail":
                    if young_shop(key):
                        continue
                    per_day = sold_week.get(key, {}).get(item, 0.0)
                    busiest = sold.get(key, {}).get(item, 0.0) * factor
                elif row:
                    if row.get("firstFill"):
                        continue
                    per_day = line_need(row, mode)
                    onward, _waits = plan_draw(key, item, mode)
                    per_day += onward
                    busiest = per_day
                elif key in unread_sites and not any(i == item for _d, i, _a in edges.get(key, [])):
                    per_day = log.received_per_day(key, item) or 0.0
                    busiest = per_day
                else:
                    per_day, waits = plan_draw(key, item, mode)
                    per_day += sold_week.get(key, {}).get(item, 0.0)
                    if waits == "fresh":
                        continue
                    if not per_day:
                        if waits:
                            continue
                        per_day = log.shipped_per_day(key, item, edges) or 0.0
                    busiest = per_day
                entry = {"target": target, "perWeek": round(per_day * 7)}
                if per_day <= 0:
                    if units < DEAD_UNITS:
                        continue
                    unfed = [u for u in unfed_by_item.get(item, []) if u[0] != index[key]]
                    entry.update(weeks=None, dead=True, level="warn",
                                 why="notRouted" if unfed else "notMoving")
                    if unfed:
                        entry["unfed"] = unfed
                    elif (target and source in index and (key, item) not in all_eaten
                            and not any(i == item for _d, i, _a in edges.get(key, []))):
                        entry["routedFrom"] = index[source]
                else:
                    weeks = units / (per_day * 7)
                    if weeks < IDLE_WEEKS:
                        continue
                    entry.update(weeks=round(weeks, 1), dead=False,
                                 level="warn" if weeks >= IDLE_WEEKS * 2 else "info")
                    brings = (supply["target"] if supply and supply.get("smart")
                              else supply["weekly"] if supply else 0)
                    if brings and brings >= IDLE_WEEKS * per_day * 7:
                        entry.update(why="importHigh", importLevel=brings,
                                     smart=bool(supply.get("smart")))
                    elif target and (target >= IDLE_WEEKS * 7 * busiest
                                     or (business["status"] == "retail" and target >= units)):
                        entry["why"] = "targetHigh"
                    else:
                        entry["why"] = "overstock"
                idle_by[(key, item)][mode] = entry

    idle_rows = []
    for (key, item), by_mode in idle_by.items():
        line = next(l for l in businesses[index[key]]["lines"] if l["slug"] == item)
        base = by_mode.get("cap") or by_mode["dem"]
        row = {"s": index[key], "item": line["item"], "slug": item, "stock": line["units"],
               "price": line["price"], "value": money(line["units"] * line["price"]),
               **base, "modes": [mode for mode in SIZING_MODES if mode in by_mode]}
        dem = by_mode.get("dem")
        if dem and "cap" in by_mode:
            changed = _mode_changes(base, dem)
            if changed:
                row["dem"] = changed
        idle_rows.append(row)
    idle_rows.sort(key=lambda r: (-(r["weeks"] or 999), r["s"], r["slug"]))
    still = {(index[key], item) for (key, item), by_mode in idle_by.items()
             if (by_mode.get("cap") or {}).get("dead")}
    idle_facts = collections.defaultdict(dict)
    extra = collections.defaultdict(dict)
    via = {}
    for (key, item), by_mode in idle_by.items():
        for mode, entry in by_mode.items():
            idle_facts[(key, item)][mode] = {"idle": entry["why"], "idleLvl": entry["level"]}
        cap = by_mode.get("cap") or by_mode["dem"]
        if cap.get("unfed"):
            extra[(key, item)]["unfed"] = cap["unfed"]
            units = held[key][item]
            for s, _per_day, _days in cap["unfed"]:
                best = via.get((s, item))
                if best is None or units > best[0]:
                    via[(s, item)] = (units, index[key])
    for (s, item), (_units, depot) in via.items():
        extra[(businesses[s]["key"], item)]["via"] = depot

    return {"rows": idle_rows, "facts": dict(idle_facts), "extra": dict(extra),
            "still": still, "made_at": made_at}


def _supply_reconcile(names: Names, businesses: list, *, index: dict, factories: dict,
                      target_at: dict, import_rows: list, import_rows_dem: list,
                      peak_of, wholesale: dict, idle_facts: dict, extra: dict, log,
                      walked: dict, made_now: dict, held: dict, edges: dict,
                      imports: dict, made_day: dict, made_at: set, unread: set,
                      shop_rows: list) -> dict:
    def sourced(key: str, item: str) -> bool:
        if key not in index:
            return True
        node = walked.get("cap", {}).get((key, item)) or {}
        return bool(held.get(key, {}).get(item, 0) > 0 or (key, item) in imports
                    or (key, item) in wholesale or made_day.get((key, item))
                    or (key, item) in made_at or (key, item) in unread or node.get("inbound"))

    facts = _supply_facts({
        "businesses": businesses, "index": index, "factories": factories,
        "targets": target_at, "import_rows": import_rows, "import_rows_dem": import_rows_dem,
        "peak": peak_of, "wholesale": wholesale,
        "idle": idle_facts, "extra": extra, "roundGap": log.round_gap,
        "walk": walked, "made": made_now, "sourced": sourced, "held": held, "label": names.label,
        "edges": edges, "catalogue": _type_ranges(names),
    })
    have_row = {(r["s"], r["slug"]) for r in shop_rows}
    for s_key, items in facts.items():
        for slug, fact in items.items():
            if (fact["role"] != "shelf" or fact["st"] != "noplan" or fact["why"] not in ("source", "priced")
                    or (int(s_key), slug) in have_row):
                continue
            business = businesses[int(s_key)]
            line = next((l for l in business["lines"] if l["slug"] == slug), None)
            target, source = target_at.get((business["key"], slug), (0, None))
            shop_rows.append({
                "s": int(s_key), "item": line["item"] if line else names.label(slug), "slug": slug,
                "sold": 0, "peakSold": 0, "peakDay": None, "target": target, "pressure": None,
                "stock": line["units"] if line else 0,
                "from": fact.get("from", index.get(source) if source else None),
                "level": "critical" if fact["lvl"] == "critical" else "warn",
            })
    factories.pop("_ramp", None)
    factories.pop("_approximate", None)
    for site in factories.get("sites", []):
        for row in site["needs"]:
            fact = facts.get(str(site["s"]), {}).get(row["slug"])
            if not fact:
                continue
            row["status"], row["why"], row["level"] = fact["st"], fact["why"], fact["lvl"]
            if fact.get("via") is not None:
                row["via"] = fact["via"]
            row["raiseTarget"] = (fact["setTo"] if row["target"] and fact["cad"] == "daily"
                                  else None)
            def own_paused(own):
                return bool(own) and own.get("st") == "paused" and own.get("lvl") != "info"
            paused_cap = own_paused(fact.get("import"))
            paused_dem = own_paused((fact.get("dem") or {}).get("import", fact.get("import")))
            if paused_cap:
                row["ownPaused"] = True
            at = row["importSite"] if row["importSite"] is not None else site["s"]
            upstream_fact = facts.get(str(at), {}).get(row["slug"]) or {}
            row["raiseImport"] = (upstream_fact.get("setTo")
                                  if upstream_fact.get("cad") == "weekly" else None)
            dem = fact.get("dem")
            if dem:
                row["dem"] = {name: dem[field] for field, name in (
                    ("st", "status"), ("why", "why"), ("lvl", "level"), ("use", "use"),
                    ("setTo", "setTo")) if field in dem}
            if paused_dem != paused_cap:
                row.setdefault("dem", {})["ownPaused"] = paused_dem

    return facts


def _supply(
    save: Save,
    names: Names,
    businesses: list,
    day: int,
    rhythm: dict,
    recipes: dict | None = None,
    history: "History | None" = None,
    character: str = "default",
) -> dict:
    index = {b["key"]: i for i, b in enumerate(businesses)}
    sold = {b["key"]: {l["slug"]: l.get("tradeRate", l["rate"]) for l in b["lines"] if not l.get("retired")}
            for b in businesses}
    held = {b["key"]: {l["slug"]: l["units"] for l in b["lines"]} for b in businesses}
    sold_week = {b["key"]: {l["slug"]: _week_sold(b, l) / 7 for l in b["lines"] if not l.get("retired")}
                 for b in businesses}

    left_today = max(0.0, (24 - save.root["Hour"] - int(save.root["Minute"]) / 60) / 24)
    spent_today = 1 - left_today

    chain_beat = rhythm.get("customers") or rhythm.get("revenue")

    def beat(business: dict) -> dict:
        profile = business.get("rhythm") or chain_beat
        if not profile:
            return {wd: 1.0 for wd in range(7)}
        by_name = {p["day"]: p["index"] / 100 for p in profile}
        return {wd: by_name.get(WEEKDAYS[wd], 1.0) for wd in range(7)}

    def peak_of(business: dict):
        profile = business.get("rhythm") or chain_beat
        if not profile:
            return 1.0, None
        top = max(profile, key=lambda p: p["index"])
        return top["index"] / 100, top["day"]

    edges, target_at = _supply_plans(save, businesses)
    wholesale = _supply_wholesale(save, index, day, spent_today)
    leaves = _supply_leaves(businesses, index, sold_week, target_at)

    draw = _supply_draw(index, edges, leaves)

    log = _DeliveryLog(save, day)
    imports, configured, next_day = _supply_imports(save, names, day)

    days_to_import = (next_day - day) if next_day is not None else None
    hours_to_import = (
        max(days_to_import - spent_today, 0.0) if days_to_import is not None else None
    )

    shop_rows = _supply_shop_rows(businesses, index, target_at, wholesale, peak_of)

    sized = _supply_factory_flow(
        save, names, businesses, index=index, edges=edges, leaves=leaves, held=held,
        sold=sold, sold_week=sold_week, target_at=target_at, imports=imports,
        configured=configured, wholesale=wholesale, log=log, day=day, left_today=left_today,
        beat=beat, peak_of=peak_of, recipes=recipes or {}, history=history, character=character)
    factories, walked = sized["factories"], sized["walked"]
    made_day, unread, made_now = sized["made_day"], sized["unread"], sized["made_now"]
    weekly_use = sized["weekly_use"]
    import_rows, import_rows_dem = sized["import_rows"], sized["import_rows_dem"]

    idle = _supply_idle(
        businesses, index=index, factories=factories, edges=edges, target_at=target_at,
        wholesale=wholesale, imports=imports, held=held, sold=sold, sold_week=sold_week,
        log=log, peak_of=peak_of)
    idle_rows, idle_facts, extra = idle["rows"], idle["facts"], idle["extra"]
    still, made_at = idle["still"], idle["made_at"]
    import_rows = [r for r in import_rows if (r["s"], r["slug"]) not in still]
    import_rows_dem = [r for r in import_rows_dem if (r["s"], r["slug"]) not in still]

    facts = _supply_reconcile(
        names, businesses, index=index, factories=factories, target_at=target_at,
        import_rows=import_rows, import_rows_dem=import_rows_dem, peak_of=peak_of,
        wholesale=wholesale, idle_facts=idle_facts, extra=extra, log=log, walked=walked,
        made_now=made_now, held=held, edges=edges, imports=imports, made_day=made_day,
        made_at=made_at, unread=unread, shop_rows=shop_rows)

    graph = _supply_graph(
        save, names, businesses, index, edges=edges, target_at=target_at, imports=imports,
        wholesale=wholesale, walked=walked, weekly_use=weekly_use, shop_rows=shop_rows,
        import_rows=import_rows, import_rows_dem=import_rows_dem, factories=factories, facts=facts,
        day=day, spent_today=spent_today, peak_of=peak_of, draw=draw)


    result = {
        "day": day,
        "today": weekday(day),
        "graph": graph,
        "nextImportDay": next_day,
        "nextImportWeekday": weekday(next_day) if next_day else None,
        "daysToImport": days_to_import,
        "hoursToImport": round(hours_to_import, 2)
        if hours_to_import is not None
        else None,
        "leftToday": round(left_today, 3),
        "shops": shop_rows,
        "wholesaleShops": sorted({index[shop] for shop, _item in wholesale}),
        "routed": sorted(
            (
                [index[shop], item]
                for shop, item in (
                    {k for k, (amount, _src) in target_at.items() if (amount or 0) > 0}
                    | set(wholesale)
                )
                if shop in index
            ),
            key=lambda r: (r[0], r[1] is None, r[1] or ""),
        ),
        "imports": import_rows,
        "importsDem": import_rows_dem,
        "idle": idle_rows,
        "idleWeeks": IDLE_WEEKS,
        "factories": factories,
        "facts": facts,
        "margin": SUPPLY_MARGIN,
        "roundTo": SUPPLY_ROUND_TO,
    }

    return ba_street_food.restrict_supply(save, businesses, result)


def _below(have, figure) -> bool:
    return bool(figure) and figure - (have or 0) > max(figure * FIT_NOISE, FIT_FLOOR)


def _supply_status(p: dict) -> tuple:
    if p.get("made"):
        return "made", None, "ok"
    if p.get("paused"):
        return "paused", "order", "warn" if p.get("cover", 0) >= 7 else "critical"
    if p.get("noplan"):
        return "noplan", p["noplan"], p.get("noplanLvl", "critical")
    if p.get("young"):
        return "new", p["young"], "info"
    if p.get("short"):
        return "short", p["short"][0], p.get("shortLvl", "critical")
    if p.get("stalled"):
        return "stalled", p["stalled"], "info" if p["stalled"] == "waiting" else "warn"
    if p.get("idle"):
        return "idle", p["idle"], p.get("idleLvl", "info")
    if p.get("tight"):
        return "tight", p["tight"], "warn"
    return "covered", p.get("covered"), "ok"


def _week_sold(business: dict, line: dict) -> float:
    if "weekSold" in line:
        return line["weekSold"]
    return line.get("tradeRate", line["rate"]) * 7


SET_WORDS = ("short", "tight", "noplan")


def _mode_changes(base: dict, other: dict) -> dict:
    changed = {k: v for k, v in other.items() if base.get(k) != v}
    changed.update({k: None for k in base if k not in other and base[k] is not None})
    return changed


def _supply_fact(facts: dict, s, slug: str, mode: str = "cap") -> dict | None:
    fact = facts.get(str(s), {}).get(slug)
    if fact and mode == "dem" and fact.get("dem"):
        return {**{k: v for k, v in fact.items() if k != "dem"}, **fact["dem"]}
    return fact


def _supply_facts(ctx: dict) -> dict:
    businesses, index = ctx["businesses"], ctx["index"]
    factories = ctx["factories"]
    target_at = ctx["targets"]
    sourced = ctx.get("sourced", lambda _key, _item: True)
    catalogue, goods = ctx.get("catalogue", ({}, set()))
    top_ups = collections.defaultdict(list)
    for (source, legs) in ctx.get("edges", {}).items():
        for dest, item, amount in legs:
            if source in index and dest != source:
                top_ups[(dest, item)].append((source, amount or 0))
    wholesale = ctx.get("wholesale", {})
    ramp_at = factories.get("_ramp", {})
    depots = factories.get("depots", {})
    route_only = factories.get("depotRoutes", {})
    walked = ctx.get("walk", {})
    stocks = ctx.get("held", {})
    idle = ctx.get("idle", {})
    extra = ctx.get("extra", {})
    import_rows_by = {
        "cap": {(r["s"], r["slug"]): r for r in ctx["import_rows"]},
        "dem": {(r["s"], r["slug"]): r for r in ctx.get("import_rows_dem", ctx["import_rows"])},
    }
    inputs, outputs = {}, {}
    for site in factories.get("sites", []):
        key = businesses[site["s"]]["key"]
        for row in site["needs"]:
            inputs[(key, row["slug"])] = row
        for line in site["lines"]:
            outputs[(key, line["slug"])] = line

    def behind(node, slug, stock, per_day):
        passing = [sender for sender in node.get("passing", ())
                   if stocks.get(sender, {}).get(slug, 0) > 0]
        held_here = stock + sum(stocks[sender][slug] for sender in passing)
        days = held_here / per_day if per_day > 0 else 999.0
        return days, (passing[0] if passing else None)

    def graded(days):
        return "critical" if days < LASTS_WEEK else "warn"

    def said_downstream(node, slug, use):
        passed = sum(asked[0] for dest, asked in node.get("asked", {}).items()
                     if (depots.get(index.get(dest), {}).get(slug) or {}).get("weekly")
                     or (dest in index and (dest, slug) not in inputs
                         and businesses[index[dest]]["status"] != "retail"))
        return use - 7 * passed <= 0.5

    def upstream_asks(sender, slug, mode, seen=frozenset()):
        if sender in seen or sender not in index:
            return False
        if (depots.get(index[sender], {}).get(slug) or {}).get("weekly"):
            return True
        node = walked.get(mode, {}).get((sender, slug)) or {}
        able = [s for s in node.get("senders", ()) if s not in node.get("passing", ())]
        return bool(able) and all(upstream_asks(s, slug, mode, seen | {sender}) for s in able)

    def upstream_root(sender, slug, mode, seen=frozenset()):
        if sender in seen or sender not in index:
            return sender
        if (depots.get(index[sender], {}).get(slug) or {}).get("weekly"):
            return sender
        node = walked.get(mode, {}).get((sender, slug)) or {}
        able = [s for s in node.get("senders", ()) if s not in node.get("passing", ())]
        return upstream_root(able[0], slug, mode, seen | {sender}) if able else sender

    def route_short(key, slug, node, mode):
        use_day = node.get("use", 0.0)
        if not use_day:
            return False
        if len(node.get("routeTargets") or {}) > 1:
            return multi_route(key, slug, node, use_day, node.get("need", 0.0)) is None
        made = ctx.get("made", {}).get(mode, {}).get((key, slug), 0.0)
        return _below(node.get("supplied", 0.0) + made, use_day)

    def asks_itself(dest, slug, mode):
        if dest not in index:
            return False
        s = index[dest]
        entry = depots.get(s, {}).get(slug)
        if (entry and (entry.get("weekly") or entry.get("pausedWeekly"))) or wholesale.get((dest, slug)):
            return False
        node = walked.get(mode, {}).get((dest, slug)) or {}
        if not node.get("inbound") or not route_short(dest, slug, node, mode):
            return False
        able = [x for x in node.get("senders", ()) if x not in node.get("passing", ())]
        return not (able and all(upstream_asks(x, slug, mode) for x in able))

    def weekly(key, slug, mode, stock):
        s = index[key]
        entry = depots.get(s, {}).get(slug)
        node = walked.get(mode, {}).get((key, slug)) or {}
        lines_use, lines_need = (7 * x for x in node.get("lines", (0.0, 0.0)))
        sites_use, sites_need = (7 * x for x in node.get("sites", (0.0, 0.0)))
        for dest, (asked_use, asked_need) in node.get("asked", {}).items():
            if (entry or {}).get("weekly") and asks_itself(dest, slug, mode):
                dnode = walked.get(mode, {}).get((dest, slug)) or {}
                now = dnode.get("brings", {}).get(key, 0.0)
                (dlu, dln), (dsu, dsn) = dnode.get("lines", (0.0, 0.0)), dnode.get("sites", (0.0, 0.0))
                off_use, off_need = 7 * max(0.0, asked_use - now), 7 * max(0.0, asked_need - now)
                share_use = dlu / (dlu + dsu) if dlu + dsu > 0 else 0.0
                share_need = dln / (dln + dsn) if dln + dsn > 0 else 0.0
                lines_use -= off_use * share_use
                sites_use -= off_use * (1 - share_use)
                lines_need -= off_need * share_need
                sites_need -= off_need * (1 - share_need)
        lines_use, lines_need = max(0.0, lines_use), max(0.0, lines_need)
        sites_use, sites_need = max(0.0, sites_use), max(0.0, sites_need)
        gross, gross_need = lines_use + sites_use, lines_need + sites_need
        row = import_rows_by.get(mode, import_rows_by["cap"]).get((s, slug))
        routed = 7 * node.get("credit", 0.0)
        able = [s for s in node.get("senders", ()) if s not in node.get("passing", ())]
        upstream = bool(able) and all(upstream_asks(s, slug, mode) for s in able)
        routed_use = routed
        if upstream:
            asks = [node.get("demand", {}).get(s, (0.0, 0.0)) for s in able]
            routed = max(routed, 7 * min(node.get("targets", 0), sum(a[1] for a in asks)))
            routed_use = max(routed_use, 7 * min(node.get("targets", 0), sum(a[0] for a in asks)))
        made = 7 * ctx.get("made", {}).get(mode, {}).get((key, slug), 0.0)
        covered = bool(node.get("covered"))
        brought = (entry or {}).get("weekly", 0) or 0
        paused = bool(entry and not brought and entry.get("pausedWeekly"))
        live = bool(entry and (brought or entry.get("pausedWeekly")))
        inbound = bool(node.get("inbound"))
        deal = wholesale.get((key, slug))
        if inbound and not live and not deal:
            return route_fed(key, slug, node, entry, stock, bool(lines_use), mode)
        use = round(max(0.0, gross - routed_use - made))
        need = round(max(0.0, gross_need - routed - made))
        parts = {"lines": round(lines_use), "sites": round(sites_use), "route": round(routed)}
        measured = row is not None
        if deal and not live:
            brings = deal["weekly"]
            p = {"short": ["order"] if use and not covered and _below(brings, use) else []}
            if need and not covered and _below(brings, need):
                p["tight"] = "order"
            if covered:
                p["covered"] = "route"
            return p, {
                "use": use, "need": need, "have": brings,
                "setTo": _ceil_ten(need) if need and not covered and _below(brings, need) else None,
                "parts": parts, "imp": False, "wholesale": True, "day": deal["day"],
            }, "weekly"
        p = {}
        if paused and use and not covered:
            p["paused"] = True
            p["cover"] = row["cover"] if row else (stock / (use / 7) if use else LASTS_CAP)
        elif not entry and use and not covered:
            shelves_say = not lines_use and not sourced(key, slug) and not any(
                stocks.get(dest, {}).get(slug, 0) > 0 for dest in node.get("asked", {}))
            said = shelves_say or said_downstream(node, slug, use)
            days, _passes = behind(node, slug, stock, use / 7)
            p["noplan"] = "order"
            p["noplanLvl"] = "info" if said else graded(days)
            lasts = days
        short = []
        passes = None
        if entry and not paused and use and not covered and _below(brought, use):
            short.append("order")
            lasts, passes = behind(node, slug, stock, (use - brought) / 7)
            p["shortLvl"] = graded(lasts)
        if measured and row["coverFit"] == "short":
            short.append("shortfall")
            p["shortLvl"] = "critical"
        p["short"] = short
        if entry and not paused and not covered and _below(brought, need):
            p["tight"] = "order"
        elif measured and row["coverFit"] == "tight":
            p["tight"] = "shortfall"
        if covered:
            p["covered"] = "route"
        set_to = None
        if not paused and need and not covered and (_below(brought, need) if entry else p.get("noplan")):
            set_to = _raise_import(entry, need) if entry else _ceil_ten(need)
        have = None
        if entry:
            have = (entry.get("target") if entry.get("smart")
                    else entry.get("pausedWeekly") if paused else brought)
        fields = {"use": use, "need": need, "have": have, "setTo": set_to,
                  "parts": parts,
                  "imp": bool(entry) or lines_use > 0 or (bool(p.get("noplan"))
                                                          and not said_downstream(node, slug, use))}
        if p.get("noplan") or "order" in short:
            fields["lasts"] = round(lasts, 1)
            if passes is not None:
                fields["passes"] = index.get(passes)
        if (entry and not entry.get("smart") and not paused and need and not covered
                and brought > need * 1.5 and not _below(brought, need)):
            fields["lower"] = _ceil_ten(need)
        return p, fields, "weekly"

    def route_fed(key, slug, node, entry, stock, lines, mode):
        use_day, need_day = node.get("use", 0.0), node.get("need", 0.0)
        several = len(node.get("routeTargets") or {}) > 1
        if several:
            got = multi_route(key, slug, node, use_day, need_day)
            if got is not None:
                return got
        if route_short(key, slug, node, mode):
            made = ctx.get("made", {}).get(mode, {}).get((key, slug), 0.0)
            credit = node.get("credit", 0.0) + made
            lines_use = 7 * node.get("lines", (0.0, 0.0))[0]
            use = round(max(0.0, use_day - credit) * 7)
            need = round(max(0.0, need_day - credit) * 7)
            days, passes = behind(node, slug, stock, use / 7)
            able = [s for s in node.get("senders", ()) if s not in node.get("passing", ())]
            if able and all(upstream_asks(s, slug, mode) for s in able):
                if several:
                    factor, _day = ctx["peak"](businesses[index[key]])
                    biggest = max(able, key=lambda s: ((node.get("room") or {}).get(s) or 0.0, s))
                    return {"noplan": "upstream", "noplanLvl": "info", "short": []}, {
                        "use": round(use_day * factor), "need": round(need_day * factor),
                        "have": max(node["routeTargets"].values()), "setTo": None, "imp": False,
                        "from": index.get(upstream_root(biggest, slug, mode))}, "daily"
                p, fields, cad = daily_route(key, slug, node, use_day, need_day)
                if not p.get("short") and not p.get("tight"):
                    p = {"noplan": "upstream", "noplanLvl": "info", "short": []}
                    fields["from"] = index.get(upstream_root(able[0], slug, mode))
                return p, fields, cad
            p = {"noplan": "order", "short": [],
                 "noplanLvl": "info" if said_downstream(node, slug, use) else graded(days)}
            set_to = (_raise_import(entry, need) if entry else _ceil_ten(need)) if need else None
            return p, {
                "use": use, "need": need, "setTo": set_to,
                "have": (entry.get("target") if entry.get("smart") else 0) if entry else None,
                "parts": {"lines": round(lines_use), "sites": round(7 * use_day - lines_use),
                          "route": round(7 * credit)},
                "imp": bool(entry) or lines or not said_downstream(node, slug, use),
                "lasts": round(days, 1),
                **({"passes": index.get(passes)} if passes is not None else {}),
            }, "weekly"
        return daily_route(key, slug, node, use_day, need_day)

    def multi_route(key, slug, node, use_day, need_day):
        factor, _day = ctx["peak"](businesses[index[key]])
        use, need = round(use_day * factor), round(need_day * factor)
        targets = node.get("routeTargets") or {}
        room = node.get("room") or {}
        capable = [s for s in _in_order(targets) if room.get(s) is None or room[s] > 0]
        cap = {s: float("inf") if room.get(s) is None else room[s] for s in capable}
        enough = not _below(sum(cap.values()), use_day)

        def replay(levels):
            held = []
            for order in (capable, capable[::-1]):
                level = 0.0
                for sender in order:
                    level = max(level, min(levels[sender], level + cap[sender]))
                held.append(level)
            return min(held) if held else 0.0

        top = max((targets[s] for s in capable), default=0)
        held = replay(targets)
        short = bool(use and (_below(top, use) or (enough and _below(held, use_day))))
        tight = not short and bool(need and (_below(top, need) or (enough and _below(held, need_day))))
        if short or tight:
            level = _ceil_ten(need)
            chosen, room_sum = [], 0.0
            for sender in sorted(capable, key=lambda s: (-cap[s], -targets[s], s)):
                if chosen and not _below(room_sum, need_day):
                    break
                chosen.append(sender)
                room_sum += cap[sender]
            raise_ = [sender for sender in chosen if targets[sender] < level]
            if raise_:
                p = {"short": ["target"]} if short else {"short": [], "tight": "target"}
                first = raise_[0]
                return p, {"use": use, "need": need, "have": targets[first], "setTo": level, "imp": False,
                           "from": index.get(first),
                           **({"raise": [[index.get(sender), targets[sender], level] for sender in raise_[1:]]}
                              if len(raise_) > 1 else {})}, "daily"
        if not enough:
            return None
        biggest = max(capable, key=lambda s: (cap[s], targets[s], s)) if capable else None
        return {"short": [], "covered": "route"}, {
            "use": use, "need": need, "have": round(min(held, max(targets.values()))), "setTo": None,
            "imp": False, "from": index.get(biggest)}, "daily"

    def daily_route(key, slug, node, use_day, need_day):
        factor, _day = ctx["peak"](businesses[index[key]])
        use, need = round(use_day * factor), round(need_day * factor)
        top = node.get("targets") or node.get("reach") or target_at[(key, slug)][0]
        source = target_at[(key, slug)][1]
        p = {"short": []}
        if use and _below(top, use):
            p["short"].append("target")
        elif need and _below(top, need):
            p["tight"] = "target"
        else:
            p["covered"] = "route"
        set_to = _ceil_ten(need) if need and _below(top, need) else None
        return p, {"use": use, "need": need, "have": top, "setTo": set_to, "imp": False,
                   "from": index.get(source)}, "daily"

    def daily_input(key, row, mode):
        cap_day = row["perDay"]
        use_day = cap_day if mode == "cap" else row.get("demDay", cap_day)
        need_day = use_day if mode == "cap" else min(use_day * (1 + SUPPLY_MARGIN), cap_day)
        use, need = round(use_day), round(need_day)
        target = row["target"]
        p = {"short": []}
        if not target:
            if index[key] in row["madeAt"]:
                p["made"] = True
            else:
                p["noplan"], p["noplanLvl"] = "target", "critical"
        elif _below(target, use):
            p["short"].append("target")
        young = bool(row.get("firstFill"))
        if target and young and not p["short"]:
            p["young"] = "firstFill"
        if target and not young and row["known"] and row["arrives"] < use_day * LINE_STARVED:
            staffed = use_day * row.get("staffedShare", 1.0)
            if row["waitingOn"]:
                p["stalled"] = "waiting"
            elif row["arrives"] >= staffed * 0.85:
                p["covered"] = "staffing"
            elif row["depotStock"] < use_day:
                p["short"].append("dry")
            elif row.get("limited"):
                p["covered"] = "limit"
            else:
                p["stalled"] = "notDrawn"
        if target and _below(target, need):
            p["tight"] = "target"
        set_to = (_ceil_ten(need) if need and (not target or _below(target, need))
                  and not p.get("made") else None)
        return p, {"use": use, "need": need, "have": target, "setTo": set_to, "imp": False}

    def shelf(business, line):
        if line.get("retired"):
            return None
        key, slug = business["key"], line["slug"]
        rate = line.get("tradeRate", line["rate"])
        target = target_at.get((key, slug), (0, None))[0]
        young = rate > 0 and business.get("tradeDays", MIN_TRADE_DAYS) < MIN_TRADE_DAYS
        deal = wholesale.get((key, slug))
        if deal and not target:
            week = max(_week_sold(business, line), 0.0)
            use = round(week)
            need = round(week * (1 + SUPPLY_MARGIN))
            have = deal["weekly"]
            p = {"short": []}
            if rate > 0 and deal["days"] and _below(line["units"], rate * deal["days"]):
                p["short"].append("shortfall")
            if use and _below(have, use):
                p["short"].append("order")
            if young and not p["short"]:
                p["young"] = "young"
            p["shortLvl"] = "critical" if "shortfall" in p["short"] else "warn"
            if need and _below(have, need):
                p["tight"] = "order"
            set_to = _ceil_ten(need) if need and _below(have, need) else None
            fields = {"use": use, "need": need, "have": have, "setTo": set_to,
                      "parts": {"lines": 0, "sites": use, "route": 0}, "imp": False,
                      "wholesale": True, "day": deal["day"]}
            if "shortfall" in p["short"]:
                fields["catchUp"] = math.ceil(rate * deal["days"] - line["units"])
            return p, fields, "weekly"
        factor, _day = ctx["peak"](business)
        peak = rate * factor if rate > 0 else 0.0
        use = round(peak)
        need = round(peak * (1 + SUPPLY_MARGIN))
        p = {"short": []}
        extra_fields = {}
        sources = [sender for sender, _t in sorted(top_ups.get((key, slug), ()), key=lambda st: (-st[1], st[0]))]
        stockable = isinstance(slug, str) and slug and not line.get("issued") and not deal
        own_range = catalogue.get(business.get("typeSlug"))
        added = bool(own_range) and slug not in own_range and slug in goods
        priced = line.get("configuredPrice", line.get("price") or None) is not None
        if (stockable and target and sources and not line["units"]
                and not any(sourced(src, slug) for src in sources)):
            p["noplan"], p["noplanLvl"] = "source", "critical" if peak else "warn"
            extra_fields["from"] = index.get(sources[0])
        elif stockable and not target and added and priced and not line["units"]:
            p["noplan"], p["noplanLvl"] = "priced", "critical" if peak else "warn"
        elif peak and not target:
            if not line["units"]:
                return None
            cover = line["units"] / peak
            p["noplan"] = "target"
            p["noplanLvl"] = "critical" if cover < 1 else "warn" if cover < 2 else "info"
        if target and peak and _below(target, use):
            p["short"].append("target")
        if target and _below(target, need):
            p["tight"] = "target"
        if peak and young and not p["short"]:
            p["young"] = "young"
        set_to = (_ceil_ten(need) if need and (not target or _below(target, need))
                  and p.get("noplan") not in ("source", "priced") else None)
        return p, {"use": use, "need": need, "have": target or line["units"],
                   "setTo": set_to, "imp": False, **extra_fields}, "daily"

    def lower_target(business, line, key, slug, fields):
        rate = line.get("tradeRate", line["rate"])
        target, source = target_at.get((key, slug), (0, None))
        if not target or rate <= 0:
            return None
        factor, _day = ctx["peak"](business)
        days = ctx.get("roundGap", lambda _key: 1)(source) if source else 1
        lowered = max(_ceil_ten(rate * factor * days * (1 + SUPPLY_MARGIN)),
                      _ceil_ten(fields.get("need") or 0))
        return lowered if 0 < lowered < target else None

    held = {}
    keys = set()
    for business in businesses:
        if business["status"] == "vacant":
            continue
        for line in business["lines"]:
            keys.add((business["key"], line["slug"]))
            held[(business["key"], line["slug"])] = line
    for s, items in list(depots.items()) + list(route_only.items()):
        if 0 <= s < len(businesses):
            keys |= {(businesses[s]["key"], slug) for slug in items}
    keys |= {k for k, node in walked.get("cap", {}).items()
             if k[0] in index and node["use"] > 0
             and businesses[index[k[0]]]["status"] != "retail"}
    keys |= set(inputs)
    label = ctx.get("label", lambda slug: slug)
    for (key, slug), (amount, _source) in target_at.items():
        if (amount and key in index and (key, slug) not in held
                and businesses[index[key]]["status"] == "retail"):
            keys.add((key, slug))
            held[(key, slug)] = {"slug": slug, "item": label(slug), "units": 0, "rate": 0.0,
                                 "tradeRate": 0.0, "weekSold": 0.0, "price": 0,
                                 "configuredPrice": None}

    facts = collections.defaultdict(dict)
    for key, slug in _in_order(keys):
        business = businesses[index[key]]
        if business["status"] in ("vacant", "office") or (
                business["status"] == "retail" and business.get("closed")):
            continue
        line = held.get((key, slug))
        stock = line["units"] if line else 0
        made_line = outputs.get((key, slug))
        entry = depots.get(index[key], {}).get(slug)
        by_mode = {}
        for mode in SIZING_MODES:
            if business["status"] == "retail":
                if not line:
                    break
                got = shelf(business, line)
                if got is None:
                    break
                p, fields, cad = got
                role = "shelf"
            elif (key, slug) in inputs and not inputs[(key, slug)]["directImport"]:
                p, fields = daily_input(key, inputs[(key, slug)], mode)
                role, cad = "input", "made" if p.get("made") else "daily"
            elif (key, slug) in inputs:
                p, fields, cad = weekly(key, slug, mode, stock)
                role = "input"
            elif made_line and not (entry and entry.get("weekly")):
                p = {"made": True}
                fields = {"use": 0, "need": 0, "have": stock, "setTo": None, "imp": False}
                role, cad = "output", "made"
            else:
                p, fields, cad = weekly(key, slug, mode, stock)
                role = "depot"
            more = idle.get((key, slug), {}).get(mode)
            if more:
                p.update(more)
            st, why, lvl = _supply_status(p)
            fact = {"st": st, "why": why, "lvl": lvl, "role": role, "cad": cad, **fields}
            if st not in SET_WORDS:
                fact["setTo"] = None
            if role == "shelf" and st == "idle" and why == "targetHigh" and cad == "daily":
                lowered = lower_target(business, line, key, slug, fields)
                if lowered is not None:
                    fact["setTo"], fact["lowers"] = lowered, True
            if st != "short":
                fact.pop("catchUp", None)
            fact.update(extra.get((key, slug), {}))
            row = inputs.get((key, slug))
            if (role == "input" and cad != "weekly" and row
                    and row.get("factoryImportSite") is not None and entry):
                ip, ifields, _icad = weekly(key, slug, mode, stock)
                ist, iwhy, ilvl = _supply_status(ip)
                ifields.pop("imp", None)
                if not entry.get("weekly") and entry.get("pausedWeekly"):
                    if st in ("short", "noplan") or (st == "stalled" and why == "notDrawn"):
                        cover = stock / row["perDay"] if row["perDay"] else LASTS_CAP
                        ist, iwhy, ilvl = "paused", "order", "warn" if cover >= 7 else "critical"
                    else:
                        ist, iwhy, ilvl = "paused", "topup", "info"
                    ifields["from"] = row.get("from")
                if ist not in SET_WORDS:
                    ifields["setTo"] = None
                fact["import"] = {"st": ist, "why": iwhy, "lvl": ilvl, "role": "input",
                                  "cad": "weekly", **ifields}
                fact["imp"] = True
            if mode == "dem" and role in ("input", "depot"):
                ramp = sorted(ramp_at.get((key, slug)) or ())
                if ramp:
                    fact["ramp"] = ramp
            if mode == "dem" and (key, slug) in factories.get("_approximate", ()):
                def withhold(f):
                    f.update(st="new", why="demandApproximate", lvl="info",
                             demandApproximate=True, setTo=None, lower=None)
                    for field in ("raise", "catchUp", "lowers"):
                        if field in f:
                            f[field] = None
                withhold(fact)
                if fact.get("import"):
                    withhold(fact["import"])
            by_mode[mode] = fact
        if not by_mode:
            continue
        base = by_mode["cap"]
        dem = _mode_changes(base, by_mode["dem"])
        if dem:
            base["dem"] = dem
        facts[str(index[key])][slug] = base
    return {s: facts[s] for s in _in_order(facts)}


HOUR_WEEKS_THIN = 2
AT_CAP = 0.95
IDLE_RATIO = 2.0
IDLE_RUN = 3
IDLE_STAFF = 2
HYPE_TIGHT = 0.90
PHRASE_SHAPES = 2


def _sp_list(items: list, sep: str):
    if not items:
        return ""
    if len(items) == 1:
        return items[0]
    rest = _sp_list(items[1:], sep)
    if sep == ", ":
        return msg("sp.py.list.comma", "{a}, {b}", a=items[0], b=rest)
    if sep == "; ":
        return msg("sp.py.list.semi", "{a}; {b}", a=items[0], b=rest)
    if sep == " and ":
        return msg("sp.py.list.and", "{a} and {b}", a=items[0], b=rest)
    raise ValueError(f"_sp_list(): no message joins by {sep!r}")


def _sp_weekday(wd: int):
    return (
        msg("sp.py.wd.0", "Sun") if wd == 0 else msg("sp.py.wd.1", "Mon") if wd == 1
        else msg("sp.py.wd.2", "Tue") if wd == 2 else msg("sp.py.wd.3", "Wed") if wd == 3
        else msg("sp.py.wd.4", "Thu") if wd == 4 else msg("sp.py.wd.5", "Fri") if wd == 5
        else msg("sp.py.wd.6", "Sat")
    )


def _sp_hours(start: int, end: int):
    if end - start > 1:
        return msg("sp.py.when.hours", "{a}-{b}", a=start, b=end)
    return msg("sp.py.when.hour", "{h}", h=start)


def _sp_days(first: int, last: int):
    return msg("sp.py.when.days", "{a}-{b}", a=_sp_weekday(first), b=_sp_weekday(last))


def _sp_counters(office: bool):
    return msg("sp.py.workstations", "workstations") if office else msg("sp.py.counters", "counters")


def _sp_station_noun(words: dict):
    if not words["noun"]:
        return None
    return msg("sp.py.noun.station", "{stations}", stations=words["noun"], station_name=words["stationName"])


def _cap_first(text):
    if text[:1].upper() == text[:1]:
        return text
    if isinstance(text, Msg):
        rest = {k: v for k, v in text.p.items() if k != "a"}
        if text.key == "sp.py.list.and":
            return msg("sp.py.list.and", "{a} and {b}", a=_cap_first(text.p["a"]), **rest)
        if text.key == "sp.py.list.comma":
            return msg("sp.py.list.comma", "{a}, {b}", a=_cap_first(text.p["a"]), **rest)
        if text.key == "sp.py.list.semi":
            return msg("sp.py.list.semi", "{a}; {b}", a=_cap_first(text.p["a"]), **rest)
        if text.key == "sp.py.limit.staffing":
            return msg("sp.py.limit.staffing.first", "Staffing")
        if text.key == "sp.py.limit.registers":
            return msg("sp.py.limit.registers.first", "Registers")
        if text.key == "sp.py.workstations":
            return msg("sp.py.workstations.first", "Workstations")
        if text.key == "sp.py.limit.station":
            return msg("sp.py.limit.station.first", "{stations}", stations=_cap_first(text.p["stations"]),
                       station_name=text.p["station_name"])
        if text.key == "sp.py.limit.station.staff":
            return msg("sp.py.limit.station.staff.first", "{station} staffing",
                       station=_cap_first(text.p["station"]), station_name=text.p["station_name"])
    return text[:1].upper() + text[1:]


def _hour_phrase(hours_by_day: dict, sep: str = "; "):
    def runs(hours):
        out, start = [], None
        for h in range(25):
            if h in hours and start is None:
                start = h
            elif h not in hours and start is not None:
                out.append(_sp_hours(start, h))
                start = None
        return out

    shapes = collections.defaultdict(list)
    for wd, hours in hours_by_day.items():
        shapes[tuple(runs(hours))].append(wd)
    parts, spare = [], 0
    ranked = sorted(shapes.items(), key=lambda kv: (-len(kv[1]), -len(kv[0])))
    for shape, days in ranked:
        order = [1, 2, 3, 4, 5, 6, 0]
        picked = sorted(days, key=order.index)
        if len(parts) >= PHRASE_SHAPES:
            spare += sum(len(h) for d, h in hours_by_day.items() if d in picked)
            continue
        if len(picked) == 7:
            label = msg("sp.py.when.everyday", "every day")
        elif len(picked) > 2 and [order.index(d) for d in picked] == list(
            range(order.index(picked[0]), order.index(picked[0]) + len(picked))
        ):
            label = _sp_days(picked[0], picked[-1])
        else:
            label = _sp_list([_sp_weekday(d) for d in picked], ", ")
        parts.append(msg("sp.py.when.part", "{days} {hours}", days=label, hours=_sp_list(list(shape), ", ")))
    phrase = _sp_list(parts, sep)
    if spare:
        return msg("sp.py.when.scattered", {"one": "{when} and {n} scattered hour",
                                            "other": "{when} and {n} scattered hours"}, when=phrase, n=spare)
    return phrase


def _off_hours(covered: set):
    weekdays = (1, 2, 3, 4, 5, 6, 0)
    groups, said = {}, {}
    for day, wd in enumerate(weekdays):
        gaps = [h for h in range(24) if (wd, h) not in covered]
        if not gaps:
            continue
        runs, start, prev = [], gaps[0], gaps[0]
        for h in gaps[1:]:
            if h != prev + 1:
                runs.append(msg("sp.py.when.hours", "{a}-{b}", a=start, b=prev + 1))
                start = h
            prev = h
        runs.append(msg("sp.py.when.hours", "{a}-{b}", a=start, b=prev + 1))
        hours = _sp_list(runs, ", ")
        groups.setdefault(str(hours), []).append(day)
        said.setdefault(str(hours), hours)
    parts = []
    for hours, days in groups.items():
        ranges, start, prev = [], days[0], days[0]
        def day_range(first, last):
            a, b = (weekdays[d] for d in (first, last))
            return _sp_weekday(a) if first == last else _sp_days(a, b)
        for day in days[1:]:
            if day != prev + 1:
                ranges.append(day_range(start, prev))
                start = day
            prev = day
        ranges.append(day_range(start, prev))
        parts.append(msg("sp.py.when.part", "{days} {hours}", days=_sp_list(ranges, ", "), hours=said[hours]))
    return _sp_list(parts, "; ")


def _ceil_ten(value: float) -> int:
    return int(math.ceil(value / SUPPLY_ROUND_TO) * SUPPLY_ROUND_TO)


def _depot_routes(flow: dict, index: dict) -> dict:
    out = collections.defaultdict(dict)
    for (key, slug), (routed_week, covered, draw_week) in sorted(flow.get("routeOnly", {}).items()):
        if key in index:
            out[index[key]][slug] = {"routed": round(routed_week), "covered": covered,
                                     "drawWeek": round(draw_week)}
    return out


def _depot_flow(flow: dict, index: dict) -> dict:
    depots = collections.defaultdict(dict)
    for (depot, slug), supply in flow["imports"].items():
        if depot in index:
            routed_week, covered, draw_week = flow.get("routed", {}).get(
                (depot, slug), (0, False, 0))
            depots[index[depot]][slug] = {
                "weekly": supply["weekly"], "pausedWeekly": supply.get("pausedWeekly", 0),
                "routed": round(routed_week), "covered": covered, "drawWeek": round(draw_week),
                **_import_setting(supply),
            }
    for (depot, slug), contracts in flow.get("configured", {}).items():
        if depot not in index:
            continue
        smart = [c for c in contracts if c["smart"]]
        named = next((c for c in smart if c["active"]), smart[0] if smart else None)
        group = [c for c in contracts if named is not None and c["active"] == named["active"]]
        depots[index[depot]][slug] = {
            "weekly": 0, "pausedWeekly": 0, "zeroOnly": True,
            "smart": named is not None, "target": named["amount"] if named else None,
            "plain": 0, "plainAfter": 0, "plainBefore": 0,
            "levelImporter": named["importer"] if named else None,
            "levelId": named["id"] if named else None,
            "levelName": _level_name(contracts, named["importer"], named["order"]) if named else None,
            "levelAt": group.index(named) if named else None,
            "pass": [{"amount": c["amount"], "smart": c["smart"]} for c in group],
            "arrivedLastWeek": 0, "contracts": contracts,
        }
    return depots


def _recipe_identity(rid: str | None, station: str, recipes: dict, chosen: dict) -> tuple:
    if not rid:
        return None, None
    for slug, basis in ((RECIPE_ITEMS.get(rid), "table"), (chosen.get(rid), "you")):
        rec = recipes.get(slug)
        if rec and rec["workstation"] == station:
            return slug, basis
    return None, None


def _line_hours(posted: list, machines: int, rate: float, dem_makes: float, basis: str) -> dict:
    posted = sorted(posted, key=lambda m: (m["slot"], str(m["id"])))
    least = min(posted, key=lambda m: sum(m["days"]), default=None)
    weekly = sum(least["days"]) if least else 0
    now = weekly // 7
    thin = (min(least["days"]), least["days"].index(min(least["days"]))) if least else None
    dem = 24
    if basis == "sales" and rate and machines:
        dem = min(24, math.ceil(round(dem_makes * (1 + SUPPLY_MARGIN) / (rate * machines), 6)))

    def verdict(need):
        if weekly < need * 7:
            level = "critical" if weekly < need * 7 * STAFF_CRITICAL else "warn"
            return {"status": "short", "why": "hours", "level": level}
        out = {"status": "covered", "why": None, "level": "ok"}
        if now > need:
            out["lower"] = need
        return out

    return {
        "hoursNow": now,
        **({"thinDay": {"day": WEEKDAYS[thin[1]][:3], "hours": thin[0]}}
           if thin is not None and thin[0] < now else {}),
        "needHours": {"cap": 24, "dem": dem},
        "demBasis": basis,
        "running": sum(m["running"] for m in posted),
        **verdict(24),
        "dem": verdict(dem),
        "_posts": [m["id"] for m in posted],
    }


def _line_use(machines: int, rate: float, makes: float, sold: float | None,
              use: float | None) -> dict:
    if sold is None or use is None:
        return {"soldDay": None, "needDay": None, "production": None}
    need = use * (1 + SUPPLY_MARGIN)
    out = {"soldDay": round(round(sold, 6)), "needDay": round(round(need, 6)),
           "production": {"status": "covered", "level": "ok"}}
    each = rate * 24
    if each and _past_capacity(need, makes):
        total = max(machines + 1, math.ceil(round(need / each, 6)))
        out["production"] = {"status": "short", "level": "critical" if _past_capacity(use, makes) else "warn",
                             "more": total - machines, "makesWith": round(total * each)}
    return out


def _past_capacity(figure: float, makes: float) -> bool:
    return round(figure, 6) > round(makes * (1 + LINE_FULL_SLACK), 6)


def _station_name(names: Names, slug: str) -> str:
    text = names.locale.get(f"help_factory_workstation_{slug}_content", "")
    match = re.search(r"\*\*([^*]+)\*\*", text)
    return match.group(1) if match else f"{slug.title()} Workstation"


def _in_log(flow: dict):
    return flow.get("inByDay") or flow["byDay"]


def _held_at(flow: dict, key, slug) -> float:
    return flow["held"].get(key, {}).get(slug, 0)


def _shipped(flow: dict, key, slug) -> float:
    return flow["shipped"](key, slug) or 0.0


def _arrives(flow: dict, key, slug) -> float:
    in_by_day = _in_log(flow)
    seen = in_by_day(key, slug)
    drawn = [d for d, amount in seen.items() if amount > 0]
    if len(drawn) >= SHIPPED_WINDOW * FEED_SETTLED:
        forwarded = flow.get("forwarded") or (lambda *args: 0.0)
        return max(0.0, (flow["received"](key, slug) or 0.0) - forwarded(key, slug))
    if not drawn:
        return 0.0
    last = max(drawn)
    out_by_day = flow.get("outByDay") or (lambda *args: {})
    return max(0.0, seen[last] - out_by_day(key, slug).get(last, 0.0))


def _switched_off(machine: dict) -> bool:
    return bool(machine.get("produceUpTo") and not machine.get("produceUpToValue"))


def _line_limit(set_to: list):
    return max(set_to) if set_to and None not in set_to else None


def _ingredient_resolver(flow: dict, names: Names):
    seen = {slug for lines in flow["held"].values() for slug in lines}
    seen |= {slug for _key, slug in flow["targets"]} | {slug for _key, slug in flow["imports"]}
    by_label = collections.defaultdict(list)
    for slug, label in names.locale.items():
        if slug.startswith("ba:itemname_"):
            by_label[label].append(slug)

    def resolve(ing: dict) -> str:
        if ing["slug"] in seen:
            return ing["slug"]
        return next((alt for alt in by_label.get(ing["item"], []) if alt in seen), ing["slug"])

    return resolve


def _missing_inputs(flow: dict, recipes: dict, resolve, key, slug, keys: bool = False) -> list:
    if flow["received"](key, "") is None:
        return []
    return [
        ing["slug"] if keys else ing["item"]
        for ing in recipes[slug]["ingredients"]
        if not _arrives(flow, key, resolve(ing)) and not _held_at(flow, key, resolve(ing))
    ]


def _import_behind(flow: dict, factories, site, slug):
    seen = set()
    while site in factories and (site, slug) not in flow["imports"] and site not in seen:
        seen.add(site)
        behind = flow["targets"].get((site, slug), (0, None))[1]
        if not behind:
            break
        site = behind
    return site


def _unnamed_hours(machines_posted: list) -> dict:
    got = _line_hours(machines_posted, 1, 1, 0, "none")
    return {"hoursNow": got["hoursNow"], "_posts": got["_posts"]}


def _rounded_together(exacts: list) -> list | None:
    floors = [math.floor(round(exact, 6)) for exact in exacts]
    extra = round(sum(exacts)) - sum(floors)
    left = [exact - floor for exact, floor in zip(exacts, floors)]
    ranked = sorted(range(len(exacts)), key=lambda i: -left[i])
    if 0 < extra < len(exacts) and abs(left[ranked[extra - 1]] - left[ranked[extra]]) < 1e-4:
        return None
    out = list(floors)
    for i in ranked[:max(extra, 0)]:
        out[i] += 1
    return out


def _factories(
    save: Save,
    names: Names,
    businesses: list,
    recipes: dict,
    flow: dict,
    history: "History | None",
    character: str,
) -> dict:
    index = flow["index"]
    empty = {"sites": [], "machines": 0, "unnamed": 0}
    machines = collections.defaultdict(collections.Counter)
    slots = collections.defaultdict(lambda: collections.defaultdict(list))
    roster = collections.defaultdict(lambda: collections.defaultdict(list))
    limits = collections.defaultdict(lambda: collections.defaultdict(list))
    posted = collections.defaultdict(lambda: collections.defaultdict(list))
    switched_off = collections.defaultdict(list)
    for building in save.items(save.root["BuildingRegistrations"]):
        if not building.get("RentedByPlayer"):
            continue
        key = site_key(_address_of(building, strict=True))
        if key not in index:
            continue
        posts = {}
        for item in _item_instances(save, building["itemInstances"]):
            if not item.get("workstationType"):
                continue
            if _switched_off(item):
                switched_off[key].append({"id": item.get("id"), "slot": (item.get("priority") or 0) + 1,
                                          "rid": item.get("selectedRecipeId"), "station": item["workstationType"]})
                machines.setdefault(key, collections.Counter())
                continue
            station = item["workstationType"].replace(WS_PREFIX, "").removesuffix("workstation")
            line = (station, item.get("selectedRecipeId"))
            slot = (item.get("priority") or 0) + 1
            machines[key][line] += 1
            slots[key][line].append(slot)
            limits[key][line].append(item.get("produceUpToValue") if item.get("produceUpTo") else None)
            posts[item.get("id")] = (line, slot)
        covered = collections.defaultdict(set)
        for scheduled in save.items(building.get("scheduleDays")):
            wd = scheduled["day"] % 7
            for shift in save.items(scheduled.get("workShifts")):
                post = shift.get("itemInstanceId")
                if post not in posts or shift.get("type") != STATION_SHIFT:
                    continue
                for hour in range(max(0, shift["startingHour"]), min(24, shift["endingHour"])):
                    covered[post].add((wd, hour))
        for post, (line, slot) in posts.items():
            roster[key][line].append(
                {"slot": slot, "hours": len(covered[post]), "off": _off_hours(covered[post])}
            )
            posted[key][line].append({
                "slot": slot, "id": post,
                "days": [sum(1 for w, _h in covered[post] if w == wd) for wd in range(7)],
                "running": line[1] is not None and bool(covered[post]),
            })
    if not machines or not recipes:
        if flow.get("walk"):
            flow.update(flow["walk"]({}, {}, {(key, item) for key in machines
                                              for item, units in flow["held"].get(key, {}).items()
                                              if units > 0}))
        return {
            **empty,
            "character": character,
            "aliases": {},
            "depots": _depot_flow(flow, index),
            "depotRoutes": _depot_routes(flow, index),
        }

    by_station = collections.defaultdict(list)
    for slug, rec in recipes.items():
        by_station[rec["workstation"]].append(slug)

    in_by_day = _in_log(flow)
    hours_today = save.root.get("Hour", 24) + (save.root.get("Minute") or 0) / 60
    resolve = _ingredient_resolver(flow, names)

    chosen = history.named(character) if history else {}

    specs = collections.defaultdict(list)
    capacity_at = collections.defaultdict(collections.Counter)
    for key, counter in machines.items():
        for (station, rid), n in counter.items():
            named = _recipe_identity(rid, station, recipes, chosen)[0]
            if named:
                specs[key].append((named, n))
                capacity_at[key][named] += n * recipes[named]["out"] * 24
    unread_pairs = {(key, item) for key, counter in machines.items()
                    if any(rid and not _recipe_identity(rid, station, recipes, chosen)[0]
                           for station, rid in counter)
                    for item, units in flow["held"].get(key, {}).items() if units > 0}
    feeds = collections.defaultdict(set)
    for key, named_lines in specs.items():
        for slug, _n in named_lines:
            for ing in recipes[slug]["ingredients"]:
                feeds[resolve(ing)].add(slug)

    def fed_by(item):
        seen, stack = set(), list(feeds.get(item, ()))
        while stack:
            here = stack.pop()
            if here not in seen:
                seen.add(here)
                stack.extend(feeds.get(here, ()))
        return seen

    looped = {item for item in feeds if item in fed_by(item)}
    if flow.get("demandMade"):
        flow["demandMade"](lambda site, item: capacity_at[site][item] > 0 or (site, item) in unread_pairs,
                           lambda site, item: capacity_at[site][item], looped)
    dem_made = {}

    def dem_output(key, slug, selling=False):
        cap = capacity_at[key][slug]
        idle = 0.0 if selling else cap
        if (key, slug, selling) in dem_made:
            got = dem_made[(key, slug, selling)]
            return idle if got is None else got
        dem_made[(key, slug, selling)] = None
        wanted = (demand(key, slug, eats=dem_eats, shelves="sales" if selling else "dem")[0]
                  * lines_share(key, slug)) if demand else 0.0
        dem_made[(key, slug, selling)] = min(cap, wanted) if wanted > 0 else idle
        return dem_made[(key, slug, selling)]

    def lines_share(key, slug):
        got = made_share(key, slug, dem_eats) if made_share else None
        return 1.0 if got is None else got

    def dem_eats(site, item, selling=False):
        total = 0.0
        for slug, n in specs.get(site, ()):
            per = sum(ing["per"] for ing in recipes[slug]["ingredients"] if resolve(ing) == item)
            if per and capacity_at[site][slug]:
                total += n * per * 24 * dem_output(site, slug, selling) / capacity_at[site][slug]
        return total

    def off_item(machine):
        station = machine["station"].replace(WS_PREFIX, "").removesuffix("workstation")
        slug = _recipe_identity(machine["rid"], station, recipes, chosen)[0]
        return recipes[slug]["item"] if slug else _station_name(names, station)

    made_by = collections.defaultdict(set)
    sites, depot_need = [], collections.defaultdict(float)
    ramp_at = collections.defaultdict(set)
    demand = flow.get("demand")
    made_share = flow.get("madeShare")
    merges = flow.get("merges")
    chain_group = flow.get("group")
    chained_sold = []

    def named_by(site):
        name = (businesses[index[site]].get("name") or "") if site in index else ""
        return name.casefold(), name, site

    dem_out = collections.defaultdict(float)
    for key, counter in machines.items():
        lines, unnamed, needs = [], [], {}
        capacity = collections.Counter()
        for (station, rid), n in counter.items():
            named = _recipe_identity(rid, station, recipes, chosen)[0]
            if named:
                capacity[named] += n * recipes[named]["out"] * 24
        for (station, rid), n in sorted(counter.items(), key=lambda kv: -kv[1]):
            slug, basis = _recipe_identity(rid, station, recipes, chosen)
            staffing = {
                "hoursWeek": sum(m["hours"] for m in roster[key][(station, rid)]),
                "fullWeek": n * STAFF_HOURS,
                "gaps": [
                    m for m in sorted(roster[key][(station, rid)], key=lambda m: m["hours"])
                    if m["hours"] < STAFF_HOURS
                ],
            }
            if not slug:
                unnamed.append(
                    {
                        "rid": rid,
                        "workstation": _station_name(names, station),
                        "workstationKey": f"ba:factoryworkstationtype_{station}",
                        "slots": sorted(slots[key][(station, rid)]),
                        "machines": n,
                        "idle": rid is None,
                        "limit": _line_limit(limits[key][(station, rid)]),
                        "candidates": [
                            {"slug": c, "item": recipes[c]["item"]}
                            for c in by_station.get(station, [])
                        ] if rid else [],
                        **staffing,
                        **(_unnamed_hours(posted[key][(station, rid)]) if rid else {}),
                    }
                )
                continue
            rec = recipes[slug]
            makes = n * rec["out"] * 24
            share = staffing["hoursWeek"] / staffing["fullWeek"] if staffing["fullWeek"] else 0.0
            ships = _shipped(flow, key, slug)
            stock = _held_at(flow, key, slug)
            to_city = sum(a or 0 for d, i, a in flow["edges"].get(key, []) if i == slug and d in index)
            to_pier = sum(a or 0 for d, i, a in flow["edges"].get(key, []) if i == slug and d not in index)
            stopped = _missing_inputs(flow, recipes, resolve, key, slug)
            dem_makes, ramp, dem_basis, sold, use = makes, (), "none", None, None
            if demand:
                here = lines_share(key, slug)
                wanted, ramp = demand(key, slug, eats=dem_eats)
                wanted *= here
                split = here * makes / capacity[slug] if capacity[slug] else 0.0
                sold = demand(key, slug, eats=dem_eats, shelves="measured")[0] * split
                use = demand(key, slug, eats=dem_eats, shelves="sales")[0] * split
                group = chain_group(key, slug, dem_eats) if chain_group else None
                if wanted > 0 and capacity[slug]:
                    dem_makes = min(makes, wanted * makes / capacity[slug])
                    dem_basis = "sales"
            else:
                group = None
            chain = chain_key = None
            for at, via, brings in (merges(key, slug, dem_eats) if merges and demand else ()):
                drawn = demand(at, slug, eats=dem_eats, shelves="sales")[0]
                link = {"at": index[at],
                        "from": [index[v] for v in sorted((v for v in via if v in index), key=named_by)],
                        "makes": round(round(brings, 6)), "need": round(round(drawn * (1 + SUPPLY_MARGIN), 6))}
                if chain is None or (chain["makes"] - chain["need"], named_by(chain_key)) > (
                        link["makes"] - link["need"], named_by(at)):
                    chain, chain_key = link, at
            dem_out[(key, slug)] += min(makes, dem_makes * (1 + SUPPLY_MARGIN))
            limit = _line_limit(limits[key][(station, rid)])
            make_back = min(ships, makes / 24 * hours_today, (limit or 0) * LIMIT_SLACK)
            limit_held = limit is not None and stock > 0 and stock >= limit - make_back
            lines.append(
                {
                    "rid": rid,
                    "item": rec["item"],
                    "slug": slug,
                    "missing": stopped,
                    "missingSlugs": _missing_inputs(flow, recipes, resolve, key, slug, keys=True),
                    "workstation": _station_name(names, station),
                    "workstationKey": f"ba:factoryworkstationtype_{station}",
                    "slots": sorted(slots[key][(station, rid)]),
                    "machines": n,
                    "rate": rec["out"],
                    "makes": round(makes),
                    "ships": round(ships),
                    "stock": stock,
                    "toCity": to_city,
                    "toPier": to_pier,
                    "basis": basis,
                    "piling": stock > makes * PILE_DAYS and ships < makes * share * 0.8,
                    "limit": limit,
                    "limitHeld": limit_held,
                    "atRoster": round(makes * share),
                    **staffing,
                    **_line_hours(posted[key][(station, rid)], n, rec["out"], dem_makes, dem_basis),
                    **_line_use(n, rec["out"], makes, sold, use),
                    **({"chain": chain} if chain else {}),
                }
            )
            if group:
                chained_sold.append((lines[-1], group, sold))
            made_by[slug].add(key)
            for ing in rec["ingredients"]:
                item = resolve(ing)
                row = needs.setdefault(
                    item,
                    {"item": ing["item"], "slug": item, "perDay": 0.0, "lines": [], "lineSlugs": [],
                     "staffedDay": 0.0,
                     "demDay": 0.0, "ramp": set(), "_shipDraw": 0.0, "_allLimit": True},
                )
                row["perDay"] += n * ing["per"] * 24
                row["_shipDraw"] += n * ing["per"] * 24 * (min(makes, ships) / makes if makes else 0.0)
                row["_allLimit"] = row["_allLimit"] and limit is not None
                row["staffedDay"] += n * ing["per"] * 24 * share
                row["demDay"] += n * ing["per"] * 24 * (dem_makes / makes if makes else 1.0)
                row["ramp"] |= set(ramp)
                if slug not in row["lineSlugs"]:
                    row["lineSlugs"].append(slug)
                    row["lines"].append(rec["item"])
        rest_of_day = max(0.0, 24 - hours_today) / 24
        on_hand = {slug: _held_at(flow, key, slug) >= row["perDay"] * rest_of_day for slug, row in needs.items()}
        for line in lines:
            if line["limitHeld"] or line["limit"] is None or line["missing"]:
                continue
            eats = [resolve(ing) for ing in recipes[line["slug"]]["ingredients"]]
            if (eats and all(on_hand.get(item) for item in eats) and line["stock"] > 0
                    and line["ships"] < line["atRoster"] * LINE_STARVED):
                line["limitHeld"] = True
        stopped_lines = {line["item"]: line["missing"] for line in lines if line["missing"]}
        stopped_pairs = {line["item"]: list(zip(line["missing"], line.get("missingSlugs") or []))
                         for line in lines if line["missing"]}
        held_lines = collections.defaultdict(lambda: True)
        for line in lines:
            held_lines[line["item"]] = held_lines[line["item"]] and line["limitHeld"]
        free_draw = collections.defaultdict(float)
        for line in lines:
            if line["limitHeld"]:
                continue
            for ing in recipes[line["slug"]]["ingredients"]:
                free_draw[resolve(ing)] += line["machines"] * ing["per"] * 24
        for slug, row in needs.items():
            target, source = flow["targets"].get((key, slug), (0, None))
            own_import = flow["imports"].get((key, slug))
            direct_weekly = own_import["weekly"] if own_import else 0
            mixed = bool(own_import and target and source)
            share = direct_weekly
            direct_need = min(share, row["perDay"] * 7) if mixed else row["perDay"] * 7 if own_import else 0
            warehouse_need = max(row["perDay"] * 7 - direct_need, 0) if source and (mixed or not own_import) else 0
            direct = bool(own_import and not warehouse_need and not (mixed and not direct_weekly))
            import_source = key if direct else _import_behind(flow, machines, source, slug) if source else None
            waiting = (
                sorted({pair for line in row["lines"] for pair in stopped_pairs[line] if pair[0] != row["item"]},
                       key=lambda pair: (pair[0], str(pair[1])))
                if all(line in stopped_lines for line in row["lines"])
                else []
            )
            row["waitingOn"] = [name for name, _slug in waiting]
            row["waitingOnSlugs"] = [slug for _name, slug in waiting]
            ship_draw, all_limit = row.pop("_shipDraw"), row.pop("_allLimit")
            row["limited"] = bool(
                row["lines"] and _held_at(flow, key, slug) > 0 and (
                    all(held_lines[line] for line in row["lines"])
                    or (all_limit and ship_draw > 0 and _arrives(flow, key, slug) >= ship_draw * 0.85
                        and _held_at(flow, key, slug) >= free_draw[slug] * rest_of_day))
            )
            row["target"] = target
            row["source"] = import_source
            row["from"] = index.get(source) if source and not direct else None
            row["directImport"] = direct
            row["factoryImportSite"] = index[key] if own_import else None
            row["directWeekly"] = direct_weekly if own_import else None
            row["directNeed"] = direct_need
            row["warehouseNeed"] = warehouse_need
            row["dailyNeed"] = row["perDay"]
            row["importSite"] = index.get(import_source)
            row["known"] = not own_import and flow["received"](key, slug) is not None
            row["arrives"] = round(_arrives(flow, key, slug))
            row["stock"] = _held_at(flow, key, slug)
            row["depotStock"] = _held_at(flow, source, slug) if source and not direct else 0
            row["stalled"] = bool(row["known"] and not row["arrives"] and row["depotStock"] > 0)
            if own_import:
                depot_need[(key, slug)] += direct_need
            if source:
                depot_need[(import_source, slug)] += warehouse_need
            ramp = row.pop("ramp")
            if ramp:
                ramp_at[(key, slug)] |= ramp
                if source:
                    ramp_at[(import_source, slug)] |= ramp
            row["demDay"] = round(row["demDay"])
            fed = [d for d, amount in in_by_day(key, slug).items() if amount > 0]
            first, _once = flow.get("firstFill", lambda *_: (None, 0.0))(key, slug)
            row["firstFill"] = bool(
                fed and flow.get("day") is not None and first is not None
                and first == min(fed) and first >= flow["day"] - MIN_TRADE_DAYS)
        into = {
            slug: [amount, index.get(source)]
            for (dest, slug), (amount, source) in flow["targets"].items()
            if dest == key
        }
        watched = set(into) | set(flow["held"].get(key, {}))
        sites.append(
            {
                "s": index[key],
                "machines": sum(counter.values()) + len(switched_off[key]),
                "running": sum(m["running"] for line in posted[key].values() for m in line),
                "lines": lines,
                "unnamed": unnamed,
                "needs": list(needs.values()),
                "targets": into,
                "known": flow["received"](key, "") is not None,
                "arrivals": {slug: round(_arrives(flow, key, slug)) for slug in _in_order(watched)},
                "_offPosts": [{"id": m["id"], "item": off_item(m), "slot": m["slot"]}
                              for m in sorted(switched_off[key], key=lambda m: m["slot"])],
            }
        )

    by_chain = collections.defaultdict(list)
    for entry, group, exact in chained_sold:
        by_chain[(entry["slug"], group)].append((entry, exact))
    for members in by_chain.values():
        whole = _rounded_together([exact for _entry, exact in members]) if len(members) > 1 else None
        for (entry, _exact), n in zip(members, whole or ()):
            entry["soldDay"] = n

    if flow.get("walk"):
        makes_at, eats_at = {mode: collections.defaultdict(float) for mode in SIZING_MODES}, {
            mode: {} for mode in SIZING_MODES}
        for site in sites:
            key = businesses[site["s"]]["key"]
            for line in site["lines"]:
                makes_at["cap"][(key, line["slug"])] += line["makes"]
            for row in site["needs"]:
                cap_day, dem_day = row["perDay"], row["demDay"]
                eats_at["cap"][(key, row["slug"])] = (cap_day, cap_day)
                eats_at["dem"][(key, row["slug"])] = (
                    dem_day, min(dem_day * (1 + SUPPLY_MARGIN), cap_day))
        for line, per_day in dem_out.items():
            makes_at["dem"][line] += per_day
        flow.update(flow["walk"]({mode: dict(by) for mode, by in makes_at.items()}, eats_at, unread_pairs))

    for site in sites:
        for row in site["needs"]:
            per_day, source = row["perDay"], row.pop("source")
            if row["directImport"]:
                source = businesses[site["s"]]["key"]
            supply = flow["imports"].get((source, row["slug"])) if source else None
            weekly_need = depot_need.get((source, row["slug"]), 0.0)
            staffed = row.pop("staffedDay", per_day)
            row["staffedShare"] = round(staffed / per_day, 2) if per_day else 1.0
            row["perDay"] = round(per_day)
            row["perWeek"] = round(per_day * 7)
            row["depotNeed"] = round(weekly_need)
            row["importWeekly"] = supply["weekly"] if supply else None
            row["importSmart"] = bool(supply and supply.get("smart"))
            row["importTarget"] = supply.get("target") if row["importSmart"] else None
            row["importPlainAfter"] = supply.get("plainAfter", 0) if row["importSmart"] else 0
            row["importPlainBefore"] = supply.get("plainBefore", 0) if row["importSmart"] else 0
            row["importLevelImporter"] = supply.get("levelImporter") if row["importSmart"] else None
            row["importLevelName"] = (
                supply.get("levelName", supply.get("levelImporter")) if row["importSmart"] else None)
            routes = flow.get("routed", {}) if supply else flow.get("routeOnly", {})
            routed_week, covered, draw_week = routes.get((source, row["slug"]), (0, False, 0))
            routed_week, draw_week = round(routed_week), round(draw_week)
            if routed_week:
                weekly_need = round(weekly_need)
            covered = covered and weekly_need <= draw_week * (1 + FIT_TIGHT)
            row["importRouted"] = routed_week
            row["importCovered"] = covered
            row["importDrawWeek"] = draw_week
            to_factories = max(0, routed_week - max(0, draw_week - weekly_need))
            row["importRoutedFactories"] = round(to_factories)
            weekly_need = 0 if covered else max(weekly_need - to_factories, 0)
            row["importNeed"] = round(weekly_need)
            row["importPaused"] = bool(supply and not supply["weekly"] and supply.get("pausedWeekly")
                                       and not covered)
            row["importFit"] = (
                "short" if weekly_need and not supply["weekly"] else _fit(weekly_need, supply["weekly"])
            ) if supply else None
            row["madeAt"] = sorted(index[k] for k in made_by.get(row["slug"], ()) if k in index)
            row["raiseTarget"] = row["raiseImport"] = None
            if row["importPaused"]:
                status, level = "paused", "critical"
            elif row["directImport"]:
                if row["importFit"] in ("short", "tight"):
                    status, level = "import", "critical" if row["importFit"] == "short" else "warn"
                    if row["importFit"] == "short":
                        row["raiseImport"] = _raise_import(supply, weekly_need)
                else:
                    status, level = "ok", "ok"
            elif not row["target"]:
                status, level = "unplanned", "critical"
            elif row["target"] < row["dailyNeed"] * (1 - FEED_SLACK):
                status, level = "target", "critical"
                row["raiseTarget"] = _ceil_ten(row["dailyNeed"])
            elif row["known"] and row["arrives"] < per_day * LINE_STARVED:
                if row["waitingOn"]:
                    status, level = "waiting", "info"
                elif row["arrives"] >= staffed * 0.85:
                    status, level = "staffing", "warn"
                elif row["depotStock"] < per_day:
                    status, level = "dry", "critical"
                elif row["limited"]:
                    status, level = "limit", "ok"
                else:
                    status, level = "idle", "warn"
            elif supply and row["importFit"] == "short":
                status, level = "import", "critical"
                row["raiseImport"] = _raise_import(supply, weekly_need)
            elif supply and row["importFit"] == "tight":
                status, level = "import", "warn"
            elif not supply and row["madeAt"]:
                status, level = "made", "ok"
            elif not supply and row["depotStock"] < weekly_need:
                status, level = "noimport", "warn"
            else:
                status, level = "ok", "ok"
            row["status"], row["level"] = status, level
        site["needs"].sort(
            key=lambda r: ({"critical": 0, "warn": 1, "info": 2, "ok": 3}[r["level"]], -r["perDay"])
        )
    sites.sort(key=lambda s: -s["machines"])
    depots = _depot_flow(flow, index)
    unsettled = {item for item, _flag in flow.get("unsettled", ())}
    approximate = set()
    if unsettled:
        incoming = collections.defaultdict(list)
        for source, legs in flow["edges"].items():
            for dest, item, amount in legs:
                if (amount or 0) > 0 and source != dest:
                    incoming[(dest, item)].append((source, item))
        lines_at = collections.defaultdict(list)
        for site in sites:
            key = businesses[site["s"]]["key"]
            for line in site["lines"]:
                lines_at[(key, line["slug"])].append(line)
        stack = [pair for pair in lines_at if pair[1] in unsettled]
        while stack:
            pair = stack.pop()
            if pair in approximate:
                continue
            approximate.add(pair)
            stack.extend(incoming.get(pair, ()))
            for line in lines_at.get(pair, ()):
                line["demandApproximate"] = True
                line["production"] = None
                line["dem"] = {"status": None, "why": None, "level": "info"}
                stack.extend((pair[0], resolve(ing)) for ing in recipes[line["slug"]]["ingredients"]
                             if ing["per"] > 0)
        for site in sites:
            key = businesses[site["s"]]["key"]
            for row in site["needs"]:
                if (key, row["slug"]) in approximate:
                    row["demandApproximate"] = True
    return {
        "sites": sites,
        "machines": sum(s["machines"] for s in sites),
        "unnamed": sum(u["machines"] for s in sites for u in s["unnamed"]),
        "character": character,
        "aliases": {
            ing["slug"]: resolve(ing)
            for rec in recipes.values()
            for ing in rec["ingredients"]
            if resolve(ing) != ing["slug"]
        },
        "depots": depots,
        "depotRoutes": _depot_routes(flow, index),
        "_ramp": ramp_at,
        "_approximate": approximate,
    }


def _serves(status: str | None, skill, needed: str | None = None) -> bool:
    held = [skill] if skill is None or isinstance(skill, str) else list(skill)
    if status == "office":
        top = held[0] if held else None
        return bool(top) and top != CLEANING_SKILL
    return needed is not None and needed in held


def _service_wages(staff: list, status_of: dict) -> dict:
    wages = collections.defaultdict(lambda: collections.defaultdict(float))
    unknown = set()
    for person in staff:
        if not person["addr"]:
            continue
        key = site_key(person["addr"])
        skill = person["skill"]
        if status_of.get(key) == "office":
            if not skill or skill == CLEANING_SKILL:
                continue
            skill = None
        if person.get("wageUnavailable"):
            unknown.add((key, skill))
            continue
        wages[key][skill] = max(wages[key].get(skill, 0.0), person["wage"])
    return {key: {skill: wage for skill, wage in values.items() if (key, skill) not in unknown}
            for key, values in wages.items()}


def _cinema_capacity(save: Save, building: dict, names: Names | None) -> dict | None:
    if building.get("businessTypeName") != "ba:businesstype_cinema":
        return None
    row = load_buildings(save).get(_address_of(building, strict=True), {})
    if row.get("t") != "cinema":
        return None
    ceiling = _size_cap(row, _door_caps(names) if names else FALLBACK_CAPS)
    current = building.get("customerCapacity") or 0
    if not ceiling or not 0 < current < ceiling:
        return None
    items = list(_item_instances(save, building.get("itemInstances")))
    counts = collections.Counter(item.get("itemName") for item in items)
    rules = load_store_rules()
    furniture = rules.get("furniture") or {}
    groups = (("kiosk", "ba:itemname_ticketkiosk"), ("screen", "ba:itemname_screencinema"),
              ("projection", "ba:itemname_boothprojection"),
              ("concessions", "ba:itemname_concessionsstandregister"))
    requirements = (rules.get("types", {}).get("ba:businesstype_cinema") or {}).get("rq", ())
    required = {slug for req in requirements
                for slug in req.get("i", ()) if furniture.get(slug, {}).get("c")}
    if required != {slug for _, slug in groups}:
        return None
    by_id = {item.get("id"): item for item in items if item.get("id") is not None}
    for item in items:
        if item.get("itemName") not in required:
            continue
        facts = furniture[item["itemName"]]
        parent = by_id.get(item.get("parentId"), {})
        if any(parent.get("itemName") not in group for group in facts.get("m", ())):
            return None
    available = set(save.items(building.get("cachedAvailableProducts")))
    displays = collections.Counter()
    for item in items:
        facts = furniture.get(item.get("itemName"), {})
        if item.get("itemName") in required or "shelf" not in facts.get("x", ()):
            continue
        cargo = save.items(item.get("cargoInstances"))
        product = cargo[0].get("itemName") if len(cargo) == 1 else None
        if product in available and facts.get("c"):
            displays[product] += facts["c"]
    if any(cap <= current for cap in displays.values()):
        return None
    capacities = [(key, counts[slug] * (furniture.get(slug, {}).get("c") or 0))
                  for key, slug in groups]
    if not all(cap for _, cap in capacities) or min(cap for _, cap in capacities) != current:
        return None
    return {"building": ceiling, "limits": [key for key, cap in capacities if cap == current]}


def _hourly(
    save: Save,
    buildings: list,
    businesses: list,
    stations: dict,
    computers: set,
    crew: dict,
    names: Names | None = None,
) -> list:
    by_key = {b["key"]: b for b in businesses}
    role_of = _station_roles(stations, names)
    out = []
    for b in buildings:
        key = site_key(_address_of(b, strict=True))
        business = by_key.get(key)
        if not business or business["status"] not in ("retail", "office"):
            continue
        office = business["status"] == "office"
        posts = (
            {slug: (None, OFFICE_POST_RATE) for slug in computers} if office else stations
        )

        seen = [[[] for _ in range(24)] for _ in range(7)]
        for entry in save.items(b["orderHistory"]):
            wd = entry["dayNumber"] % 7
            for report in save.items(entry.get("hourReports")):
                hour = report.get("hour")
                if hour is not None and 0 <= hour < 24:
                    seen[wd][hour].append(report.get("customers", 0))
        weeks = [max((len(h) for h in row), default=0) for row in seen]
        customers = [
            [round(sum(h) / len(h), 1) if h else None for h in row] for row in seen
        ]

        furniture = load_store_rules().get("furniture") or {}
        kind = (business.get("typeSlug") or "").removeprefix("ba:businesstype_")
        accepts = None if office else ASSIGN_SKILLS.get(business.get("typeSlug"))
        venue_roles = {} if office else _requirement_roles(business.get("typeSlug"), posts)
        stray = collections.Counter()
        here, labels, slugs, keys = {}, {}, {}, {}
        for item in _item_instances(save, b["itemInstances"]):
            if item.get("itemName") in posts and works_in(furniture.get(item["itemName"]) or {}, kind):
                if accepts is not None and posts[item["itemName"]][0] not in accepts:
                    stray[item["itemName"]] += 1
                    continue
                if venue_roles and item["itemName"] not in venue_roles:
                    continue
                here[item.get("id")] = posts[item["itemName"]]
                slugs[item.get("id")] = item["itemName"]
                labels[item.get("id")] = (
                    names.label(item["itemName"]) if names else item["itemName"]
                )
                keys[item.get("id")] = (
                    None if office else venue_roles.get(item["itemName"])
                    or role_of.get(item["itemName"], here[item.get("id")][0])
                )
        by_role = collections.defaultdict(dict)
        skill_of = {}
        for post, (skill, rate) in here.items():
            by_role[keys[post]][post] = rate
            skill_of[keys[post]] = skill
        roles = []
        for role_key in _in_order(by_role):
            skill = skill_of[role_key]
            rates = {}
            for post, rate in by_role[role_key].items():
                label = labels[post]
                rates[label] = max(rates.get(label, 0), rate)
            biggest = max(_in_order(rates), key=rates.get)
            role = {
                "key": role_key,
                "skill": skill,
                "label": names.label(skill) if skill and names else skill,
                "station": biggest,
                "stationKey": min(slugs[p] for p in by_role[role_key] if labels[p] == biggest),
                "counters": sum(by_role[role_key].values()),
                "stationCount": len(by_role[role_key]),
                "staffed": [[0] * 24 for _ in range(7)],
                "onShift": [[0] * 24 for _ in range(7)],
                "posts": [[0] * 24 for _ in range(7)],
            }
            role["noun"] = _role_words(role, office)["noun"]
            role["one"] = _lower_first(role["station"])
            role["many"] = _plural(role["one"])
            roles.append(role)
        for role in roles:
            if sum(1 for other in roles if other["skill"] == role["skill"]) > 1:
                role["shared"] = True
                role["noun"] = _role_words(role, office)["noun"]

        open_hours = _open_hours(save, b)
        staffed = [[0] * 24 for _ in range(7)]
        on_shift = [[0] * 24 for _ in range(7)]
        if by_role:
            for scheduled in save.items(b.get("scheduleDays")):
                wd = scheduled["day"] % 7
                manned = {k: [set() for _ in range(24)] for k in by_role}
                on = {k: [0] * 24 for k in by_role}
                for shift in save.items(scheduled.get("workShifts")):
                    if shift.get("type") != STATION_SHIFT:
                        continue
                    post = shift.get("itemInstanceId")
                    if post not in here:
                        continue
                    needed = here[post][0]
                    if not _serves(
                        business["status"], crew.get(shift.get("employeeId")), needed
                    ):
                        continue
                    for hour in range(
                        max(0, shift["startingHour"]), min(24, shift["endingHour"])
                    ):
                        manned[keys[post]][hour].add(post)
                        on[keys[post]][hour] += 1
                for role in roles:
                    role_key = role["key"]
                    posts_here = by_role[role_key]
                    for hour in range(24):
                        role["staffed"][wd][hour] = sum(
                            rate
                            for post, rate in posts_here.items()
                            if post in manned[role_key][hour]
                        )
                        role["onShift"][wd][hour] = on[role_key][hour]
                        role["posts"][wd][hour] = len(
                            manned[role_key][hour] & set(posts_here)
                        )
                for hour in range(24):
                    staffed[wd][hour] = min(role["staffed"][wd][hour] for role in roles)
                    on_shift[wd][hour] = min(role["onShift"][wd][hour] for role in roles)

        door = b.get("customerCapacity", 0) or 0
        effective = [
            [min(staffed[wd][h], door) if door else staffed[wd][h] for h in range(24)]
            for wd in range(7)
        ]
        entry = {
            "key": key,
            "name": business["name"],
            "office": office,
            "reported": any(weeks),
            "postRate": OFFICE_POST_RATE if office else None,
            "customers": customers,
            "weeks": weeks,
            "thin": [w < HOUR_WEEKS_THIN for w in weeks],
            "staffed": staffed,
            "onShift": on_shift,
            "effective": effective,
            "door": door,
            "cap": door,
            "counters": min((role["counters"] for role in roles), default=0),
            "stationCount": len(here),
            "roles": roles,
            "stations": sorted(
                (
                    {
                        "id": post,
                        "slug": slugs[post],
                        "name": labels[post],
                        "skill": skill,
                        "rate": rate,
                        **({"role": keys[post]} if keys[post] != skill else {}),
                    }
                    for post, (skill, rate) in here.items()
                ),
                key=lambda s: (s["skill"] or "", -s["rate"], s["name"], str(s["id"])),
            ),
            "open": open_hours,
            "basket": business["basket"],
            "peak": max(
                (c for row in customers for c in row if c is not None), default=0
            ),
        }
        cinema_capacity = _cinema_capacity(save, b, names)
        if cinema_capacity:
            entry["cinemaCapacity"] = cinema_capacity
        entry["capHours"] = len(_capped_cells(entry))
        if stray:
            entry["unstaffable"] = _unstaffable_rows(
                stray, {slug: posts[slug][0] for slug in stray}, names)
        out.append(entry)
    return out


def _unstaffable_rows(counts: collections.Counter, skills: dict, names: Names | None) -> list:
    label = lambda key: names.label(key) if key and names else key  # noqa: E731
    return sorted(
        ({"slug": slug, "station": label(slug), "skill": skills[slug],
          "role": label(skills[slug]), "n": n} for slug, n in counts.items()),
        key=lambda r: (str(r["station"]), r["slug"]),
    )


def _capped_cells(grid: dict) -> set:
    return {
        (wd, hour)
        for wd in range(7)
        if not grid["thin"][wd]
        for hour in range(24)
        if grid["customers"][wd][hour] is not None
        and grid["effective"][wd][hour]
        and grid["customers"][wd][hour] >= grid["effective"][wd][hour] * AT_CAP
    }


CAPPED_INITIAL_BUILD = 2847


def _initial_customers(
    build_at_start: int | None,
    size_cap,
    type_slug: str,
    sqm: float,
    products=(),
) -> float:
    if (build_at_start or 0) >= CAPPED_INITIAL_BUILD:
        return size_cap if isinstance(size_cap, (int, float)) and size_cap > 0 else 0
    curves = load_demand_curves()
    curve = curves["types"].get(type_slug)
    if not curve:
        return 0
    ratios = curves["items"]
    primary = set(curve.get("p") or ())
    return max(
        (
            ratios.get(name, 0.0)
            for name in products
            if isinstance(name, str) and name in primary
        ),
        default=0.0,
    ) * (sqm or 0)


def _arrival_ceiling(
    type_slug: str,
    initial: float,
    promotion: float,
    base_promotion: float,
    door: int,
) -> list | None:
    curve = load_demand_curves()["types"].get(type_slug)
    if not curve or not initial or initial <= 0:
        return None
    promo = base_promotion + 0.75 * (promotion or 0) / 100
    day, hour = curve["d"], curve["h"]
    out = []
    for wd in range(7):
        row = []
        for h in range(24):
            reach = initial * promo * day[wd] * hour[h]
            row.append(math.ceil(min(reach, door) if door else reach))
        out.append(row)
    return out


def _fill_stations(demand: float, rates: list) -> int:
    if demand <= 0:
        return 0
    served, count = 0.0, 0
    for rate in sorted(rates, reverse=True):
        if served >= demand:
            break
        served += rate
        count += 1
    return count


def _role_rates(role: dict, rates: dict | None) -> list:
    if rates and _role_key(role) in rates:
        return list(rates[_role_key(role)])
    count = role["stationCount"]
    if not count:
        return []
    return [role["counters"] / count] * count


def _need_curve(
    grid: dict, day: list | None = None, ceiling: list | None = None, rates: dict | None = None
) -> dict:
    capped = _capped_cells(grid)
    customers, door = grid["customers"], grid["door"]
    measured_days = [
        wd
        for wd in range(7)
        if not grid["thin"][wd] and any(c is not None for c in customers[wd])
    ]
    source = (
        min(measured_days, key=lambda wd: (-grid["weeks"][wd], wd))
        if measured_days
        else None
    )

    out = {}
    for role in grid["roles"]:
        station_rates = _role_rates(role, rates)
        installed = sum(station_rates)

        def cell(wd: int, hour: int) -> tuple:
            seen = customers[wd][hour]
            if grid["thin"][wd] or seen is None:
                return (0.0, None)
            if (wd, hour) not in capped:
                return (seen, "measured")
            served = grid["effective"][wd][hour]
            step = max(station_rates) if station_rates else 0
            bounds = [served + step]
            if installed:
                bounds.append(installed)
            if door:
                bounds.append(door)
            if ceiling:
                bounds.append(ceiling[wd][hour])
            return (max(seen, min(bounds)), "censored")

        demand = [[0.0] * 24 for _ in range(7)]
        basis = [["none"] * 24 for _ in range(7)]
        for wd in range(7):
            for hour in range(24):
                value, case = cell(wd, hour)
                if case:
                    demand[wd][hour], basis[wd][hour] = value, case
                elif source is not None and day and day[source]:
                    from_value, from_case = cell(source, hour)
                    if from_case:
                        demand[wd][hour] = from_value * day[wd] / day[source]
                        basis[wd][hour] = "scaled"
        out[_role_key(role)] = {
            "demand": [[round(v, 1) for v in row] for row in demand],
            "need": [[_fill_stations(v, station_rates) for v in row] for row in demand],
            "basis": basis,
        }
    return out


SHIFT_CAP = 12
SLACK_SHARE = 0.10
MIN_SPLIT = 4
FULL_TIME = (30, 50)
SECURITY_SKILL = "ba:skill_securityguard"
COVER_STATIONS = {
    "ba:itemname_cleaningstation": ("clean", CLEANING_SKILL),
    "ba:itemname_securityguardlocker": ("security", SECURITY_SKILL),
}
WEEKEND_WEEKDAYS = (6, 0)


def _cut_run(start: int, end: int) -> list:
    length = end - start
    if length <= 0:
        return []
    pieces = math.ceil(length / SHIFT_CAP)
    base, extra = divmod(length, pieces)
    out, at = [], start
    for index in range(pieces):
        span = base + (1 if index < extra else 0)
        out.append((at, at + span))
        at += span
    return out



def _cut_at(start: int, end: int, points=None, snap: bool = True) -> list:
    inner = []
    near = (lambda p: min(max(p, start + MIN_SPLIT), end - MIN_SPLIT)) if snap else (lambda p: p)
    for point in sorted({near(p) for p in points or () if start < p < end}):
        if point - (inner[-1] if inner else start) >= MIN_SPLIT and end - point >= MIN_SPLIT:
            inner.append(point)
    out, at = [], start
    for point in inner + [end]:
        out.extend(_cut_run(at, point))
        at = point
    return out

def _runs(hours) -> list:
    out = []
    for hour in sorted(hours):
        if out and out[-1][1] == hour:
            out[-1][1] = hour + 1
        else:
            out.append([hour, hour + 1])
    return [(start, end) for start, end in out]


def _plan_people(save: Save, staff: list) -> dict:
    """Everyone hired, as the roster builder has to think of them.

    A demand the table does not know is skipped rather than guessed at, and a
    person with no hours demand has **no band** — 225 of 227 on the reference
    save demand full time, but the plan may not invent one for the other two.
    """
    demands, training = {}, set()
    home = collections.defaultdict(set)
    for reg in save.items(save.root.get("BuildingRegistrations")):
        for day in save.items(reg.get("scheduleDays")):
            for shift in save.items(day.get("workShifts")):
                if isinstance(shift, dict) and shift.get("employeeId") is not None:
                    home[shift["employeeId"]].add(shift.get("itemInstanceId"))
    for employee in save.items(save.root.get("EmployeeInstances")):
        if save.deref(employee.get("trainingSession")):
            training.add(employee.get("id"))
        demands[employee.get("id")] = [
            slug
            for slug in dict.fromkeys(save.items(employee.get("demands")))
            if slug in JOB_DEMANDS
        ]
    out = {}
    for person in staff:
        if person.get("streetFood"):
            continue
        held = demands.get(person["id"], [])
        rules = [JOB_DEMANDS[slug] for slug in held]
        out[person["id"]] = {
            "id": person["id"],
            "name": person["name"],
            "skills": {person["skill"]} if person["skill"] else set(),
            "wage": person["wage"] or 0.0,
            **({"wageBasis": person["wageBasis"]} if person.get("wageBasis") else {}),
            **({"wageUnavailable": True} if person.get("wageUnavailable") else {}),
            "addr": person["addr"],
            "demands": held,
            "band": next((r[1] for r in rules if r[0] == "hours"), None),
            "days": next((r[1] for r in rules if r[0] == "days"), None),
            "weekendsOff": any(r[0] == "daysoff" for r in rules),
            "blackouts": sorted(
                window for rule in rules if rule[0] == "noshift" for window in rule[1]
            ),
            "nocleaning": any(r[0] == "nocleaning" for r in rules),
            "training": person["id"] in training,
            "now": person.get("hours") or 0,
            "home": home.get(person["id"], set()),
            "desks": [tuple("ba:itemname_" + name for name in r[1]) for r in rules if r[0] == "desk"],
            "site": site_key(person["addr"]) if person["addr"] else None,
        }
    return out


def _fresh_state() -> dict:
    return {
        "hours": 0.0,
        "busy": [set() for _ in range(7)],
        "days": set(),
        "stations": set(),
    }


def _copy_state(entry: dict) -> dict:
    return {
        "hours": entry["hours"],
        "busy": [set(hours) for hours in entry["busy"]],
        "days": set(entry["days"]),
        "stations": set(entry["stations"]),
    }


def _week_without(entry: dict, shift: dict) -> dict:
    wd = shift["wd"]
    busy = list(entry["busy"])
    busy[wd] = busy[wd].difference(range(shift["from"], shift["to"]))
    days = set(entry["days"])
    if not busy[wd]:
        days.discard(wd)
    return {
        "hours": entry["hours"] - (shift["to"] - shift["from"]),
        "busy": busy,
        "days": days,
        "stations": entry["stations"],
    }


def _usable(person: dict, skill: str | None, kind: str) -> bool:
    if skill and skill not in person["skills"]:
        return False
    return not (
        kind == "clean" and (person["nocleaning"] or SERVICE_SKILL in person["skills"])
    )


def _can_work(person: dict, state: dict, slot: dict) -> bool:
    return _may_take(person, slot) and _has_room(person, state, slot)


def _may_take(person: dict, slot: dict) -> bool:
    if not _usable(person, slot["skill"], slot["kind"]):
        return False
    if person["weekendsOff"] and slot["wd"] in WEEKEND_WEEKDAYS:
        return False
    start, end = slot["from"], slot["to"]
    return not any(low < end and start < high for low, high in person["blackouts"])


def _slot_shape(slot: dict) -> tuple:
    return (slot["skill"], slot["kind"], slot["wd"], slot["from"], slot["to"])


def _has_room(person: dict, state: dict, slot: dict) -> bool:
    start, end, wd = slot["from"], slot["to"], slot["wd"]
    hours = end - start
    busy = state["busy"][wd]
    if len(busy) + hours > SHIFT_CAP:
        return False
    if not busy.isdisjoint(range(start, end)):
        return False
    if state["hours"] + hours > (person["band"] or FULL_TIME)[1]:
        return False
    return not (
        person["days"] is not None
        and wd not in state["days"]
        and len(state["days"]) >= person["days"]
    )


def _placement_rank(person: dict, state: dict, slot: dict, here: dict) -> tuple:
    floor = person["band"][0] if person["band"] else 0
    wants_day = (
        person["days"] is not None
        and slot["wd"] not in state["days"]
        and len(state["days"]) < person["days"]
    )
    adjacent = (
        (slot["station"], (slot["wd"] - 1) % 7) in state["stations"]
        or (slot["station"], (slot["wd"] + 1) % 7) in state["stations"]
    )
    fits = _desk_fits(person, slot, here) if person.get("desks") and here.get("groups") else True
    short = state["hours"] < floor
    on_roster = person["id"] in here["rostered"]
    return (
        1 if person.get("hire") else 0,
        0 if person["id"] in here["rostered"] else 1,
        0 if here.get("groups") and person["addr"] and person.get("desks")
        and fits else 1,
        (0 if short else 1) if on_roster else 0,
        (state["hours"] if short else 0.0) if on_roster else 0.0,
        0 if on_roster else here["flex"].get(person["id"], 0),
        0.0 if on_roster else -((person["band"] or FULL_TIME)[1] - state["hours"]),
        0 if wants_day else 1,
        0 if fits else 1,
        0 if slot["station"] in (person.get("home") or ()) else 1,
        0 if adjacent else 1,
        0 if person["addr"] else 1,
        person["wage"],
        str(person["id"]),
    )


def _desk_fits(person: dict, slot: dict, here: dict) -> bool:
    wants = person.get("desks") or ()
    groups = here.get("groups") or {}
    if not wants or not groups:
        return True
    held = groups.get(slot["station"], ())
    return all(any(name in held for name in names) for names in wants)


def _cover_runs(need: list, rates: list, open_hours: list) -> dict:
    out = {}
    for index in range(len(rates)):
        wanted = [set() for _ in range(7)]
        for wd in range(7):
            for hour in open_hours[wd]:
                if need[wd][hour] >= index + 1:
                    wanted[wd].add(hour)
        out[index] = wanted
    return out


def _bridge_troughs(wanted: dict, wages: dict, budget: float, slots: list) -> tuple:
    order = _in_order(wanted)
    gaps = []
    for rank, skill in enumerate(order):
        for index in sorted(wanted[skill]):
            for wd in range(7):
                runs = _runs(wanted[skill][index][wd])
                for (_first, start), (end, _second) in zip(runs, runs[1:]):
                    if not any(
                        low <= start and end <= high for low, high in slots[wd]
                    ):
                        continue
                    gaps.append(
                        ((end - start) * wages.get(skill, 0.0), wd, start, rank,
                         index, end)
                    )
    gaps.sort()
    spent, cost = 0.0, 0.0
    for price, wd, start, rank, index, end in gaps:
        hours = end - start
        if spent + hours > budget:
            continue
        wanted[order[rank]][index][wd].update(range(start, end))
        spent += hours
        cost += price
    return spent, cost


HIRE_ID = "hire:"


def _placeholder(skill, n: int) -> dict:
    return {
        "id": f"{HIRE_ID}{skill}:{n}",
        "name": None,
        "skills": {skill} if skill else set(),
        "skill": skill,
        "wage": 0.0,
        "addr": None,
        "demands": [],
        "band": FULL_TIME,
        "days": None,
        "weekendsOff": False,
        "blackouts": [],
        "nocleaning": False,
        "training": False,
        "now": 0,
        "home": set(),
        "desks": [],
        "hire": True,
    }


def _hire_bound(lines: list, people: list) -> int:
    hours = sum(s["to"] - s["from"] for s in lines)
    held = sum((person["band"] or FULL_TIME)[1] for person in people)
    bound = math.ceil(max(0, hours - held) / FULL_TIME[1])
    helpers = len(people)
    for wd in range(7):
        day = [s for s in lines if s["wd"] == wd]
        if not day:
            continue
        bound = max(bound, math.ceil(sum(s["to"] - s["from"] for s in day) / SHIFT_CAP) - helpers)
        running = [0] * 24
        for s in day:
            for hour in range(max(s["from"], 0), min(s["to"], 24)):
                running[hour] += 1
        bound = max(bound, max(running) - helpers)
    return max(bound, 0)


def _fill_hole(row: dict, pool: list, state: dict, here: dict) -> bool:
    person = _best_for(row, pool, state, here)
    if person is None:
        return False
    here["rostered"].add(person["id"])
    _take_over(row, person, state)
    return True


HIRE_ORDERS = (
    lambda s: (s["wd"], s["from"], s["to"], str(s["station"])),
    lambda s: (s["wd"], -(s["to"] - s["from"]), s["from"], str(s["station"])),
)
HIRE_PACKINGS = tuple((order, balanced) for balanced in (False, True) for order in HIRE_ORDERS)
WEEKEND_FIRST = (lambda s: (s["wd"] not in WEEKEND_WEEKDAYS, s["wd"], s["from"], s["to"],
                            str(s["station"])), False)


def _deal_hires(rows: list, hires: list, state: dict, here: dict, order, balanced,
                allowed: dict, ordered: bool = False) -> None:
    by_skill = collections.defaultdict(list)
    for hire in hires:
        by_skill[hire["skill"]].append((hire, state[hire["id"]]))
    ceiling = FULL_TIME[1]
    shortest = {}
    for row in rows:
        if row["employee"] is None:
            shortest[row["skill"]] = min(shortest.get(row["skill"], 24), row["to"] - row["from"])
    for row in (rows if ordered else sorted(rows, key=order)):
        if row["employee"] is not None:
            continue
        mine = by_skill.get(row["skill"], ())
        if not mine:
            continue
        shape = _slot_shape(row)
        if shape not in allowed:
            allowed[shape] = _may_take(mine[0][0], row)
        if not allowed[shape]:
            continue
        start, end, wd = row["from"], row["to"], row["wd"]
        hours = end - start
        span = range(start, end)
        able = (hire for hire, week in mine
                if week["hours"] + hours <= ceiling
                and len(week["busy"][wd]) + hours <= SHIFT_CAP
                and week["busy"][wd].isdisjoint(span))
        if balanced:
            able = list(able)
            hire = min(able, key=lambda h: state[h["id"]]["hours"]) if able else None
        else:
            hire = next(able, None)
        if hire is None:
            continue
        here["rostered"].add(hire["id"])
        _take_over(row, hire, state)
        if state[hire["id"]]["hours"] + shortest[row["skill"]] > ceiling:
            mine[:] = [entry for entry in mine if entry[0] is not hire]


def _may_split(rows: list, hires: list, state: dict) -> bool:
    room = collections.Counter()
    for hire in hires:
        room[hire["skill"]] += max(0, FULL_TIME[1] - state[hire["id"]]["hours"])
    owed = collections.Counter()
    for row in rows:
        if row["employee"] is None:
            if row["to"] - row["from"] < 2 * MIN_SPLIT or not room[row["skill"]]:
                return False
            owed[row["skill"]] += row["to"] - row["from"]
    return bool(owed) and all(hours <= room[skill] for skill, hours in owed.items())


def _cut_role(indices: list, rows: list, pool: list, by_id: dict, state: dict, here: dict,
              before: dict) -> None:
    snapshot = ([dict(row) for row in rows],
                {person["id"]: _copy_state(state[person["id"]]) for person in pool},
                set(here["rostered"]))

    def restore():
        rows[:] = [dict(row) for row in snapshot[0]]
        for pid, entry in snapshot[1].items():
            state[pid] = _copy_state(entry)
        here["rostered"] = set(snapshot[2])

    def short(pid, entry):
        return _short_of_demands(by_id[pid], entry, before.get(pid, (0.0, 0)))

    def run(at):
        failed, took, covered = set(), set(), 0
        for index in indices:
            row = rows[index]
            if _slot_shape(row) in failed:
                continue
            cut = _cut_for_pool(row, rows, pool, state, here, at)
            if cut:
                took.update(cut)
                covered += 1
            else:
                failed.add(_slot_shape(row))
        if any(short(pid, state[pid]) and not short(pid, snapshot[1][pid]) for pid in took):
            return None
        return covered

    best = (run(None), None)
    if best[0] != len(indices):
        lines = [snapshot[0][i] for i in indices]
        middle = sum(line["from"] + line["to"] for line in lines) / (2 * len(lines))
        points = sorted({at for line in lines
                         for at in range(line["from"] + MIN_SPLIT, line["to"] - MIN_SPLIT + 1)},
                        key=lambda at: (abs(at - middle), at))[:8]
        for at in points:
            restore()
            covered = run(at)
            if covered is not None and (best[0] is None or covered > best[0]):
                best = (covered, at)
        restore()
        if best[0]:
            run(best[1])


def _cut_for_pool(row: dict, rows: list, pool: list, state: dict, here: dict,
                  at=None) -> tuple:
    start, end = row["from"], row["to"]
    points = sorted(range(start + MIN_SPLIT, end - MIN_SPLIT + 1),
                    key=lambda cut: (abs(2 * cut - start - end), cut))
    if at is not None:
        points = [at] if at in points else []
    for at in points:
        head, tail = dict(row, to=at), dict(row, **{"from": at})
        first = _best_for(head, [p for p in pool if _may_take(p, head)], state, here)
        if first is None:
            continue
        second = _best_for(tail, [p for p in pool if p is not first and _may_take(p, tail)],
                           state, here)
        if second is None:
            continue
        row["to"] = at
        for piece, person in ((row, first), (tail, second)):
            here["rostered"].add(person["id"])
            _take_over(piece, person, state)
        rows.append(tail)
        return (first["id"], second["id"])
    return ()


def _short_of_demands(person: dict, entry: dict, before: tuple) -> bool:
    hours = entry["hours"] - before[0]
    if not hours:
        return False
    if person["band"] and hours < person["band"][0]:
        return True
    return person["days"] is not None and len(entry["days"]) - before[1] != person["days"]


def _split_open(rows: list, hires: list, state: dict, here: dict) -> None:
    clock = HIRE_ORDERS[0]
    for row in sorted((r for r in rows if r["employee"] is None), key=clock):
        mine = [hire for hire in hires if hire["skill"] == row["skill"]]
        if not mine or not _may_take(mine[0], row):
            continue
        start, end = row["from"], row["to"]
        cut = _split_for(row, mine, state, start, end)
        if cut is None:
            continue
        first, second, at, head_first = cut
        tail = dict(row, **{"from": at})
        row["to"] = at
        _take_over(row, first if head_first else second, state)
        _take_over(tail, second if head_first else first, state)
        rows.append(tail)
        here["rostered"].update((first["id"], second["id"]))


def _split_for(row: dict, mine: list, state: dict, start: int, end: int):
    for first in mine:
        week = state[first["id"]]
        most = min(FULL_TIME[1] - week["hours"], SHIFT_CAP - len(week["busy"][row["wd"]]),
                   end - start - MIN_SPLIT)
        for piece in range(int(most), MIN_SPLIT - 1, -1):
            for head_first in (True, False):
                at = start + piece if head_first else end - piece
                mine_piece = dict(row, to=at) if head_first else dict(row, **{"from": at})
                if not _has_room(first, week, mine_piece):
                    continue
                other = dict(row, **{"from": at}) if head_first else dict(row, to=at)
                second = next((hire for hire in mine if hire is not first
                               and _has_room(hire, state[hire["id"]], other)), None)
                if second is not None:
                    return first, second, at, head_first
    return None


def _open_crowded(residue: list, limit: int) -> bool:
    at = [[0] * 24 for _ in range(7)]
    day = [0] * 7
    for s in residue:
        day[s["wd"]] += s["to"] - s["from"]
        for hour in range(s["from"], s["to"]):
            at[s["wd"]][hour] += 1
    return any(at[wd][hour] and (at[wd][hour] > limit or day[wd] > limit * SHIFT_CAP)
               for wd in range(7) for hour in range(24))


def _spread_open(residue: list, shifts: list, pool: list, state: dict, before: dict,
                 limit: int) -> list:
    if not residue:
        return residue
    skill = residue[0]["skill"]
    residue = list(residue)
    by_id = {person["id"]: person for person in pool}
    stuck = set()

    def load():
        at = [[0] * 24 for _ in range(7)]
        day = [0] * 7
        for s in residue:
            day[s["wd"]] += s["to"] - s["from"]
            for hour in range(s["from"], s["to"]):
                at[s["wd"]][hour] += 1
        return at, day

    def find(wd, hour, at, day):
        rows = sorted((s for s in residue if s["wd"] == wd and s["from"] <= hour < s["to"]),
                      key=lambda s: (s["from"], s["to"], str(s["station"])))
        free = sorted((pid for pid in by_id if not state[pid]["busy"][wd]), key=str)
        theirs = collections.defaultdict(list)
        for s in shifts:
            if s["skill"] == skill and s["wd"] != wd and s["employee"] in by_id:
                theirs[s["employee"]].append(s)
        for mine_list in theirs.values():
            mine_list.sort(key=lambda s: (s["wd"], s["from"]))
        for open_row in rows:
            for pid in free:
                person = by_id[pid]
                if not _usable(person, skill, open_row["kind"]):
                    continue
                for mine in theirs.get(pid, ()):
                    if any(at[mine["wd"]][h] + 1 > limit for h in range(mine["from"], mine["to"])):
                        continue
                    if day[mine["wd"]] + (mine["to"] - mine["from"]) > limit * SHIFT_CAP:
                        continue
                    here = state[pid]["hours"] - before[pid][0]
                    after = here - (mine["to"] - mine["from"]) + (open_row["to"] - open_row["from"])
                    floor = person["band"][0] if person["band"] else 0
                    if after < min(floor, here):
                        continue
                    trial = _copy_state(state[pid])
                    _week_take(trial, mine["wd"], mine["from"], mine["to"], drop_day=True)
                    if not _can_work(person, trial, open_row):
                        continue
                    days_after = len(trial["days"] | {wd}) - before[pid][1]
                    if person["days"] is not None and days_after < min(
                            person["days"], len(state[pid]["days"]) - before[pid][1]):
                        continue
                    return open_row, person, mine
        return None

    for _ in range(4 * len(shifts) + 1):
        at, day = load()
        crowded = sorted(
            (-at[wd][hour], wd, hour)
            for wd in range(7) for hour in range(24)
            if at[wd][hour] and (at[wd][hour] > limit or day[wd] > limit * SHIFT_CAP)
            and (wd, hour) not in stuck
        )
        if not crowded:
            break
        _, wd, hour = crowded[0]
        swap = find(wd, hour, at, day)
        if swap is None:
            stuck.add((wd, hour))
            continue
        open_row, person, mine = swap
        _week_off(mine, person, state, shifts)
        _take_over(open_row, person, state)
        residue.remove(open_row)
        residue.append(mine)
    return residue




PART_TIME_FLOOR = 10


def _hire_band(hours: float) -> str:
    if hours >= FULL_TIME[0]:
        return "full"
    return "part" if hours >= PART_TIME_FLOOR else "short"


def _absorb_scraps(rows: list, hires: list, pool: list, state: dict, here: dict) -> None:
    clock = HIRE_ORDERS[0]
    for hire in sorted(hires, key=lambda h: (state[h["id"]]["hours"], h["id"])):
        mine = sorted((row for row in rows if row["employee"] == hire["id"]), key=clock)
        if not mine or state[hire["id"]]["hours"] >= PART_TIME_FLOOR:
            continue
        others = _working_here(rows, pool, hires, state, hire["id"])
        saved = {p["id"]: _copy_state(state[p["id"]]) for p in pool + hires}
        rostered = set(here["rostered"])
        moved = []
        for row in mine:
            _week_off(row, hire, state, rows)
            taker = _best_for(row, [p for p in others if _may_take(p, row)], state, here)
            if taker is None:
                break
            here["rostered"].add(taker["id"])
            _take_over(row, taker, state)
            moved.append(row)
        if len(moved) < len(mine):
            for row in mine:
                row.update(employee=hire["id"], name=None, fromBench=True)
            state.update(saved)
            here["rostered"] = rostered


def _working_here(rows: list, pool: list, hires: list, state: dict, *leave) -> list:
    working = {row["employee"] for row in rows if row["employee"] is not None}
    return [p for p in pool + hires if p["id"] in working and p["id"] not in leave]


def _lift_short_hires(rows: list, hires: list, pool: list, state: dict, here: dict,
                      before: dict, entry: dict) -> None:
    floor = FULL_TIME[0]
    by_id = {person["id"]: person for person in pool}
    everyone = pool + hires

    def snapshot():
        return ([(row, dict(row)) for row in rows], len(rows),
                {p["id"]: _copy_state(state[p["id"]]) for p in everyone},
                set(here["rostered"]))

    def restore(saved):
        pairs, length, weeks, rostered = saved
        del rows[length:]
        for row, kept in pairs:
            row.clear()
            row.update(kept)
        state.update(weeks)
        here["rostered"] = rostered

    def givers(hire):
        return {p["id"]: p for p in everyone if p["id"] != hire["id"]}

    for hire in sorted(hires, key=lambda h: (state[h["id"]]["hours"], h["id"])):
        hours = state[hire["id"]]["hours"]
        if not 0 < hours < floor:
            continue
        saved = snapshot()
        if _lift_hire(hire, rows, givers(hire), state, before, floor, full=True):
            continue
        restore(saved)
        if _stand_one_down(hire, rows, pool, hires, by_id, state, here, before, floor,
                           snapshot, restore, givers(hire)):
            continue
        saved = snapshot()
        if not _lift_hire(hire, rows, givers(hire), state, before, floor, full=False):
            restore(saved)
    cut = {pid for pid in by_id if state[pid]["hours"] < entry.get(pid, 0)}
    for hire in sorted(hires, key=lambda h: (state[h["id"]]["hours"], h["id"])):
        if state[hire["id"]]["hours"] >= floor and cut:
            _stand_one_down(hire, rows, pool, hires, by_id, state, here, before, floor,
                            snapshot, restore, givers(hire), below=floor, among=cut)


def _stand_one_down(hire, rows, pool, hires, by_id, state, here, before, floor,
                    snapshot, restore, givers, below=None, among=None) -> bool:
    own = collections.defaultdict(list)
    for row in rows:
        if row["employee"] in by_id:
            own[row["employee"]].append(row)
    spares = sorted(
        (pid for pid, mine in own.items()
         if any(row["skill"] == hire["skill"] for row in mine)
         and state[pid]["hours"] - before.get(pid, (0.0, 0))[0]
         == sum(row["to"] - row["from"] for row in mine)
         and (below is None or state[pid]["hours"] - before.get(pid, (0.0, 0))[0] < below)
         and (among is None or pid in among)),
        key=lambda pid: (0 if not by_id[pid]["addr"] else 1, state[pid]["hours"], str(pid)))
    for pid in spares:
        saved = snapshot()
        person, moved = by_id[pid], True
        others = _working_here(rows, pool, hires, state, pid, hire["id"])
        for row in sorted(own[pid], key=HIRE_ORDERS[0]):
            _week_off(row, person, state, rows)
            if _may_take(hire, row) and _has_room(hire, state[hire["id"]], row):
                taker = hire
            else:
                taker = _best_for(row, [p for p in others if _may_take(p, row)], state, here)
            if taker is None:
                moved = False
                break
            _take_over(row, taker, state)
        if moved and (state[hire["id"]]["hours"] >= floor
                      or _lift_hire(hire, rows, {k: v for k, v in givers.items() if k != pid},
                                    state, before, floor, full=True)):
            here["rostered"].discard(pid)
            return True
        restore(saved)
    return False


def _lift_hire(hire: dict, rows: list, givers: dict, state: dict, before: dict,
               floor: int, full: bool) -> bool:
    mine = state[hire["id"]]
    while mine["hours"] < floor:
        need = floor - mine["hours"]
        donors = sorted({row["employee"] for row in rows
                         if row["employee"] in givers and row["skill"] == hire["skill"]},
                        key=lambda pid: (-state[pid]["hours"], str(pid)))
        moved = False
        for pid in donors:
            giver, week = givers[pid], state[pid]
            here_hours = week["hours"] - before.get(pid, (0.0, 0))[0]
            keep = giver["band"][0] if giver["band"] else 0
            if full:
                keep = max(keep, FULL_TIME[0])
            spare = here_hours - keep
            if spare < 1:
                continue
            lines = sorted((row for row in rows if row["employee"] == pid
                            and row["skill"] == hire["skill"]), key=HIRE_ORDERS[0])
            for row in lines:
                length = row["to"] - row["from"]
                whole_day = week["busy"][row["wd"]] == set(range(row["from"], row["to"]))
                keeps_days = giver["days"] is None or not whole_day
                if length <= spare and keeps_days and _may_take(hire, row) \
                        and _has_room(hire, mine, row):
                    _hand_over(row, giver, hire, state, rows)
                    moved = True
                    break
                take = int(min(max(need, MIN_SPLIT), spare, length - MIN_SPLIT))
                if take < MIN_SPLIT:
                    continue
                piece = dict(row, **{"from": row["to"] - take})
                if _may_take(hire, piece) and _has_room(hire, mine, piece):
                    _piece_over(row, giver, hire, state, rows, take)
                    moved = True
                    break
            if moved:
                break
        if not moved:
            return False
    return True


def _week_take(week: dict, wd: int, start: int, end: int, drop_day: bool = False) -> None:
    week["hours"] -= end - start
    week["busy"][wd].difference_update(range(start, end))
    if drop_day and not week["busy"][wd]:
        week["days"].discard(wd)


def _week_off(row: dict, person: dict, state: dict, rows: list) -> None:
    mine = state[person["id"]]
    _week_take(mine, row["wd"], row["from"], row["to"], drop_day=True)
    if not any(other is not row and other["employee"] == person["id"]
               and other["station"] == row["station"] and other["wd"] == row["wd"]
               for other in rows):
        mine["stations"].discard((row["station"], row["wd"]))
    row.update(employee=None, name=None, fromBench=False)


def _place_hires(shifts: list, pool: list, state: dict, here: dict, before: dict) -> tuple:
    entry = {person["id"]: state[person["id"]]["hours"] for person in pool}
    holes = collections.defaultdict(list)
    for row in shifts:
        if row["employee"] is None:
            holes[row["skill"]].append(row)
    limit = {skill: len(rows) for skill, rows in holes.items()}
    count = {
        skill: min(_hire_bound([row for row in shifts if row["skill"] == skill],
                               [p for p in pool if _usable(p, skill, rows[0]["kind"])]),
                   limit[skill])
        for skill, rows in holes.items()
    }
    clock = HIRE_ORDERS[0]
    first = [dict(row) for row in shifts]
    allowed = {}
    open_rows = [row for row in first if row["employee"] is None]
    for row in open_rows:
        shape = _slot_shape(row)
        if shape not in allowed:
            allowed[shape] = [person for person in pool if _may_take(person, row)]
    for row in sorted(open_rows, key=clock):
        _fill_hole(row, allowed[_slot_shape(row)], state, here)
    by_id = {person["id"]: person for person in pool}
    cut_rows = collections.defaultdict(list)
    for index, row in enumerate(first):
        if row["employee"] is None and not allowed[_slot_shape(row)]:
            cut_rows[row["skill"]].append(index)
    for skill in _in_order(cut_rows):
        _cut_role(sorted(cut_rows[skill], key=lambda i: clock(first[i])), first, pool, by_id,
                  state, here, before)
    saved = {person["id"]: _copy_state(state[person["id"]]) for person in pool}
    saved_rostered = set(here["rostered"])

    spreads_done = {}
    hire_may = {}
    known = {}
    swapped = {}
    swap_may = {}

    def counted():
        return tuple(sorted(count.items(), key=lambda item: str(item[0])))

    def attempt(packing, spread, split=False, settle=True, how=None):
        if settle is not True:
            key = (counted(), packing, spread, split)
            if (key, settle) in known:
                return [], None, known[key, settle][0]
            if settle == "swaps" and (key, False) in known and not known[key, False][0]:
                return [], None, set()
            if settle is False and not split:
                read = dealt_again(packing, spread)
                if read is not None:
                    known[key, settle] = read
                    return [], None, read[0]
            memo = dealt.get((counted(), same_packing(packing), spread)) if settle == "swaps" else None
            sig = None if memo is None else (counted(), spread, split, tuple(memo))
            if sig in same_deal:
                left, near, kept = same_deal[sig]
                known[key, settle] = (left, near)
                if kept is not None:
                    swapped[key] = kept
                return [], None, left
            hires, rows, left = attempt_now(packing, spread, split, settle)
            near = bool(left) and _may_split(rows, hires, state)
            known[key, settle] = (left, near)
            if near and settle == "swaps" and not split:
                swapped[key] = ([dict(row) for row in rows],
                                {pid: _copy_state(state[pid])
                                 for pid in list(saved) + [hire["id"] for hire in hires]},
                                set(here["rostered"]))
            if sig is not None:
                same_deal[sig] = (left, near, swapped.get(key))
            return hires, rows, left
        return attempt_now(packing, spread, split, settle, how)

    def may_split(packing, spread, settle):
        entry = known.get(((counted(), packing, spread, False), settle))
        return bool(entry and entry[1])

    dealt = {}
    same_deal = {}
    sorted_at = {}
    shares = {}

    def same_packing(packing):
        return (packing[0], False) if packing[1] and all(n <= 1 for n in count.values()) else packing

    def deal(open_rows, hires, key, packing, spread):
        packing = same_packing(packing)
        memo = dealt.get((key, packing, spread))
        by_id = {hire["id"]: hire for hire in hires}
        if memo is None:
            by = (key if spread else None, spread, packing[0])
            if by not in sorted_at:
                sorted_at[by] = sorted(range(len(open_rows)), key=lambda i: packing[0](open_rows[i]))
            memo = []
            for skill in _in_order(count):
                if not count[skill]:
                    continue
                own = (packing[0], packing[1] and count[skill] > 1)
                part_key = (skill, count[skill], own, key if spread else None, spread)
                part = shares.get(part_key)
                if part is None:
                    mine = [i for i in sorted_at[by] if open_rows[i]["skill"] == skill]
                    _deal_hires([open_rows[i] for i in mine],
                                [hire for hire in hires if hire["skill"] == skill],
                                state, here, *own, hire_may, ordered=True)
                    shares[part_key] = [(i, open_rows[i]["employee"]) for i in mine
                                        if open_rows[i]["employee"] is not None]
                else:
                    for index, hid in part:
                        here["rostered"].add(hid)
                        _take_over(open_rows[index], by_id[hid], state)
            memo = sorted((index, row["employee"]) for index, row in enumerate(open_rows)
                          if row["employee"] is not None)
            dealt[key, packing, spread] = memo
            return
        for index, hid in memo:
            here["rostered"].add(hid)
            _take_over(open_rows[index], by_id[hid], state)

    def attempt_now(packing, spread, split, settle, how=None):
        hires = [_placeholder(skill, n) for skill in _in_order(count) for n in range(count[skill])]
        key = counted()
        if split and settle == "swaps" and (key, packing, spread, False) in swapped:
            kept_rows, kept_state, kept_rostered = swapped[key, packing, spread, False]
            rows = [dict(row) for row in kept_rows]
            for pid, entry in kept_state.items():
                state[pid] = _copy_state(entry)
            here["rostered"] = set(kept_rostered)
            _split_open(rows, hires, state, here)
            return hires, rows, {row["skill"] for row in rows if row["employee"] is None}
        for hire in hires:
            state[hire["id"]] = _fresh_state()
        here["rostered"] = set(saved_rostered)
        if settle is False and (not spread or key in spreads_done):
            source = spreads_done[key][0] if spread else first
            open_rows = [dict(row) for row in source if row["employee"] is None]
            deal(open_rows, hires, key, packing, spread)
            if split:
                _split_open(open_rows, hires, state, here)
            return hires, open_rows, {row["skill"] for row in open_rows if row["employee"] is None}
        everyone = pool + hires
        for pid, entry in saved.items():
            state[pid] = _copy_state(entry)
        rows = [dict(row) for row in first]
        open_rows = [row for row in rows if row["employee"] is None]
        if spread:
            if key not in spreads_done:
                for skill in _in_order(count):
                    _spread_open([row for row in rows if row["employee"] is None
                                  and row["skill"] == skill], rows, pool, state, before,
                                 count[skill])
                spreads_done[key] = ([dict(row) for row in rows],
                                     {pid: _copy_state(state[pid]) for pid in saved})
                if len(rows) == len(first) and all(
                        row["employee"] == was["employee"] for row, was in zip(rows, first)):
                    moot[key] = True
            else:
                spread_rows, spread_state = spreads_done[key]
                rows = [dict(row) for row in spread_rows]
                for pid, entry in spread_state.items():
                    state[pid] = _copy_state(entry)
            open_rows = [row for row in rows if row["employee"] is None]
        deal(open_rows, hires, key, packing, spread)
        if not settle:
            if split:
                _split_open(rows, hires, state, here)
            return hires, rows, {row["skill"] for row in rows if row["employee"] is None}
        if settle == "swaps":
            if any(row["employee"] is None for row in rows):
                _fill_by_exchange(rows, everyone, state, here["rostered"],
                                  final=lambda row: row["to"] - row["from"] < 2 * MIN_SPLIT
                                  or not count.get(row["skill"]), answers=swap_may)
            if split and any(row["employee"] is None for row in rows):
                _split_open(rows, hires, state, here)
            return hires, rows, {row["skill"] for row in rows if row["employee"] is None}
        if split and how is False and any(row["employee"] is None for row in rows):
            _split_open(rows, hires, state, here)
        _repair_week(rows, everyone, state, here["rostered"],
                     {**before, **{hire["id"]: (0.0, 0) for hire in hires}},
                     only={hire["id"] for hire in hires})
        if split and any(row["employee"] is None for row in rows):
            _split_open(rows, hires, state, here)
        left = {row["skill"] for row in rows if row["employee"] is None}
        return hires, rows, left

    spreads = (False, True) if any(
        _usable(person, rows[0]["skill"], rows[0]["kind"])
        for rows in holes.values() for person in pool) else (False,)
    tries = [(packing, spread) for spread in spreads
             for packing in (WEEKEND_FIRST,) + HIRE_PACKINGS]

    def distinct(among):
        if spread_moot():
            among = [(packing, spread) for packing, spread in among if not spread]
        if any(count.values()):
            return among
        seen = set()
        return [(packing, spread) for packing, spread in among
                if spread not in seen and not seen.add(spread)]

    moot = {}

    def dealt_again(packing, spread):
        at = counted()
        memo = dealt.get((at, same_packing(packing), spread))
        source = first if not spread else (spreads_done[at][0] if at in spreads_done else None)
        if memo is None or source is None:
            return None
        open_rows = [row for row in source if row["employee"] is None]
        worked = collections.Counter()
        for index, hid in memo:
            worked[hid] += open_rows[index]["to"] - open_rows[index]["from"]
        taken = {index for index, _ in memo}
        left_rows = [row for index, row in enumerate(open_rows) if index not in taken]
        left = {row["skill"] for row in left_rows}
        room = collections.Counter()
        for skill in _in_order(count):
            for n in range(count[skill]):
                room[skill] += max(0, FULL_TIME[1] - worked[_placeholder(skill, n)["id"]])
        owed = collections.Counter()
        near = bool(left)
        for row in left_rows:
            if row["to"] - row["from"] < 2 * MIN_SPLIT or not room[row["skill"]]:
                near = False
                break
            owed[row["skill"]] += row["to"] - row["from"]
        near = near and bool(owed) and all(hours <= room[skill] for skill, hours in owed.items())
        return left, near

    def spread_moot():
        key = counted()
        if key not in moot:
            moot[key] = not any(
                _open_crowded([row for row in first if row["employee"] is None
                               and row["skill"] == skill], count[skill])
                for skill in _in_order(count))
        return moot[key]

    def run_all(modes):
        covered = set()
        for split, settle in modes:
            among = distinct(tries)
            for packing, spread in among:
                if split and not may_split(packing, spread, settle):
                    continue
                hires, _rows, left = attempt(packing, spread, split, settle)
                for hire in hires:
                    del state[hire["id"]]
                covered |= set(count) - left
                if not left:
                    return covered, (packing, spread, split, settle)
        return covered, None

    def screen():
        return run_all(((False, False), (True, False)))

    def settle_all():
        return run_all(((False, False), (False, "swaps"), (True, False), (True, "swaps")))

    start = dict(count)
    for skill, rows in holes.items():
        guess = math.ceil(sum(row["to"] - row["from"] for row in rows) / FULL_TIME[1])
        count[skill] = min(limit[skill], max(count[skill], guess))
    failed = {skill: count[skill] - 1 for skill in count}
    enough = {skill: None for skill in count}
    step = {skill: 1 for skill in count}
    while True:
        todo = [skill for skill in count
                if enough[skill] is None or enough[skill] - failed[skill] > 1]
        if not todo:
            break
        for skill in count:
            if skill not in todo:
                count[skill] = enough[skill]
            elif enough[skill] is None:
                count[skill] = min(limit[skill], failed[skill] + step[skill])
            else:
                count[skill] = (failed[skill] + enough[skill]) // 2
        covered, _ = screen()
        for skill in todo:
            if skill in covered or count[skill] >= limit[skill]:
                enough[skill] = count[skill]
            else:
                failed[skill] = count[skill]
                step[skill] = step[skill] * 2 if step[skill] else 1
    count.update(enough)
    found = None
    for skill in _in_order(count):
        while count[skill] > start[skill]:
            count[skill] -= 1
            _covered, below = settle_all()
            if below is None:
                count[skill] += 1
                break
            found = below
    def keep(found):
        packing, spread, split, how = found
        hires, rows, left = attempt(packing, spread, split, True, how)
        if not left:
            return hires, rows, left
        ids = list(saved) + [hire["id"] for hire in hires]
        first = (hires, rows, left, {pid: _copy_state(state[pid]) for pid in ids},
                 set(here["rostered"]))
        others = [("swaps" if how is False else False)] if split else [False, "swaps"]
        for other in others:
            again = attempt(packing, spread, True, True, other)
            if not again[2]:
                return again
        hires, rows, left, weeks, rostered = first
        for pid, entry in weeks.items():
            state[pid] = entry
        here["rostered"] = rostered
        return hires, rows, left

    while True:
        if found is None:
            _covered, found = settle_all()
        if found is not None:
            hires, rows, left = keep(found)
            grow = [skill for skill in _in_order(left) if count[skill] < limit[skill]]
            if not left or not grow:
                break
            for hire in hires:
                del state[hire["id"]]
            for skill in grow:
                count[skill] += 1
            found = None
            continue
        hires, rows, left = attempt(HIRE_PACKINGS[0], False)
        grow = [skill for skill in _in_order(left) if count[skill] < limit[skill]]
        if not left or not grow:
            break
        for hire in hires:
            del state[hire["id"]]
        for skill in grow:
            count[skill] += 1
    _absorb_scraps(rows, hires, pool, state, here)
    _lift_short_hires(rows, hires, pool, state, here, before, entry)
    ids = {hire["id"]: hire for hire in hires}
    theirs = collections.defaultdict(list)
    for row in rows:
        if row["employee"] in ids:
            theirs[row["employee"]].append(row)
    weeks = collections.defaultdict(list)
    for hire in hires:
        mine = theirs.get(hire["id"])
        if mine:
            weeks[hire["skill"]].append({
                "hours": sum(row["to"] - row["from"] for row in mine),
                "busy": state[hire["id"]]["busy"],
                "slots": mine,
            })
        del state[hire["id"]]
        here["rostered"].discard(hire["id"])
    for row in rows:
        if row["employee"] in ids:
            row.update(employee=None, name=None, fromBench=False)
    return rows, dict(weeks)


def _weeks_now(current, pool: list) -> dict:
    own = {person["id"] for person in pool if person["addr"]}
    out = {}
    for row in current or ():
        pid = row.get("employee")
        if pid not in own or row["to"] <= row["from"]:
            continue
        mine = out.setdefault(pid, {"hours": 0, "days": set(), "rows": []})
        mine["hours"] += row["to"] - row["from"]
        mine["days"].add(row["wd"])
        mine["rows"].append(row)
    return out


def _worse_off(person: dict, entry: dict, before: tuple, now: dict) -> bool:
    hours = entry["hours"] - before[0]
    if not hours:
        return False
    days = len(entry["days"]) - before[1]
    band = person["band"]
    if band and hours < band[0] and hours < now["hours"]:
        return True
    want = person["days"]
    return want is not None and abs(days - want) > abs(len(now["days"]) - want)


def _pin_weeks(ids: list, now: dict, stations: dict, open_hours: list, by_id: dict, base=None) -> list:
    taken = collections.defaultdict(set)
    opened = [set(hours) for hours in open_hours]
    out = []
    for pid in sorted(ids, key=str):
        person = by_id[pid]
        week = _copy_state(base[pid]) if base and pid in base else _fresh_state()
        for row in sorted(now[pid]["rows"], key=lambda r: (r["wd"], r["from"], r["to"],
                                                         str(r["station"]))):
            if row["station"] not in stations:
                continue
            skill, kind = stations[row["station"]]
            wd = row["wd"]
            free = [hour for hour in range(row["from"], row["to"])
                    if hour in opened[wd] and hour not in taken[(row["station"], wd)]]
            for start, end in _runs(free):
                for low, high in _cut_run(start, end):
                    piece = {"wd": wd, "station": row["station"], "skill": skill,
                             "from": low, "to": high, "kind": kind}
                    if not _can_work(person, week, piece):
                        continue
                    week["hours"] += high - low
                    week["busy"][wd].update(range(low, high))
                    week["days"].add(wd)
                    taken[(row["station"], wd)].update(range(low, high))
                    out.append(dict(piece, employee=pid, name=person["name"], hours=high - low,
                                    fromBench=False))
    return out


def _without_pins(slots: list, pins: list) -> list:
    held = collections.defaultdict(set)
    for row in pins:
        held[(row["station"], row["wd"])].update(range(row["from"], row["to"]))
    out = []
    for slot in slots:
        hours = held.get((slot["station"], slot["wd"]))
        if not hours or hours.isdisjoint(range(slot["from"], slot["to"])):
            out.append(slot)
            continue
        for start, end in _runs(set(range(slot["from"], slot["to"])) - hours):
            for low, high in _cut_run(start, end):
                out.append(dict(slot, **{"from": low, "to": high}))
    return out


def _waiting_drops(shifts: list, standing: list, role_keys: dict) -> tuple:
    if not any(s["employee"] is None or s.get("fromBench") for s in shifts):
        return [], 0
    planned, here, now = (collections.Counter() for _ in range(3))
    for s in shifts:
        role = role_keys.get(s["station"])
        for hour in range(s["from"], s["to"]):
            planned[role, s["wd"], hour] += 1
            if s["employee"] is not None and not s.get("fromBench"):
                here[role, s["wd"], hour] += 1
    for row in standing:
        for hour in range(row["from"], row["to"]):
            now[role_keys.get(row["station"]), row["wd"], hour] += 1
    short = {key: min(count, planned[key]) - here[key] for key, count in now.items()
             if here[key] < min(count, planned[key])}
    return [row for row in standing
            if any((role_keys.get(row["station"]), row["wd"], hour) in short
                   for hour in range(row["from"], row["to"]))], sum(short.values())


def _hold_rows(rows: list, slots: list, role_keys: dict, by_id: dict, base: dict,
               taken=()) -> list:
    wanted = collections.defaultdict(set)
    shape = {}
    for slot in slots:
        wanted[slot["station"], slot["wd"]].update(range(slot["from"], slot["to"]))
        shape[slot["station"]] = (slot["skill"], slot["kind"])
    for row in taken:
        wanted[row["station"], row["wd"]].difference_update(range(row["from"], row["to"]))
    by_role = collections.defaultdict(list)
    for station in shape:
        by_role[role_keys.get(station)].append(station)
    weeks, out = {}, []

    def place(person, station, wd, hours):
        week = weeks.setdefault(person["id"], _copy_state(base[person["id"]])
                                if base and person["id"] in base else _fresh_state())
        left = set(hours)
        for start, end in _runs(hours):
            for low, high in _cut_run(start, end):
                skill, kind = shape[station]
                piece = {"wd": wd, "station": station, "skill": skill,
                         "from": low, "to": high, "kind": kind}
                if not _can_work(person, week, piece):
                    continue
                week["hours"] += high - low
                week["busy"][wd].update(range(low, high))
                week["days"].add(wd)
                wanted[station, wd].difference_update(range(low, high))
                left.difference_update(range(low, high))
                out.append(dict(piece, employee=person["id"], name=person["name"],
                                hours=high - low, fromBench=False))
        return left

    order = sorted(rows, key=lambda r: (str(r["employee"]), r["wd"], r["from"], r["to"],
                                        str(r["station"])))
    rest = []
    for row in order:
        person = by_id.get(row["employee"])
        if person is None:
            continue
        hours = [h for h in range(row["from"], row["to"])
                 if h in wanted.get((row["station"], row["wd"]), ())]
        left = place(person, row["station"], row["wd"], hours) if hours else set()
        left |= set(range(row["from"], row["to"])) - set(hours)
        if left:
            rest.append((row, person, left))
    for row, person, left in rest:
        for start, end in _runs(left):
            run = set(range(start, end))
            for station in by_role.get(role_keys.get(row["station"]), ()):
                if station != row["station"] and run <= wanted[station, row["wd"]]:
                    place(person, station, row["wd"], sorted(run))
                    break
    return out


def _current_roster(save: Save, building: dict, stations: dict) -> dict:
    rows, fragments = [], 0
    for scheduled in save.items(building.get("scheduleDays")):
        wd = scheduled["day"] % 7
        for shift in save.items(scheduled.get("workShifts")):
            start = max(0, shift.get("startingHour") or 0)
            end = min(24, shift.get("endingHour") or 0)
            if end <= start:
                continue
            post = shift.get("itemInstanceId")
            station = stations.get(post)
            if shift.get("type") == CLEANING_SHIFT:
                kind = "clean"
            elif station and station["slug"] in COVER_STATIONS:
                kind = COVER_STATIONS[station["slug"]][0]
            else:
                kind = "serve"
            rows.append(
                {
                    "wd": wd,
                    "station": post,
                    "from": start,
                    "to": end,
                    "employee": shift.get("employeeId"),
                    "kind": kind,
                }
            )
            if end - start <= 2:
                fragments += 1
    rows.sort(
        key=lambda r: (r["wd"], r["from"], r["to"], str(r["station"]), str(r["employee"]))
    )
    return {
        "shifts": len(rows),
        "fragments": fragments,
        "coverFragments": sum(
            1 for r in rows if r["kind"] != "serve" and r["to"] - r["from"] <= 2
        ),
        "cleaning": sum(1 for r in rows if r["kind"] == "clean"),
        "security": sum(1 for r in rows if r["kind"] == "security"),
        "list": rows,
    }


def _address_of(building: dict, strict: bool = False) -> tuple:
    if strict:
        return (building["StreetName"], building["StreetNumber"])
    return (building.get("StreetName"), building.get("StreetNumber"))


def _first_skill(person: dict) -> str | None:
    return _in_order(person["skills"])[0] if person["skills"] else None


def _site_pool(people: dict, business: dict, bench: list) -> list:
    here = [
        people[pid]
        for pid in _in_order(
            pid for pid in people
            if people[pid]["addr"] and (people[pid]["site"] if "site" in people[pid]
                                        else site_key(people[pid]["addr"])) == business["key"]
        )
    ]
    return here + list(bench)


def _role_wage(site_pool: list, skill: str | None) -> float:
    wages = [
        person["wage"]
        for person in site_pool
        if not skill or skill in person["skills"]
    ]
    return sum(wages) / len(wages) if wages else 0.0


def _cover_posts(save: Save, building: dict, names: Names) -> list:
    out = []
    for item in _item_instances(save, building.get("itemInstances")):
        if item.get("itemName") in COVER_STATIONS:
            out.append(
                {
                    "id": item.get("id"),
                    "slug": item["itemName"],
                    "name": names.label(item["itemName"]) if names else item["itemName"],
                }
            )
    out.sort(key=lambda post: (post["slug"], str(post["id"])))
    return out


def _by_fewest_eligible(slots: list, allowed: dict, state: dict, layers=None) -> list:
    eligible = {}
    for slot in slots:
        shape = _slot_shape(slot)
        if shape not in eligible:
            eligible[shape] = sum(
                1 for person in allowed[shape]
                if _has_room(person, state[person["id"]], slot)
            )
    counted = [
        (
            layers.get(slot["station"], 0) if layers else 0,
            eligible[_slot_shape(slot)],
            slot["wd"],
            slot["from"],
            slot["to"],
            str(slot["station"]),
            slot,
        )
        for slot in slots
    ]
    counted.sort(key=lambda row: row[:6])
    return [row[-1] for row in counted]


def _best_for(slot: dict, pool: list, state: dict, here: dict, room=None):
    rostered = here["rostered"]
    answers = room.setdefault(_slot_shape(slot), {}) if room is not None else None
    tiers = ([], [], [])
    for person in pool:
        tiers[2 if person.get("hire") else 0 if person["id"] in rostered else 1].append(person)
    for tier in tiers[:2]:
        if answers is None:
            able = [person for person in tier if _has_room(person, state[person["id"]], slot)]
        else:
            able = []
            for person in tier:
                pid = person["id"]
                fits = answers.get(pid)
                if fits is None:
                    fits = answers[pid] = _has_room(person, state[pid], slot)
                if fits:
                    able.append(person)
        if able:
            return min(able, key=lambda p: _placement_rank(p, state[p["id"]], slot, here))
    return next((hire for hire in tiers[2] if _has_room(hire, state[hire["id"]], slot)), None)


def _take_slot(slot: dict, pool: list, state: dict, shifts: list, here: dict, room=None) -> bool:
    person = _best_for(slot, pool, state, here, room)
    if person is None:
        return False
    here["rostered"].add(person["id"])
    mine = state[person["id"]]
    mine["hours"] += slot["to"] - slot["from"]
    mine["busy"][slot["wd"]].update(range(slot["from"], slot["to"]))
    mine["days"].add(slot["wd"])
    mine["stations"].add((slot["station"], slot["wd"]))
    if room is not None:
        for answers in room.values():
            answers.pop(person["id"], None)
    shifts.append(
        {
            "wd": slot["wd"],
            "station": slot["station"],
            "skill": slot["skill"],
            "from": slot["from"],
            "to": slot["to"],
            "employee": person["id"],
            "name": person["name"],
            "hours": slot["to"] - slot["from"],
            "kind": slot["kind"],
            "fromBench": not person["addr"],
        }
    )
    return True


def _take_over(shift: dict, taker: dict, state: dict) -> None:
    theirs = state[taker["id"]]
    theirs["hours"] += shift["to"] - shift["from"]
    theirs["busy"][shift["wd"]].update(range(shift["from"], shift["to"]))
    theirs["days"].add(shift["wd"])
    theirs["stations"].add((shift["station"], shift["wd"]))
    shift["employee"] = taker["id"]
    shift["name"] = taker["name"]
    shift["hours"] = shift["to"] - shift["from"]
    shift["fromBench"] = not taker["addr"]


def _hand_over(shift: dict, donor: dict, taker: dict, state: dict, shifts: list) -> None:
    _week_off(shift, donor, state, shifts)
    _take_over(shift, taker, state)


def _piece_over(shift: dict, donor: dict, taker: dict, state: dict, shifts: list,
                take: int) -> dict:
    start = shift["to"] - take
    _week_take(state[donor["id"]], shift["wd"], start, shift["to"])
    shift["to"] = start
    shift["hours"] = shift["to"] - shift["from"]
    piece = dict(shift, **{"from": start, "to": start + take})
    _take_over(piece, taker, state)
    shifts.append(piece)
    return piece


def _keeps_floors(person: dict, before: dict, without: dict, gained: dict) -> bool:
    hours = without["hours"] + (gained["to"] - gained["from"])
    days = len(without["days"] | {gained["wd"]})
    floor = person["band"][0] if person["band"] else 0
    if hours < min(before["hours"], floor):
        return False
    want = person["days"]
    return want is None or days >= min(len(before["days"]), want)


def _broken(pool: list, state: dict, before: dict, shifts: list) -> set:
    worked = {shift["employee"] for shift in shifts if shift["employee"] is not None}
    out = set()
    for person in pool:
        if not (person["addr"] or person["id"] in worked):
            continue
        mine, (hours0, days0) = state[person["id"]], before[person["id"]]
        if person["band"] and mine["hours"] - hours0 < person["band"][0]:
            out.add((person["id"], "hours"))
        if person["days"] is not None and len(mine["days"]) - days0 < person["days"]:
            out.add((person["id"], "days"))
    return out


def _fill_by_exchange(shifts: list, pool: list, state: dict, rostered: set,
                      final=None, answers=None) -> int:
    placed_count = 0
    by_id = {person["id"]: person for person in pool}
    people = [by_id[pid] for pid in sorted(rostered, key=str) if pid in by_id]
    clock = lambda s: (s["wd"], s["from"], s["to"], str(s["station"]))  # noqa: E731
    takers, by_person = {}, None
    order = {id(s): (clock(s), i) for i, s in enumerate(shifts)}
    answers = {} if answers is None else answers
    allowed = answers.setdefault(("allowed", tuple(p["id"] for p in people)), {})

    def asked(person, slot, shape) -> bool:
        key = (person["id"], shape)
        if key not in answers:
            answers[key] = _may_take(person, slot)
        return answers[key]

    def may_take(slot, shape=None) -> list:
        shape = shape or _slot_shape(slot)
        if shape not in allowed:
            allowed[shape] = [person for person in people if asked(person, slot, shape)]
        return allowed[shape]

    failed = set()
    for hole in sorted((s for s in shifts if s["employee"] is None), key=clock):
        placed = False
        if _slot_shape(hole) in failed:
            continue
        if by_person is None:
            by_person = collections.defaultdict(list)
            for s in shifts:
                by_person[s["employee"]].append(s)
            for entries in by_person.values():
                entries.sort(key=clock)
            for pid in by_person:
                by_person[pid] = [(s, _slot_shape(s)) for s in by_person[pid]]
        span = range(hole["from"], hole["to"])
        for giver in may_take(hole):
            week = state[giver["id"]]
            busy = week["busy"][hole["wd"]]
            day_full = (len(busy) + len(span) > SHIFT_CAP or not busy.isdisjoint(span))
            ceiling = (giver["band"] or FULL_TIME)[1]
            keep = min(week["hours"], giver["band"][0] if giver["band"] else 0)
            for given, shape in by_person[giver["id"]]:
                if day_full and given["wd"] != hole["wd"]:
                    continue
                after = week["hours"] - (given["to"] - given["from"]) + len(span)
                if after > ceiling or after < keep:
                    continue
                if shape not in takers:
                    room = (q for q in may_take(given, shape) if _has_room(q, state[q["id"]], given))
                    takers[shape] = [q for q, _ in zip(room, range(2))]
                taker = next((q for q in takers[shape] if q["id"] != giver["id"]), None)
                if taker is None:
                    continue
                trial = _week_without(state[giver["id"]], given)
                if not _has_room(giver, trial, hole):
                    continue
                if not _keeps_floors(giver, state[giver["id"]], trial, hole):
                    continue
                _hand_over(given, giver, taker, state, shifts)
                _take_over(hole, giver, state)
                mine = by_person[giver["id"]]
                theirs = by_person[taker["id"]]
                mine.remove((given, shape))
                mine.append((hole, _slot_shape(hole)))
                theirs.append((given, shape))
                mine.sort(key=lambda entry: order[id(entry[0])])
                theirs.sort(key=lambda entry: order[id(entry[0])])
                takers = {}
                failed = set()
                placed = True
                placed_count += 1
                break
            if placed:
                break
        if not placed:
            failed.add(_slot_shape(hole))
            if final is not None and final(hole):
                return placed_count
    return placed_count


def _top_up_short(shifts: list, pool: list, state: dict, rostered: set, only=None) -> None:
    by_id = {person["id"]: person for person in pool}
    floor_of = {
        pid: (by_id[pid]["band"][0] if by_id[pid]["band"] else 0) for pid in by_id
    }
    roster = [pid for pid in sorted(rostered, key=str) if pid in by_id]

    def slack(donor) -> float:
        return state[donor["id"]]["hours"] - floor_of[donor["id"]]

    def donors(taker) -> list:
        out = []
        for shift in shifts:
            donor = by_id.get(shift["employee"])
            if donor is None or donor["id"] == taker["id"]:
                continue
            out.append((-state[donor["id"]]["hours"], shift["wd"], shift["from"],
                        shift["to"], str(shift["station"]), shift, donor))
        out.sort(key=lambda row: row[:5])
        return [(row[-2], row[-1]) for row in out]

    def settle(taker, goal=None) -> bool:
        pid = taker["id"]
        keep = floor_of if not taker.get("hire") else {
            other: floor_of[other] if by_id[other]["band"] or by_id[other].get("hire")
            else FULL_TIME[0]
            for other in by_id
        }
        weeks = {pid: _copy_state(state[pid])}
        on_roster = set(roster) | {pid}

        def week(other) -> dict:
            return weeks[other] if other in weeks else state[other]

        def own(other) -> dict:
            if other not in weeks:
                weeks[other] = _copy_state(state[other])
            return weeks[other]

        rows = list(shifts)
        moves = []

        def spare_of(other) -> float:
            return week(other)["hours"] - keep[other]

        static = {}

        def allowed(row, start, stop) -> bool:
            shape = (row["skill"], row["kind"], row["wd"], start, stop)
            ok = static.get(shape)
            if ok is False:
                return False
            slot = {"from": start, "to": stop, "wd": row["wd"], "skill": row["skill"],
                    "kind": row["kind"], "station": row["station"]}
            if ok is None:
                ok = static[shape] = _may_take(taker, slot)
            return ok and _has_room(taker, weeks[pid], slot)

        def order():
            spare = {other: spare_of(other) >= 1 for other in on_roster if other != pid}
            return sorted(
                (index for index, row in enumerate(rows) if spare.get(row["employee"])),
                key=lambda index: (
                    -week(rows[index]["employee"])["hours"], rows[index]["wd"],
                    rows[index]["from"], rows[index]["to"], str(rows[index]["station"])),
            )

        goal = floor_of[pid] if goal is None else goal
        while weeks[pid]["hours"] < goal:
            gap = goal - weeks[pid]["hours"]
            picked = None
            donors_now = order()
            for index in donors_now:
                row = rows[index]
                length = row["to"] - row["from"]
                giver = by_id[row["employee"]]
                if spare_of(giver["id"]) < length:
                    continue
                if giver["days"] is not None and week(giver["id"])["busy"][row["wd"]] \
                        == set(range(row["from"], row["to"])):
                    continue
                if allowed(row, row["from"], row["to"]):
                    picked = (index, length)
                    break
            if picked is None:
                for index in donors_now:
                    row = rows[index]
                    room = min(spare_of(row["employee"]),
                               row["to"] - row["from"] - MIN_SPLIT)
                    for want in (max(gap, MIN_SPLIT), gap):
                        take = int(min(room, want))
                        if take >= 1 and allowed(row, row["to"] - take, row["to"]):
                            picked = (index, take)
                            break
                    if picked:
                        break
            if picked is None:
                return False
            index, take = picked
            row = rows[index]
            start = row["to"] - take
            theirs = weeks[pid]
            _week_take(own(row["employee"]), row["wd"], start, row["to"])
            theirs["hours"] += take
            theirs["busy"][row["wd"]].update(range(start, row["to"]))
            theirs["days"].add(row["wd"])
            moves.append((index, row["employee"], take, take == row["to"] - row["from"]))
            if take == row["to"] - row["from"]:
                rows[index] = dict(row, employee=pid)
            else:
                rows[index] = dict(row, to=start)
                rows.append(dict(row, **{"from": start, "employee": pid}))

        for index, giver, take, entire in moves:
            if entire:
                _hand_over(shifts[index], by_id[giver], taker, state, shifts)
            else:
                _piece_over(shifts[index], by_id[giver], taker, state, shifts, take)
        return True

    def settle_everybody() -> None:
        tried = set()
        while True:
            short = sorted(
                (state[pid]["hours"] - floor_of[pid], str(pid))
                for pid in roster
                if state[pid]["hours"] < floor_of[pid] and pid not in tried
                and (only is None or pid in only)
            )
            if not short:
                break
            pid = short[0][1]
            tried.add(pid)
            if (not settle(by_id[pid]) and by_id[pid].get("hire")
                    and state[pid]["hours"] < PART_TIME_FLOOR):
                settle(by_id[pid], PART_TIME_FLOOR)

    settle_everybody()

    def would_suit(taker, rows) -> bool:
        low, high = taker["band"]
        if not low <= sum(row["to"] - row["from"] for row in rows) <= high:
            return False
        week = _fresh_state()
        for row in sorted(rows, key=lambda r: (r["wd"], r["from"])):
            if not _can_work(taker, week, {
                "from": row["from"], "to": row["to"], "wd": row["wd"],
                "skill": row["skill"], "kind": row["kind"],
                "station": row["station"],
            }):
                return False
            week["hours"] += row["to"] - row["from"]
            week["busy"][row["wd"]].update(range(row["from"], row["to"]))
            week["days"].add(row["wd"])
        return taker["days"] is None or len(week["days"]) == taker["days"]

    for taker in [
        person for person in pool
        if person["band"] and person["addr"] and not state[person["id"]]["hours"]
        and only is None
    ]:
        for giver_id in [pid for pid in roster if not by_id[pid]["band"]]:
            mine = [row for row in shifts if row["employee"] == giver_id]
            if not mine or not would_suit(taker, mine):
                continue
            for row in mine:
                _hand_over(row, by_id[giver_id], taker, state, shifts)
            roster.append(taker["id"])
            roster.remove(giver_id)
            break

    def ceiling_of(person) -> float:
        return (person["band"] or FULL_TIME)[1]

    def keeps_promises(person, week) -> bool:
        return (
            week["hours"] >= floor_of[person["id"]]
            and week["hours"] <= ceiling_of(person)
            and (person["days"] is None or len(week["days"]) <= person["days"])
        )

    def leg(weeks, giver, taker, shift, take) -> bool:
        start = shift["to"] - take
        if not _can_work(taker, dict(weeks[taker["id"]], hours=0.0), {
            "from": start, "to": shift["to"], "wd": shift["wd"],
            "skill": shift["skill"], "kind": shift["kind"],
            "station": shift["station"],
        }):
            return False
        theirs = weeks[taker["id"]]
        _week_take(weeks[giver["id"]], shift["wd"], start, shift["to"])
        theirs["hours"] += take
        theirs["busy"][shift["wd"]].update(range(start, shift["to"]))
        theirs["days"].add(shift["wd"])
        return True

    def can_land(taker, shift, take) -> bool:
        start = shift["to"] - take
        return _can_work(taker, dict(state[taker["id"]], hours=0.0), {
            "from": start, "to": shift["to"], "wd": shift["wd"],
            "skill": shift["skill"], "kind": shift["kind"], "station": shift["station"],
        })

    def share(taker, want) -> bool:
        for shift, donor in donors(taker):
            if shift["wd"] != want:
                continue
            length = shift["to"] - shift["from"]
            take = int(min(length - MIN_SPLIT, max(MIN_SPLIT, length // 2)))
            if take < MIN_SPLIT:
                continue
            owed = max(
                take - (ceiling_of(taker) - state[taker["id"]]["hours"]),
                take - slack(donor),
            )
            offers = [None]
            if owed > 0:
                offers = [
                    (mine, give, by_id[pid])
                    for mine in sorted(
                        (s for s in shifts
                         if s["employee"] == taker["id"] and s["wd"] != want),
                        key=lambda s: (-(s["to"] - s["from"]), s["wd"], s["from"],
                                       str(s["station"])),
                    )
                    for give in [int(min(max(owed, MIN_SPLIT),
                                         (mine["to"] - mine["from"]) - MIN_SPLIT))]
                    if give >= MIN_SPLIT
                    for pid in [donor["id"]] + [
                        other for other in roster
                        if other not in (donor["id"], taker["id"])
                        and state[other]["hours"] > 0
                        and not (by_id[other]["days"] is not None
                                 and len(state[other]["days"]) < by_id[other]["days"])
                    ]
                ]
            if not can_land(taker, shift, take):
                continue
            for offer in offers:
                if offer and not can_land(offer[2], offer[0], offer[1]):
                    continue
                weeks = {pid: _copy_state(state[pid])
                         for pid in {taker["id"], donor["id"]}
                         | ({offer[2]["id"]} if offer else set())}
                if offer and not leg(weeks, taker, offer[2], offer[0], offer[1]):
                    continue
                if not leg(weeks, donor, taker, shift, take):
                    continue
                if not all(keeps_promises(by_id[pid], week)
                           for pid, week in weeks.items()):
                    continue
                if offer:
                    _piece_over(offer[0], taker, offer[2], state, shifts, offer[1])
                _piece_over(shift, donor, taker, state, shifts, take)
                return True
        return False

    moved = True
    while moved:
        moved = False
        for _gap, pid in sorted(
            (len(state[pid]["days"]) - by_id[pid]["days"], str(pid))
            for pid in roster
            if by_id[pid]["days"] is not None
            and len(state[pid]["days"]) < by_id[pid]["days"]
            and (only is None or pid in only)
        ):
            for want in range(7):
                if want in state[pid]["days"]:
                    continue
                if share(by_id[pid], want):
                    moved = True
                    break
            if moved:
                break

    settle_everybody()


def _repair_week(shifts: list, pool: list, state: dict, rostered: set, before: dict,
                 only=None) -> None:
    if not any(shift["employee"] is None for shift in shifts):
        _top_up_short(shifts, pool, state, rostered, only)
        return
    plain_shifts = [dict(shift) for shift in shifts]
    unswapped = {pid: _copy_state(state[pid]) for pid in rostered}
    swapped = _fill_by_exchange(shifts, pool, state, rostered)
    plain_state = None
    if swapped:
        plain_state = {
            pid: unswapped[pid] if pid in unswapped else _copy_state(state[pid])
            for pid in (person["id"] for person in pool)
        }
    _top_up_short(shifts, pool, state, rostered, only)
    if swapped:
        _top_up_short(plain_shifts, pool, plain_state, rostered, only)
        if not _broken(pool, state, before, shifts) <= _broken(
            pool, plain_state, before, plain_shifts
        ):
            shifts[:] = plain_shifts
            state.update(plain_state)


def _fill_week(slots: list, cover_slots: list, pool: list, state: dict, here: dict,
               pins=(), allowed=None, layers=None) -> list:
    by_id = {person["id"]: person for person in pool}
    for row in pins:
        here["rostered"].add(row["employee"])
        _take_over(dict(row), by_id[row["employee"]], state)
    if pins:
        slots, cover_slots = _without_pins(slots, pins), _without_pins(cover_slots, pins)
    allowed = {} if allowed is None else allowed
    for slot in slots + cover_slots:
        shape = _slot_shape(slot)
        if shape not in allowed:
            allowed[shape] = [person for person in pool if _may_take(person, slot)]
    shifts = []
    room = {}
    for group in (slots, cover_slots):
        for slot in _by_fewest_eligible(group, allowed, state, layers):
            if not _take_slot(slot, allowed[_slot_shape(slot)], state, shifts, here, room):
                shifts.append(_open_slot(slot))
    return shifts


def _open_slot(slot: dict) -> dict:
    return {
        "wd": slot["wd"],
        "station": slot["station"],
        "skill": slot["skill"],
        "from": slot["from"],
        "to": slot["to"],
        "employee": None,
        "name": None,
        "hours": slot["to"] - slot["from"],
        "kind": slot["kind"],
        "fromBench": False,
    }


def _demand_driven(shifts: list, pool: list) -> list:
    kinds = {"noshift", "daysoff", "days"}
    wanted = {}
    for person in pool:
        driving = [
            slug for slug in person["demands"] if JOB_DEMANDS[slug][0] in kinds
        ]
        if driving:
            wanted[person["id"]] = (person, driving[0])
    out = []
    for shift in shifts:
        if shift["employee"] not in wanted:
            continue
        person, demand = wanted[shift["employee"]]
        out.append(
            {
                "employee": person["id"],
                "name": person["name"],
                "demand": demand,
                "wd": shift["wd"],
                "from": shift["from"],
                "to": shift["to"],
            }
        )
    return out


def _shift_row(shift: dict, table: dict) -> dict:
    row = {
        "d": shift["wd"],
        "s": table["station"][shift["station"]],
        "f": shift["from"],
        "t": shift["to"],
        "p": table["person"].get(shift["employee"]),
    }
    if shift["kind"] != "serve":
        row["k"] = shift["kind"]
    return row


def _schedule_demands(person: dict | None) -> list:
    return [slug for slug in (person or {}).get("demands") or ()
            if DEMAND_SCOPE.get(JOB_DEMANDS.get(slug, (None,))[0]) == "schedule"]


def _index_table(posts: list, station_rows, person_rows, people: dict) -> dict:
    stations, station_index = [], {}

    def station(post_id, name=None, skill=None, rate=None):
        if post_id not in station_index:
            station_index[post_id] = len(stations)
            stations.append(
                {"id": post_id, "name": name, "skill": skill, "rate": rate}
            )
        return station_index[post_id]

    for post in posts:
        station(
            post["id"],
            post.get("name"),
            post.get("skill") or (COVER_STATIONS.get(post.get("slug")) or (None, None))[1],
            post.get("rate"),
        )
    for rows in station_rows:
        for row in rows:
            station(row["station"])

    seen = [
        row["employee"]
        for rows in person_rows
        for row in rows
        if row.get("employee") is not None
    ]
    order = sorted(
        dict.fromkeys(seen),
        key=lambda pid: ((people.get(pid) or {}).get("name") or "", str(pid)),
    )
    person_index = {pid: index for index, pid in enumerate(order)}
    return {
        "stations": stations,
        "station": station_index,
        "people": [
            {"id": pid, "name": (people.get(pid) or {}).get("name"),
             **({"demands": held} if (held := _schedule_demands(people.get(pid))) else {})}
            for pid in order
        ],
        "person": person_index,
    }


def _current_cost(current: dict, wage_of: dict) -> float:
    return sum(
        (row["to"] - row["from"]) * wage_of.get(row["employee"], 0.0)
        for row in current["list"]
    )


def _plan_world(save: Save, staff: list) -> dict:
    people = _plan_people(save, staff)
    return {
        "people": people,
        "state": {pid: _fresh_state() for pid in people},
        "bench": [people[pid] for pid in _in_order(people)
                  if not people[pid]["addr"] and not people[pid]["training"] and not people[pid].get("wageUnavailable")],
    }


@contextlib.contextmanager
def _collector_paused():
    was = gc.isenabled()
    gc.disable()
    try:
        yield
    finally:
        if was:
            gc.enable()


_PLAN_FAILURES_SAID: set = set()


def _plan_failed(exc: BaseException, what: str) -> str:
    error = f"{type(exc).__name__}: {exc}{_raised_at(exc)}"
    if error not in _PLAN_FAILURES_SAID:
        _PLAN_FAILURES_SAID.add(error)
        print(f"could not plan {what}: {error}", file=sys.stderr, flush=True)
        if sys.platform != "emscripten":
            traceback.print_exception(type(exc), exc, exc.__traceback__, file=sys.stderr)
    return error


def _staffing(
    save: Save,
    names: Names,
    businesses: list,
    grids: list,
    staff: list,
    base_promotion: float,
    world: dict | None = None,
) -> list:
    by_key = {b["key"]: b for b in businesses}
    buildings = {
        site_key(_address_of(b, strict=True)): b
        for b in save.items(save.root.get("BuildingRegistrations"))
        if b.get("RentedByPlayer")
    }
    world = world or _plan_world(save, staff)
    people = world["people"]
    bench = list(world["bench"])
    everyone_on_bench = list(bench)
    curves = load_demand_curves()
    table = load_buildings(save)
    caps = _door_caps(names)

    state = world["state"]
    planned = sorted(
        (
            (by_key[grid["key"]], buildings[grid["key"]], grid)
            for grid in grids
            if grid["key"] in by_key
            and by_key[grid["key"]]["status"] == "retail"
            and grid["key"] in buildings
        ),
        key=lambda row: (row[0]["name"] or "", row[0]["key"]),
    )

    def failed(business, error):
        return {
            "key": business["key"],
            "name": business["name"],
            "typeSlug": business["typeSlug"],
            "failed": True,
            "error": error,
        }

    sites, mod_blocked = [], []
    for business, building, grid in planned:
        issues = _mod_staffing_issues(save, business, building, staff, grid["open"])
        if issues:
            mod_blocked.append(_mod_staffing_blocked(business, issues))
            continue
        scratch = {
            person["id"]: _copy_state(state[person["id"]])
            for person in _site_pool(people, business, bench)
        }
        try:
            site = _plan_site(save, names, business, building, grid, people,
                              list(bench), scratch, curves, table, base_promotion, caps)
        except Exception as exc:
            sites.append((business, _plan_failed(exc, f"the staffing of {business['key']}")))
            continue
        sites.append((business, site))
        if _opens_first(site, business):
            state.update({pid: entry for pid, entry in scratch.items() if people[pid]["addr"]})
            continue
        state.update(scratch)
        taken = {p["id"] for p in site["took"]}
        bench = [person for person in bench if person["id"] not in taken]

    def live(entry):
        business, site = entry[1]
        if isinstance(site, str):
            return 1
        grid = site["grid"]
        opens = [wd for wd in range(7) if grid["open"][wd]]
        thin = not opens or min(grid["weeks"][wd] for wd in opens) < HOUR_WEEKS_THIN
        return 0 if (
            (thin and site["run"] < DEMAND_RUN_DAYS)
            or (_open_all_hours(grid["open"]) and _full_cover_in_game(
                site["current"]["list"], grid["stations"], grid["open"]))
        ) else 1

    left = list(bench)
    shared = {person["id"]: _copy_state(state[person["id"]]) for person in left}
    out = [None] * len(sites)
    for index, (business, site) in sorted(enumerate(sites), key=lambda e: (live(e), e[0])):
        if isinstance(site, str):
            out[index] = failed(business, site)
            continue
        mine = {p["id"] for p in site["took"]}
        free = {p["id"] for p in left}
        site_bench = [p for p in everyone_on_bench if p["id"] in mine or p["id"] in free]
        scratch = {pid: _copy_state(entry) for pid, entry in site["before"].items()
                   if pid not in free}
        scratch.update({pid: _copy_state(shared[pid]) for pid in free})
        opened_scratch = {pid: _copy_state(entry) for pid, entry in scratch.items()}
        grid = site["grid"]
        offered = any(s["skill"] for s in grid["stations"]) and any(grid["open"])
        try:
            full = _place_week(
                grid, _full_need(grid), ALL_DAY_OPEN, site["coverPosts"],
                site["own"] + site_bench, people, business, site_bench, scratch,
                current=site["current"]["list"],
                keep=_open_all_hours(grid["open"]), layered=True,
            )
            if not offered:
                opened = None
            elif _open_is_full(site):
                opened = _copy_week(full)
            else:
                opened = _place_week(
                    grid, _open_need(site), grid["open"], site["coverPosts"],
                    site["own"] + site_bench, people, business, site_bench, opened_scratch,
                    current=site["current"]["list"], keep=True,
                )
            row = _finish_site(site, full, names, people, opened)
            issues = ba_economy.staffing_issues(save, _address_of(site["building"]), ALL_DAY_OPEN)
            if issues:
                row["fullCover"] = _mod_staffing_blocked(business, issues)
        except Exception as exc:
            out[index] = failed(business, _plan_failed(exc, f"the full cover of {business['key']}"))
            continue
        if opened is not None and _opens_first(site, business):
            drawn = {p["id"] for p in opened["took"]}
            for pid in drawn & free:
                shared[pid] = opened_scratch[pid]
            left = [person for person in left if person["id"] not in drawn]
        out[index] = row
    state.update(shared)
    world["bench"] = left
    return out + mod_blocked


def _mod_staffing_issues(save, business, building, staff, opening=None):
    if ba_economy.report(save, "rlo") is None:
        return []
    addr = _address_of(building)
    issues = ba_economy.staffing_issues(save, addr, opening)
    if any(p.get("wageUnavailable") for p in staff if p.get("addr") == addr):
        issues.append("ordinary-wage-unavailable")
    if business.get("promotionUnavailable") and business.get("status") in ("retail", "office"):
        issues.append("promotion-observation-unavailable")
    return list(dict.fromkeys(issues))


def _mod_staffing_blocked(business, issues):
    return {"key": business["key"], "name": business["name"], "typeSlug": business["typeSlug"],
            "failed": True, "unavailable": "modCompatibility", "modReasons": issues}


def _opens_first(site: dict, business: dict) -> bool:
    grid = site["grid"]
    offered = any(s["skill"] for s in grid["stations"]) and any(grid["open"])
    return offered and (site["run"] < DEMAND_RUN_DAYS or not business.get("staff"))


def _open_is_full(site: dict) -> bool:
    return (site["run"] >= DEMAND_RUN_DAYS and _open_all_hours(site["grid"]["open"])
            and not any(_station_layers(site["grid"], site["coverPosts"]).values()))


def _copy_week(week: dict) -> dict:
    shifts = [dict(shift) for shift in week["shifts"]]
    twin = {id(old): new for old, new in zip(week["shifts"], shifts)}
    return dict(
        week,
        shifts=shifts,
        headcount={skill: dict(entry) for skill, entry in week["headcount"].items()},
        hireWeeks={
            skill: [dict(hire, slots=[twin[id(s)] for s in hire["slots"]],
                         busy=[set(hours) for hours in hire["busy"]]) for hire in hires]
            for skill, hires in week["hireWeeks"].items()
        },
    )


def _open_need(site: dict) -> dict:
    if site["run"] >= DEMAND_RUN_DAYS:
        return _full_need(site["grid"])
    return _open_floor(site["need"], site["grid"])


def _open_floor(need: dict, grid: dict) -> dict:
    stations = collections.Counter(_station_role(s) for s in grid["stations"])
    out = {}
    for skill, row in need.items():
        count = stations.get(skill, 0)
        cells = [list(day) for day in row["need"]]
        basis = [list(day) for day in row["basis"]]
        for wd in range(7):
            for start, end in grid["open"][wd]:
                for hour in range(max(0, start), min(24, end)):
                    if count and basis[wd][hour] == "none":
                        cells[wd][hour] = count
                        basis[wd][hour] = "open"
        out[skill] = dict(row, need=cells, basis=basis)
    return out


def _full_need(grid: dict) -> dict:
    out = {}
    for role in grid["roles"]:
        count = sum(1 for s in grid["stations"] if _station_role(s) == _role_key(role))
        out[_role_key(role)] = {
            "need": [[count] * 24 for _ in range(7)],
            "basis": [["full"] * 24 for _ in range(7)],
        }
    return out


ALL_DAY_OPEN = [[[0, 24]] for _ in range(7)]


FACTORY_SKILL = "ba:skill_factoryworker"
FACTORY_RUN_START = 6


def _factory_run_start(hours: int, pool: list) -> int:
    if hours >= 24:
        return 0
    best = None
    for start in range(0, 25 - hours):
        score = sum(
            1
            for low, high in _cut_run(start, start + hours)
            for person in pool
            if not any(a < high and low < b for a, b in person["blackouts"])
        )
        rank = (-score, abs(start - FACTORY_RUN_START), start)
        if best is None or rank < best[0]:
            best = (rank, start)
    return best[1]


def _factory_staffing(save: Save, names, businesses: list, factories: dict, staff: list,
                      detail: bool = False, world: dict | None = None,
                      posts: dict | None = None) -> dict:
    sites = factories.get("sites", [])
    posts_of = _take_posts(factories) if posts is None else posts
    world = world or _plan_world(save, staff)
    people = world["people"]
    label = names.label(FACTORY_SKILL) if names else FACTORY_SKILL
    buildings = {
        site_key(_address_of(b)): b
        for b in save.items(save.root.get("BuildingRegistrations"))
        if isinstance(b, dict)
    }
    out = {mode: [] for mode in SIZING_MODES}
    for site in sites:
        business = businesses[site["s"]]
        if site.get("streetFoodRestricted"):
            for mode in SIZING_MODES:
                out[mode].append({"key": business["key"], "name": business["name"],
                                  "typeSlug": business["typeSlug"], "failed": True,
                                  "unavailable": "streetFood"})
            continue
        building = buildings.get(business["key"])
        issues = _mod_staffing_issues(save, business, building or {}, staff, _open_hours(save, building or {}))
        if issues:
            for mode in SIZING_MODES:
                out[mode].append(_mod_staffing_blocked(business, issues))
            continue
        pool = [p for p in _site_pool(people, business, world["bench"])
                if _usable(p, FACTORY_SKILL, "serve")]
        workers = [
            p for p in staff
            if p["addr"] and site_key(p["addr"]) == business["key"]
            and p["skill"] == FACTORY_SKILL
        ]
        wage_day = money(sum(p["daily"] for p in workers) / len(workers)) if workers else 0.0
        drawn = set()
        rows = {}
        for mode in SIZING_MODES:
            if mode == "dem" and any(line.get("demandApproximate") for line in site["lines"]):
                rows[mode] = {"key": business["key"], "s": site["s"], "name": business["name"],
                              "failed": True, "unavailable": "demandApproximate"}
                continue
            twin = next((other for other in rows if _factory_hours(site, other)
                         == _factory_hours(site, mode)), None)
            try:
                if twin is not None:
                    row = copy.deepcopy(rows[twin])
                else:
                    row = _factory_site_plan(save, building, site, business, posts_of, pool,
                                             people, mode, label, names, wage_day, world["state"])
            except Exception as exc:
                row = {"key": business["key"], "s": site["s"], "name": business["name"],
                       "failed": True,
                       "error": _plan_failed(exc, f"the {mode} staffing of factory {business['key']}")}
            rows[mode] = row
        for mode in SIZING_MODES:
            row = rows[mode]
            if row is not None and not detail and not row.get("failed"):
                for field in ("placed", "shortHours"):
                    row.pop(field, None)
            if row is not None:
                drawn.update(row.pop("_took", ()))
                out[mode].append(row)
        world["bench"] = [p for p in world["bench"] if p["id"] not in drawn]
    return out


def _factory_hours(site: dict, mode: str) -> list:
    return ([line["needHours"][mode] for line in site["lines"]]
            + [24 if mode == "cap" or not line.get("hoursNow") else line["hoursNow"]
               for line in site.get("unnamed", []) if line.get("rid") is not None])


STEP_DOWN_MISSES = 3


def _fewest_covering(place, low: int, high: int) -> dict:
    weeks = {}

    def covers(count):
        if count not in weeks:
            weeks[count] = place(count)
        return all(shift["employee"] is not None for shift in weeks[count]["shifts"])

    missed, best, count, stride = low - 1, None, low, 1
    while count < high:
        if covers(count):
            best = count
            break
        missed, count, stride = count, min(high, count + stride), stride * 2
    top = high if best is None else best
    while top - missed > 1:
        middle = (missed + top) // 2
        if covers(middle):
            top = best = middle
        else:
            missed = middle
    count, misses = top - 1, 0
    while count >= low and misses < STEP_DOWN_MISSES:
        if covers(count):
            best, misses = count, 0
        else:
            misses += 1
        count -= 1
    if best is None:
        covers(high)
        return weeks[high]
    return weeks[best]


def _factory_site_plan(save, building, site, business, posts_of, pool, people, mode, label,
                       names, wage_day, state=None):
    stations, runs, lines, idle = [], {}, [], []
    unnamed_machines = 0
    todo = [(line, posts_of.get(("line", site["s"], i)) or [], line["needHours"][mode], line["item"], False)
            for i, line in enumerate(site["lines"])]
    for i, line in enumerate(site.get("unnamed", [])):
        if line.get("rid") is None:
            continue
        now = line.get("hoursNow") or 0
        todo.append((line, posts_of.get(("unnamed", site["s"], i)) or [],
                     24 if mode == "cap" or not now else now,
                     msg("sp.py.factory.unnamed", "{workstation}, recipe not named",
                         workstation=tok(line.get("workstationKey"), line["workstation"])), True))
    for line, posts, hours, item, unnamed in todo:
        if posts and not hours:
            idle.extend({"id": post, "skill": FACTORY_SKILL, "rate": 1,
                         "name": f"{item}, position {position}"}
                        for position, post in zip(line["slots"], posts))
        if not posts or not hours:
            continue
        if unnamed:
            unnamed_machines += len(posts)
        start = _factory_run_start(hours, [p for p in pool if p["addr"]] or pool)
        for position, post in zip(line["slots"], posts):
            runs[len(stations)] = [set(range(start, start + hours)) for _ in range(7)]
            stations.append({"id": post, "skill": FACTORY_SKILL, "rate": 1,
                             "name": msg("sp.py.factory.station", "{item}, position {slot}",
                                         item=plain(item), slot=position, item_name=item)})
        lines.append({
            "slug": line.get("slug"), "item": item, "machines": line["machines"],
            "hoursNow": line.get("hoursNow"), "hours": hours, "from": start, "to": start + hours,
            "cuts": [list(cut) for cut in _cut_run(start, start + hours)],
            **({"unnamed": True} if unnamed else {}),
        })
    idle.extend({"id": m["id"], "skill": FACTORY_SKILL, "rate": 1,
                 "name": msg("sp.py.factory.station", "{item}, position {slot}",
                             item=plain(m["item"]), slot=m["slot"], item_name=m["item"])}
                for m in posts_of.get(("off", site["s"]), []))
    if not lines:
        return None
    grid = {"roles": [{"skill": FACTORY_SKILL, "label": label}], "stations": stations}
    need = {FACTORY_SKILL: {
        "need": [[sum(1 for days in runs.values() if hour in days[wd]) for hour in range(24)]
                 for wd in range(7)],
        "stations": runs,
    }}
    pieces = [cut for line in lines for cut in line["cuts"]]
    current = (
        _current_roster(save, building, {s["id"]: dict(s, slug=None) for s in stations + idle})
        if building is not None else {"shifts": 0, "fragments": 0, "list": []}
    )
    ranked = sorted(
        enumerate(pool),
        key=lambda entry: (
            not entry[1]["addr"],
            sum(1 for low, high in pieces for a, b in entry[1]["blackouts"]
                if a < high and low < b),
            entry[1]["weekendsOff"],
            entry[1]["days"] is not None,
            entry[0],
        ),
    )
    ranked = [person for _index, person in ranked]
    needed = sum(len(hours) for days in runs.values() for hours in days)

    def place(count):
        trial = ranked[:count]
        trial_state = {
            person["id"]: _copy_state(state[person["id"]]) if state else _fresh_state()
            for person in trial
        }
        return _place_week(grid, need, ALL_DAY_OPEN, [], trial, people, business,
                           [p for p in trial if not p["addr"]], trial_state,
                           current=current["list"], hires=count == len(ranked))

    week = _fewest_covering(place, min(math.ceil(needed / FULL_TIME[1]), len(ranked)), len(ranked))
    table = _index_table(stations + idle, (week["shifts"], current["list"]),
                         (current["list"], week["shifts"], week["shortHours"], week["placed"]),
                         people)
    count = week["headcount"][FACTORY_SKILL]
    worked = {shift["employee"] for shift in week["shifts"] if shift["employee"] is not None}
    own = {p["id"] for p in pool if p["addr"]}
    took = [p for p in pool if not p["addr"] and p["id"] in worked]
    headcount = {"needed": count["needed"], "min": count["min"], "have": len(own) + len(took),
                 "spare": len(own - worked), "hire": count["hire"]}
    workers = headcount["hire"] - headcount["spare"]
    week["spareIds"] = _in_order(own - worked)
    week["spareSkills"] = {pid: [FACTORY_SKILL] for pid in week["spareIds"]}
    return {
        "key": business["key"],
        "s": site["s"],
        "name": business["name"],
        "lines": lines,
        "headcount": headcount,
        "wageDay": wage_day,
        "delta": {"workers": workers, "perDay": money(workers * wage_day)},
        **({"unnamedMachines": unnamed_machines} if unnamed_machines else {}),
        "stations": table["stations"],
        "people": table["people"],
        "shifts": [_shift_row(shift, table) for shift in week["shifts"]],
        "current": {
            "shifts": current["shifts"],
            "fragments": current["fragments"],
            "list": [_shift_row(r, table) for r in current["list"]],
        },
        "placed": [
            {"p": table["person"][r["employee"]], "demand": r["demand"],
             "label": names.label(r["demand"]) if names else r["demand"],
             "wd": r["wd"], "from": r["from"], "to": r["to"]}
            for r in week["placed"]
        ],
        "shortHours": [
            {"p": table["person"][r["employee"]], "hours": r["hours"], "min": r["min"],
             "planned": r["planned"]}
            for r in week["shortHours"]
        ],
        "addPeople": _add_people(week, people, names),
        "_hire": _hire_fields(week),
        "_took": [p["id"] for p in took],
    }


DEMAND_RUN_DAYS = 9


def _days_open(save: Save, building: dict) -> int:
    today = save.root.get("Day")
    served, held = [], []
    for entry in save.items(building.get("orderHistory")):
        number = entry.get("dayNumber")
        if number is None or (today is not None and number >= today):
            continue
        held.append(number)
        if save.items(entry.get("hourReports")):
            served.append(number)
    if not held:
        return 0
    end = today if today is not None else max(held) + 1
    return end - min(served) if served else 0


def _open_day_average(save: Save, building: dict, slots: list) -> list:
    today = save.root.get("Day")
    entries = []
    for entry in save.items(building.get("orderHistory")):
        number = entry.get("dayNumber")
        if number is None or (today is not None and number >= today):
            continue
        entries.append((number, save.items(entry.get("hourReports"))))
    served = [number for number, reports in entries if reports]
    sums = [[0.0] * 24 for _ in range(7)]
    days = [0] * 7
    for number, reports in entries:
        wd = number % 7
        if not served or number < min(served) or not slots[wd]:
            continue
        days[wd] += 1
        for report in reports:
            hour = report.get("hour")
            if hour is not None and 0 <= hour < 24:
                sums[wd][hour] += report.get("customers", 0) or 0
    return [
        [round(total / days[wd], 1) for total in sums[wd]] if days[wd] else [0.0] * 24
        for wd in range(7)
    ]


def _run_measured(grid: dict, run: int, daily: list | None = None) -> dict:
    if run < DEMAND_RUN_DAYS:
        return grid
    customers = [
        [0.0 if value is None else value for value in row] for row in grid["customers"]
    ]
    for wd in range(7):
        if daily is not None:
            customers[wd] = list(daily[wd])
    return dict(grid, thin=[False] * 7, customers=customers)


def _unmeasured(grid: dict, run: int) -> list:
    if run < DEMAND_RUN_DAYS:
        return [[] for _ in range(7)]
    return [
        sorted(
            hour
            for start, end in grid["open"][wd]
            for hour in range(max(0, start), min(24, end))
            if grid["customers"][wd][hour] is None
        )
        for wd in range(7)
    ]


def _demand_data_complete(run, week, grid, in_game) -> bool:
    if not in_game or run < DEMAND_RUN_DAYS:
        return False
    return _serving_hours(week["shifts"]) < _own_full_hours(grid)


def _own_full_hours(grid: dict) -> int:
    opened = sum(
        len({hour for start, end in grid["open"][wd] for hour in range(max(0, start), min(24, end))})
        for wd in range(7)
    )
    return opened * len(grid["stations"])


def _open_all_hours(slots: list) -> bool:
    return all(
        {hour for start, end in slots[wd] for hour in range(max(0, start), min(24, end))}
        == set(range(24))
        for wd in range(7)
    )


def _full_cover_in_game(current: list, stations: list, slots: list) -> bool:
    opened = {
        (wd, hour)
        for wd in range(7)
        for start, end in slots[wd]
        for hour in range(max(0, start), min(24, end))
    }
    if not stations or not opened:
        return False
    covered = {station["id"]: set() for station in stations}
    for row in current:
        if row["kind"] == "serve" and row["station"] in covered:
            covered[row["station"]].update(
                (row["wd"], hour) for hour in range(row["from"], row["to"])
            )
    return all(opened <= hours for hours in covered.values())


def _serving_hours(shifts: list) -> int:
    return sum(s["to"] - s["from"] for s in shifts if s["kind"] == "serve")


def _place_week(grid, need, slots_open, cover_posts, pool, people, business, bench, state,
                groups=None, current=None, hires=True, fixed=None, keep=False,
                layered=False) -> dict:
    args = (grid, need, slots_open, cover_posts, pool, people, business, bench)
    kwargs = {"groups": groups, "current": current, "hires": hires, "fixed": fixed,
              "keep": keep, "layered": layered}
    kept = {pid: _copy_state(entry) for pid, entry in state.items()}
    week = _place_cut_week(*args, state, **kwargs)
    week.pop("snapMoved")
    cuts = _blackout_cuts(week, pool)
    if not cuts:
        return week
    best = None
    for snap in (True, False):
        trial = {pid: _copy_state(entry) for pid, entry in kept.items()}
        other = _place_cut_week(*args, trial, cuts=cuts, snap=snap, **kwargs)
        moved = other.pop("snapMoved")
        if _week_rank(other) < _week_rank(best[0] if best else week):
            best = (other, trial)
        if not moved:
            break
    if best is None:
        return week
    state.clear()
    state.update(best[1])
    return best[0]


def _blackout_cuts(week: dict, pool: list) -> dict:
    open_roles = {(s["skill"], s["kind"]) for s in week["shifts"] if s["employee"] is None}
    if not open_roles:
        return {}
    cuts, useful = collections.defaultdict(set), {}
    for person in pool:
        if not person["blackouts"]:
            continue
        for skill in {skill for skill, kind in open_roles if _usable(person, skill, kind)}:
            for low, high in person["blackouts"]:
                cuts[skill].update((low, high))
    for shift in week["shifts"]:
        points = cuts.get(shift["skill"])
        if points:
            inside = {p for p in points if shift["from"] < p < shift["to"]}
            if inside:
                cuts[shift["skill"]] = points - inside
                useful.setdefault(shift["skill"], set()).update(inside)
    return useful



def _week_rank(week: dict) -> tuple:
    return (
        sum(entry["hire"] for entry in week["headcount"].values()),
        sum(s["to"] - s["from"] for s in week["shifts"] if s["employee"] is None),
        len(week["shortHours"]) + len(week["shortDays"]),
        len(week["shifts"]),
    )


def _place_cut_week(grid, need, slots_open, cover_posts, pool, people, business, bench, state,
                    groups=None, current=None, hires=True, fixed=None, cuts=None,
                    snap=True, keep=False, layered=False) -> dict:
    _progress()
    ctx = {
        "grid": grid, "need": need, "slots_open": slots_open, "cover_posts": cover_posts,
        "pool": pool, "people": people, "business": business, "bench": bench,
        "state": state, "groups": groups, "current": current, "hires": hires,
        "fixed": fixed or [], "cuts": cuts, "snap": snap, "keep": keep,
        "layers": _station_layers(grid, cover_posts) if layered else None,
        "snap_moved": False,
    }
    _week_a_cover(ctx)
    _week_b_cut(ctx)
    _week_f_cover_slots(ctx)
    _week_c_headcount(ctx)
    _week_d_place(ctx)
    return _week_e_residue(ctx)


def _station_layers(grid: dict, cover_posts: list) -> dict:
    layers, seen = {}, collections.Counter()
    for post in grid["stations"]:
        role = _station_role(post)
        layers[post["id"]] = seen[("serve", role)]
        seen[("serve", role)] += 1
    for post in cover_posts:
        role = COVER_STATIONS[post["slug"]]
        layers[post["id"]] = seen[role]
        seen[role] += 1
    return layers


def _layer_gaps(shifts: list) -> dict:
    lines = collections.defaultdict(collections.Counter)
    worked = collections.defaultdict(collections.Counter)
    for s in shifts:
        role = (s["skill"], s["kind"])
        cells = [(s["wd"], hour) for hour in range(s["from"], s["to"])]
        lines[role].update(cells)
        if s["employee"] is not None:
            worked[role].update(cells)
    out = {}
    for role, wanted in lines.items():
        short = [0] * max(wanted.values())
        for cell, count in wanted.items():
            for k in range(worked[role][cell], count):
                short[k] += 1
        out[role] = tuple(short)
    return out


def _no_layer_lost(week: dict, plain: dict) -> bool:
    for role in set(week) | set(plain):
        mine, theirs = week.get(role, ()), plain.get(role, ())
        width = max(len(mine), len(theirs))
        if mine + (0,) * (width - len(mine)) > theirs + (0,) * (width - len(theirs)):
            return False
    return True


def _lift_layers(shifts: list, pool: list, state: dict, layers: dict) -> int:
    by_id = {person["id"]: person for person in pool}
    layer = lambda s: layers.get(s["station"], 0)  # noqa: E731
    clock = lambda s: (s["wd"], s["from"], s["to"], str(s["station"]))  # noqa: E731
    moved = 0
    for hole in sorted((s for s in shifts if s["employee"] is None),
                       key=lambda s: (layer(s), clock(s))):
        if hole["employee"] is not None:
            continue
        level = layer(hole)
        shapes = collections.defaultdict(list)
        for s in shifts:
            if s["employee"] in by_id and s["skill"] == hole["skill"] and s["kind"] == hole["kind"]:
                shapes[_slot_shape(s)].append(s)
        tops = sorted(
            (max(rows, key=lambda s: (layer(s), clock(s))) for rows in shapes.values()),
            key=lambda s: (-layer(s), clock(s)),
        )
        for top in tops:
            if layer(top) <= level:
                break
            done = False
            for given in sorted(shapes[_slot_shape(top)], key=lambda s: (-layer(s), clock(s))):
                person = by_id[given["employee"]]
                week = state[person["id"]]
                trial = _week_without(week, given)
                if not (_may_take(person, hole) and _has_room(person, trial, hole)
                        and _keeps_floors(person, week, trial, hole)):
                    continue
                _week_off(given, person, state, shifts)
                _take_over(hole, person, state)
                if given is not top:
                    other = by_id[top["employee"]]
                    _week_off(top, other, state, shifts)
                    _take_over(given, other, state)
                moved += 1
                done = True
                break
            if done:
                break
    return moved


def _week_a_cover(ctx: dict) -> None:
    grid, need, slots_open = ctx["grid"], ctx["need"], ctx["slots_open"]
    open_hours = [
        sorted({hour for start, end in slots_open[wd] for hour in range(start, end)})
        for wd in range(7)
    ]
    wanted, role_wages = {}, {}
    site_pool = _site_pool(ctx["people"], ctx["business"], ctx["bench"])
    for role in grid["roles"]:
        skill, role_key = role["skill"], _role_key(role)
        posts = [s for s in grid["stations"] if _station_role(s) == role_key]
        role_wages[role_key] = _role_wage(site_pool, skill)
        stations = need[role_key].get("stations")
        wanted[role_key] = {
            index: [set(hours) for hours in days] for index, days in stations.items()
        } if stations else _cover_runs(
            need[role_key]["need"], [s["rate"] for s in posts], open_hours
        )
    required = sum(
        len(days[wd])
        for by_index in wanted.values()
        for days in by_index.values()
        for wd in range(7)
    )
    budget = required * SLACK_SHARE
    slack_hours, slack_cost = _bridge_troughs(
        wanted, role_wages, budget, slots_open
    )
    ctx["open_hours"] = open_hours
    ctx["wanted"] = wanted
    ctx["slack"] = (slack_hours, slack_cost, budget)


def _week_cut_piece(ctx: dict, start: int, end: int, skill) -> list:
    points = (ctx["cuts"] or {}).get(skill)
    pieces = _cut_at(start, end, points, ctx["snap"])
    if points and ctx["snap"] and not ctx["snap_moved"]:
        ctx["snap_moved"] = pieces != _cut_at(start, end, points, False)
    return pieces


def _week_b_cut(ctx: dict) -> None:
    grid = ctx["grid"]
    slots = []
    for role in grid["roles"]:
        skill, role_key = role["skill"], _role_key(role)
        posts = [s for s in grid["stations"] if _station_role(s) == role_key]
        for index, days in ctx["wanted"][role_key].items():
            post = posts[index]
            for wd in range(7):
                for start, end in _runs(days[wd]):
                    for cut_start, cut_end in _week_cut_piece(ctx, start, end, skill):
                        slots.append(
                            {
                                "wd": wd,
                                "station": post["id"],
                                "skill": skill,
                                "from": cut_start,
                                "to": cut_end,
                                "kind": "serve",
                            }
                        )
    ctx["slots"] = slots


def _week_f_cover_slots(ctx: dict) -> None:
    cover_slots = []
    for post in ctx["cover_posts"]:
        kind, skill = COVER_STATIONS[post["slug"]]
        for wd in range(7):
            for start, end in _runs(ctx["open_hours"][wd]):
                for cut_start, cut_end in _week_cut_piece(ctx, start, end, skill):
                    cover_slots.append(
                        {
                            "wd": wd,
                            "station": post["id"],
                            "skill": skill,
                            "from": cut_start,
                            "to": cut_end,
                            "kind": kind,
                        }
                    )
    ctx["cover_slots"] = cover_slots


def _week_c_headcount(ctx: dict) -> None:
    headcount = {}
    for group in (ctx["slots"], ctx["cover_slots"]):
        for slot in group:
            entry = headcount.setdefault(
                slot["skill"],
                {"kind": slot["kind"], "needed": 0, "min": 0, "max": 0,
                 "have": 0, "spare": 0, "hire": 0, "hireHours": 0},
            )
            entry["needed"] += slot["to"] - slot["from"]
    for entry in headcount.values():
        entry["min"] = math.ceil(entry["needed"] / FULL_TIME[1])
        entry["max"] = entry["needed"] // FULL_TIME[0]
    ctx["headcount"] = headcount


def _week_d_place(ctx: dict) -> None:
    grid, cover_posts, pool, state = ctx["grid"], ctx["cover_posts"], ctx["pool"], ctx["state"]
    current, fixed, slots, cover_slots = ctx["current"], ctx["fixed"], ctx["slots"], ctx["cover_slots"]
    before = {
        person["id"]: (
            state[person["id"]]["hours"],
            len(state[person["id"]]["days"]),
        )
        for person in pool
    }
    for row in fixed:
        entry = state.get(row["employee"])
        if entry is not None:
            entry["hours"] += row["to"] - row["from"]
            entry["busy"][row["wd"]].update(range(row["from"], row["to"]))
            entry["days"].add(row["wd"])
            entry["stations"].add((row["station"], row["wd"]))
    roles_here = list(dict.fromkeys((role["skill"], "serve") for role in grid["roles"]))
    roles_here += [
        (COVER_STATIONS[post["slug"]][1], COVER_STATIONS[post["slug"]][0])
        for post in cover_posts
    ]
    flex = {
        person["id"]: sum(1 for skill, kind in roles_here if _usable(person, skill, kind))
        for person in pool
    }
    owned = {s["id"] for s in grid["stations"]} | {post["id"] for post in cover_posts}
    now = _weeks_now([row for row in current or () if row["station"] in owned] + fixed, pool)
    planned_roles = {(slot["skill"], slot["kind"]) for slot in slots + cover_slots}
    fixed_people = {row["employee"] for row in fixed}
    protected = [
        person for person in pool
        if person["id"] in now and (person["band"] or person["days"] is not None)
        and (person["id"] in fixed_people or any(_usable(person, skill, kind) for skill, kind in planned_roles))
    ]
    standing = [
        row for row in current or ()
        if row["station"] in owned and row.get("employee") in now
    ] if ctx["keep"] and ctx["hires"] else []
    role_keys = {s["id"]: ("serve", _station_role(s)) for s in grid["stations"]}
    role_keys.update({post["id"]: COVER_STATIONS[post["slug"]] for post in cover_posts})
    ctx.update(
        before=before, roles_here=roles_here, flex=flex, now=now, protected=protected,
        fixed_people=fixed_people, role_keys=role_keys,
        by_id={person["id"]: person for person in pool},
        start={pid: _copy_state(state[pid]) for pid in before} if protected or standing else None,
        keys=set(state),
    )

    shifts, hire_weeks, here = _week_d_fill(ctx, [])
    dropped, missing = _waiting_drops(shifts, standing, role_keys) if standing else ([], 0)
    if dropped:
        start, keys = ctx["start"], ctx["keys"]
        plain = _week_d_snapshot(ctx, shifts, hire_weeks, here)
        here_ids, bench_ids, hired = _week_d_who(ctx, shifts, hire_weeks)
        short_roles = {role_keys.get(row["station"]) for row in dropped}
        tries = [
            [row for row in standing
             if row["employee"] in here_ids and role_keys.get(row["station"]) in short_roles],
            [row for row in dropped if row["employee"] in here_ids],
        ]
        kept = None
        gaps = _layer_gaps(shifts) if ctx["layers"] else None
        for index, held in enumerate(tries):
            if not held or (index and held == tries[0]):
                continue
            for pid, entry in start.items():
                state[pid] = _copy_state(entry)
            for pid in set(state) - keys:
                del state[pid]
            shifts, hire_weeks, here = _week_d_fill(ctx, held)
            now_here, now_bench, now_hired = _week_d_who(ctx, shifts, hire_weeks)
            short = _waiting_drops(shifts, standing, role_keys)[1]
            if (now_here <= here_ids and now_bench == bench_ids and now_hired <= hired
                    and short < missing
                    and (gaps is None or _no_layer_lost(_layer_gaps(shifts), gaps))):
                kept = _week_d_snapshot(ctx, shifts, hire_weeks, here)
                break
        shifts, hire_weeks, here = _week_d_restore(ctx, kept or plain)
    shifts.sort(
        key=lambda s: (s["wd"], s["from"], s["to"], str(s["station"]), str(s["employee"]))
    )
    ctx["shifts"] = shifts
    ctx["hire_weeks"] = hire_weeks


def _week_d_fill(ctx: dict, held: list) -> tuple:
    grid, pool, state, before = ctx["grid"], ctx["pool"], ctx["state"], ctx["before"]
    slots, cover_slots, start = ctx["slots"], ctx["cover_slots"], ctx["start"]
    role_keys, by_id, now = ctx["role_keys"], ctx["by_id"], ctx["now"]
    pins, kept, allowed = [], [], {}
    if held:
        pins = _hold_rows(held, slots + cover_slots, role_keys, by_id, start)
    while True:
        here = {"groups": ctx["groups"] or {}, "rostered": set(), "flex": ctx["flex"]}
        shifts = _fill_week(slots, cover_slots, pool, state, here, pins, allowed, ctx["layers"])
        _repair_week(shifts, pool, state, here["rostered"], before)
        if ctx["layers"]:
            _lift_layers(shifts, pool, state, ctx["layers"])
        worse = [
            person["id"] for person in ctx["protected"]
            if person["id"] not in kept
            and _worse_off(person, state[person["id"]], before[person["id"]], now[person["id"]])
        ]
        if not worse:
            break
        for pid, entry in start.items():
            state[pid] = _copy_state(entry)
        kept += worse
        role_of = {s["id"]: _station_role(s) for s in grid["stations"]}
        staffed_roles = {role_of.get(slot["station"]) for slot in slots}
        staffed_roles.update(role_of[row["station"]] for pid in kept if pid in ctx["fixed_people"]
                             for row in now[pid]["rows"] if row["station"] in role_of)
        stations_ok = {s["id"]: (s["skill"], "serve") for s in grid["stations"]
                       if _station_role(s) in staffed_roles}
        stations_ok.update({slot["station"]: (slot["skill"], slot["kind"])
                            for slot in cover_slots})
        pins = _pin_weeks(kept, now, stations_ok, ctx["open_hours"], by_id, start)
        if held:
            pins += _hold_rows([row for row in held if row["employee"] not in kept],
                               slots + cover_slots, role_keys, by_id, start, taken=pins)

    hire_weeks = {}
    if ctx["hires"] and any(shift["employee"] is None for shift in shifts):
        shifts, hire_weeks = _place_hires(shifts, pool, state, here, before)
    shifts.extend(pins)
    return shifts, hire_weeks, here


def _week_d_who(ctx: dict, shifts: list, hire_weeks: dict) -> tuple:
    here_ids = {s["employee"] for s in shifts + ctx["fixed"]
                if s["employee"] is not None and not s.get("fromBench")}
    bench_ids = {s["employee"] for s in shifts if s.get("fromBench")}
    return here_ids, bench_ids, sum(len(weeks) for weeks in hire_weeks.values())


def _week_d_snapshot(ctx: dict, shifts: list, hire_weeks: dict, here: dict) -> tuple:
    start, keys = ctx["start"], ctx["keys"]
    return (shifts, hire_weeks, here, {pid: _copy_state(entry) for pid, entry in ctx["state"].items()
                                       if pid in start or pid not in keys})


def _week_d_restore(ctx: dict, saved: tuple) -> tuple:
    state = ctx["state"]
    for pid in set(state) - ctx["keys"]:
        del state[pid]
    state.update(saved[3])
    return saved[:3]


def _week_e_residue(ctx: dict) -> dict:
    pool, bench, state, fixed = ctx["pool"], ctx["bench"], ctx["state"], ctx["fixed"]
    shifts, hire_weeks, headcount = ctx["shifts"], ctx["hire_weeks"], ctx["headcount"]
    before, by_id = ctx["before"], ctx["by_id"]
    worked = {
        shift["employee"] for shift in shifts + fixed if shift["employee"] is not None
    }
    mine_now = {
        person["id"]
        for person in pool
        if person["addr"] or person["id"] in worked
    }
    for skill, entry in headcount.items():
        entry["have"] = sum(
            1
            for person in pool
            if person["id"] in mine_now and _usable(person, skill, entry["kind"])
        )
        entry["hire"] = max(0, entry["min"] - entry["have"])
        entry["spare"] = sum(
            1
            for person in pool
            if person["id"] in mine_now
            and _usable(person, skill, entry["kind"])
            and person["id"] not in worked
        )

    for skill in _in_order(hire_weeks):
        headcount[skill]["hire"] = max(headcount[skill]["hire"], len(hire_weeks[skill]))
    for skill in _in_order(headcount):
        weeks = hire_weeks.setdefault(skill, [])
        while len(weeks) < headcount[skill]["hire"]:
            weeks.append({"hours": 0.0, "busy": [set() for _ in range(7)], "slots": []})
    spare_ids = _in_order({
        person["id"]
        for person in pool
        if person["addr"] and person["id"] not in worked
        and any(_usable(person, skill, entry["kind"]) for skill, entry in headcount.items())
    })
    spare_skills = {
        pid: [
            skill for skill in _in_order(headcount)
            if _usable(by_id[pid], skill, headcount[skill]["kind"])
        ]
        for pid in spare_ids
    }
    for skill, entry in headcount.items():
        entry["hireHours"] = sum(week["hours"] for week in hire_weeks.get(skill, ()))
    short_hours, short_days = [], []
    for person in pool:
        if person["id"] not in mine_now:
            continue
        mine = state[person["id"]]
        hours_here = mine["hours"] - before[person["id"]][0]
        days_here = len({r["wd"] for r in shifts + fixed if r["employee"] == person["id"]})
        planned = any(
            _usable(person, skill, entry["kind"])
            for skill, entry in headcount.items()
        )
        if person["band"] and hours_here < person["band"][0]:
            short_hours.append(
                {"employee": person["id"], "hours": hours_here,
                 "min": person["band"][0], "planned": planned}
            )
        if person["days"] is not None and days_here < person["days"]:
            short_days.append(
                {"employee": person["id"], "days": days_here,
                 "want": person["days"], "planned": planned}
            )
    short_hours.sort(key=lambda r: (r["hours"] - r["min"], str(r["employee"])))
    fewer = sorted(
        (
            {"employee": person["id"], "name": person["name"], "now": person.get("now") or 0,
             "hours": state[person["id"]]["hours"] - before[person["id"]][0]}
            for person in pool
            if person["addr"] and person["id"] in worked
            and 0 < state[person["id"]]["hours"] - before[person["id"]][0] < (person.get("now") or 0)
        ),
        key=lambda r: (r["hours"] - r["now"], str(r["employee"])),
    )
    short_days.sort(key=lambda r: (r["days"] - r["want"], str(r["employee"])))

    wage_of = {person["id"]: person["wage"] for person in pool}
    weekly = sum(
        s["hours"] * wage_of.get(s["employee"], 0.0)
        for s in shifts
        if s["employee"] is not None
    )
    bench_rows = []
    for person in bench:
        if person["id"] not in worked:
            continue
        usable = _in_order({
            skill for skill, kind in ctx["roles_here"] if _usable(person, skill, kind)
        })
        bench_rows.append({
            "employee": person["id"],
            "skill": usable[0] if usable else _first_skill(person),
            "skills": usable,
        })
    return {
        "need": ctx["need"],
        "shifts": shifts,
        "headcount": headcount,
        "shortHours": short_hours,
        "shortDays": short_days,
        "placed": _demand_driven(shifts, pool),
        "bench": bench_rows,
        "slack": ctx["slack"],
        "weekly": weekly,
        "took": [person for person in bench if person["id"] in worked],
        "hireWeeks": hire_weeks,
        "spareIds": spare_ids,
        "spareSkills": spare_skills,
        "fewer": fewer,
        "snapMoved": ctx["snap_moved"],
    }


def _add_people(week: dict, people: dict, names) -> dict:
    label = lambda skill: names.label(skill) if skill and names else skill  # noqa: E731
    assign = [
        {
            "id": row["employee"],
            "name": (people.get(row["employee"]) or {}).get("name"),
            "skill": row["skill"],
            "role": label(row["skill"]),
        }
        for row in week["bench"]
    ]
    hire = [
        {"skill": skill, "role": label(skill), "people": week["headcount"][skill]["hire"]}
        for skill in _in_order(week["headcount"])
        if week["headcount"][skill]["hire"]
    ]
    return {
        "assign": assign,
        "hire": hire,
        "people": len(assign) + sum(row["people"] for row in hire),
        "hoursUncovered": sum(
            s["to"] - s["from"]
            for s in week["shifts"]
            if s["employee"] is None or s.get("fromBench")
        ),
    }


def _hire_fields(week: dict) -> dict:
    index = {id(shift): i for i, shift in enumerate(week["shifts"])}
    slot_key = lambda s: (s["wd"], s["from"], s["to"], str(s["station"]))  # noqa: E731
    weeks = []
    for skill in _in_order(week["hireWeeks"]):
        packed = [
            (sorted(hire["slots"], key=slot_key), hire)
            for hire in week["hireWeeks"][skill]
        ]
        packed.sort(key=lambda e: (-sum(s["to"] - s["from"] for s in e[0]),
                                   [slot_key(s) for s in e[0]]))
        for slots, _hire in packed:
            hours = sum(s["to"] - s["from"] for s in slots)
            weeks.append({
                "skill": skill,
                "hours": hours,
                "days": len({s["wd"] for s in slots}),
                "band": _hire_band(hours),
                "slots": [
                    {"shift": index[id(s)], "d": s["wd"], "f": s["from"], "t": s["to"],
                     "station": s["station"]}
                    for s in slots
                ],
            })
    return {
        "hireWeeks": weeks,
        "shortHires": [{"skill": w["skill"], "hours": w["hours"]}
                       for w in weeks if w["band"] == "short" and w["slots"]],
        "spare": list(week["spareIds"]),
        "spareSkills": {pid: list(skills) for pid, skills in (week.get("spareSkills") or {}).items()},
        "bench": [row["employee"] for row in week["bench"]],
        "fewer": [{"id": r["employee"], "name": r["name"], "now": r["now"], "hours": r["hours"]}
                  for r in week.get("fewer") or []],
    }


def _plan_fields(week: dict, table: dict, names, people: dict, cost: dict) -> dict:
    need = week["need"]
    slack_hours, slack_cost, budget = week["slack"]
    add = _add_people(week, people, names)
    for row in add["assign"]:
        row["p"] = table["person"][row["id"]]
    return {
        "need": {skill: need[skill]["need"] for skill in _in_order(need)},
        "basis": {skill: need[skill]["basis"] for skill in _in_order(need)},
        "shifts": [_shift_row(s, table) for s in week["shifts"]],
        "headcount": {skill: week["headcount"][skill] for skill in _in_order(week["headcount"])},
        "shortHours": [
            {"p": table["person"][r["employee"]], "hours": r["hours"],
             "min": r["min"], "planned": r["planned"]}
            for r in week["shortHours"]
        ],
        "shortDays": [
            {"p": table["person"][r["employee"]], "days": r["days"],
             "want": r["want"], "planned": r["planned"]}
            for r in week["shortDays"]
        ],
        "placed": [
            {
                "p": table["person"][r["employee"]],
                "demand": r["demand"],
                "label": names.label(r["demand"]),
                "wd": r["wd"],
                "from": r["from"],
                "to": r["to"],
            }
            for r in week["placed"]
        ],
        "bench": [
            {
                "p": table["person"][r["employee"]],
                "skill": r["skill"],
                "skills": r["skills"],
            }
            for r in week["bench"]
        ],
        "slack": {
            "hours": round(slack_hours, 1),
            "cost": money(slack_cost),
            "budget": round(budget, 1),
        },
        "cost": dict(cost, weekly=money(week["weekly"]),
                     **({"basis": "ordinary-hourly"} if any(p.get("wageBasis") == "ordinary-hourly"
                                                            for p in people.values()) else {})),
        "addPeople": add,
        "_hire": _hire_fields(week),
    }


def _plan_site(
    save, names, business, building, grid, people, bench, state, curves, table,
    base_promotion, caps,
) -> dict:
    curve = curves["types"].get(business["typeSlug"]) or {}
    row = table.get(_address_of(building)) or {}
    initial = _initial_customers(
        save.root.get("buildNumberAtStart"),
        _size_cap(row, caps),
        business["typeSlug"],
        row.get("m") or 0,
        save.items(building.get("cachedAvailableProducts")),
    )
    ceiling = _arrival_ceiling(
        business["typeSlug"],
        initial,
        business.get("promotion") or 0,
        base_promotion,
        grid["door"],
    )
    rates = collections.defaultdict(list)
    for station in grid["stations"]:
        rates[_station_role(station)].append(station["rate"])
    run = _days_open(save, building)
    daily = _open_day_average(save, building, grid["open"]) if run >= DEMAND_RUN_DAYS else None
    need = _need_curve(_run_measured(grid, run, daily), day=curve.get("d"), ceiling=ceiling,
                       rates=dict(rates))

    accepts = ASSIGN_SKILLS.get(business.get("typeSlug"))
    cover_posts, stray = [], collections.Counter()
    for post in _cover_posts(save, building, names):
        if accepts is None or COVER_STATIONS[post["slug"]][1] in accepts:
            cover_posts.append(post)
        else:
            stray[post["slug"]] += 1
    unstaffable = (grid.get("unstaffable") or []) + _unstaffable_rows(
        stray, {slug: COVER_STATIONS[slug][1] for slug in stray}, names)
    pool = _site_pool(people, business, bench)
    before = {pid: _copy_state(entry) for pid, entry in state.items()}
    stations = {s["id"]: s for s in grid["stations"]}
    cover_stations = {post["id"]: post for post in cover_posts}
    current = _current_roster(save, building, {**stations, **cover_stations})
    week = _place_week(grid, need, grid["open"], cover_posts, pool, people, business,
                       bench, state, current=current["list"], keep=True)
    return {
        "save": save,
        "business": business,
        "building": building,
        "grid": grid,
        "ceiling": ceiling,
        "need": need,
        "coverPosts": cover_posts,
        "unstaffable": unstaffable,
        "own": [person for person in pool if person["addr"]],
        "before": before,
        "week": week,
        "took": week["took"],
        "wage": {person["id"]: person["wage"] for person in pool},
        "current": current,
        "run": run,
    }


def _finish_site(site, full, names, people, opened=None) -> dict:
    business, grid = site["business"], site["grid"]
    week, current, cover_posts = site["week"], site["current"], site["coverPosts"]
    wage_of = dict(site["wage"])
    for person in full["took"] + (opened["took"] if opened else []):
        wage_of[person["id"]] = person["wage"]
    lists = lambda w: (w["shifts"], w["shortHours"], w["shortDays"], w["placed"], w["bench"])  # noqa: E731
    table = _index_table(
        grid["stations"] + cover_posts,
        (week["shifts"], full["shifts"], current["list"]) + ((opened["shifts"],) if opened else ()),
        (current["list"],) + lists(week) + lists(full) + (lists(opened) if opened else ()),
        people,
    )
    cost = {
        "current": money(_current_cost(current, site["wage"])),
        "currentCover": money(_current_cost(
            {"list": [r for r in current["list"] if r["kind"] != "serve"]}, site["wage"])),
    }
    in_game = _full_cover_in_game(current["list"], grid["stations"], grid["open"])
    return {
        "key": grid["key"],
        "name": business["name"],
        "typeSlug": business["typeSlug"],
        "open": grid["open"],
        "stations": table["stations"],
        "people": table["people"],
        "roles": [
            {
                "skill": role["skill"],
                **({"key": _role_key(role)} if _role_key(role) != role["skill"] else {}),
                "label": role["label"],
                "stations": [
                    table["station"][s["id"]]
                    for s in grid["stations"]
                    if _station_role(s) == _role_key(role)
                ],
            }
            for role in grid["roles"]
        ],
        "ceiling": site["ceiling"],
        **({"unstaffable": site["unstaffable"]} if site["unstaffable"] else {}),
        **_plan_fields(week, table, names, people, cost),
        "fullCover": {
            key: value
            for key, value in _plan_fields(full, table, names, people, cost).items()
            if key not in ("need", "basis")
        } | {
            "open": ALL_DAY_OPEN,
            "openAllHours": True,
            "openNow": _open_all_hours(grid["open"]),
            "inGame": in_game,
            "daysMeasured": site["run"],
            "daysNeeded": DEMAND_RUN_DAYS,
        },
        **({"openCover": {
            key: value
            for key, value in _plan_fields(opened, table, names, people, cost).items()
            if key not in ("need", "basis")
        } | {"open": grid["open"], "openAllHours": False,
             "complete": site["run"] >= DEMAND_RUN_DAYS}} if opened else {}),
        "demandDataComplete": _demand_data_complete(site["run"], week, grid, in_game),
        "unmeasured": _unmeasured(grid, site["run"]),
        "current": {
            "shifts": current["shifts"],
            "fragments": current["fragments"],
            "coverFragments": current["coverFragments"],
            "cleaning": current["cleaning"],
            "security": current["security"],
            "list": [_shift_row(r, table) for r in current["list"]],
        },
        "measure": {
            "days": sum(grid["weeks"]),
            "need": HOUR_WEEKS_THIN,
            "open": business.get("daysOpen"),
        },
    }


_SHOP_SKILLS = ("ba:skill_customerservice", "ba:skill_securityguard", CLEANING_SKILL)
ASSIGN_SKILLS = {
    "ba:businesstype_bookstore": _SHOP_SKILLS,
    "ba:businesstype_clothingstore": _SHOP_SKILLS,
    "ba:businesstype_electronicsstore": _SHOP_SKILLS,
    "ba:businesstype_florist": _SHOP_SKILLS,
    "ba:businesstype_fruitandvegetablestore": _SHOP_SKILLS,
    "ba:businesstype_giftshop": _SHOP_SKILLS,
    "ba:businesstype_jewelrystore": _SHOP_SKILLS,
    "ba:businesstype_liquorstore": _SHOP_SKILLS,
    "ba:businesstype_supermarket": _SHOP_SKILLS,
    "ba:businesstype_coffeeshop": ("ba:skill_customerservice", CLEANING_SKILL),
    "ba:businesstype_fastfoodrestaurant": ("ba:skill_customerservice", CLEANING_SKILL),
    "ba:businesstype_gym": ("ba:skill_gymtrainer", "ba:skill_securityguard", CLEANING_SKILL),
    "ba:businesstype_hairdresser": (
        "ba:skill_hairstylist", "ba:skill_customerservice", "ba:skill_securityguard",
        CLEANING_SKILL),
    "ba:businesstype_nightclub": ("ba:skill_dj", "ba:skill_customerservice", CLEANING_SKILL),
    "ba:businesstype_cinema": (
        "ba:skill_projectionist", "ba:skill_customerservice", CLEANING_SKILL),
    "ba:businesstype_theater": (
        "ba:skill_actor", "ba:skill_stagecrew", "ba:skill_customerservice", CLEANING_SKILL),
    "ba:businesstype_eventplanningagency": ("ba:skill_eventplanner", CLEANING_SKILL),
    "ba:businesstype_graphicdesigner": ("ba:skill_graphicdesigner", CLEANING_SKILL),
    "ba:businesstype_lawfirm": ("ba:skill_lawyer", CLEANING_SKILL),
    "ba:businesstype_travelagency": ("ba:skill_travelagent", CLEANING_SKILL),
    "ba:businesstype_webdevelopmentagency": ("ba:skill_programmer", CLEANING_SKILL),
    "ba:businesstype_headquarters": (
        "ba:skill_purchasingagent", "ba:skill_logisticsmanager", "ba:skill_hrmanager",
        "ba:skill_headhunter", "ba:skill_pricingmanager", CLEANING_SKILL),
    "ba:businesstype_warehouse": ("ba:skill_deliverydriver",),
    "ba:businesstype_factory": ("ba:skill_deliverydriver", "ba:skill_factoryworker"),
}
FACTORY_TYPES = COST_CENTRE_TYPES - OVERHEAD_TYPES

OFFICE_ALWAYS_ON = 3
OFFICE_FULL_DOOR = 50
OFFICE_DAY = (8, 22)
OFFICE_WEEKEND = (6, 0)


def _office_always_on(computers: int, door: int) -> int:
    wanted = math.floor(OFFICE_ALWAYS_ON * (door or 0) / OFFICE_FULL_DOOR + 0.5)
    return min(computers, max(1, wanted))


def _office_runs(computers: int, open_hours: list, door: int) -> tuple:
    if not computers:
        return {}, 0
    always = _office_always_on(computers, door)
    opened = [
        {hour for start, end in open_hours[wd] for hour in range(max(0, start), min(24, end))}
        for wd in range(7)
    ]
    if not any(opened):
        opened = [set(range(24)) for _ in range(7)]
    day = set(range(*OFFICE_DAY))
    weekend = math.ceil(computers / 2)
    runs = {}
    for index in range(computers):
        week = []
        for wd in range(7):
            hours = set()
            if index < always:
                hours = set(range(24))
            elif wd not in OFFICE_WEEKEND or index < weekend:
                hours = set(day)
            week.append(hours & opened[wd])
        if any(week):
            runs[index] = week
    return runs, always


def _office_recent(save: Save, building: dict) -> list:
    today = save.root.get("Day")
    recent = [[[] for _ in range(24)] for _ in range(7)]
    days = sorted(
        (entry for entry in save.items(building.get("orderHistory"))
         if entry.get("dayNumber") is not None and (today is None or entry["dayNumber"] < today)),
        key=lambda entry: entry["dayNumber"], reverse=True)
    for entry in days:
        wd = entry["dayNumber"] % 7
        for report in save.items(entry.get("hourReports")):
            hour = report.get("hour")
            if hour is not None and 0 <= hour < 24 and len(recent[wd][hour]) < 2:
                recent[wd][hour].append(report.get("customers", 0) or 0)
    return recent


OFFICE_CUT_GAP = 2


def _office_need(grid: dict, skill: str, runs: dict, run: int = 0, daily: list | None = None,
                 recent: list | None = None) -> tuple:
    measured = _run_measured(dict(grid, roles=[dict(grid["roles"][0], key=skill, skill=skill)]), run, daily)
    measured["customers"] = [[v if grid["customers"][wd][h] is not None
                              and (v or grid["effective"][wd][h] > 0) else None
                              for h, v in enumerate(day)]
                             for wd, day in enumerate(measured["customers"])]
    need = _need_curve(measured, rates={skill: [OFFICE_POST_RATE] * len(grid["stations"])})
    entry = need[skill]
    opened = grid["open"] if any(grid["open"]) else ALL_DAY_OPEN
    demand_based = any(entry["basis"][wd][h] != "none"
                       for wd in range(7) for a, z in opened[wd] for h in range(a, z))
    for wd in range(7):
        hours = {h for a, z in opened[wd] for h in range(a, z)}
        for h in range(24):
            current = math.ceil(grid["effective"][wd][h] / OFFICE_POST_RATE)
            if h not in hours:
                entry["need"][wd][h] = 0
                entry["basis"][wd][h] = "closed"
            elif entry["basis"][wd][h] == "none":
                default = sum(h in days[wd] for days in runs.values())
                entry["need"][wd][h] = min(len(grid["stations"]),
                                           max(entry["need"][wd][h], default, current) if demand_based else default)
                entry["basis"][wd][h] = "office"
            else:
                latest = [math.ceil(c / OFFICE_POST_RATE) for c in recent[wd][h]] if recent else []
                cut = (entry["basis"][wd][h] == "measured" and len(latest) == 2
                       and max(latest) <= current - OFFICE_CUT_GAP
                       and max(latest) < AT_CAP * (current - 1))
                entry["need"][wd][h] = min(len(grid["stations"]),
                                           max(latest) + 1 if cut else max(entry["need"][wd][h], current))
    if not demand_based:
        entry["stations"] = runs
    return need, demand_based


def _office_staffing(save: Save, names, businesses: list, grids: list, staff: list,
                     world: dict | None = None) -> list:
    by_key = {b["key"]: b for b in businesses}
    buildings = {
        site_key(_address_of(b)): b
        for b in save.items(save.root.get("BuildingRegistrations"))
        if b.get("RentedByPlayer")
    }
    world = world or _plan_world(save, staff)
    people, state = world["people"], world["state"]
    bench = list(world["bench"])
    offices = sorted(
        (
            (by_key[g["key"]], buildings[g["key"]], g)
            for g in grids
            if g["key"] in by_key and g["key"] in buildings
            and by_key[g["key"]]["status"] == "office"
        ),
        key=lambda row: (row[0]["name"] or "", row[0]["key"]),
    )
    out = []
    for business, building, grid in offices:
        issues = _mod_staffing_issues(save, business, building, staff, _open_hours(save, building))
        if issues:
            out.append(_mod_staffing_blocked(business, issues))
            continue
        skill = next(iter(ASSIGN_SKILLS.get(business["typeSlug"], ())), None)
        if not skill or not grid["stations"]:
            continue
        pool = [p for p in _site_pool(people, business, bench) if _usable(p, skill, "serve")]
        scratch = {p["id"]: _copy_state(state[p["id"]]) for p in pool}
        try:
            row, took = _office_site_plan(save, names, business, building, grid, skill,
                                          pool, people, bench, scratch)
        except Exception as exc:
            out.append({"key": business["key"], "name": business["name"],
                        "typeSlug": business["typeSlug"], "failed": True,
                        "error": _plan_failed(exc, f"the staffing of office {business['key']}")})
            continue
        if not row.get("failed") and any(grid["open"]):
            reserved = {p["id"] for p in took}
            open_pool = [p for p in pool if p["addr"] or p["id"] in reserved]
            open_state = {p["id"]: _copy_state(state[p["id"]]) for p in open_pool}
            try:
                row["openCover"], _ = _office_site_plan(
                    save, names, business, building, grid, skill, open_pool, people,
                    [p for p in bench if p["id"] in reserved], open_state, every_open=True)
            except Exception as exc:
                row["openCover"] = {"failed": True, "error": _plan_failed(
                    exc, f"the open-hours staffing of office {business['key']}")}
        state.update(scratch)
        taken = {p["id"] for p in took}
        bench = [p for p in bench if p["id"] not in taken]
        out.append(row)
    world["bench"] = bench
    return out


def _unrepresentable(save: Save, building: dict) -> int:
    bad = 0
    for scheduled in save.items(building.get("scheduleDays")):
        for shift in save.items(scheduled.get("workShifts")):
            start, end = shift.get("startingHour"), shift.get("endingHour")
            if not isinstance(start, int) or not isinstance(end, int) or not 0 <= start < end <= 24:
                bad += 1
    return bad


def _mod_office_fallback_issue(save, building, need, skill):
    if ba_economy.report(save, "rlo") is None:
        return False
    if not any(basis == "office" for day in need[skill]["basis"] for basis in day):
        return False
    status = ba_economy.module(save, "rlo", "interiors")["status"]
    if status == "disabled":
        return False
    if status != "ready":
        return True
    site = ba_economy.index(save, "rlo", "interiors", "sites").get(_address_of(building))
    return site is None or site.get("officeBoostThousandths") != 0


def _office_site_plan(save, names, business, building, grid, skill, pool, people, bench,
                      state, *, every_open=False) -> tuple:
    label = names.label(skill) if names else skill
    stations = [
        {"id": s["id"], "slug": s["slug"], "name": s["name"], "skill": skill,
         "rate": OFFICE_POST_RATE}
        for s in grid["stations"]
    ]
    office_capacity = None
    if ba_mods.ee_office(save, _address_of(building), business["typeSlug"]) is not None:
        baseline = _size_cap(load_buildings(save).get(_address_of(building), {}), _door_caps(names or Names({})))
        office_capacity = ModRules(save).office_capacity(
            _address_of(building), business["typeSlug"], baseline if baseline is not None else grid["door"])
    default_computers = min(len(stations), office_capacity) if office_capacity is not None else len(stations)
    runs, always = _office_runs(default_computers, grid["open"],
                               office_capacity if office_capacity is not None else grid["door"])
    slots_open = grid["open"] if any(grid["open"]) else ALL_DAY_OPEN
    demand_based = False
    if every_open:
        slots_open = grid["open"]
        need = {skill: {
            "need": [[len(stations) if any(a <= h < z for a, z in day) else 0
                      for h in range(24)] for day in slots_open],
            "basis": [["open" if any(a <= h < z for a, z in day) else "closed"
                       for h in range(24)] for day in slots_open],
        }}
    else:
        run = _days_open(save, building)
        daily = _open_day_average(save, building, slots_open) if run >= DEMAND_RUN_DAYS else None
        need, demand_based = _office_need(grid, skill, runs, run, daily, _office_recent(save, building))
    if not every_open and office_capacity is not None:
        for wd in range(7):
            need[skill]["need"][wd] = [min(n, office_capacity) for n in need[skill]["need"][wd]]
        if not office_capacity:
            need[skill]["stations"] = {}
    if not every_open and _mod_office_fallback_issue(save, building, need, skill):
        return _mod_staffing_blocked(business, ["office-unread-hours-with-mod-demand"]), []
    replaces = demand_based or every_open
    fake = {"roles": [{"skill": skill, "label": label}], "stations": stations}
    usable_bench = [p for p in bench if _usable(p, skill, "serve")]
    current = _current_roster(save, building, {s["id"]: s for s in stations})
    owned = {s["id"] for s in stations}
    retained = [r for r in current["list"] if r["station"] not in owned or r["kind"] != "serve"]
    week = _place_week(fake, need, slots_open, [], pool, people, business, usable_bench,
                       state, groups=_station_groups(save, building),
                       current=[r for r in current["list"] if r not in retained] if replaces else current["list"],
                       fixed=retained if replaces else None, keep=replaces)
    if replaces:
        retained_people = {r["employee"] for r in retained}
        worked = {r["employee"] for r in week["shifts"]} | retained_people
        week["spareIds"] = _in_order(p["id"] for p in pool if p["addr"] and p["id"] not in worked)
        week["spareSkills"] = {pid: [skill] for pid in week["spareIds"]}
        head = week["headcount"].setdefault(skill, {
            "kind": "serve", "needed": 0, "min": 0, "max": 0,
            "have": sum(bool(p["addr"]) for p in pool), "hire": 0, "hireHours": 0})
        head["spare"] = len(week["spareIds"])
        week["weekly"] += _current_cost({"list": retained}, {pid: p["wage"] for pid, p in people.items()})
    bad = _unrepresentable(save, building)
    lists = (week["shifts"], week["shortHours"], week["shortDays"], week["placed"],
             week["bench"])
    table = _index_table(stations, (week["shifts"], current["list"]),
                         (current["list"],) + lists, people)
    wage_of = {
        pid: person["wage"] for pid, person in people.items()
        if person["addr"] and site_key(person["addr"]) == business["key"]
    }
    cost = {"current": money(_current_cost(current, wage_of)), "currentCover": 0.0}
    fields = _plan_fields(week, table, names, people, cost)
    if every_open:
        fields.pop("need", None)
        fields.pop("basis", None)
    if not replaces:
        fields.pop("basis", None)
    row = {
        "key": business["key"],
        "name": business["name"],
        "typeSlug": business["typeSlug"],
        "skill": skill,
        "label": label,
        "alwaysOn": always,
        **({"variant": "open"} if every_open else {"demandBased": True} if demand_based else {}),
        **({"unrepresentable": bad} if bad else {}),
        "computers": len(stations),
        "staffedComputers": max((max(day) for day in need[skill]["need"]), default=0),
        "open": slots_open,
        "openAllHours": False,
        "stations": table["stations"],
        "people": table["people"],
        "roles": [{"skill": skill, "label": label,
                   "stations": [table["station"][s["id"]] for s in stations]}],
        **fields,
        "current": {
            "shifts": current["shifts"],
            "fragments": current["fragments"],
            "list": [_shift_row(r, table) for r in current["list"]],
        },
    }
    return row, week["took"]


def _business_kind(business: dict) -> str | None:
    slug = business.get("typeSlug")
    if business.get("status") == "vacant" or slug == EMPTY_TYPE:
        return None
    if business.get("status") == "retail":
        return "shop"
    if business.get("status") == "office":
        return "office"
    if slug in FACTORY_TYPES:
        return "factory"
    if slug == "ba:businesstype_headquarters":
        return "hq"
    if slug in OVERHEAD_TYPES:
        return "warehouse"
    return None


DEMAND_SCOPE = {
    "hours": "schedule", "days": "schedule", "daysoff": "schedule", "noshift": "schedule",
    "nocleaning": "schedule",
    "desk": "station", "building": "site", "clean": "site",
    "insurance": "company", "happiness": "company",
}


def _station_groups(save: Save, registration: dict) -> dict:
    items = []
    for item in _item_instances(save, registration.get("itemInstances")):
        if item.get("id") is not None:
            items.append(item)
    by_id = {item["id"]: item for item in items}
    kids = collections.defaultdict(list)
    for item in items:
        if item.get("parentId") in by_id:
            kids[item["parentId"]].append(item)

    def root(item):
        seen = set()
        while item.get("parentId") in by_id and item["id"] not in seen:
            seen.add(item["id"])
            item = by_id[item["parentId"]]
        return item

    def names(item, seen):
        if item["id"] in seen:
            return set()
        seen.add(item["id"])
        out = {item.get("itemName")} - {None}
        for kid in kids[item["id"]]:
            out |= names(kid, seen)
        return out

    groups = {}
    out = {}
    for item in items:
        top = root(item)
        if top["id"] not in groups:
            groups[top["id"]] = names(top, set())
        out[item["id"]] = groups[top["id"]]
    return out


UNSTAFFED_MIN_HOURS = 8


def _unstaffed_now(row: dict) -> tuple:
    stations, people = row.get("stations") or [], row.get("people") or []
    person = lambda p: people[p]["id"] if p is not None and 0 <= p < len(people) else None  # noqa: E731
    role_of = {}
    for entry in row.get("roles") or ():
        for index in entry.get("stations") or ():
            role_of[index] = entry.get("key", entry.get("skill"))
    skill_of = lambda s: stations[s].get("skill") if s is not None and 0 <= s < len(stations) else None  # noqa: E731
    skill = lambda s: role_of.get(s, skill_of(s))  # noqa: E731
    now = collections.Counter()
    working = set()
    for entry in (row.get("current") or {}).get("list") or ():
        role, day = skill(entry.get("s")), entry.get("d")
        for hour in range(entry.get("f", 0), entry.get("t", 0)):
            now[(role, day, hour)] += 1
        if person(entry.get("p")) and entry.get("t", 0) > entry.get("f", 0):
            working.add(person(entry.get("p")))
    return skill, now, working


def _unstaffed(row: dict, shifts, own: set, training=frozenset(), read=None) -> dict | None:
    stations, people = row.get("stations") or [], row.get("people") or []
    person = lambda p: people[p]["id"] if p is not None and 0 <= p < len(people) else None  # noqa: E731
    skill, now, working = read or _unstaffed_now(row)
    named = {}
    for index, station in enumerate(stations):
        named.setdefault(skill(index), station.get("skill"))
    want = collections.Counter()
    cells = collections.defaultdict(set)
    for entry in shifts:
        pid = person(entry.get("p"))
        if pid is None or pid not in own:
            continue
        role, day = skill(entry.get("s")), entry.get("d")
        mine = cells[(role, pid)]
        for hour in range(entry.get("f", 0), entry.get("t", 0)):
            want[(role, day, hour)] += 1
            mine.add((day, hour))
    gap = collections.Counter()
    for (role, day, hour), n in want.items():
        gap[role] += max(0, n - now[(role, day, hour)])
    idle = collections.defaultdict(set)
    for (role, pid), hours in cells.items():
        if pid not in working and pid not in training \
                and any(want[(role, d, h)] > now[(role, d, h)] for d, h in hours):
            idle[role].add(pid)
    hours_of, idle_of = collections.Counter(), collections.defaultdict(set)
    for role in gap:
        if gap[role] and idle[role]:
            hours_of[named.get(role, role)] += gap[role]
            idle_of[named.get(role, role)] |= idle[role]
    roles = [
        {"skill": name, "hours": hours_of[name], "idle": len(idle_of[name])}
        for name in _in_order(hours_of)
    ]
    total = sum(r["hours"] for r in roles)
    if total < UNSTAFFED_MIN_HOURS:
        return None
    return {"hours": total, "roles": roles}


def _station_roots(save: Save, registration: dict) -> list:
    items = []
    for item in _item_instances(save, registration.get("itemInstances")):
        if item.get("id") is not None:
            items.append(item)
    ids = {item["id"] for item in items}
    return [item["id"] for item in items if item.get("parentId") not in ids]


def _station_facts(save: Save, registration: dict, stations) -> dict:
    groups = _station_groups(save, registration)
    desk = [(slug, setting) for slug, (kind, setting, _p) in sorted(JOB_DEMANDS.items())
            if kind == "desk"]
    out = {}
    for sid in sorted({s for s in stations if s is not None}, key=str):
        held = groups.get(sid, set())
        met = [slug for slug, setting in desk
               if any("ba:itemname_" + name in held for name in setting)]
        if met:
            out[str(sid)] = met
    return out


def _site_facts(save: Save, registration: dict) -> dict:
    here = _items_by_name(save, registration)
    clean = None
    out = {}
    for slug in sorted(JOB_DEMANDS):
        kind, setting, _priority = JOB_DEMANDS[slug]
        if DEMAND_SCOPE.get(kind) != "site":
            continue
        if kind == "clean":
            if clean is None:
                clean = _cleanliness(save, registration)
            out[slug] = clean >= setting
        elif kind == "building":
            out[slug] = _holds_demanded_item(save, here, setting)
    return out


def _company_facts(save: Save) -> dict:
    root = save.root
    by_id = {e.get("id"): e for e in save.items(root.get("EmployeeInstances"))}
    best = -1
    for plan in save.items(root.get("hrManagerPlans")):
        cover = save.deref(plan.get("healthInsurancePlan")) or {}
        manager = by_id.get(plan.get("assignedEmployeeId")) or {}
        if cover and manager and not manager.get("isBeingReplaced"):
            best = max(best, cover.get("planType") or 0)
    happiness = root.get("Happiness") or 0
    out = {}
    for slug in sorted(JOB_DEMANDS):
        kind, setting, _priority = JOB_DEMANDS[slug]
        if kind == "insurance":
            out[slug] = "plan" if best >= setting else False
        elif kind == "happiness":
            out[slug] = happiness >= setting
    return out


def _hiring(save: Save, businesses: list, staffing: list, factory_staffing: dict,
            office_staffing: list, hires: dict | None = None) -> dict:
    regs = {
        site_key(_address_of(b)): b
        for b in save.items(save.root.get("BuildingRegistrations"))
        if b.get("RentedByPlayer")
    }
    shops = {row["key"]: row for row in staffing}
    factories = collections.defaultdict(dict)
    for mode in SIZING_MODES:
        for row in factory_staffing.get(mode, []):
            factories[row["key"]][mode] = row
    offices = {row["key"]: row for row in office_staffing}

    def take(row):
        if hires is not None:
            return hires.get(id(row)) if isinstance(row, dict) else None
        return (row or {}).pop("_hire", None)

    def rows_of(kind, key):
        if kind == "shop":
            return [shops.get(key)]
        if kind == "factory":
            return list(factories.get(key, {}).values())
        if kind == "office":
            return [offices.get(key)]
        return []

    own = collections.defaultdict(set)
    training = set()
    for employee in save.items(save.root.get("EmployeeInstances")):
        addr = save.address(employee.get("assignedAddress")) if isinstance(employee, dict) else None
        if addr:
            own[site_key(addr)].add(employee.get("id"))
        if isinstance(employee, dict) and save.deref(employee.get("trainingSession")):
            training.add(employee.get("id"))
    sites = []
    for business in businesses:
        _progress()
        kind = _business_kind(business)
        reg = regs.get(business["key"])
        if kind is None or reg is None:
            continue
        plans = {}
        no_hours = False
        if kind == "shop":
            row = shops.get(business["key"])
            demand = take(row)
            full = take((row or {}).get("fullCover"))
            opened = take((row or {}).get("openCover"))
            if row and not row.get("failed") and demand is not None:
                if not any(row.get("open") or ()):
                    no_hours = True
                elif opened is not None and not (row.get("openCover") or {}).get("complete"):
                    plans["open"] = opened
                else:
                    plans["demand"] = demand
                    if opened is not None:
                        plans["open"] = opened
            if row and not row.get("failed") and full is not None:
                plans["full"] = full
        elif kind == "factory":
            for mode, row in factories.get(business["key"], {}).items():
                found = take(row)
                if found is not None:
                    plans[mode] = found
        elif kind == "office":
            row = offices.get(business["key"])
            found = take(row)
            if found is not None:
                plans["office"] = found
            opened = take((row or {}).get("openCover"))
            if opened is not None:
                plans["open"] = opened
        unstaffed = {}
        base = shops.get(business["key"]) if kind == "shop" else offices.get(business["key"]) if kind == "office" else None
        if base and not base.get("failed"):
            pairs = (("demand", base.get("shifts")), ("full", (base.get("fullCover") or {}).get("shifts")),
                     ("open", (base.get("openCover") or {}).get("shifts"))) \
                if kind == "shop" else (("office", base.get("shifts")),
                                        ("open", (base.get("openCover") or {}).get("shifts")))
            done, now = [], _unstaffed_now(base)
            for mode, shifts in pairs:
                if kind == "office" and mode == "open":
                    opened = base.get("openCover")
                    if opened:
                        gap = _unstaffed(opened, shifts or (), own.get(business["key"], set()),
                                         training, _unstaffed_now(opened))
                        if gap:
                            unstaffed[mode] = gap
                    continue
                shifts = shifts or ()
                gap = next((copy.deepcopy(found) for other, found in done if other == shifts),
                           False)
                if gap is False:
                    gap = _unstaffed(base, shifts, own.get(business["key"], set()), training,
                                     now)
                done.append((shifts, gap))
                if gap:
                    unstaffed[mode] = gap
        sites.append({
            "key": business["key"],
            "name": business["name"],
            "kind": kind,
            "address": {"street": reg.get("StreetName"), "number": reg.get("StreetNumber")},
            "planned": kind in ("shop", "office", "factory"),
            **({"noHours": True} if no_hours else {}),
            **({"unstaffed": unstaffed} if unstaffed else {}),
            "new": not business.get("staff"),
            "accepts": list(ASSIGN_SKILLS.get(business["typeSlug"], ())),
            "plans": {mode: plans[mode] for mode in _in_order(plans)},
            "facts": _site_facts(save, reg),
            "stations": _station_facts(save, reg, [
                station["id"] for row in rows_of(kind, business["key"])
                for station in (row or {}).get("stations") or ()
            ] or _station_roots(save, reg)),
        })
    for row in staffing:
        take(row)
        take(row.get("fullCover"))
        take(row.get("openCover"))
    for rows in factories.values():
        for row in rows.values():
            take(row)
    for row in office_staffing:
        take(row)
        take(row.get("openCover"))

    employees = [e for e in save.items(save.root.get("EmployeeInstances")) if isinstance(e, dict)]
    bench = _in_order({
        e.get("id") for e in employees if not save.address(e.get("assignedAddress"))
        and not ba_street_food.reserved(save, e)
    })
    named = set(bench)
    for site in sites:
        for plan in site["plans"].values():
            named.update(plan["spare"])
            named.update(plan["bench"])
    display_ids = set()
    for row in [*staffing, *(r for rows in factory_staffing.values() for r in rows), *office_staffing]:
        for plan in (row, row.get("fullCover") or {}, row.get("openCover") or {}):
            display_ids.update(p["id"] for p in plan.get("people") or () if p.get("id") is not None)
    people, display_people = {}, {}
    for e in employees:
        pid = e.get("id")
        if pid not in named and pid not in display_ids:
            continue
        char = _character(save, e)
        hourly, wage_complete = ba_economy.hourly(save, pid, e.get("hourlyWage") or 0)
        display = {
            "skills": _skill_rows(char),
            "wage": money(hourly),
            **_wage_basis(save, wage_complete),
        }
        if pid in display_ids:
            display_people[pid] = display
        if pid not in named:
            continue
        addr = save.address(e.get("assignedAddress"))
        people[pid] = {
            "name": char["name"],
            **display,
            "site": site_key(addr) if addr else None,
            "hours": e.get("assignedWeeklyHours") or 0,
            "demands": _in_order(
                {d for d in save.items(e.get("demands")) if isinstance(d, str)}),
            "training": bool(save.deref(e.get("trainingSession"))),
        }
    return {
        "sites": sites,
        "bench": bench,
        "people": {pid: people[pid] for pid in _in_order(people)},
        "displayPeople": {pid: display_people[pid] for pid in _in_order(display_people)},
        "demandKinds": {
            slug: DEMAND_SCOPE[JOB_DEMANDS[slug][0]]
            for slug in sorted(JOB_DEMANDS)
            if JOB_DEMANDS[slug][0] in DEMAND_SCOPE
        },
        "company": _company_facts(save),
        "recruiting": _recruiting(save),
    }


def _recruiting(save: Save) -> dict:
    out = collections.Counter()
    for plan in save.items(save.root.get("headhunterPlans")):
        if isinstance(plan, dict) and plan.get("assignedEmployeeId") and plan.get("isRecruiting") \
                and isinstance(plan.get("skillRecruiting"), str):
            out[plan["skillRecruiting"]] += 1
    return {skill: out[skill] for skill in sorted(out)}


def _lower_first(text: str) -> str:
    return " ".join(
        word if word.isupper() and len(word) > 1 else word.lower()
        for word in text.split(" ")
    )


def _role_words(role: dict, office: bool) -> dict:
    if office:
        return {
            "noun": None,
            "staffing": (msg("sp.py.limit.staffing", "staffing"),
                         msg("sp.py.fix.office.staff", "more staff at the computers on those hours")),
            "posts": (msg("sp.py.workstations", "workstations"),
                      msg("sp.py.fix.office.post", "another computer workstation")),
        }
    if role["skill"] == SERVICE_SKILL and not role.get("shared"):
        return {
            "noun": None,
            "staffing": (msg("sp.py.limit.staffing", "staffing"),
                         msg("sp.py.fix.service.staff", "more service staff on those hours")),
            "posts": (msg("sp.py.limit.registers", "registers"), msg("sp.py.fix.service.post", "another counter")),
        }
    station = _lower_first(role["station"])
    role_name = tok(role["skill"], role["label"])
    station_name = tok(role.get("stationKey"), role["station"])
    if role.get("shared"):
        staffing = (
            msg("sp.py.limit.station.staff", "{station} staffing",
                station=station, station_name=station_name),
            msg("sp.py.fix.station.staff", "another {role} at the {station}",
                role=role_name, station=station, station_name=station_name),
        )
    else:
        staffing = (
            msg("sp.py.limit.role", "{role} staffing", role=role_name),
            msg("sp.py.fix.role.staff", "another {role} on those hours", role=role_name),
        )
    return {
        "noun": _plural(station),
        "stationName": station_name,
        "staffing": staffing,
        "posts": (msg("sp.py.limit.station", "{stations}", stations=_plural(station), station_name=station_name),
                  msg("sp.py.fix.role.post", "another {station}", station=station, station_name=station_name)),
    }


KIND_ORDER = {"the building": 0, "cinema furniture": 1, "staffing": 2, "registers": 3}


def _limit_order(limit: tuple) -> tuple:
    kind, skill = limit
    return (KIND_ORDER[kind], skill is None, str(skill))


def _hour_findings(grids: list, businesses: list, wages: dict) -> list:
    out = []
    for grid in grids:
        uncertain = grid.get("countsOnly")
        if uncertain and not grid.get("cinemaCapacity"):
            continue
        basket = grid["basket"] or 0
        door = grid["door"]

        office = grid.get("office", False)
        roles = {_role_key(role): role for role in grid["roles"]}
        by_limit = collections.defaultdict(lambda: collections.defaultdict(set))
        if uncertain:
            for wd, hours in enumerate(grid["customers"]):
                for hour, seen in enumerate(hours):
                    if door and seen is not None and seen >= door * AT_CAP:
                        by_limit[(("cinema furniture", None),)][wd].add(hour)
        for wd, hour in (() if uncertain else sorted(_capped_cells(grid))):
            if door and door <= grid["staffed"][wd][hour]:
                limit = "cinema furniture" if grid.get("cinemaCapacity") else "the building"
                tied = [(limit, None)]
                if limit == "cinema furniture" and door == grid["staffed"][wd][hour]:
                    tied.extend(("staffing", _role_key(r)) for r in roles.values()
                                if r["staffed"][wd][hour] == door < r["counters"])
                by_limit[tuple(sorted(tied, key=_limit_order))][wd].add(hour)
                continue
            site_staffed = grid["staffed"][wd][hour]
            here = tuple(sorted(
                (
                    (
                        "staffing"
                        if r["staffed"][wd][hour] < r["counters"]
                        else "registers",
                        _role_key(r),
                    )
                    for r in roles.values()
                    if r["staffed"][wd][hour] == site_staffed
                ),
                key=_limit_order,
            ))
            if here:
                by_limit[here][wd].add(hour)

        for limits in sorted(
            by_limit, key=lambda ks: tuple(_limit_order(k) for k in ks)
        ):
            capped = {wd: sorted(hours) for wd, hours in by_limit[limits].items()}
            cells = [(wd, h) for wd in sorted(capped) for h in capped[wd]]
            ceilings = [door if uncertain else grid["effective"][wd][h] for wd, h in cells]
            finding = {
                "kind": "cap",
                "key": grid["key"],
                "site": grid["name"],
                "office": office,
                "hours": len(cells),
                "when": _hour_phrase(capped),
                "cap": min(ceilings),
                "capTop": max(ceilings),
                "basket": basket,
                "throughput": money(
                    sum(grid["customers"][wd][h] for wd, h in cells) * basket / 7
                ),
            }
            finding["heldBy"] = [
                ["door"] if kind == "the building"
                else ["furniture"] if kind == "cinema furniture"
                else ["staff" if kind == "staffing" else "post", skill]
                for kind, skill in limits
            ]
            if limits[0][0] == "cinema furniture":
                words = {
                    "kiosk": msg("sp.py.cinema.kiosks", "ticket kiosks"),
                    "screen": msg("sp.py.cinema.screens", "cinema screens"),
                    "projection": msg("sp.py.cinema.booths", "projection booths"),
                    "concessions": msg("sp.py.cinema.registers", "concessions stand registers"),
                }
                items = [words[key] for key in grid["cinemaCapacity"]["limits"]]
                finding["limit"] = msg("sp.py.cinema.limit", "capacity of the {items}",
                                       items=_sp_list(items, " and "))
                finding["fix"] = msg("sp.py.cinema.more", "more {items}, with the employee stations staffed",
                                     items=_sp_list(items, " and "))
                finding["limits"] = 1
                finding["noun"] = msg("sp.py.cinema.capacity", "available cinema capacity")
                staff_words = [_role_words(roles[skill], office)["staffing"]
                               for kind, skill in limits if kind == "staffing"]
                if staff_words:
                    finding["limit"] = _sp_list([finding["limit"], *[w[0] for w in staff_words]], " and ")
                    finding["fix"] = _sp_list([finding["fix"], *[w[1] for w in staff_words]], " and ")
                    finding["limits"] += len(staff_words)
            elif limits[0][0] == "the building":
                finding["limit"] = msg("sp.py.limit.building", "the building")
                finding["fix"] = ""
            else:
                said = [
                    (
                        _role_words(roles[skill], office),
                        "staffing" if kind == "staffing" else "posts",
                    )
                    for kind, skill in limits
                ]
                finding["limit"] = _sp_list([w[part][0] for w, part in said], " and ")
                finding["fix"] = _sp_list([w[part][1] for w, part in said], " and ")
                finding["limits"] = len(said)
                finding["noun"] = (
                    _sp_station_noun(said[0][0])
                    if len(said) == 1
                    else _sp_list([_sp_station_noun(w) or _sp_counters(office) for w, _ in said], " and ")
                )
            out.append(finding)

        if uncertain:
            continue

        wages_here = wages.get(grid["key"], {})
        best = None
        runs_here = []
        for role in grid["roles"]:
            for wd in range(7):
                if grid["thin"][wd]:
                    continue
                run = []
                for hour in range(25):
                    seen = grid["customers"][wd][hour] if hour < 24 else None
                    on = role["onShift"][wd][hour] if hour < 24 else 0
                    cap = role["staffed"][wd][hour] if hour < 24 else 0
                    slack = (
                        seen is not None
                        and on >= IDLE_STAFF
                        and cap > max(seen, 0.5) * IDLE_RATIO
                    )
                    if slack:
                        per_post = cap / on if on else 0
                        needed = max(1, math.ceil(seen / per_post)) if per_post else 1
                        run.append((hour, on - needed, seen, on))
                        continue
                    role_wage = wages_here.get(role["skill"])
                    if len(run) >= IDLE_RUN and role_wage:
                        for _, piece in itertools.groupby(run, key=lambda r: r[3]):
                            piece = list(piece)
                            spare = sum(r[1] for r in piece)
                            runs_here.append(
                                {
                                    "noun": _sp_station_noun(_role_words(role, office)),
                                    "wd": wd,
                                    "hours": [r[0] for r in piece],
                                    "staff": piece[0][3],
                                    "seen": [r[2] for r in piece],
                                    "spare": spare,
                                    "worth": spare * role_wage / 7,
                                }
                            )
                            if not best or spare > best["spare"]:
                                best = {
                                    "wd": wd,
                                    "from": piece[0][0],
                                    "to": piece[-1][0] + 1,
                                    "spare": spare,
                                    "staff": piece[0][3],
                                    "seen": round(sum(r[2] for r in piece) / len(piece)),
                                    "role": role,
                                    "wage": role_wage,
                                }
                    run = []
        if best:
            wage = best["wage"]
            out.append(
                {
                    "kind": "idle",
                    "key": grid["key"],
                    "site": grid["name"],
                    "office": office,
                    "noun": _sp_station_noun(_role_words(best["role"], office)),
                    "day": WEEKDAYS[best["wd"]],
                    "from": best["from"],
                    "to": best["to"],
                    "staff": best["staff"],
                    "seen": best["seen"],
                    "spare": best["spare"],
                    "worth": money(best["spare"] * wage / 7),
                    "week": _idle_week(runs_here),
                }
            )
    return out


def _idle_week(runs: list) -> dict:
    parts = collections.OrderedDict()
    seen = {}
    for run in runs:
        part = parts.setdefault(
            (run["noun"], run["staff"]),
            {"noun": run["noun"], "staff": run["staff"], "spare": 0, "hours": {}},
        )
        part["spare"] += run["spare"]
        part["hours"].setdefault(run["wd"], set()).update(run["hours"])
        for hour, customers in zip(run["hours"], run["seen"]):
            seen[(run["wd"], hour)] = customers
    return {
        "spare": sum(r["spare"] for r in runs),
        "worth": money(sum(r["worth"] for r in runs)),
        "seen": round(sum(seen.values()) / len(seen)) if seen else 0,
        "cells": [list(cell) for cell in sorted(seen)],
        "parts": [
            {"noun": p["noun"], "staff": p["staff"], "spare": p["spare"],
             "when": _hour_phrase(p["hours"], sep=" and ")}
            for p in parts.values()
        ],
    }


IDLE_PARTS = 2


def _idle_parts(parts: list, default):
    ranked = sorted(range(len(parts)), key=lambda i: (-(parts[i].get("spare") or 0), i))
    named = sorted(ranked[:IDLE_PARTS])
    said = _sp_list([
        msg("sp.py.idle.part", {"one": "{n} {noun} {when}", "other": "{n} {noun} {when}"},
            n=parts[i]["staff"], noun=parts[i]["noun"] or default, when=parts[i]["when"])
        for i in named
    ], "; ")
    more = len(parts) - len(named)
    if more:
        return msg("sp.py.idle.more", {"one": "{parts} (and {n} more)", "other": "{parts} (and {n} more)"},
                   parts=said, n=more)
    return said


GLOBAL_HOOD = "ba:neighborhood_global"
HYPE_EVENT = 2
SUPPLIER_EVENTS = {
    3: "Product shortage",
    4: "Supplier strain",
    5: "Backorder",
    6: "Supplier strain",
}
HISTORY_DAYS = 60
TREND_WINDOW = 7
BROWSER_HISTORY_DAYS = 14
BROWSER_HISTORY_CHARACTERS = 8


def _market_event_active(event, day):
    start = event.get("startDay") or 0
    return not event.get("stopped") and start <= day < start + (event.get("durationInDays") or 0)


def _supply_event_items(save, day) -> set:
    return {
        e["itemName"] for e in save.items(save.root.get("marketEvents"))
        if e and e.get("itemName") and e.get("type") in (3, 4) and _market_event_active(e, day)
    }


def _wiki_market_prices(save, day):
    blocked = dict.fromkeys(_in_order(_supply_event_items(save, day)), "Supply-event pricing unavailable")
    prices = {}
    buildings = load_buildings(save)
    for b in save.items(save.root.get("BuildingRegistrations")):
        if not b or b.get("temporarilyClosed") or not b.get("BusinessName"):
            continue
        building = buildings.get(_address_of(b))
        hood = hood_key(building)
        for line in save.items(b.get("retailPrices")):
            if not line or not line.get("itemName"):
                continue
            price = _configured_price(line.get("price"))
            if price is None or line["price"] <= 0:
                continue
            item = line["itemName"]
            if not hood:
                blocked[item] = "Seller location unavailable"
                continue
            key = (item, hood)
            prices[key] = min(prices.get(key, price), price)
    return prices, blocked


def _price_level(hood: dict) -> float:
    shares = (hood.get("w") or 0, hood.get("m") or 0, hood.get("u") or 0)
    return sum(w * s for w, s in zip(PRICE_ACCEPTANCE, shares)) / (sum(shares) or 1)


def _price_ceiling(reference: float, level: float, monopoly: bool) -> float:
    price = min(reference * (level + (MONOPOLY_PRICE_BONUS if monopoly else 0)), PRICE_LIMIT)
    return math.floor(price * (1 - PRICE_SINGLE_PRECISION) * 100) / 100


def _pricing_managers(save: Save, staff: list) -> dict:
    people = {p["id"]: p for p in staff}
    out = {}
    for plan in save.items(save.root.get("pricingManagerPlans")):
        person = people.get(plan.get("assignedEmployeeId"))
        hood = plan.get("supervisedNeighborhood")
        if person and hood and hood not in out:
            out[hood] = {"name": person["name"],
                         "manual": _in_order({i for i in save.items(plan.get("manuallyPricedItems")) if isinstance(i, str)})}
    return out


def _price_listings(save: Save, businesses: list, products: dict) -> tuple:
    table = load_buildings(save)
    open_shops = {b["key"]: {line["slug"]: line for line in b["lines"] if not line.get("retired")}
                  for b in businesses if b["status"] in ("retail", "office") and not b.get("closed")}
    own, others, unplaced = collections.defaultdict(list), {}, set()
    for reg in save.items(save.root.get("BuildingRegistrations")):
        if not reg or reg.get("temporarilyClosed") or not reg.get("BusinessName"):
            continue
        hood = hood_key(table.get(_address_of(reg)))
        shop = open_shops.get(site_key(_address_of(reg, strict=True)), {}) if reg.get("RentedByPlayer") else {}
        seen = set()
        for listing in save.items(reg.get("retailPrices")):
            item = listing.get("itemName") if listing else None
            price = _configured_price(listing.get("price")) if item in products else None
            if not price or item in seen:
                continue
            seen.add(item)
            if not hood:
                unplaced.add(item)
            elif item in shop:
                own[(item, hood)].append((site_key(_address_of(reg, strict=True)), price, shop[item].get("_paid") or 0))
            else:
                others[(item, hood)] = min(others.get((item, hood), price), price)
    return own, others, unplaced


def _pricing(save: Save, names: Names, businesses: list, staff: list, day: int,
             mod_rules: ModRules | None = None) -> dict:
    mod_rules = mod_rules or ModRules(save)
    out = {"rows": [], "gain": 0, "managers": _pricing_managers(save, staff)}
    unknown = mod_rules.price_response_unknown
    if unknown:
        return {**out, "unavailable": unknown}
    rules, _prices = mod_rules.tables(load_store_rules(), {})
    products = {item: row for item, row in (rules.get("products") or {}).items() if (row.get("p") or 0) > 0}
    hoods = rules.get("hoods") or {}
    own, others, unplaced = _price_listings(save, businesses, products)
    monopolies = {
        (entry.get("itemName"), value.get("neighborhood"))
        for entry in save.items(save.root.get("productMarketEntries"))
        for value in save.items(entry.get("demandValues")) if value.get("hasPlayerMonopoly")
    }
    blocked = _supply_event_items(save, day) | unplaced | set(
        mod_rules.price_unavailable({item for item, _hood in own}))
    total = 0.0
    for item, hood in sorted(own):
        if item in blocked or hood not in hoods:
            continue
        product, listed = products[item], own[(item, hood)]
        usual, asked = product["p"], others.get((item, hood))
        monopoly = (item, hood) in monopolies and hood in (product.get("l") or [hood])
        level = _price_level(hoods[hood])
        reference = min(usual, asked) if asked else usual
        best = _price_ceiling(reference, level, monopoly)
        now = _price_ceiling(min(reference, *(price for _key, price, _paid in listed)), level, monopoly)
        manager = out["managers"].get(hood)
        managed = bool(manager and product.get("d") and item not in manager["manual"])
        sites = []
        for key, price, paid in sorted(listed):
            state = ("over" if price > best + PRICE_NOISE else "held" if price > now + PRICE_NOISE
                     else "under" if price < best - PRICE_NOISE else "ok")
            below = price < best - PRICE_NOISE
            gain = (best - price) * paid if below else 0.0
            sites.append({"key": key, "price": price, "paid": round(paid, 2), "state": state, "below": below,
                          "gain": round(gain, 2)})
        gain = sum(site["gain"] for site in sites)
        total += 0 if managed else gain
        out["rows"].append({
            "slug": item, "item": names.label(item), "hood": hood, "best": best, "now": now,
            "usual": round(usual, 2), "asked": asked, "level": round(level * 100, 1), "monopoly": monopoly,
            "managed": managed, "gain": round(gain, 2), "sites": sites,
        })
    out["rows"].sort(key=lambda row: (-row["gain"], row["slug"], row["hood"]))
    out["gain"] = money(total)
    return out


def _market(
    save: Save, names: Names, businesses: list, day: int, history, character: str
) -> dict:
    trading = [
        b
        for b in businesses
        if b["neighbourhood"] and b["status"] in ("retail", "office")
    ]

    sells = collections.defaultdict(set)
    for b in trading:
        for line in b["lines"]:
            if line["price"] and not line.get("retired"):
                sells[line["slug"]].add(b["neighbourhood"])
    makes = set()
    for plan in save.items(save.root["logisticsManagerPlans"]):
        if not plan.get("isFactory"):
            continue
        for dest in save.items(plan["destinations"]):
            for target in save.items(dest["stockTargets"]):
                makes.add(target["itemName"])

    hype = {}
    starts = {}
    shortages = []
    for event in save.items(save.root["marketEvents"]):
        span = event.get("durationInDays") or 0
        start = event.get("startDay") or 0
        left = start + span - day
        if not _market_event_active(event, day):
            continue
        item = event.get("itemName")
        if event["type"] == HYPE_EVENT and item:
            hood = event.get("neighbourhood") or ""
            hype[(item, hood)] = left
            starts[(item, hood)] = start
        elif event["type"] in SUPPLIER_EVENTS and item:
            shortages.append(
                {
                    "item": names.label(item),
                    "slug": item,
                    "kind": SUPPLIER_EVENTS[event["type"]],
                    "where": _importer_name(names, save.address(event.get("address")))
                    if event.get("address")
                    else names.label(event.get("neighbourhood"), "-"),
                    "hood": None if event.get("address") else event.get("neighbourhood") or None,
                    "siteKey": site_key(save.address(event.get("address"))) or None
                    if event.get("address")
                    else None,
                    "daysLeft": left,
                    "mine": item in sells or item in makes,
                }
            )
    shortages.sort(key=lambda s: (not s["mine"], s["daysLeft"]))

    hoods, today_snapshot, rows = [], {}, []
    market_prices, price_gaps = _wiki_market_prices(save, day)
    for entry in save.items(save.root["productMarketEntries"]):
        item = entry["itemName"]
        cells = []
        for value in save.items(entry["demandValues"]):
            if value["neighborhood"] == GLOBAL_HOOD:
                continue
            hood = value["neighborhood"]
            if hood not in hoods:
                hoods.append(hood)
            today_snapshot[f"{item}|{names.label(hood)}"] = value["demand"]
            market_price = None if item in price_gaps else market_prices.get((item, hood))
            price_note = price_gaps.get(item) or (
                "No eligible seller; game fallback unavailable" if market_price is None else "")
            cells.append(
                {
                    "hood": hood,
                    "demand": value["demand"],
                    "providers": value["providers"],
                    "monopoly": bool(value["hasPlayerMonopoly"]),
                    "sell": hood in sells.get(item, ()),
                    "hype": hype.get((item, hood)),
                    "marketPrice": market_price,
                    **({"marketPriceNote": price_note} if price_note else {}),
                }
            )
        if cells:
            rows.append(
                {
                    "item": names.label(item),
                    "slug": item,
                    "sell": bool(sells.get(item)),
                    "make": item in makes,
                    "cells": cells,
                }
            )

    by_item_hood = {
        (row["slug"], cell["hood"]): cell for row in rows for cell in row["cells"]
    }
    catalogue = _type_catalogue(names, {row["slug"] for row in rows})
    mine_types = {
        b["typeSlug"] for b in businesses if b["status"] in ("retail", "office")
    }

    seen = history.demand(character, day, today_snapshot)
    span = seen["span"]
    for row in rows:
        for cell in row["cells"]:
            was = seen["was"].get(f"{row['slug']}|{names.label(cell['hood'])}")
            cell["delta"] = (cell["demand"] - was) if was is not None else None

    hoods.sort(key=names.label)
    for row in rows:
        by_hood = {c["hood"]: c for c in row["cells"]}
        row["cells"] = [by_hood.get(h) for h in hoods]
        live = [c for c in row["cells"] if c]
        row["peak"] = max((c["demand"] for c in live), default=0)
        row["rising"] = max((c["delta"] or 0 for c in live), default=0)
        row["hyped"] = any(c["hype"] for c in live)
        open_cells = [c for c in live if not c["sell"]]
        best = max(
            open_cells, key=lambda c: (c["demand"], -c["providers"]), default=None
        )
        row["gap"] = (
            {
                "hood": best["hood"],
                "demand": best["demand"],
                "providers": best["providers"],
            }
            if best
            else None
        )
    rows.sort(key=lambda r: (not (r["sell"] or r["make"]), -r["peak"]))

    gaps = []
    for row in rows:
        for cell in row["cells"]:
            if not cell or cell["sell"] or cell["demand"] < 50:
                continue
            gaps.append(
                {
                    "item": row["item"],
                    "slug": row["slug"],
                    "hood": cell["hood"],
                    "demand": cell["demand"],
                    "providers": cell["providers"],
                    "make": row["make"],
                    "hype": cell["hype"],
                }
            )
    gaps.sort(key=lambda g: (g["providers"], -g["demand"]))

    singles = []
    if span:
        for row in rows:
            for cell in row["cells"]:
                if cell and cell["delta"] and abs(cell["delta"]) >= 5:
                    singles.append(
                        {
                            "item": row["item"],
                            "slug": row["slug"],
                            "hood": cell["hood"],
                            "demand": cell["demand"],
                            "delta": cell["delta"],
                            "sell": cell["sell"],
                        }
                    )
    opened_in = collections.defaultdict(list)
    if span:
        for b in trading:
            if day - b["opened"] <= span:
                opened_in[(b["neighbourhood"], b["type"])].append(b)
    movers = _group_movers(
        singles, _family_of(catalogue, names, mine_types), opened_in
    )

    stores = {(b["typeSlug"], b["neighbourhood"]) for b in trading}
    shops = {k: v for k, v in catalogue.items() if k not in OFFICE_TYPES}
    offices = {k: v for k, v in catalogue.items() if k in OFFICE_TYPES}
    fees = set().union(*offices.values())
    for row in rows:
        row["office"] = row["slug"] in fees
    types = _type_demand(shops, by_item_hood, hoods, names, mine_types, stores)
    office_hoods = {hood_key(r) for r in load_buildings(save).values() if r.get("t") == "office"}
    return {
        "hoods": hoods,
        "rows": rows,
        "catalogue": {kind: sorted(items) for kind, items in catalogue.items()},
        "types": types,
        "offices": _office_demand(offices, by_item_hood, hoods, names, mine_types, stores),
        "noOffices": [h for h in hoods if h not in office_hoods] if office_hoods else [],
        "movers": movers,
        "hype": _group_hype(hype, starts, names, sells, makes),
        "shortages": _group_shortages(shortages),
        "gaps": gaps[:20],
        "trendDays": span,
        "trackedDays": seen["days"],
    }


def _family_of(catalogue: dict, names: Names, mine: set) -> dict:
    best = {}
    ordered = sorted(catalogue.items(), key=lambda kv: (kv[0] not in mine, len(kv[1])))
    for kind, items in ordered:
        for item in items:
            best.setdefault(item, names.label(kind))
    return best


def _group_movers(singles: list, family: dict, opened_in: dict) -> list:
    buckets = collections.OrderedDict()
    for row in sorted(singles, key=lambda m: (not m["sell"], -abs(m["delta"]))):
        key = (row["hood"], row["delta"] > 0, family.get(row["slug"], row["item"]))
        bucket = buckets.setdefault(
            key,
            {
                "hood": row["hood"],
                "family": family.get(row["slug"], row["item"]),
                "up": row["delta"] > 0,
                "items": [],
                "deltas": [],
                "sell": False,
            },
        )
        bucket["items"].append(row["item"])
        bucket["deltas"].append(row["delta"])
        bucket["demand"] = row["demand"]
        bucket["sell"] = bucket["sell"] or row["sell"]

    out = []
    for bucket in buckets.values():
        deltas = bucket["deltas"]
        opened = opened_in.get((bucket["hood"], bucket["family"]), [])
        blame = opened[0] if opened and not bucket["up"] else None
        out.append(
            {
                "hood": bucket["hood"],
                "family": bucket["family"],
                "up": bucket["up"],
                "count": len(deltas),
                "items": bucket["items"][:3],
                "delta": round(sum(deltas) / len(deltas)),
                "worst": max(deltas) if bucket["up"] else min(deltas),
                "demand": bucket["demand"],
                "sell": bucket["sell"],
                "openedHere": blame["name"] if blame else None,
                "openedDay": blame["opened"] if blame else None,
            }
        )
    out.sort(key=lambda m: (not m["sell"], -abs(m["delta"]) * m["count"]))
    return out[:6]


def _type_catalogue(names: Names, tradeable: set) -> dict:
    catalogue = {}
    for kind, items in _type_catalogue_from_help(names).items():
        kept = items & tradeable
        if kept:
            catalogue[kind] = kept
    return catalogue


def _type_demand(
    catalogue: dict, demand: dict, hoods: list, names: Names, mine: set, stores: set
) -> list:
    rows = []
    for kind, items in catalogue.items():
        cells = []
        for hood in hoods:
            scores = [
                demand[(item, hood)]
                for item in items
                if (item, hood) in demand
            ]
            if not scores:
                cells.append(None)
                continue
            cells.append(
                {
                    "hood": hood,
                    "demand": round(sum(x["demand"] for x in scores) / len(scores)),
                    "count": len(scores),
                    "providers": round(
                        sum(x["providers"] for x in scores) / len(scores)
                    ),
                    "sell": sum(1 for x in scores if x["sell"]),
                    "here": (kind, hood) in stores,
                }
            )
        live = [c for c in cells if c]
        if not live:
            continue
        rows.append(
            {
                "type": names.label(kind),
                "slug": kind,
                "products": len(items),
                "mine": kind in mine,
                "cells": cells,
                "peak": max(c["demand"] for c in live),
            }
        )
    return sorted(rows, key=lambda r: (-r["peak"], r["type"]))


def _office_demand(
    catalogue: dict, demand: dict, hoods: list, names: Names, mine: set, stores: set
) -> list:
    rows = []
    for kind, fees in catalogue.items():
        cells = []
        for hood in hoods:
            scores = [demand[(fee, hood)] for fee in fees if (fee, hood) in demand]
            if not scores:
                cells.append(None)
                continue
            deltas = [x["delta"] for x in scores if x["delta"] is not None]
            cells.append(
                {
                    "hood": hood,
                    "demand": round(sum(x["demand"] for x in scores) / len(scores)),
                    "providers": round(sum(x["providers"] for x in scores) / len(scores)),
                    "hype": max((x["hype"] or 0 for x in scores), default=0) or None,
                    "delta": round(sum(deltas) / len(deltas)) if deltas else None,
                    "here": (kind, hood) in stores,
                }
            )
        live = [c for c in cells if c]
        if not live:
            continue
        rows.append(
            {
                "type": names.label(kind),
                "slug": kind,
                "fees": [names.label(fee) for fee in sorted(fees)],
                "feeSlugs": sorted(fees),
                "mine": kind in mine,
                "cells": cells,
                "peak": max(c["demand"] for c in live),
            }
        )
    return sorted(rows, key=lambda r: (-r["peak"], r["type"]))


def _group_hype(hype: dict, starts: dict, names: Names, sells: dict, makes: set) -> list:
    waves = collections.defaultdict(list)
    for (item, hood), left in hype.items():
        waves[(hood, left)].append(item)
    out = []
    for (hood, left), items in waves.items():
        began = min(starts.get((i, hood), 0) for i in items)
        out.append(
            {
                "hood": hood,
                "daysLeft": left,
                "startDay": began,
                "items": [names.label(i) for i in sorted(items)],
                "slugs": sorted(items),
                "count": len(items),
                "mine": any(i in sells or i in makes for i in items),
                "sellHere": any(hood in sells.get(i, ()) for i in items),
            }
        )
    return sorted(out, key=lambda h: (not h["mine"], -h["daysLeft"]))


def _group_shortages(shortages: list) -> list:
    grouped = collections.OrderedDict()
    for row in shortages:
        key = (row["slug"], row["kind"])
        if key in grouped:
            grouped[key]["count"] += 1
            grouped[key]["daysLeft"] = max(grouped[key]["daysLeft"], row["daysLeft"])
        else:
            grouped[key] = dict(row, count=1)
    return sorted(grouped.values(), key=lambda s: (not s["mine"], -s["daysLeft"]))


def _prune_days(store: dict, keep: int, day: int | None = None) -> None:
    keys = sorted(store, key=int)
    if day is None:
        drop = keys[:-keep]
    else:
        before = [k for k in keys if int(k) <= day]
        after = [k for k in keys if int(k) > day]
        drop = before[:-keep] + after[:-keep]
    for old in drop:
        del store[old]


def _counts_only(grids: list) -> None:
    for grid in grids:
        grid["capHours"] = 0
        grid["countsOnly"] = True
        if grid["office"] and not any(grid["open"]):
            grid["open"] = [[list(slot) for slot in day] for day in ALL_DAY_OPEN]


class History:
    def __init__(self, path: str | None):
        self.path = path
        self.writable = True
        self.book = self._load()
        self._touched = set()
        self._retention = None

    def _load(self) -> dict:
        if not self.path or not os.path.exists(self.path):
            return {}
        try:
            with open(self.path, encoding="utf-8") as fh:
                whole = json.load(fh)
            book = whole.get("characters", {}) if isinstance(whole, dict) else None
            if not isinstance(book, dict):
                raise ValueError("no characters table")
            for record in book.values():
                if not isinstance(record, dict):
                    raise ValueError("invalid character record")
                for name in ("days", "ledger", "rivalry", "recipes", "lineNames"):
                    if name not in record:
                        continue
                    table = record[name]
                    if not isinstance(table, dict):
                        raise ValueError(f"invalid {name} table")
                    if name in ("days", "ledger", "rivalry"):
                        for day, entry in table.items():
                            int(day)
                            if not isinstance(entry, dict):
                                raise ValueError(f"invalid {name} day record")
            return book
        except ValueError:
            self.writable = False
            try:
                os.replace(self.path, self.path + ".bad")
            except OSError:
                pass
        except OSError:
            self.writable = False
        return {}

    def _for(self, character: str) -> dict:
        return self.book.setdefault(character, {})

    def demand(self, character: str, day: int, snapshot: dict) -> dict:
        store = self._for(character).setdefault("days", {})
        store[str(day)] = snapshot
        _prune_days(store, HISTORY_DAYS, day)

        earlier = [d for d in sorted(store, key=int) if int(d) < day]
        if not earlier:
            return {"was": {}, "span": 0, "days": len(store)}
        target = day - TREND_WINDOW
        reference = min(earlier, key=lambda d: abs(int(d) - target))
        return {
            "was": store[reference],
            "span": day - int(reference),
            "days": len(store),
        }

    def ledger_entries(self, character: str) -> list:
        store = self._for(character).get("ledger", {})
        return [dict(store[d], day=int(d)) for d in sorted(store, key=int)]

    def ledger(self, character: str, day: int, entry: dict) -> list:
        store = self._for(character).setdefault("ledger", {})
        store[str(day)] = {**store.get(str(day), {}), **entry}
        _prune_days(store, HISTORY_DAYS, day)
        return [dict(store[d], day=int(d)) for d in sorted(store, key=int) if int(d) <= day]

    def rivalry(self, character: str, day: int, today: dict, earlier: dict) -> list:
        store = self._for(character).get("rivalry")
        if not isinstance(store, dict):
            store = self._for(character)["rivalry"] = {}
        for past, record in earlier.items():
            store.setdefault(str(past), record)
        store[str(day)] = today
        _prune_days(store, HISTORY_DAYS, day)
        return [dict(store[d], day=int(d)) for d in sorted(store, key=int) if int(d) <= day]

    def payback(self, character: str) -> dict:
        store = self._for(character).setdefault("payback", {})
        if not isinstance(store, dict):
            store = self._for(character)["payback"] = {}
        for part in ("sites", "chains", "vehicleFees"):
            if not isinstance(store.get(part), dict):
                store[part] = {}
        return store

    def named(self, character: str, updates: dict | None = None) -> dict:
        store = self._for(character).setdefault("lineNames", {})
        for rid, slug in (updates or {}).items():
            self._touched.add((character, rid))
            if slug:
                store[rid] = slug
            else:
                store.pop(rid, None)
        return dict(store)

    def keep_recent(self, character: str, days: int, characters: int, day: int | None = None) -> None:
        self._retention = (character, days, characters, day)
        if character in self.book:
            self.book[character] = self.book.pop(character)
        for old in list(self.book)[:-characters]:
            del self.book[old]
        for name, record in self.book.items():
            _prune_days(record.get("days", {}), days, day if name == character else None)

    def write(self) -> bool:
        if not self.path:
            return True
        if not self.writable:
            return False
        # A build takes seconds and loads this file at its start; a name given
        # in between must not be undone by the build writing what it loaded.
        # Manual names and legacy recipe guesses are preserved from disk: only
        # the names this instance itself changed overrule it.
        disk = self._load()
        if not self.writable:
            return False
        for character, record in disk.items():
            if self._retention is not None:
                self.book[character] = self.book.pop(character, record)
            else:
                self.book.setdefault(character, record)
        if self._retention is not None:
            self.keep_recent(*self._retention)
        for character, ours in self.book.items():
            theirs = disk.get(character, {})
            ours.pop("staffingEvidence", None)
            names = dict(theirs.get("lineNames", {}))
            mine = ours.get("lineNames", {})
            for rid in list(names) + list(mine):
                if (character, rid) in self._touched:
                    if rid in mine:
                        names[rid] = mine[rid]
                    else:
                        names.pop(rid, None)
            ours["lineNames"] = names
            learnt = dict(theirs.get("recipes", {}))
            learnt.update(ours.get("recipes", {}))
            ours["recipes"] = learnt
        tmp = self.path + ".tmp"
        try:
            with open(tmp, "w", encoding="utf-8") as fh:
                json.dump({"characters": self.book}, fh, separators=(",", ":"))
            os.replace(tmp, self.path)
            return True
        except OSError:
            try:
                os.remove(tmp)
            except OSError:
                pass
            return False


def _cash_flow(ledger: list, daily: list, day: int) -> dict | None:
    if len(ledger) < 2:
        return None
    latest = ledger[-1]
    earlier = [e for e in ledger if e["day"] < day]
    if not earlier:
        return None
    target = day - TREND_WINDOW
    ref = min(earlier, key=lambda e: abs(e["day"] - target))
    booked = sum(d["profit"] for d in daily if ref["day"] <= d["day"] < day)
    change = latest["cash"] - ref["cash"]
    flow = {
        "days": day - ref["day"],
        "fromDay": ref["day"],
        "cashFrom": ref["cash"],
        "cashTo": latest["cash"],
        "cashChange": money(change),
        "profit": money(booked),
        "reinvested": money(booked - change),
        "netWorthFrom": None,
        "netWorthTo": None,
        "netWorthChange": None,
    }
    if ref.get("netWorth") is not None and latest.get("netWorth") is not None:
        flow["netWorthFrom"] = ref["netWorth"]
        flow["netWorthTo"] = latest["netWorth"]
        flow["netWorthChange"] = money(latest["netWorth"] - ref["netWorth"])
    return flow


ENDS_A_CHAIN = ("retail", "office")

MAKES_GOODS = frozenset({
    "ba:businesstype_factory",
    "ba:businesstype_foodfactory",
    "ba:businesstype_electronicsfactory",
})


def _chains(save: Save, businesses: list, trends: list) -> list:
    by_key = {b["key"]: b for b in businesses}
    lines = collections.defaultdict(dict)
    arriving = collections.defaultdict(dict)
    fed_by = {}
    makers = {b["key"] for b in businesses if b["typeSlug"] in MAKES_GOODS}
    for plan in save.items(save.root["logisticsManagerPlans"]):
        source = site_key(save.address(plan["targetAddress"]))
        if source not in by_key:
            continue
        if plan.get("isFactory"):
            makers.add(source)
        for dest in save.items(plan["destinations"]):
            target = site_key(save.address(dest["deliveryTargetAddress"]))
            if target not in by_key or target == source:
                continue
            for stock in save.items(dest["stockTargets"]):
                fed_by.setdefault(target, source)
                item = stock.get("itemName")
                lines[source][(target, item)] = None
                arriving[target][item] = None

    ships = {key: {item: None for _, item in shipped} for key, shipped in lines.items()}

    carries = collections.defaultdict(bool)
    ends = collections.defaultdict(frozenset)
    made = collections.defaultdict(frozenset)

    def carried(target: str, item, known: dict) -> frozenset:
        if by_key[target]["status"] in ENDS_A_CHAIN:
            return frozenset(((target, item),))
        return known[(target, item)]

    def gets_somewhere(target: str, item) -> bool:
        site = by_key[target]
        if site["status"] in ENDS_A_CHAIN:
            return True
        if target in makers and item not in ships.get(target, ()):
            return True
        return carries[(target, item)]

    settling = True
    while settling:
        settling = False
        for source, shipped in lines.items():
            if by_key[source]["status"] in ENDS_A_CHAIN:
                continue
            for item in arriving.get(source, ()):
                if carries[(source, item)]:
                    continue
                if any(gets_somewhere(t, i) for t, i in shipped if i == item):
                    carries[(source, item)] = True
                    settling = True

    readings = sum(len(items) for items in arriving.values())
    settling = True
    passes = readings + 2
    while settling and passes:
        settling = False
        passes -= 1
        for source, shipped in lines.items():
            if by_key[source]["status"] in ENDS_A_CHAIN:
                continue
            if source in makers:
                own = [step for step in shipped if not carries[(source, step[1])]]
                everything = frozenset().union(
                    *(carried(t, i, ends) for t, i in own)
                )
                if everything != made[source]:
                    made[source] = everything
                    settling = True
            for item in arriving.get(source, ()):
                onward = frozenset().union(
                    *(carried(t, i, ends) for t, i in shipped if i == item)
                )
                if not carries[(source, item)] and source in makers:
                    found = made[source]
                else:
                    found = onward
                if found != ends[(source, item)]:
                    ends[(source, item)] = found
                    settling = True

    def votes(key: str) -> collections.Counter:
        cast = collections.Counter()
        for target, item in lines.get(key, ()):
            found = carried(target, item, ends)
            if not found:
                continue
            kinds = collections.Counter(by_key[shop]["typeSlug"] for shop, _ in found)
            reach = sum(kinds.values())
            for slug, count in kinds.items():
                cast[slug] += fractions.Fraction(count, reach)
        return cast

    def winner(cast: collections.Counter):
        return min(cast, key=lambda k: (-cast[k], str(k))) if cast else None

    groups = collections.OrderedDict()
    for b in businesses:
        if b["status"] == "vacant":
            key = "\0vacant"
        elif b["status"] in ENDS_A_CHAIN:
            key = b["typeSlug"]
        else:
            key = winner(votes(b["key"])) or "\0support"
        groups.setdefault(key, []).append(b)

    by_trend = {t["key"]: t for t in trends}
    chains = []
    for key, members in groups.items():
        shops = [b for b in members if b["status"] in ENDS_A_CHAIN]
        if key == "\0vacant":
            name = msg("co.chain.name.vacant", "Vacant leases")
        elif key == "\0support":
            name = msg("co.chain.name.support", "Head office and support")
        else:
            b = shops[0] if shops else members[0]
            name = msg("co.chain.name.type", "{chain}", chain=_plural(b["type"]) if shops else b["type"],
                       type=tok(b.get("typeSlug"), b["type"]))
        chains.append(_chain(name, members, fed_by, by_key, by_trend))
    chains.sort(key=lambda c: -c["profit"])
    return chains


def _plural(label: str) -> str:
    if label.endswith("s"):
        return label
    if len(label) > 1 and label.endswith("y") and label[-2].lower() not in "aeiou":
        return label[:-1] + "ies"
    if label.endswith(("sh", "ch", "x", "z")):
        return label + "es"
    return label + "s"


COST_KEYS = ("cogs", "wages", "rent", "marketing", "theft", "licensing")


def _chain(name: str, members: list, fed_by: dict, by_key: dict, by_trend: dict) -> dict:
    index = {b["key"]: b for b in members}
    revenue = sum(b["revenue"] for b in members)
    cost = sum(sum(b[k] for k in COST_KEYS) + b.get("economyExpansion", {}).get("cost", 0)
               + b.get("economyExpansion", {}).get("installation", 0) for b in members)
    profit = sum(b["profit"] for b in members)
    external = sum(b["revenue"] for b in members if b["status"] not in ENDS_A_CHAIN)
    outside = {
        fed_by[b["key"]]
        for b in members
        if b["key"] in fed_by and fed_by[b["key"]] not in index
    }
    earners = [b for b in members if b["revenue"] > 0]
    rows = [by_trend[b["key"]] for b in earners if b["key"] in by_trend]
    ready = bool(rows) and len(rows) == len(earners) and all(r["ready"] for r in rows)
    last7 = money(sum(r["last7"] for r in rows)) if ready else None
    prev7 = money(sum(r["prev7"] for r in rows)) if ready else None
    return {
        "name": name,
        "sites": [b["key"] for b in members],
        "count": len(members),
        "revenue": money(revenue),
        "retailRevenue": money(revenue - external),
        "external": money(external),
        "cost": money(cost),
        "profit": money(profit),
        "margin": round(profit / revenue * 100, 1) if revenue else None,
        "last7": last7,
        "prev7": prev7,
        "change": round((last7 - prev7) / prev7, 4) if ready and prev7 else None,
        "staff": sum(b["staff"] for b in members),
        "suppliedBy": sorted(
            by_key[k]["name"] for k in outside if k in by_key
        ),
        **{k: money(sum(b[k] for b in members)) for k in COST_KEYS},
        **({"economyExpansion": {
            "cost": money(sum(b.get("economyExpansion", {}).get("cost", 0) for b in members)),
            "installation": money(sum(b.get("economyExpansion", {}).get("installation", 0) for b in members)),
            "components": {component: money(sum(b.get("economyExpansion", {}).get("components", {}).get(component, 0)
                                                for b in members)) for component in ba_mods.EE_COMPONENTS
                           if any(component in b.get("economyExpansion", {}).get("components", {}) for b in members)},
        }} if any("economyExpansion" in b for b in members) else {}),
    }


def _site_trends(businesses: list, day: int) -> list:
    out = []
    for i, b in enumerate(businesses):
        if b["status"] == "vacant":
            continue
        series = {s["day"]: s["revenue"] for s in b["series"]}
        last = [series[d] for d in range(day - 7, day) if d in series]
        prev = [series[d] for d in range(day - 14, day - 7) if d in series]
        ready = (
            day - b["opened"] >= TREND_MIN_DAYS and len(last) == 7 and len(prev) == 7
        )
        row = {
            "s": i,
            "key": b["key"],
            "ready": ready,
            "last7": money(sum(last)),
            "prev7": money(sum(prev)),
        }
        row["change"] = (
            round((row["last7"] - row["prev7"]) / row["prev7"], 4)
            if ready and row["prev7"]
            else None
        )
        out.append(row)
    return out


INSTALL_FEE_PER_M2 = 586
PAYBACK_RECENT_DAYS = 14
STATEMENT_WINDOW = 61
PAYBACK_REMEMBER_SLACK = 0.01

_ORDINAL_WORDS = (
    "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth",
    "ninth", "tenth", "eleventh", "twelfth", "thirteenth", "fourteenth",
    "fifteenth", "sixteenth", "seventeenth", "eighteenth", "nineteenth", "twentieth",
)


def _ordinal(n: int) -> str:
    return f"{n}{'th' if 10 <= n % 100 <= 20 else {1: 'st', 2: 'nd', 3: 'rd'}.get(n % 10, 'th')}"


_ORDINALS = {word: _ordinal(i) for i, word in enumerate(_ORDINAL_WORDS, 1)}


def _address_words(text: str) -> str:
    words = re.findall(r"[a-z0-9]+", str(text or "").lower())
    return " ".join(_ORDINALS.get(w, w) for w in words)


def item_price(name: str, paid, prices: dict | None = None) -> float:
    if paid:
        return float(paid)
    table = (prices if prices is not None else load_item_prices())["items"]
    return float((table.get(name) or {}).get("p") or 0)


def setup_cost(items, materials, square_metres, deposit, prices: dict | None = None,
               vehicles: float = 0, occupancy_setup: float = 0) -> dict:
    prices = prices if prices is not None else load_item_prices()
    furniture = sum(item_price(name, paid, prices) for name, paid in items)
    table = prices["materials"]
    walls = sum(float((table.get(m) or {}).get("p") or 0) for m in materials)
    fee = INSTALL_FEE_PER_M2 * float(square_metres or 0)
    deposit = float(deposit or 0)
    vehicles = float(vehicles or 0)
    return {
        "furniture": money(furniture),
        "materials": money(walls),
        "fee": money(fee),
        "deposit": money(deposit),
        "vehicles": money(vehicles),
        "firm": money(furniture + fee + deposit + vehicles + occupancy_setup),
        "self": money(furniture + walls + deposit + vehicles + occupancy_setup),
        **({"economyExpansion": money(occupancy_setup)} if occupancy_setup else {}),
    }


def _vehicle_type(vehicle: dict):
    name = (vehicle or {}).get("vehicleTypeName")
    return name if isinstance(name, str) else None


def _vehicle_deliveries(save: Save, table: dict) -> dict:
    bought = collections.defaultdict(list)
    for t in save.items(save.root.get("Transactions")):
        if not isinstance(t, dict) or t.get("transactionType") != "ba:transaction_vehiclebought":
            continue
        data = {e.get("$k"): e.get("$v") for e in save.items(t.get("transactionData")) if isinstance(e, dict)}
        kind = data.get("vehicleName")
        if isinstance(kind, str) and kind in table:
            bought[kind].append(-float(t.get("amount") or 0) - float(table[kind]))
    by_type = collections.defaultdict(list)
    for v in save.items(save.root.get("VehicleInstances")):
        if isinstance(v, dict) and v.get("id") and _vehicle_type(v) in bought:
            by_type[_vehicle_type(v)].append(v["id"])
    out = {}
    for kind, fees in bought.items():
        ids = by_type[kind][-len(fees):]
        for vid, fee in zip(ids, fees[len(fees) - len(ids):]):
            if fee > 0:
                out[vid] = money(fee)
    return out


def _site_vehicles(save: Save, registration: dict, table: dict) -> dict:
    instances = {v.get("id"): v for v in save.items(save.root.get("VehicleInstances")) if isinstance(v, dict)}
    out = {}
    for slot in save.items(registration.get("vehicleSlots")):
        vid = slot.get("vehicleInstanceId") if isinstance(slot, dict) else None
        if vid and vid in instances:
            out[vid] = float(table.get(_vehicle_type(instances[vid])) or 0)
    return out


def _site_setup(save: Save, registration: dict, addr, prices: dict, vehicles: float = 0) -> dict:
    items = []
    for item in _item_instances(save, registration.get("itemInstances")):
        if item.get("itemName"):
            items.append((item["itemName"], item.get("priceOnPurchase")))
    materials = []
    for design in save.items(registration.get("interiorDesigns")):
        for slot in save.items((save.deref(design) or {}).get("materials")):
            if isinstance(slot, dict) and slot.get("MaterialID"):
                materials.append(slot["MaterialID"])
    building = load_buildings(save).get(addr) or {}
    return setup_cost(items, materials, building.get("m"), registration.get("lastDeposit"), prices, vehicles)


def _install_bills(save: Save, names: Names, addresses: dict) -> dict:
    by_words = {_address_words(names.addr(addr)): key for key, addr in addresses.items()
                if isinstance(addr[0], str)}
    by_addr = {addr: key for key, addr in addresses.items()}
    out = collections.defaultdict(list)
    for t in save.items(save.root.get("Transactions")):
        if not isinstance(t, dict) or t.get("transactionType") != "ba:transaction_interiorinstallation":
            continue
        key = by_addr.get(save.address(t.get("address")))
        if key is None:
            data = {e.get("$k"): e.get("$v") for e in save.items(t.get("transactionData"))
                    if isinstance(e, dict)}
            key = by_words.get(_address_words(data.get("address")))
        if key is None:
            continue
        day = (save.deref(t.get("timestamp")) or {}).get("Day")
        out[key].append((day, -float(t.get("amount") or 0)))
    return out


def payback_outcome(investment: float, days: list, exact: bool, opened: int, rate, not_before=None) -> dict:
    total = 0.0
    for day, profit in days:
        total += profit
        if total >= investment and (not_before is None or day >= not_before):
            if exact:
                return {"state": "reached", "day": day, "after": day - opened}
            return {"state": "latest", "day": day}
    if not exact:
        if rate is not None and rate > 0:
            days = max(1, math.ceil(investment / rate))
            return {"state": "window", "days": days, "day": opened + days}
        return {"state": "window"}
    if rate is None:
        return {"state": "unknown"}
    if rate <= 0:
        return {"state": "never"}
    return {"state": "togo", "days": max(1, math.ceil((investment - total) / rate))}


def _payback_rate(days: list, opened: int):
    selling = [i for i, (day, _p, sales) in enumerate(days) if day > opened and sales > 0]
    if not selling:
        return None
    recent = [p for day, p, _s in days[selling[0]:] if day > opened][-PAYBACK_RECENT_DAYS:]
    return sum(recent) / len(recent) if recent else None


def chain_window_day(members: list):
    if not members:
        return None
    newest = max(opened for opened, _r, _i in members)
    invested = sum(inv for _o, _r, inv in members)
    if sum((rate or 0) * (newest - opened) for opened, rate, _i in members) >= invested:
        return newest
    slope = sum(rate or 0 for _o, rate, _i in members)
    if slope <= 0:
        return None
    need = invested + sum((rate or 0) * opened for opened, rate, _i in members)
    return max(newest, math.ceil(need / slope - 1e-9))


def _member_rate(days: list, opened: int):
    recent = [p for day, p, _s in days if day > opened][-PAYBACK_RECENT_DAYS:]
    return sum(recent) / len(recent) if recent else None


PAYBACK_TRAIL_DAYS = 180
PAYBACK_TRAIL_AFTER = 30


def _payback_trail(days: list, exact: bool, opened: int, memory: dict, invest: float, last_day=None):
    if exact:
        full = [[d, money(p), money(s)] for d, p, s in days if d >= opened]
        before = money(sum(p for d, p, _s in days if d < opened))
        since = days[0][0] if days else None
        memory.pop("rolled", None)
    else:
        if memory.get("rolled"):
            return None, True
        kept = memory.get("trail")
        try:
            kept = [[int(d), float(p), float(s)] for d, p, s in kept] if isinstance(kept, list) else []
        except (TypeError, ValueError):
            kept = []
        if last_day is not None:
            kept = [d for d in kept if d[0] <= last_day]
        if not kept:
            return None, False
        if days and days[0][0] > kept[-1][0] + 1:
            for field in ("trail", "before", "since"):
                memory.pop(field, None)
            memory["rolled"] = True
            return None, True
        full = kept + [[d, money(p), money(s)] for d, p, s in days if d > kept[-1][0]]
        before = money(memory.get("before") or 0)
        since = memory.get("since") if isinstance(memory.get("since"), int) else None
    capped, reached, total = [], None, before
    for d in full:
        total += d[1]
        if reached is None and total >= invest:
            reached = d[0]
        if len(capped) >= PAYBACK_TRAIL_DAYS or (reached is not None and d[0] > reached + PAYBACK_TRAIL_AFTER):
            break
        capped.append(d)
    memory["trail"], memory["before"], memory["since"] = capped, before, since
    return (full, before, since), False


def _payback_row(days: list, cost: dict, exact: bool, opened: int, memory: dict, last_day,
                 not_before=None) -> dict:
    rate = _payback_rate(days, opened)
    row = {
        "since": days[0][0] if days else None,
        "exact": exact,
        "opened": opened,
        "profit": money(sum(p for _d, p, _s in days)),
        "rate": money(rate) if rate is not None else None,
    }
    for mode in ("firm", "self"):
        outcome = payback_outcome(cost[mode], [(d, p) for d, p, _s in days], exact, opened, rate, not_before)
        kept = memory.get(mode)
        if outcome["state"] == "reached":
            memory[mode] = [outcome["day"], cost[mode]]
        elif (isinstance(kept, list) and len(kept) == 2 and last_day is not None
              and kept[0] <= last_day and (not_before is None or kept[0] >= not_before)
              and abs(kept[1] - cost[mode]) <= PAYBACK_REMEMBER_SLACK * max(cost[mode], 1)):
            outcome = {"state": "reached", "day": kept[0], "after": kept[0] - opened, "kept": True}
        row[mode] = outcome
    return row


def _payback(save: Save, names: Names, buildings: list, businesses: list, chains: list,
             stmt_history: list, history, character: str) -> dict:
    prices = load_item_prices()
    regs = {site_key(_address_of(b, strict=True)): b for b in buildings}
    addresses = {key: _address_of(b, strict=True) for key, b in regs.items()}
    bills = _install_bills(save, names, addresses)
    occupancy = ba_mods.ee_records(save)
    vehicle_prices = load_store_rules().get("vehicles") or {}
    deliveries = _vehicle_deliveries(save, vehicle_prices)
    start = stmt_history[0][0] if stmt_history else None
    last_day = stmt_history[-1][0] if stmt_history else None
    whole = len(stmt_history) < STATEMENT_WINDOW
    store = history.payback(character)
    today = save.root.get("Day")
    now = last_day if last_day is not None else (today - 1 if isinstance(today, int) else None)
    kept_day = store.get("day") if isinstance(store.get("day"), int) else None
    older = kept_day is not None and (now is None or now < kept_day)
    if older:
        store = json.loads(json.dumps(store))
    elif now is not None:
        store["day"] = now
    kept_sites, kept_chains = store["sites"], store["chains"]
    existing = {v.get("id") for v in save.items(save.root.get("VehicleInstances")) if isinstance(v, dict)}
    kept_fees = store["vehicleFees"]
    vehicle_fees = {vid: deliveries.get(vid, kept_fees.get(vid)) for vid in existing if vid}
    vehicle_fees = {vid: fee for vid, fee in vehicle_fees.items() if isinstance(fee, (int, float)) and fee > 0}
    kept_fees.clear()
    kept_fees.update(vehicle_fees)

    sites, series, window_exact, runs = {}, {}, {}, {}
    for b in businesses:
        key = b["key"]
        if b["status"] == "vacant" or key not in regs:
            continue
        addr = addresses[key]
        days = [(day, by[addr].get("TotalProfit", 0), by[addr].get("TotalSales", 0))
                for day, by in stmt_history if addr in by]
        opened = b["opened"]
        exact = not days or whole or days[0][0] > start or opened > start
        prior = [i for i, (day, _p, sales) in enumerate(days) if day < opened and sales > 0]
        if prior:
            days, exact = days[prior[-1] + 1:], True
        first = days[0][0] if days else None
        memory = kept_sites.get(key)
        if not isinstance(memory, dict) or memory.get("opened") != opened:
            memory = {"opened": opened}
        held = _site_vehicles(save, regs[key], vehicle_prices)
        cost = _site_setup(save, regs[key], addr, prices,
                           sum(held.values()) + sum(vehicle_fees.get(vid, 0) for vid in held))
        lease = min(opened, first) if first is not None else opened
        selling = next((day for day, _p, sales in days if sales > 0), None)
        billed = sum(amount for day, amount in bills.get(key, ())
                     if exact and (day is None or (day >= lease and (selling is None or day <= selling))))
        if billed:
            memory["bill"] = money(billed)
        billed = memory.get("bill") or 0
        if billed:
            cost["billed"] = money(billed)
            cost["firm"] = money(cost["deposit"] + billed + cost["vehicles"])
        if occupancy is not None:
            fees = {str(stamp): [amount, deducted] for stamp, amount, deducted in memory.get("eeSetup", [])
                    if stamp <= today}
            observed = collections.defaultdict(lambda: [0, 0])
            for stamp, amount, deducted in occupancy["setup"].get(addr, ()):
                if stamp >= lease and stamp <= today:
                    observed[str(stamp)][0] += amount
                    observed[str(stamp)][1] += amount if deducted else 0
            fees.update(observed)
            if fees:
                memory["eeSetup"] = [[int(stamp), *fees[stamp]] for stamp in sorted(fees, key=int)]
                setup = setup_cost([], [], 0, 0, prices, occupancy_setup=sum(amount for amount, _ in fees.values()))
                cost["economyExpansion"] = setup["economyExpansion"]
                for mode in ("firm", "self"):
                    cost[mode] = money(cost[mode] + setup[mode])
                days = [(stamp, profit + fees.get(str(stamp), [0, 0])[1], sales)
                        for stamp, profit, sales in days]
        kept_sites[key] = memory
        series[key] = days
        row = {"costCentre": b["costCentre"], "cost": cost}
        if b["costCentre"]:
            row.update(since=first, exact=exact, opened=opened,
                       profit=money(sum(p for _d, p, _s in days)))
            if exact:
                runs[key] = days
        else:
            window_exact[key] = exact
            full, rolled = _payback_trail(days, exact, opened, memory, max(cost["firm"], cost["self"]), last_day)
            if full is not None:
                trail, before, since = full
                run = ([(since, before, 0)] if since is not None and since < opened else []) + [tuple(d) for d in trail]
                runs[key] = run
                row.update(_payback_row(run, cost, True, opened, memory, last_day))
                row["since"] = since if since is not None else row["since"]
                row["days"] = [list(d) for d in trail]
                row["before"] = before
            else:
                row.update(_payback_row(days, cost, exact, opened, memory, last_day))
                if rolled:
                    row["rolled"] = True
        if ba_economy.report(save, "rlo") is not None:
            row["basis"] = "statement-profit"
            accounting = ba_economy.outside(save, addr)
            row["modAccounting"] = accounting if accounting is not None else {
                "coverage": "unavailable", "knownOmittedCategories": [], "rows": [],
                "statementAdjustment": "none", "balancesAreSeparate": True}
        sites[key] = row
    for key in [k for k in kept_sites if k not in sites]:
        del kept_sites[key]

    out_chains = {}
    for chain in chains:
        members = [k for k in chain["sites"] if k in sites]
        if not members or (all(sites[k]["costCentre"] for k in members)
                           and not any(sales > 0 for k in members for _d, _p, sales in series[k])):
            continue
        cost = {field: money(sum(sites[k]["cost"].get(field, 0) for k in members))
                for field in ("furniture", "materials", "fee", "deposit", "vehicles", "billed", "firm", "self")}
        if any("economyExpansion" in sites[k]["cost"] for k in members):
            cost["economyExpansion"] = money(sum(sites[k]["cost"].get("economyExpansion", 0) for k in members))
        whole = all(k in runs for k in members)
        by_day = collections.defaultdict(lambda: [0.0, 0.0])
        for k in members:
            for day, profit, sales in (runs[k] if whole else series[k]):
                by_day[day][0] += profit
                by_day[day][1] += sales
        days = [(day, p, s) for day, (p, s) in sorted(by_day.items())]
        opened = min(sites[k]["opened"] for k in members)
        exact = whole or all(window_exact.get(k, sites[k]["exact"]) for k in members)
        name = str(chain["name"])
        memory = kept_chains.get(name)
        if not isinstance(memory, dict) or memory.get("opened") != opened:
            memory = {"opened": opened}
        newest = max(sites[k]["opened"] for k in members)
        row = {"sites": members, "cost": cost, **_payback_row(days, cost, exact, opened, memory, last_day, newest)}
        for mode in ("firm", "self"):
            if row[mode]["state"] == "window":
                rates = [(sites[k]["opened"],
                          sites[k].get("rate") if sites[k].get("rate") is not None
                          else _member_rate(series[k], sites[k]["opened"]),
                          sites[k]["cost"][mode]) for k in members]
                day = chain_window_day(rates)
                row[mode] = {"state": "window", "day": day} if day is not None else {"state": "window"}
        kept_chains[name] = memory
        if ba_economy.report(save, "rlo") is not None:
            row["basis"] = "statement-profit"
            observations = [sites[k]["modAccounting"] for k in members]
            row["modAccounting"] = {
                "coverage": ("unavailable" if all(x["coverage"] == "unavailable" for x in observations)
                             else "complete" if all(x["coverage"] == "complete" for x in observations) else "partial"),
                "knownOmittedCategories": sorted({c for x in observations for c in x["knownOmittedCategories"]}),
                "rows": [r for x in observations for r in x["rows"]],
                "statementAdjustment": "none", "balancesAreSeparate": True}
        out_chains[chain["sites"][0]] = row
    for name in [n for n in kept_chains if n not in {str(c["name"]) for c in chains}]:
        del kept_chains[name]
    return {"sites": sites, "chains": out_chains, "recentDays": PAYBACK_RECENT_DAYS}


_store_rules = None


def load_store_rules() -> dict:
    global _store_rules
    if _store_rules is None:
        _store_rules = _load_data(
            "ba_store_rules.json",
            lambda loaded: {**{part: loaded.get(part) or {} for part in STORE_RULE_PARTS},
                            "nonMotorVehicles": loaded.get("nonMotorVehicles") or []},
            lambda: {**{part: {} for part in STORE_RULE_PARTS}, "nonMotorVehicles": []},
            catch=(OSError, ValueError, AttributeError),
        )
    return _store_rules


STORE_RULE_PARTS = ("products", "furniture", "types", "hoods", "banks", "vendors", "vehicles", "skills", "rival")
PLAN_KINDS = ("retail", "office", "cinema", "theater")
PLAN_HQ = "ba:businesstype_headquarters"
WORK_COMPUTER_FLAG = 8388608
PLAN_WAGES = {"cashier": 16, "cleaner": 12, "guard": 15, "perCashier": 30}
PLAN_OFFICE_WAGES = {
    "ba:skill_lawyer": 50, "ba:skill_programmer": 36, "ba:skill_graphicdesigner": 35,
    "ba:skill_eventplanner": 33, "ba:skill_travelagent": 31,
}
MARKETING_CAMPAIGNS = tuple((name.lower(), price, reach) for name, price, reach in MARKETING_TYPES)
BANK_PLACES = {
    "VantanderBankSettings": ("Vantander Bank", ("ba:street_secondavenue", 6)),
    "JensenCapitalSettings": ("Jensen Capital", ("ba:street_fourthavenue", 17)),
}
LOAN_MINIMUM = 500
TUTORIAL_LOAN_FLOOR = 15500
TUTORIAL_LOAN_OBJECTIVE = "tutorial_quest_establish_first_business_objective_1"
BOAT_PRICES = {0: 3_200_000, 1: 2_500_000, 2: 90_000_000}
PLAN_SATISFACTION = 95
PRICE_ACCEPTANCE = (1.2, 1.4, 1.7)
MONOPOLY_PRICE_BONUS = 0.3
PRICE_LIMIT = 10000
PRICE_SINGLE_PRECISION = 1e-6
PRICE_NOISE = 0.015
OWN_PROFIT_DAYS = 14
RAMP = (0.55, 0.92, 0.94, 0.97, 0.99)
RAMP_DAYS = len(RAMP)
SALES_DAYS = 7
FURNITURE_DELIVERY_FEE = 250
MUSIC_FLAG, SEATING_FLAG, SINK_FLAG, TOILET_FLAG = 1024, 4096, 16777216, 33554432
WORKOUT_VARIETY = 5
LAYOUT_SLOTS = {
    "A1": (121, 75, 61), "A2": (176, 120, 74), "B1": (102, 54, 49), "C1": (290, 225, 84),
    "C2": (306, 225, 114), "D2": (416, 345, 95), "F1": (158, 96, 82), "J1": (444, 360, 107),
    "K1": (789, 660, 183), "L1": (294, 204, 114), "M1": (1296, 1131, 212),
    "R1": (2575, 1947, 1019), "S1": (2356, 1821, 943),
}


def _plan_initial(build_at_start, model: str | None, size_cap, type_slug: str, sqm, products) -> float:
    if model == "office":
        return _initial_customers(CAPPED_INITIAL_BUILD, size_cap, type_slug, sqm, products)
    return _initial_customers(build_at_start, size_cap, type_slug, sqm, products)


def optimal_providers(default_price: float) -> int:
    if not default_price:
        return 7
    return min(math.ceil(math.sqrt(1300 / default_price)), 7)


def decor_route(elements: int, floor_slots: int, wall_slots: int, materials: dict, target: int) -> dict | None:
    if not elements or not floor_slots and not wall_slots:
        return None
    if target <= 0:
        return {"floors": 0, "walls": 0, "floor": None, "wall": None, "cost": 0, "score": 0}

    def cheapest(kind):
        paid = [(m["p"], uuid) for uuid, m in materials.items()
                if m.get("t") == kind and m.get("b") and (m.get("p") or 0) > 0]
        return min(paid) if paid else None

    floor, wall = cheapest(1), cheapest(2)
    kinds = sorted([k for k in ((floor, floor_slots, "floor"), (wall, wall_slots, "wall")) if k[0]],
                   key=lambda k: k[0][0])
    slots = floor_slots + wall_slots
    painted = {"floor": 0, "wall": 0}
    spend = 0.0
    for (price, _uuid), room, kind in kinds:
        for _ in range(room):
            if math.floor((min(spend / elements, 100) + 100 * sum(painted.values()) / slots) / 2) >= target:
                break
            painted[kind] += 1
            spend += price
    score = math.floor((min(spend / elements, 100) + 100 * sum(painted.values()) / slots) / 2)
    if score < target:
        return None
    return {"floors": painted["floor"], "walls": painted["wall"],
            "floor": floor[1] if floor and painted["floor"] else None,
            "wall": wall[1] if wall and painted["wall"] else None,
            "floorPrice": floor[0] if floor else None, "wallPrice": wall[0] if wall else None,
            "cost": money(spend), "score": score}


def _decor_routes(elements, floor_slots, wall_slots, materials):
    if not elements or not floor_slots and not wall_slots:
        return {}
    def cheapest(kind):
        return min(((m["p"], key) for key, m in materials.items()
                    if m.get("t") == kind and m.get("b") and (m.get("p") or 0) > 0), default=None)
    floor, wall = cheapest(1), cheapest(2)
    kinds = sorted([kind for kind in ((floor, floor_slots, "floor"), (wall, wall_slots, "wall")) if kind[0]],
                   key=lambda kind: kind[0][0])
    total = floor_slots + wall_slots
    painted, spend, last, routes = {"floor": 0, "wall": 0}, 0.0, 0, {}
    for (price, _key), room, kind in kinds:
        for _ in range(room):
            painted[kind] += 1
            spend += price
            score = math.floor((min(spend / elements, 100) + 100 * sum(painted.values()) / total) / 2)
            if score > last:
                routes[str(score)] = {"floors": painted["floor"], "walls": painted["wall"],
                    "floor": floor[1] if floor and painted["floor"] else None,
                    "wall": wall[1] if wall and painted["wall"] else None,
                    "floorPrice": floor[0] if floor else None, "wallPrice": wall[0] if wall else None,
                    "cost": money(spend), "score": score}
                last = score
            if score >= 100:
                return routes
    return routes


def works_in(facts: dict, kind: str) -> bool:
    if not kind:
        return True
    only = facts.get("o")
    return (not only or kind in only) and kind not in (facts.get("no") or ())


class _OutfitCatalogue:
    def __init__(self, rules, prices):
        self.furniture = rules.get("furniture") or {}
        self.table = prices.get("items") or {}
        self.flag_items = {}
        self.displays = collections.defaultdict(list)
        self.flag_queries = {}
        self.types = {}
        for name, row in self.table.items():
            bits = int(row.get("t") or 0)
            while bits > 0:
                bit = bits & -bits
                self.flag_items.setdefault(bit, []).append(name)
                bits -= bit
        for name, facts in self.furniture.items():
            if (facts.get("c") or 0) > 0:
                for product in dict.fromkeys(facts.get("h") or ()):
                    self.displays[product].append(name)

    def flagged(self, mask):
        if mask > 0 and mask & (mask - 1) == 0:
            return self.flag_items.get(mask, ())
        if mask not in self.flag_queries:
            self.flag_queries[mask] = [n for n, row in self.table.items()
                                       if int(row.get("t") or 0) & mask]
        return self.flag_queries[mask]

    def for_type(self, slug):
        if slug not in self.types:
            self.types[slug] = _OutfitType(self, slug)
        return self.types[slug]


class _OutfitType:
    def __init__(self, catalogue, slug):
        self.catalogue = catalogue
        self.kind = slug.removeprefix("ba:businesstype_")
        self.sold_cache = {}
        self.mount_cache = {}
        self.cost_cache = {}

    def price(self, name):
        return float((self.catalogue.table.get(name) or {}).get("p") or 0)

    def flags(self, name):
        return int((self.catalogue.table.get(name) or {}).get("t") or 0)

    def facts(self, name):
        return self.catalogue.furniture.get(name) or {}

    def sold(self, name, typed=True):
        key = (name, typed)
        if key in self.sold_cache:
            return self.sold_cache[key]
        fits = self.facts(name).get("bt")
        result = (self.price(name) > 0 and bool(self.facts(name).get("v")) and works_in(self.facts(name), self.kind)
                and (not typed or not fits or self.kind in fits))
        self.sold_cache[key] = result
        return result

    def mounts(self, name):
        if name in self.mount_cache:
            return self.mount_cache[name]
        groups = self.facts(name).get("m") or []
        if groups and not isinstance(groups[0], list):
            groups = [groups]
        out = []
        for group in groups:
            under = [m for m in group if self.sold(m)]
            stores = set(self.facts(name).get("v") or ())
            under = ([m for m in under if self.kind in (self.facts(m).get("bt") or ())]
                     or [m for m in under if stores & set(self.facts(m).get("v") or ())] or under)
            if under:
                out.append(min(under, key=lambda m: (self.price(m), m)))
        self.mount_cache[name] = tuple(out)
        return self.mount_cache[name]

    def unit_cost(self, name):
        if name not in self.cost_cache:
            self.cost_cache[name] = self.price(name) + sum(self.price(under) for under in self.mounts(name))
        return self.cost_cache[name]



def outfit_lines(type_slug: str, rules: dict, prices: dict, cap, sqm, copied=None, *, _catalogue=None) -> list:
    t = (rules.get("types") or {}).get(type_slug) or {}
    furniture = rules.get("furniture") or {}
    products = rules.get("products") or {}
    cap = int(cap or 0)

    catalogue = _catalogue or _OutfitCatalogue(rules, prices)
    type_facts = catalogue.for_type(type_slug)
    flags, facts = type_facts.flags, type_facts.facts
    sold, mounts, unit_cost = type_facts.sold, type_facts.mounts, type_facts.unit_cost
    kind = type_facts.kind

    def cheapest(names, typed=True):
        names = [n for n in names if sold(n, typed)]
        return min(names, key=lambda n: (unit_cost(n), n)) if names else None

    def sized(names, typed=True):
        best = None
        for n in _in_order(set(names)):
            if not sold(n, typed):
                continue
            rate = facts(n).get("c") or 0
            qty = max(1, math.ceil(cap / rate)) if rate and cap else 1
            key = (qty * unit_cost(n), -rate, n)
            if best is None or key < best[0]:
                best = (key, n, qty)
        return (best[1], best[2]) if best else (None, 0)

    lines = []

    def add(item, qty, group, why):
        if not item or qty <= 0:
            return
        lines.append({"item": item, "qty": int(qty), "group": group, "why": why})
        for under in mounts(item):
            lines.append({"item": under, "qty": int(qty), "group": group, "why": "mount"})

    def held():
        return {line["item"] for line in lines}

    shelf_products = []
    if type_slug == PLAN_HQ:
        add(cheapest(catalogue.flagged(WORK_COMPUTER_FLAG)), len(t.get("sk") or ()), "staff", "workcomputer")
    for req in t.get("rq") or ():
        if req.get("any") or req.get("lic"):
            continue
        if req.get("i"):
            names = [n for n in req["i"] if n in furniture]
            if not names:
                shelf_products.extend(n for n in req["i"] if n in products)
                continue
        elif req.get("t"):
            names = [n for n in catalogue.flagged(req["t"]) if n in furniture]
        else:
            continue
        name = req.get("n") or ""
        if req.get("sq"):
            item = cheapest(names)
            qty = min(math.ceil(float(sqm or 0) / req["sq"]), req.get("mx") or 1) if sqm else 1
            add(item, max(1, qty), "req", name)
            continue
        item, qty = sized(names)
        add(item, 1, "req", name)
        if qty > 1:
            add(item, qty - 1, "cap", name)

    demands = [d for d, weight in t.get("dm") or () if weight and weight > 0]

    def has(pred):
        return any(pred(n) for n in held())

    for demand in demands:
        if demand == "music" and not has(lambda n: flags(n) & MUSIC_FLAG):
            add(cheapest([n for n in catalogue.flagged(MUSIC_FLAG) if n in furniture], False), 1, "dem", demand)
        elif demand == "seating" and not has(lambda n: flags(n) & SEATING_FLAG):
            add(cheapest([n for n in catalogue.flagged(SEATING_FLAG) if n in furniture], False), 1, "dem", demand)
        elif demand == "sink" and not has(lambda n: flags(n) & SINK_FLAG):
            add(cheapest([n for n in catalogue.flagged(SINK_FLAG) if n in furniture], False), 1, "dem", demand)
        elif demand == "employeeuniforms" and not has(lambda n: "uniform" in (facts(n).get("x") or ())):
            add(cheapest([n for n in furniture if "uniform" in (facts(n).get("x") or ())], False), 1, "dem", demand)
        elif demand in ("toilet", "toiletprivacy") and not has(lambda n: flags(n) & TOILET_FLAG):
            private = "toiletprivacy" in demands
            pool = [n for n in catalogue.flagged(TOILET_FLAG) if n in furniture
                    and (not private or "privacy" in (facts(n).get("x") or ()))]
            add(cheapest(pool, False), 1, "dem", "toilet+privacy" if private and "toilet" in demands else demand)
        elif demand == "workoutvariety":
            trained = {facts(n).get("wt") for n in held() if facts(n).get("wt") is not None}
            offer = {}
            for n in _in_order({n for n in furniture if facts(n).get("wt") is not None}):
                if sold(n) and facts(n)["wt"] not in trained:
                    key = (unit_cost(n), n)
                    if facts(n)["wt"] not in offer or key < offer[facts(n)["wt"]][0]:
                        offer[facts(n)["wt"]] = (key, n)
            for _key, n in sorted(offer.values())[:max(0, WORKOUT_VARIETY - len(trained))]:
                add(n, 1, "dem", demand)

    if t.get("b") in ("cinema", "theater") and cap:
        seats = [n for n in furniture if (facts(n).get("st") or 0) > 0 and kind in (facts(n).get("bt") or ()) and sold(n)]
        if seats:
            screens = sum(line["qty"] for line in lines if line["why"] == "cinemascreen") or 1
            for seat, qty in _cheapest_cover(math.ceil(cap / screens), {n: (facts(n)["st"], unit_cost(n)) for n in seats}):
                add(seat, screens * qty, "cap", "seats")

    covered = set()
    for item, qty, held_products in copied or ():
        add(item, qty, "shelf", list(held_products) or "storage")
        covered.update(held_products)
    shelves = {}
    main = dict(t.get("i") or ())
    for p in [*main, *shelf_products]:
        row = products.get(p) or {}
        if p in covered or row.get("s") or row.get("k") or p in (t.get("f"), t.get("fw")):
            continue
        shows = catalogue.displays.get(p, ())
        item, qty = sized(shows)
        if not item and (main.get(p, 0) >= 1 or p in shelf_products):
            item, qty = sized(shows, False)
        if not item:
            continue
        got = shelves.setdefault(item, [0, []])
        got[0] += qty
        got[1].append(p)
    for item, (qty, held_products) in shelves.items():
        add(item, qty, "shelf", held_products)
    if t.get("ss") and not has(lambda n: "scale" in (facts(n).get("x") or ())) and any(
            (products.get(p) or {}).get("wg")
            for line in lines if line["group"] == "shelf" and isinstance(line["why"], list) for p in line["why"]):
        add(cheapest([n for n in furniture if "scale" in (facts(n).get("x") or ())], False), 1, "req", "scale")
    return lines


CLEANING_STATION = "ba:itemname_cleaningstation"
SECURITY_LOCKER = "ba:itemname_securityguardlocker"
SECURITY_CAMERAS = ("ba:itemname_securitycamera", "ba:itemname_securitycameraroof")


def expansion_displays(type_slug: str, rules: dict, prices: dict, *, _catalogue=None) -> dict:
    catalogue = _catalogue or _OutfitCatalogue(rules, prices)
    typed = catalogue.for_type(type_slug)
    t = (rules.get("types") or {}).get(type_slug) or {}
    products = rules.get("products") or {}

    def kit(item):
        return [[n, 1] for n in (item, *typed.mounts(item))]

    out = {}
    for product, impact in t.get("i") or ():
        row = products.get(product) or {}
        if impact <= 0 or row.get("s") or row.get("k") or product in (t.get("f"), t.get("fw")):
            continue
        extra = []
        if t.get("ss") and row.get("wg"):
            scales = [n for n in catalogue.furniture if "scale" in (typed.facts(n).get("x") or ())
                      and typed.sold(n, False)]
            if not scales:
                continue
            extra = kit(min(scales, key=lambda n: (typed.unit_cost(n), n)))
        options = []
        for item in sorted(catalogue.displays.get(product, ())):
            if typed.sold(item, False):
                options.append({"capacity": typed.facts(item)["c"], "lines": kit(item), "extra": extra})
        if options:
            out[product] = options
    return out


def outfit_optional(type_slug: str, rules: dict, prices: dict, lines: list, *, _catalogue=None) -> list:
    catalogue = _catalogue or _OutfitCatalogue(rules, prices)
    type_facts = catalogue.for_type(type_slug)
    sold, mounts, unit_cost = type_facts.sold, type_facts.mounts, type_facts.unit_cost
    held = {line["item"] for line in lines}
    out = []

    def add(item, qty, why):
        out.append({"item": item, "qty": int(qty), "group": "opt", "why": why})
        for under in mounts(item):
            out.append({"item": under, "qty": int(qty), "group": "opt", "why": "mount"})

    if sold(CLEANING_STATION) and CLEANING_STATION not in held:
        add(CLEANING_STATION, 1, "cleaning")
    if sold(SECURITY_LOCKER):
        if SECURITY_LOCKER not in held:
            add(SECURITY_LOCKER, 1, "security")
        cameras = [n for n in SECURITY_CAMERAS if sold(n)]
        if cameras and not held & set(SECURITY_CAMERAS):
            add(min(cameras, key=lambda n: (unit_cost(n), n)), 1, "security")

    products = rules.get("products") or {}
    shelved = {p for line in lines if isinstance(line["why"], list) for p in line["why"]}
    shelves = {}
    for product, _weight in _plan_extra(type_slug, shelved, rules):
        row = products.get(product) or {}
        if row.get("s") or row.get("k"):
            continue
        shows = [n for n in catalogue.displays.get(product, ()) if sold(n, False)]
        if shows:
            shelves.setdefault(min(shows, key=lambda n: (unit_cost(n), n)), []).append(product)
    for item, held_products in shelves.items():
        add(item, len(held_products), held_products)
    return out


def plan_layout(row: dict) -> str | None:
    if row.get("layoutKnown") is False:
        return None
    if "layout" in row or "size" in row:
        if row.get("layout"):
            return row["layout"]
        street, _, number = str(row.get("key") or "").partition("#")
        found = load_buildings().get((street, int(number))) if number.isdigit() else None
        return plan_layout(found) if found else row.get("size")
    if row.get("z") and row.get("v") is not None and not _layout(row):
        return f"{row['z']}{row['v']}"
    return _layout(row) or row.get("z")


def _building_row(reg: dict, save=None) -> dict:
    return load_buildings(save).get(_address_of(reg)) or {}


def _cheapest_cover(need: int, pieces: dict) -> list:
    if need <= 0 or not pieces:
        return []
    top = need + max(places for places, _price in pieces.values())
    best = [(0.0, None)] + [(math.inf, None)] * top
    for total in range(1, top + 1):
        for name in sorted(pieces):
            places, price = pieces[name]
            if places <= total and best[total - places][0] + price < best[total][0]:
                best[total] = (best[total - places][0] + price, name)
    total = min(range(need, top + 1), key=lambda n: (best[n][0], n))
    counts = collections.Counter()
    while total > 0 and best[total][1]:
        name = best[total][1]
        counts[name] += 1
        total -= pieces[name][0]
    return sorted(counts.items())


def _setup_items(lines: list) -> list:
    return [(line["item"], None) for line in lines for _ in range(line["qty"])]


def _layout_slots(save: Save, regs: list, prices: dict) -> dict:
    table = load_buildings(save)
    materials = prices.get("materials") or {}
    out = dict(LAYOUT_SLOTS)
    for reg in regs:
        layout = _layout(table.get(_address_of(reg)) or {})
        if not layout:
            continue
        designs = list(save.items(reg.get("interiorDesigns")))
        floors = walls = 0
        for design in designs:
            for slot in save.items((save.deref(design) or {}).get("materials")):
                kind = (materials.get(slot.get("MaterialID")) or {}).get("t") if isinstance(slot, dict) else None
                floors += kind == 1
                walls += kind == 2
        if designs and floors:
            out[layout] = (len(designs), floors, walls)
    return out


def _copied_shelving(save: Save, reg: dict, type_slug: str, rules: dict) -> list:
    furniture = rules.get("furniture") or {}
    sells = {p for p, _impact in ((rules.get("types") or {}).get(type_slug) or {}).get("i") or ()}
    counts = collections.Counter()
    for item in _item_instances(save, reg.get("itemInstances")):
        name = item.get("itemName")
        if name:
            counts[name] += 1
    out = []
    for name in _in_order(counts):
        facts = furniture.get(name) or {}
        holds = sorted(sells & set(facts.get("h") or ()))
        if holds or "storage" in (facts.get("x") or ()):
            out.append((name, counts[name], holds))
    return out


def required_placed(placed: collections.Counter, type_slug: str, rules: dict, prices: dict, sqm,
                    available=None, stocked=None) -> list:
    t = (rules.get("types") or {}).get(type_slug) or {}
    furniture = rules.get("furniture") or {}
    table = prices.get("items") or {}
    sells = {p for p, _impact in t.get("i") or ()}
    offered = set(available or ())
    kind = type_slug.removeprefix("ba:businesstype_")

    def holding(products) -> int:
        return sum(n for name, n in placed.items() if products & set((furniture.get(name) or {}).get("h") or ()))

    on_display = set(stocked or ())

    out = []
    for req in t.get("rq") or ():
        if req.get("lic"):
            continue
        if req.get("any"):
            have = holding(sells)
            if not have and sells & offered:
                have = 1
            out.append([req.get("n") or "", 1, have])
            continue
        if req.get("i") and any(n not in furniture for n in req["i"]):
            products = {n for n in req["i"] if n not in furniture}
            have = sum(placed[n] for n in req["i"] if n in furniture and n in placed)
            if not have and products & (offered | on_display):
                have = 1
            out.append([req.get("n") or "", 1, have])
            continue
        if req.get("i"):
            names = set(req["i"])
        elif req.get("t"):
            names = {n for n in placed if int((table.get(n) or {}).get("t") or 0) & req["t"]}
        else:
            continue
        need = 1
        if req.get("sq"):
            need = max(1, math.ceil(float(sqm) / req["sq"])) if sqm else 1
            if req.get("mx"):
                need = min(need, req["mx"])
        out.append([req.get("n") or "", need, sum(placed[n] for n in names if n in placed and works_in(furniture.get(n) or {}, kind))])
    produce = {p for p, row in (rules.get("products") or {}).items() if row.get("wg")}
    if t.get("ss") and not any(row[0] == "scale" for row in out) and (
            holding(sells & produce) or produce & sells & (offered | on_display)):
        out.append(["scale", 1, sum(n for name, n in placed.items() if "scale" in ((furniture.get(name) or {}).get("x") or ()))])
    return out


def _placed_items(save: Save, reg: dict) -> collections.Counter:
    placed = collections.Counter()
    for item in _item_instances(save, reg.get("itemInstances")):
        if item.get("itemName"):
            placed[item["itemName"]] += 1
    return placed


def _stocked_products(save: Save, reg: dict, furniture: dict) -> set:
    out = set()
    for item in _item_instances(save, reg.get("itemInstances")):
        shows = set((furniture.get(item.get("itemName")) or {}).get("h") or ())
        for cargo in save.items(item.get("cargoInstances")):
            if cargo.get("itemName") in shows and (cargo.get("amount") or 0) > 0:
                out.add(cargo["itemName"])
    return out


def _opened_stores(save: Save, regs: dict, businesses: list, types: dict, rules: dict, prices: dict) -> dict:
    out = {}
    table = prices.get("items") or {}
    for b in businesses:
        reg = regs.get(b.get("key"))
        if reg is None or b.get("typeSlug") not in types or b.get("status") == "vacant":
            continue
        placed = _placed_items(save, reg)
        available = {n for n in save.items(reg.get("cachedAvailableProducts")) if isinstance(n, str)}
        out[b["key"]] = {
            "placed": sum(placed.values()),
            "req": required_placed(placed, b["typeSlug"], rules, prices, _building_row(reg, save).get("m"), available,
                                   _stocked_products(save, reg, rules.get("furniture") or {})),
            "seating": any(int((table.get(n) or {}).get("t") or 0) & SEATING_FLAG for n in placed),
            "sells": sorted(available),
        }
    return out


def _store_market(save: Save, rules: dict, items: set, mpm: float, agent: int,
                  mod_rules: ModRules | None = None) -> dict:
    table = load_buildings(save)
    products = rules.get("products") or {}
    idx, sellers, last_sold = {}, {}, {}
    for entry in save.items(save.root.get("productMarketEntries")):
        name = entry.get("itemName") if isinstance(entry, dict) else None
        if name not in items:
            continue
        idx[name] = entry.get("importPriceIndex") or 1.0
        for value in save.items(entry.get("demandValues")):
            hood = value.get("neighborhood")
            if hood and hood != GLOBAL_HOOD:
                sellers[(name, hood)] = int(value.get("providers") or 0)
                last = value.get("lastDaySold")
                last_sold[(name, hood)] = int(last) if isinstance(last, (int, float)) else None
    rival_sells, lowest = set(), {}
    for reg in save.items(save.root.get("BuildingRegistrations")):
        if not reg or not reg.get("BusinessName") or reg.get("temporarilyClosed"):
            continue
        hood = hood_key(table.get(_address_of(reg)))
        if not hood:
            continue
        stocked = {n for n in save.items(reg.get("cachedAvailableProducts")) if isinstance(n, str) and n in items}
        for line in save.items(reg.get("retailPrices")):
            name = line.get("itemName") if isinstance(line, dict) else None
            price = _configured_price(line.get("price")) if name in stocked or (
                reg.get("RentedByPlayer") and name in items) else None
            if price:
                lowest[(name, hood)] = min(lowest.get((name, hood), price), price)
        if reg.get("businessOwnerRivalId"):
            rival_sells.update((name, hood) for name in stocked)
    discount = 1 - 0.25 * max(0, min(100, agent)) / 100
    mod_rules, today = mod_rules or ModRules(save), save.root.get("Day") or 0
    hoods = _in_order({h for (_n, h) in sellers} | {h for (_n, h) in lowest})
    out = {}
    for name in _in_order(items):
        row = products.get(name) or {}
        out[name] = {
            "p": row.get("p") or 0,
            "r": mod_rules.sales_ratio(row.get("r") or 0, name, today),
            "d": row.get("d") or 0,
            "s": row.get("s") or 0,
            "opt": optimal_providers(row.get("p") or 0),
            "cost": round((row.get("w") or 0) * idx.get(name, 1.0) * mpm * discount, 4),
            **({"only": row["l"]} if row.get("l") else {}),
            "hoods": {hood: [sellers.get((name, hood), 0), int((name, hood) in rival_sells),
                             lowest.get((name, hood)), last_sold.get((name, hood))] for hood in hoods},
        }
    return out


def _own_shops(save: Save, regs: dict, businesses: list, grids: list, stmt_history: list,
               market: dict, caps: dict, day: int, models: dict) -> dict:
    table = load_buildings(save)
    hours = {g["key"]: g.get("open") for g in grids}
    staffed = {g["key"]: g.get("staffed") for g in grids if g.get("office")}
    out = collections.defaultdict(list)
    for b in businesses:
        slug = b.get("typeSlug")
        reg = regs.get(b["key"])
        if b.get("status") not in ("retail", "office") or not reg:
            continue
        addr = _address_of(reg, strict=True)
        row = table.get(addr) or {}
        opened = b.get("opened") or 0
        orders = {e.get("dayNumber"): e for e in save.items(reg.get("orderHistory"))}
        sold_on = [d for d, by in stmt_history if addr in by and d >= opened and (by[addr].get("TotalSales") or 0) > 0]
        sold_on += [d for d, e in orders.items() if isinstance(d, int) and d >= opened
                    and any((s.get("amountSold") or 0) > 0 for s in save.items(e.get("itemSales")))]
        first = min(sold_on) if sold_on else opened + 1
        by_day = {d: by[addr] for d, by in stmt_history if addr in by and first < d < day}
        days = sorted(d for d in by_day if d in orders)[-OWN_PROFIT_DAYS:]
        if len(days) < 3:
            continue
        cost = 0.0
        sold = collections.Counter()
        for d in days:
            for sale in save.items(orders[d].get("itemSales")):
                name = sale.get("itemName")
                sold[name] += sale.get("amountSold", 0)
                cost += sale.get("amountSold", 0) * ((market.get(name) or {}).get("cost") or 0)
        n = len(days)
        total = sum(by_day[d].get("TotalSales", 0) - by_day[d].get("SalaryExpenses", 0)
                    - by_day[d].get("RentExpenses", 0) - by_day[d].get("MarketingExpenses", 0)
                    - by_day[d].get("LicensingFees", 0) for d in days)
        door = _size_cap(row, caps)
        initial = _plan_initial(save.root.get("buildNumberAtStart"), models.get(slug), door, slug,
                                row.get("m") or 0, save.items(reg.get("cachedAvailableProducts")))
        out[slug].append({
            "key": b["key"],
            "hood": b.get("neighbourhood"),
            "layout": plan_layout(row),
            "m2": row.get("m"),
            "cap": door,
            "initial": round(initial, 4),
            "promo": b.get("promotion") or 0,
            "marketing": money(sum(by_day[d].get("MarketingExpenses", 0) for d in days) / n),
            "open": hours.get(b["key"]),
            "sat": (b.get("satisfaction") or {}).get("overall"),
            "actual": money((total - cost) / n),
            "days": n,
            **({"k": [d - first for d in days]} if days[0] - first < RAMP_DAYS else {}),
            **({"staffed": staffed[b["key"]]} if models.get(slug) == "office" and staffed.get(b["key"]) else {}),
        })
    return {slug: sorted(rows, key=lambda r: r["key"]) for slug, rows in out.items()}


def _own_sales(save: Save, regs: dict, businesses: list, market: dict, day: int) -> dict:
    out = collections.defaultdict(lambda: collections.defaultdict(list))
    for b in businesses:
        reg = regs.get(b["key"])
        hood = b.get("neighbourhood")
        if not reg or not hood or b.get("status") != "retail":
            continue
        recent = [e for e in save.items(reg.get("orderHistory")) if e.get("dayNumber", day) < day][-SALES_DAYS:]
        if not recent:
            continue
        units, takings = collections.Counter(), collections.Counter()
        for entry in recent:
            for sale in save.items(entry.get("itemSales")):
                name = sale.get("itemName")
                if name in market:
                    units[name] += sale.get("amountSold", 0)
                    takings[name] += sale.get("totalPrice", 0)
        for name in _in_order(units):
            if units[name] <= 0:
                continue
            per_unit = takings[name] / units[name] - market[name]["cost"]
            out[hood][name].append([b["key"], round(units[name] / len(recent), 2), round(per_unit, 2)])
    return {hood: dict(items) for hood, items in sorted(out.items())}


def _finance_facts(save: Save, daily: list, rules: dict, mod_rules: ModRules | None = None) -> dict:
    mod_rules = mod_rules or ModRules(save)
    root = save.root
    gv = save.deref(root.get("gameVariables")) or {}
    funds = 0.0
    for fund in save.items(root.get("investmentFunds")):
        fund = save.deref(fund) or {}
        funds += (fund.get("initialDeposit") or 0) + (fund.get("additionalInvestment") or 0) \
            - (fund.get("withdrawal") or 0) + (fund.get("interestPayment") or 0)
    property_ = sum((save.deref(e) or {}).get("purchasePrice") or 0 for e in save.items(root.get("realEstate")))
    motor_prices, non_motor = rules.get("vehicles") or {}, rules.get("nonMotorVehicles") or []
    prices, price_model = mod_rules.vehicle_prices(motor_prices, non_motor)
    owned_types = [(save.deref(v) or {}).get("vehicleTypeName") for v in save.items(root.get("VehicleInstances"))]
    unknown_vehicles = sorted({str(kind or "unknown") for kind in owned_types if kind not in prices})
    vehicles = sum(prices.get(kind, 0) for kind in owned_types)
    complete_wealth = not unknown_vehicles and (price_model or not owned_types)
    boats = sum(BOAT_PRICES.get((save.deref(b) or {}).get("type"), 0) for b in save.items(root.get("playerBoats")))
    done = set(save.items(root.get("CompletedQuestEntries")))
    tutorial = bool(gv.get("tutorialEnabled")) and TUTORIAL_LOAN_OBJECTIVE not in done
    places = {site_key(addr): bank for bank, (_n, addr) in BANK_PLACES.items()}
    owed = collections.Counter()
    for loan in save.items(root.get("Loans")):
        loan = save.deref(loan) or {}
        addr = save.address(loan.get("bankAddress"))
        owed[places.get(site_key(addr)) if addr else None] += loan.get("remainingAmount") or 0
    last = [d["profit"] for d in daily[-7:]]
    per_year = _days_per_year(gv)
    banks = []
    for bank, terms in sorted((rules.get("banks") or {}).items()):
        name, addr = BANK_PLACES.get(bank, (bank, None))
        banks.append({
            "id": bank, "name": name, "key": site_key(addr) if addr else None,
            "rate": terms.get("r") or 0, "years": terms.get("y") or 0, "max": terms.get("x") or 0,
            "term": per_year * (terms.get("y") or 0), "owed": money(owed.get(bank, 0)),
        })
    finance_unavailable = None
    owner = mod_rules.data("rlo", "bankTerms")
    native = mod_rules.native_economy("banks")
    if owner is not None and (owner["additionalCreditIncluded"] or owner["principalIsExpense"]):
        banks = []
        finance_unavailable = ("additional-credit-eligibility" if owner["additionalCreditIncluded"]
                               else "principal-expense-basis")
    elif owner is not None:
        banks = [{"id": row["bankId"], "name": BANK_PLACES.get(row["bankId"], (row["bankId"], None))[0], "key": site_key(mod_rules.address(row)),
                  "rate": mod_rules.amount(row["annualRatePercent"]), "interestMultiplier": 1,
                  "years": row["termDays"] / per_year, "term": row["termDays"],
                  "max": row["capCents"] / 100, "owed": row["nativeDebtAtBankCents"] / 100,
                  "incomeShare": row["incomeTermShareThousandths"] / 1000,
                  "floor": row["tutorialMinimumCents"] / 100,
                  **({"unavailable": "secured-bank-eligibility"} if row["securedAccountRulesApply"]
                     and row.get("securedCapTreatment") != "included-in-effective-cap" else {})}
                 for row in owner["banks"]]
    elif native is not None:
        banks = [{"id": site_key(mod_rules.address(row)), "name": row["name"], "key": site_key(mod_rules.address(row)),
                  "rate": row["annualRatePercent"], "interestMultiplier": mod_rules.amount(row["interestMultiplier"]),
                  "years": row["yearsToPayLoan"], "term": row["paybackDays"],
                  "max": mod_rules.amount(row["capAmount"]),
                  "owed": money(owed.get(places.get(site_key(mod_rules.address(row))), 0)),
                  **({"unavailable": "secured-bank-eligibility"} if row["securedAccountRules"] != "none" else {})}
                 for row in native]
    elif ((mod_rules.report("rlo") is not None
           and mod_rules.module("rlo", "bankTerms")["status"] != "disabled")
            or "nativeEconomy" in (getattr(save, "facts", None) or {})):
        banks = []
        finance_unavailable = "native-bank-terms"
    return {
        "cash": money(root.get("Money") or 0),
        "wealth": money((root.get("Money") or 0) + funds + vehicles + boats + property_) if complete_wealth else None,
        **({"unavailable": "vehiclePrices", "unknownVehicles": unknown_vehicles} if not complete_wealth else {}),
        **({"unavailable": finance_unavailable} if finance_unavailable else {}),
        "floor": TUTORIAL_LOAN_FLOOR if tutorial else 0,
        "profit7": money(sum(last) / 7) if last else 0,
        "owed": money(sum(owed.values())),
        "multiplier": round(_house_rule(gv, "bankInterestMultiplier"), 4),
        "year": per_year,
        "minimum": LOAN_MINIMUM,
        "banks": banks,
    }


def _open_store(save: Save, names: Names, regs_list: list, businesses: list, premises: dict,
                grids: list, stmt_history: list, daily: list, staff: list,
                mod_rules: ModRules | None = None) -> dict:
    rules = load_store_rules()
    if not rules.get("types"):
        return {}
    mod_rules = mod_rules or ModRules(save)
    prices = load_item_prices()
    rules, prices = mod_rules.tables(rules, prices)
    catalogue = _OutfitCatalogue(rules, prices)
    root = save.root
    day = root["Day"]
    gv = save.deref(root.get("gameVariables")) or {}
    mpm = gv.get("marketPriceMultiplier") or 1.0
    agents = [p.get("level") or 0 for p in staff if p.get("skill") == "ba:skill_purchasingagent"]
    agent = int(max(agents)) if agents else 100
    regs = {site_key(_address_of(r, strict=True)): r for r in regs_list}
    caps = premises.get("caps") or {}
    buildings = premises.get("buildings") or []

    types, items_used, product_items, models = {}, set(), set(), {}
    slots = _layout_slots(save, regs_list, prices)
    build_at_start = root.get("buildNumberAtStart")
    offered, by_layout = {}, {}
    for b in buildings:
        layout = plan_layout(b)
        if not layout:
            continue
        by_layout.setdefault((b["type"], layout), []).append(b)
        if b["status"] in ("vacant", "rival", "mine"):
            offered.setdefault(b["type"], set()).add(layout)
    outfits = {}

    def outfit(slug, cap, m2, copied):
        key = (slug, cap, m2, tuple((item, qty, tuple(held)) for item, qty, held in copied or ()))
        if key not in outfits:
            lines = outfit_lines(slug, rules, prices, cap, m2, copied, _catalogue=catalogue)
            opt = outfit_optional(slug, rules, prices, lines, _catalogue=catalogue)
            outfits[key] = (lines, setup_cost(_setup_items(lines), [], m2, 0, prices), opt,
                            setup_cost(_setup_items(opt), [], 0, 0, prices)["furniture"])
        return outfits[key]

    def plan_entry(lines, cost, opt, opt_cost, source):
        items_used.update(line["item"] for line in lines + opt)
        listed = lambda rows: [[line["item"], line["qty"], line["group"],
                                list(line["why"]) if isinstance(line["why"], list) else line["why"]] for line in rows]
        return {
            "lines": listed(lines),
            "furniture": cost["furniture"],
            "fee": cost["fee"],
            "from": source["key"] if source else None,
            **({"opt": listed(opt), "optFurniture": opt_cost} if opt else {}),
        }

    for slug, t in sorted((rules.get("types") or {}).items()):
        cat = t.get("b")
        if not t.get("c") or slug not in RETAIL_TYPES | OFFICE_TYPES | {PLAN_HQ} or cat not in PLAN_KINDS:
            continue
        model = None if slug == PLAN_HQ or cat in ("cinema", "theater") else "office" if slug in OFFICE_TYPES else "retail"
        models[slug] = model
        sells = [[p, round(impact, 4)] for p, impact in t.get("i") or ()]
        own = [b for b in businesses if b.get("typeSlug") == slug and b.get("status") != "vacant"]
        layouts, initial = {}, {}
        for layout in _in_order(offered.get(cat, ())):
            same_layout = by_layout[(cat, layout)]
            sample = same_layout[0]
            source = None
            same = [b for b in own if b["key"] in regs and plan_layout(_building_row(regs[b["key"]], save)) == layout]
            if same and slug != PLAN_HQ:
                source = max(same, key=lambda b: (sum(s["profit"] for s in (b.get("series") or [])[-7:]), b["key"]))
            copied = _copied_shelving(save, regs[source["key"]], slug, rules) if source else None
            cap = sample.get("cap")
            layouts[layout] = plan_entry(*outfit(slug, cap, sample.get("m2"), copied), source)
            initial[layout] = round(_plan_initial(build_at_start, model, cap, slug,
                                                  sample.get("m2"), [p for p, _i in sells]), 4)
            for candidate in same_layout:
                if (candidate.get("cap"), candidate.get("m2")) == (cap, sample.get("m2")):
                    continue
                key = candidate["key"]
                layouts[key] = plan_entry(*outfit(slug, candidate.get("cap"), candidate.get("m2"), copied), source)
                initial[key] = round(_plan_initial(build_at_start, model, candidate.get("cap"), slug,
                                                   candidate.get("m2"), [p for p, _i in sells]), 4)
        if not layouts:
            continue
        product_items.update(p for p, _i in sells)
        product_items.update(x for x in (t.get("f"), t.get("fw")) if x)
        curve = load_demand_curves()["types"].get(slug) or {}
        displays = expansion_displays(slug, rules, prices, _catalogue=catalogue) if model == "retail" else {}
        items_used.update(item for options in displays.values() for option in options
                          for item, _qty in option["lines"] + option["extra"])
        types[slug] = {
            **({"expansionDisplays": displays} if displays else {}),
            "cat": cat,
            "model": model,
            "products": sells,
            "fee": t.get("f"),
            "feeWeekend": t.get("fw"),
            "amt": t.get("a") or 1,
            "noOrder": bool(t.get("n")),
            "days": curve.get("d") or [1.0] * 7,
            "hours": curve.get("h") or [1.0] * 24,
            "demands": [[d, w] for d, w in t.get("dm") or ()],
            "run": len(own),
            "layouts": layouts,
            "initial": initial,
            **({"staffSkills": list(t.get("sk") or ())} if slug == PLAN_HQ else {}),
            **({"wage": max((PLAN_OFFICE_WAGES.get(k, 0) for k in t.get("sk") or ()), default=0)}
               if model == "office" else {}),
        }

    market = _store_market(save, rules, product_items, mpm, agent, mod_rules)
    decor = {}
    materials = prices.get("materials") or {}
    targets = sorted({int(h.get("mi") or 0) for h in (rules.get("hoods") or {}).values()} - {0})
    mod_interiors = mod_rules.data("rlo", "interiors") is not None
    for layout in _in_order({layout for t in types.values() for layout in t["layouts"]}):
        near = layout if layout in slots else next((k for k in sorted(slots) if k[:1] == layout[:1]), None)
        if mod_interiors:
            routes = _decor_routes(*slots[near], materials) if near else {}
            distinct = list(routes.values())
            for target in targets:
                first = next((route for route in distinct if route["score"] >= target), None)
                if first:
                    routes[str(target)] = first
            if routes:
                decor[layout] = {score: {**route, **({"like": near} if near != layout else {})}
                                 for score, route in routes.items()}
            continue
        for target in targets:
            route = decor_route(*slots[near], materials, target) if near else None
            if route:
                decor.setdefault(layout, {})[str(target)] = {**route, **({"like": near} if near != layout else {})}
    hoods = {}
    for hood, h in sorted((rules.get("hoods") or {}).items()):
        hoods[hood] = {
            "idx": round(_price_level(h), 4),
            "strength": h.get("ms") or 0,
            "demands": h.get("cw") or 0,
            "interior": h.get("mi") or 0,
        }
    furniture = rules.get("furniture") or {}
    table = prices.get("items") or {}
    vendors = rules.get("vendors") or {}
    used_vendors = {v for item in items_used for v in (furniture.get(item) or {}).get("v") or ()}
    compatibility = mod_rules.capabilities
    return {
        **({"compatibility": compatibility} if compatibility else {}),
        **({"modEconomy": mod_rules.planner} if mod_rules.planner else {}),
        **({"economyExpansion": mod_rules.occupancy} if mod_rules.occupancy else {}),
        "game": {
            "promo": round(_house_rule(gv, "baseCustomerPromotionMultiplier"), 4),
            "prices": round(mpm, 4),
            "wages": round(_house_rule(gv, "employeeHourlySalaryMultiplier"), 4),
            "tax": gv.get("taxPercentage") or 0,
            "capInitial": (build_at_start or 0) >= CAPPED_INITIAL_BUILD,
            "agent": agent,
            "installFee": INSTALL_FEE_PER_M2,
            "delivery": FURNITURE_DELIVERY_FEE,
            "satisfaction": PLAN_SATISFACTION,
            "wageBase": PLAN_WAGES,
            "ramp": list(RAMP),
            "office": {"always": OFFICE_ALWAYS_ON, "fullDoor": OFFICE_FULL_DOOR, "day": list(OFFICE_DAY),
                       "weekend": list(OFFICE_WEEKEND)},
        },
        "types": types,
        **({"priceUnavailable": missing_prices} if (missing_prices := mod_rules.price_unavailable(items_used | product_items)) else {}),
        "market": market,
        "hoods": hoods,
        "decor": decor,
        "items": {item: {"p": float((table.get(item) or {}).get("p") or 0),
                         "v": (furniture.get(item) or {}).get("v") or []} for item in _in_order(items_used)},
        "vendors": {key: vendors[key] for key in _in_order(used_vendors) if key in vendors},
        "own": _own_shops(save, regs, businesses, grids, stmt_history, market, caps, day, models),
        "sales": _own_sales(save, regs, businesses, market, day),
        "built": _opened_stores(save, regs, businesses, types, rules, prices),
        "campaigns": ([[r["name"].lower(), r["price"], r["reach"]] for r in save.facts["marketingTypes"]]
                      if getattr(save, "facts", None) and save.facts.get("marketingTypes") else [list(c) for c in MARKETING_CAMPAIGNS]),
        "venues": {b["key"]: [plan_layout(b), b.get("cap")]
                   for b in buildings if b["type"] in ("cinema", "theater") and plan_layout(b)},
        "finance": _finance_facts(save, daily, rules, mod_rules),
    }


FACTORY_TRUCK = "ba:vehicletype_freighttruckt1"
DEPOT_VAN = "ba:vehicletype_deliverytruck"
VEHICLE_DEALER = ("General US Trucks", "ba:street_seventhavenue#1", "ba:neighborhood_industrycity")
PALLET_SHELF = "ba:itemname_palletshelf"
PALLET_SHELF_BOXES = 60
DRIVER_DAY_HOURS = 5.7
HQ_WEEK_HOURS = 40


def _factory_kits(names: Names, prices: dict) -> dict:
    table = prices.get("items") or {}
    out = {}
    for key, text in sorted(names.locale.items()):
        match = re.match(r"^help_factory_workstation_([a-z0-9]+)_content$", key)
        if not match:
            continue
        machines, _, rest = text.partition("To an Assembly Machine")
        assembly = rest.partition("can be used to create")[0]
        kit = ["ba:itemname_" + s for _n, s in _FURNITURE_RE.findall(assembly)]
        kit += ["ba:itemname_" + s for _n, s in _FURNITURE_RE.findall(machines)]
        out[match.group(1)] = [[item, float((table.get(item) or {}).get("p") or 0)]
                               for item in dict.fromkeys(kit)]
    return out


def _factory_days(save: Save, reg: dict) -> dict:
    today = save.root.get("Day")
    log = [t for t in save.items(reg.get("deliveryTransactions")) if isinstance(t, dict) and isinstance(t.get("dayOfDelivery"), int)]
    if not log:
        return {}
    out = collections.defaultdict(collections.Counter)
    for t in log:
        for e in save.items(t.get("deliveryItems")):
            amount = (e.get("amountDelivered") or 0) if isinstance(e, dict) else 0
            if amount < 0 and isinstance(e.get("itemName"), str):
                out[e["itemName"]][t["dayOfDelivery"]] -= amount
    sold = collections.defaultdict(dict)
    covered = set()
    for e in save.items(reg.get("orderHistory")):
        if isinstance(e, dict) and isinstance(e.get("dayNumber"), int):
            covered.add(e["dayNumber"])
            for s_ in save.items(e.get("itemSales")):
                if isinstance(s_, dict) and isinstance(s_.get("itemName"), str) and s_.get("amountSold"):
                    sold[s_["itemName"]][e["dayNumber"]] = sold[s_["itemName"]].get(e["dayNumber"], 0) + s_["amountSold"]
    logged = {t["dayOfDelivery"] for t in log}
    first = min(logged) + (1 if len(log) >= DELIVERY_LOG_SIZE else 0)
    days = range(first, today)
    if not days:
        return {}
    return {
        "first": first,
        "covered": [int(d in covered) for d in days],
        "out": {item: [int(out[item][d]) for d in days] for item in _in_order(out)},
        "sold": {item: [int(sold[item].get(d, 0)) if d in covered else None for d in days] for item in _in_order(sold)},
    }


def _open_factory(save: Save, names: Names, regs_list: list, businesses: list, recipes: dict,
                  staff: list, mod_rules: ModRules | None = None) -> dict:
    rules = load_store_rules()
    products = rules.get("products") or {}
    if not products:
        return {}
    mod_rules = mod_rules or ModRules(save)
    prices = load_item_prices()
    rules, prices = mod_rules.tables(rules, prices)
    products = rules.get("products") or {}
    root = save.root
    gv = save.deref(root.get("gameVariables")) or {}
    agents = sorted(((p.get("level") or 0, str(p.get("name") or "")) for p in staff
                     if p.get("skill") == "ba:skill_purchasingagent"), key=lambda a: (-a[0], a[1]))
    agent = int(agents[0][0]) if agents else 100
    by_label = collections.defaultdict(list)
    for slug, label in names.locale.items():
        if slug.startswith("ba:itemname_") and slug in products:
            by_label[label].append(slug)
    index = {}
    for entry in save.items(root.get("productMarketEntries")):
        name = entry.get("itemName") if isinstance(entry, dict) else None
        if isinstance(name, str):
            index[name] = entry.get("importPriceIndex") or 1.0

    def known(slug, label):
        if slug in products:
            return slug
        return next(iter(sorted(by_label.get(label) or ())), slug)

    wanted = {}
    for rec in recipes.values():
        wanted.setdefault(rec["slug"], rec["item"])
        for ing in rec["ingredients"]:
            wanted.setdefault(ing["slug"], ing["item"])
    facts, product_identities = {}, {}
    for slug in _in_order(wanted):
        base = known(slug, wanted[slug])
        product_identities[slug] = base
        row = products.get(base) or {}
        facts[slug] = {"w": row.get("w") or 0, "i": round(index.get(base, 1.0), 4),
                       "bx": row.get("bx") or 0, "mo": row.get("mo") or 0}

    kits = _factory_kits(names, prices)
    furniture = rules.get("furniture") or {}
    table = prices.get("items") or {}
    used = {item for kit in kits.values() for item, _p in kit} | {PALLET_SHELF}
    items = {item: {"p": float((table.get(item) or {}).get("p") or 0),
                    "v": (furniture.get(item) or {}).get("v") or []} for item in _in_order(used)}
    vendors = rules.get("vendors") or {}
    sold_by = {v for item in used for v in (furniture.get(item) or {}).get("v") or ()}
    vehicle_prices = rules.get("vehicles") or {}

    instances = {v.get("id"): v for v in save.items(root.get("VehicleInstances")) if isinstance(v, dict)}
    regs = {site_key(_address_of(r, strict=True)): r for r in regs_list}
    contracts = collections.defaultdict(dict)
    partnerships = save.items(root.get("importPartnerships"))
    for partnership in partnerships:
        active = bool(partnership.get("isActive"))
        for product in save.items(partnership.get("products")):
            where = site_key(save.address(product.get("assignedWarehouse")))
            slug = product.get("itemName")
            if where and isinstance(slug, str):
                contracts[where][slug] = contracts[where].get(slug, False) or active
    sites = {}
    for b in businesses:
        kind = {"ba:businesstype_factory": "factory", "ba:businesstype_warehouse": "depot"}.get(b.get("typeSlug"))
        reg = regs.get(b.get("key"))
        if not kind or reg is None:
            continue
        vehicles = []
        for slot in save.items(reg.get("vehicleSlots")):
            vid = slot.get("vehicleInstanceId") if isinstance(slot, dict) else None
            if vid and vid in instances:
                vehicles.append([_vehicle_type(instances[vid]), bool(slot.get("employeeDriverId"))])
        sites[b["key"]] = {
            "kind": kind,
            "shelves": _placed_items(save, reg).get(PALLET_SHELF, 0),
            **({"open": _open_hours(save, reg), "building": {**_building_row(reg, save),
                    "key": b["key"], "hood": b["neighbourhood"], "m2": _building_row(reg, save).get("m")}} if mod_rules.planner else {}),
            "imports": [[slug, contracts[b["key"]][slug]] for slug in _in_order(contracts[b["key"]])],
            "vehicles": vehicles,
            **({"days": _factory_days(save, reg)} if kind == "factory" else {}),
        }
    roles = collections.Counter(p.get("skill") for p in staff)
    hq_support = {}
    if mod_rules.planner:
        headquarters = [b for b in businesses if b.get("typeSlug") == PLAN_HQ and b.get("key") in regs]
        if len(headquarters) == 1:
            hq = headquarters[0]
            hq_reg = regs[hq["key"]]
            hq_support = {"site": {**_building_row(hq_reg, save), "key": hq["key"], "hood": hq["neighbourhood"], "m2": _building_row(hq_reg, save).get("m")},
                          "open": _open_hours(save, hq_reg)}
        catalogue = _OutfitCatalogue(rules, prices)
        computers = [item for item in catalogue.flagged(WORK_COMPUTER_FLAG) if item in table]
        computer = min(computers, key=lambda item: (table[item].get("p") or 0, item)) if computers else None
        hq_support["workstationLines"] = ([[computer, 1]] + [[item, 1] for item in catalogue.for_type(PLAN_HQ).mounts(computer)]) if computer else []
        if len(headquarters) == 1:
            groups = _station_groups(save, hq_reg)
            occupied = {shift.get("itemInstanceId") for day in save.items(hq_reg.get("scheduleDays"))
                        for shift in save.items(day.get("workShifts")) if shift.get("employeeId")}
            spares = 0
            for item in _item_instances(save, hq_reg.get("itemInstances")):
                slug, identity = item.get("itemName"), item.get("id")
                if slug not in computers or identity in occupied:
                    continue
                mounts = furniture.get(slug, {}).get("m") or []
                mounts = [mounts] if mounts and not isinstance(mounts[0], list) else mounts
                if all(set(options).intersection(groups.get(identity, set())) for options in mounts):
                    spares += 1
            hq_support["spareWorkstations"] = spares
            hq_support["spareWorkstationsBasis"] = "unassigned-complete-furniture-groups"
        for item, _qty in hq_support["workstationLines"]:
            used.add(item)
            items[item] = {"p": float((table.get(item) or {}).get("p") or 0), "v": (furniture.get(item) or {}).get("v") or []}
            sold_by.update(items[item]["v"])
    compatibility = mod_rules.capabilities
    missing_prices = set(mod_rules.price_unavailable(used | set(product_identities.values())))
    missing_prices = sorted((missing_prices & used) | {
        slug for slug, identity in product_identities.items() if identity in missing_prices})
    return {
        **({"compatibility": compatibility} if compatibility else {}),
        **({"modEconomy": mod_rules.planner} if mod_rules.planner else {}),
        **({"economyExpansion": mod_rules.occupancy} if mod_rules.occupancy else {}),
        "game": {
            "prices": round(gv.get("marketPriceMultiplier") or 1.0, 4),
            "export": round(_house_rule(gv, "exportMultiplier"), 4),
            "wages": round(_house_rule(gv, "employeeHourlySalaryMultiplier"), 4),
            "agent": agent,
            "agentName": agents[0][1] if agents else None,
            "installFee": INSTALL_FEE_PER_M2,
            "delivery": FURNITURE_DELIVERY_FEE,
            "driverHours": DRIVER_DAY_HOURS,
            "hqHours": HQ_WEEK_HOURS,
        },
        "skills": {skill: wage for skill, wage in sorted((rules.get("skills") or {}).items())
                   if skill in ("ba:skill_factoryworker", "ba:skill_deliverydriver",
                                "ba:skill_purchasingagent", "ba:skill_logisticsmanager")},
        "products": facts,
        **({"priceUnavailable": missing_prices} if missing_prices else {}),
        "kits": kits,
        "shelf": {"item": PALLET_SHELF, "p": items[PALLET_SHELF]["p"],
                  "cc": (furniture.get(PALLET_SHELF) or {}).get("cc") or PALLET_SHELF_BOXES},
        "vehicles": {role: {"type": kind, "p": float(vehicle_prices.get(kind) or 0), "name": names.label(kind),
                            "dealer": VEHICLE_DEALER[0], "at": VEHICLE_DEALER[1], "hood": VEHICLE_DEALER[2]}
                     for role, kind in (("truck", FACTORY_TRUCK), ("van", DEPOT_VAN))},
        "items": items,
        "vendors": {key: vendors[key] for key in _in_order(sold_by) if key in vendors},
        "sites": sites,
        "hq": {**hq_support, "agents": roles.get("ba:skill_purchasingagent", 0), "contracts": len(partnerships),
               "managers": roles.get("ba:skill_logisticsmanager", 0),
               "managed": len(sites)},
    }


def _hype_exposure(businesses: list, market: dict) -> list:
    retail = [b for b in businesses if b["status"] == "retail" and b["revenue"] > 0]
    hyped_hoods = {w["hood"] for w in market.get("hype", [])}

    out = []
    for wave in market.get("hype", []):
        slugs = set(wave.get("slugs", []))
        sites = []
        for b in retail:
            if b["neighbourhood"] != wave["hood"]:
                continue
            hyped = sum(l["revenue"] for l in b["lines"] if l["slug"] in slugs)
            whole = sum(l["revenue"] for l in b["lines"]) or 1
            if hyped <= 0:
                continue
            sites.append(
                {
                    "key": b["key"],
                    "name": b["name"],
                    "type": b["typeSlug"],
                    "revenue": b["revenue"],
                    "profit": b["profit"],
                    "share": round(hyped / whole * 100),
                }
            )
        if not sites:
            continue
        top = max(sites, key=lambda s: s["revenue"])
        best = next(b for b in retail if b["key"] == top["key"])

        before = [
            s["revenue"]
            for s in best["series"]
            if s["day"] < wave["startDay"] and s["revenue"] > 0
        ][-7:]
        if len(before) >= HYPE_BASELINE_DAYS:
            baseline = {
                "name": best["name"],
                "hood": best["neighbourhood"],
                "revenue": money(sum(before) / len(before)),
                "basis": msg("f.hype.basis.own", "its own {n} days before day {day}",
                             n=len(before), day=wave["startDay"]),
            }
        else:
            pool = [
                b
                for b in retail
                if b["typeSlug"] in {s["type"] for s in sites}
                and b["neighbourhood"] not in hyped_hoods
            ]
            other = max(pool, key=lambda b: b["revenue"], default=None)
            baseline = (
                {
                    "name": other["name"],
                    "hood": other["neighbourhood"],
                    "revenue": other["revenue"],
                    "basis": msg("f.hype.basis.other", "the no-hype {site}", site=other["name"]),
                }
                if other
                else None
            )
        out.append(
            {
                "hood": wave["hood"],
                "daysLeft": wave["daysLeft"],
                "startDay": wave["startDay"],
                "count": wave["count"],
                "items": wave["items"],
                "sites": sites,
                "top": top["key"],
                "revenue": money(sum(s["revenue"] for s in sites)),
                "profit": money(sum(s["profit"] for s in sites)),
                "baseline": baseline,
            }
        )
    out.sort(key=lambda w: w["daysLeft"])
    return out


def _ingredient_prices(save: Save, names: Names, supply: dict, businesses: list) -> dict:
    summaries = sorted(save.items(save.root["financialSummaries"]), key=lambda s: s["dayNumber"])
    if not summaries:
        return {"unit": {}, "day": None, "from": None}
    window = {s["dayNumber"] for s in summaries[-PRICE_DAYS:]}
    spend = collections.defaultdict(lambda: collections.defaultdict(float))
    for summary in summaries[-PRICE_DAYS:]:
        for statement in save.items(summary["businessIncomeStatements"]):
            key = site_key(save.address(statement.get("Address")))
            for line in save.items(statement.get("Resources")):
                if line.get("ItemName") and line.get("Amount"):
                    spend[(key, line["ItemName"])][summary["dayNumber"]] += line["Amount"]

    today = save.root.get("Day")
    arrived = collections.defaultdict(lambda: collections.defaultdict(float))
    covered = collections.defaultdict(set)
    for building in save.items(save.root["BuildingRegistrations"]):
        if not building.get("RentedByPlayer"):
            continue
        key = site_key(_address_of(building, strict=True))
        log = save.items(building.get("deliveryTransactions"))
        days = {t.get("dayOfDelivery") for t in log if isinstance(t.get("dayOfDelivery"), int)}
        if not days:
            continue
        reach = min(days) + 1 if len(log) >= DELIVERY_LOG_SIZE else min(days)
        covered[key] = {d for d in window
                        if d + 1 >= reach and (d + 1 != today or today in days)}
        for transaction in log:
            when = transaction.get("dayOfDelivery")
            if not isinstance(when, int) or when - 1 not in covered[key]:
                continue
            for entry in save.items(transaction.get("deliveryItems")):
                amount = entry.get("amountDelivered") or 0
                if entry.get("itemName") and amount > 0:
                    arrived[(key, entry["itemName"])][when] += amount

    made = {line["slug"] for site in (supply.get("factories") or {}).get("sites", [])
            for line in site.get("lines", [])}
    paid = collections.defaultdict(float)
    units = collections.defaultdict(float)
    for (key, slug), by_day in spend.items():
        if slug in made:
            continue
        days = covered.get(key, ())
        got = sum(arrived[(key, slug)].get(d + 1, 0.0) for d in days)
        if got <= 0:
            continue
        paid[slug] += sum(by_day.get(d, 0.0) for d in days)
        units[slug] += got
    return {
        "unit": {slug: round(paid[slug] / units[slug], 4)
                 for slug in _in_order(units) if paid[slug] > 0},
        "day": summaries[-1]["dayNumber"],
        "from": min(window),
    }


def _plan_extra(kind: str, taken: set, rules: dict | None = None) -> list:
    listed = (((rules or load_store_rules()).get("types") or {}).get(kind) or {}).get("i") or []
    extra = [[slug, weight] for slug, weight in listed
             if isinstance(weight, (int, float)) and 0 < weight < 1 and slug not in taken]
    return sorted(extra, key=lambda pair: -pair[1])


def _plan(
    save: Save,
    names: Names,
    businesses: list,
    catalogue: dict,
    recipes: dict,
    stations: dict,
    prices: dict,
    rhythm: dict,
) -> dict:
    fee_re = re.compile(r"\[([^\]]+)\]\(fees-([a-z0-9_]+)\)")
    good_re = re.compile(r"\[([^\]]+)\]\(products-([a-z0-9_]+)\)")
    services = set(ISSUED_ITEMS)
    pages = {}
    for key, text in names.locale.items():
        match = _BUSINESS_HELP_RE.match(key)
        if match:
            pages[match.group(1)] = text
            services.update("ba:itemname_" + s for _n, s in fee_re.findall(text))

    catalogue_out = {}
    for kind, items in catalogue.items():
        sold = set(items)
        text = pages.get(kind)
        header = _SELLS_HEADER_RE.search(text) if text else None
        sells = text[header.end() :].lstrip("\n").split("\n\n", 1)[0] if header else ""
        before = text[: header.start()] if header else (text or "")
        charged = {"ba:itemname_" + s for _n, s in fee_re.findall(sells)}
        kind_services = sorted(charged | (sold & services))
        physical = sold - services
        if kind_services:
            physical.update("ba:itemname_" + s for _n, s in good_re.findall(before))
        if sold & ISSUED_ITEMS and header:
            extra = _EXTRAS_HEADER_RE.search(text, header.end())
            if extra:
                block = text[extra.end() :].lstrip("\n").split("\n\n", 1)[0]
                physical.update("ba:itemname_" + s for _n, s in good_re.findall(block))
        catalogue_out[kind] = {
            "type": names.label(kind),
            "products": sorted(physical),
            "services": kind_services,
            "extra": _plan_extra(kind, physical | set(kind_services) | services),
        }

    mine = collections.defaultdict(lambda: collections.defaultdict(list))
    sites = collections.Counter()
    for b in businesses:
        if b["status"] != "retail" or not b["revenue"]:
            continue
        sites[b["typeSlug"]] += 1
        for line in b["lines"]:
            if line["price"] and line["rate"] > 0 and not line.get("retired"):
                mine[b["typeSlug"]][line["slug"]].append(line["rate"])
    own = {}
    for kind, products in mine.items():
        entry = catalogue_out.get(kind, {})
        planable = set(entry.get("products", ())) | {s for s, _w in entry.get("extra", ())}
        own[kind] = {
            "sites": sites[kind],
            "shops": sites[kind],
            "perDay": {
                s: round(sum(v) / len(v), 1)
                for s, v in products.items()
                if s in planable
            },
            "sellers": {
                s: len(v)
                for s, v in products.items()
                if s in planable and s not in entry.get("products", ())
            },
            "stocked": {
                s: len(v)
                for s, v in products.items()
                if s in entry.get("products", ())
            },
        }

    labels = {}
    for recipe in recipes.values():
        labels[recipe["slug"]] = recipe["item"]
        for ing in recipe["ingredients"]:
            labels[ing["slug"]] = ing["item"]
    for entry in catalogue_out.values():
        for slug in entry["products"] + entry["services"] + [s for s, _w in entry["extra"]]:
            labels.setdefault(slug, names.label(slug))

    partnerships = save.items(save.root["importPartnerships"])
    ranks = _import_ranks(save, partnerships)
    sources, drops = {}, collections.defaultdict(lambda: {"active": [], "paused": []})
    for order, partnership in enumerate(partnerships):
        who = _importer_name(names, save.address(partnership.get("importAddress")))
        active = bool(partnership.get("isActive"))
        smart = bool(partnership.get("isTarget"))
        for product in save.items(partnership["products"]):
            row = sources.setdefault(
                product["itemName"],
                {"ordered": 0, "paused": 0, "active": False, "contracts": []},
            )
            warehouse = save.address(product["assignedWarehouse"])
            amount = product.get("amount", 0)
            row["contracts"].append(
                {
                    "from": who,
                    "warehouse": names.addr(warehouse),
                    "ordered": amount,
                    "active": active,
                    "smart": smart,
                }
            )
            row["active"] = row["active"] or active
            drops[(product["itemName"], warehouse)]["active" if active else "paused"].append(
                {"amount": amount, "smart": smart, "rank": ranks[order], "importer": who}
            )
    for (item, _warehouse), groups in drops.items():
        row = sources[item]
        for group in groups.values():
            group.sort(key=lambda d: d["rank"])
        row["ordered"] += _import_drop(0, groups["active"])
        row["paused"] += _import_drop(0, groups["paused"])
    for item, row in sources.items():
        lead = "active" if row["active"] else "paused"
        row["depots"] = []
        for (name, warehouse), groups in drops.items():
            counted = [d for d in groups[lead] if d["amount"]]
            if name != item or not counted:
                continue
            held = _import_level(counted)
            row["depots"].append({
                "warehouse": names.addr(warehouse), "smart": held["smart"], "level": held["level"],
                "importer": counted[held["at"]]["importer"] if held["smart"] else None,
                "name": _level_name(
                    [{"importer": d["importer"], "order": d["rank"][1]}
                     for d in sorted(groups["active"] + groups["paused"], key=lambda d: d["rank"])],
                    counted[held["at"]]["importer"], counted[held["at"]]["rank"][1],
                ) if held["smart"] else None,
                "plainBefore": held["plainBefore"], "plainAfter": held["plainAfter"],
                "weekly": _import_drop(0, counted),
            })
        row["smart"] = any(d["smart"] for d in row["depots"])
        row["from"] = ", ".join(dict.fromkeys(c["from"] for c in row["contracts"]))
        row["warehouse"] = ", ".join(
            dict.fromkeys(c["warehouse"] for c in row["contracts"])
        )

    beat = rhythm.get("customers") or rhythm.get("revenue")
    uplift = (max(p["index"] for p in beat) / 100) if beat else 1.0
    return {
        "sources": sources,
        "recipes": list(recipes.values()),
        "workstations": _workstations(names),
        "catalogue": catalogue_out,
        "items": labels,
        "own": own,
        "prices": prices["unit"],
        "priceDay": prices["day"],
        "priceFrom": prices.get("from"),
        "priceCount": len(prices["unit"]),
        "peak": round(uplift, 3),
        "stations": {s: rate for s, (_skill, rate) in stations.items()},
    }



DATA_SLOT = "\x00__DATA__\x00"
WIKI_SLOT = "\x00__WIKI_PAYLOAD__\x00"
MAP_SLOT = "\x00__MAP_PAYLOAD__\x00"


def script_json(text: str) -> str:
    return text.replace("<", "\\u003c")


WIKI_SERVED = "wiki-data.min.json"

MOD_ART_FILES = {
    "3822355169": "mods/street-food.webp",
    "3803289067": "mods/seasons.webp",
    "3801675050": "mods/retail-expansion.webp",
    "3811945186": "mods/economy-expansion.webp",
    "3806322395": "mods/big-copilot-link.webp",
    "3807225297": "mods/campaign-objectives.webp",
    "3806807684": "mods/free-camera.webp",
    "3819853552": "mods/self-driving.webp",
    "3821783833": "mods/rdstr.webp",
}


def compact_wiki(text: str) -> str:
    return json.dumps(json.loads(text), ensure_ascii=False, separators=(",", ":"))


def render(
    data: dict | None,
    live: bool = False,
    *,
    banner: str = "",
    before_script: str = "",
    head: str = "",
    map_external: bool = False,
    site: bool = False,
    names: dict | None = None,
    ui: dict | None = None,
) -> str:
    names_json = "null" if not names else script_json(json.dumps(names, ensure_ascii=False, separators=(",", ":")))
    ui_json = "null" if not ui else script_json(json.dumps(ui, ensure_ascii=False, separators=(",", ":")))
    if data is None:
        payload, title = "null", "Big Copilot"
    else:
        payload = script_json(json.dumps(data, separators=(",", ":")))
        title = f"{data['meta']['save']} · Big Copilot".replace("\x00", "\ufffd")
    asset_root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "web")
    if not site:
        import base64
        artwork = {}
        for item_id, path in MOD_ART_FILES.items():
            with open(os.path.join(asset_root, path), "rb") as fh:
                artwork[item_id] = "data:image/webp;base64," + base64.b64encode(fh.read()).decode("ascii")
        head += ("<script>window.BIG_COPILOT_MOD_ART="
                 + script_json(json.dumps(artwork, separators=(",", ":"))) + ";</script>\n")
    with open(os.path.join(asset_root, "changelog.json"), encoding="utf-8") as fh:
        changes = json.load(fh)
    changes = sorted(changes, key=lambda entry: (entry["date"], entry["pr"]), reverse=True)
    if site:
        changes = changes[:1]
    changelog = "".join(
        '<li class="changelog-entry"><div class="changelog-meta">'
        f'<time datetime="{html_escape(entry["date"])}">'
        f'{dt.date.fromisoformat(entry["date"]).strftime("%d %b %Y")}</time>'
        f'<a href="https://github.com/PeterHartwieg/big-copilot/pull/{int(entry["pr"])}" '
        f'target="_blank" rel="noopener" aria-label="View pull request {int(entry["pr"])}">'
        f'PR #{int(entry["pr"])} ↗</a></div>'
        f'<h3>{html_escape(entry["title"])}</h3><p>{html_escape(entry["summary"])}</p></li>'
        for entry in changes
    )
    with open(os.path.join(asset_root, "map.js"), encoding="utf-8") as fh:
        map_script = fh.read()
    with open(os.path.join(asset_root, "map.css"), encoding="utf-8") as fh:
        map_css = fh.read()

    def optional_asset(name: str) -> str:
        try:
            with open(os.path.join(asset_root, name), encoding="utf-8") as fh:
                return fh.read()
        except OSError:
            return ""

    wiki_script = optional_asset("wiki.js")
    wiki_css = optional_asset("wiki.css")
    with open(os.path.join(asset_root, "i18n.js"), encoding="utf-8") as fh:
        i18n_script = (fh.read().replace("/*__TT_SITE__*/false", "true" if site else "false", 1)
                       .replace("/*__UI_TABLE__*/null", ui_json))
    map_payload = ""
    if data is not None and not live and not map_external:
        import base64
        with open(os.path.join(asset_root, "maps", "locations.json"), encoding="utf-8") as fh:
            locations = json.load(fh)
        with open(os.path.join(asset_root, "maps", locations["image"]), "rb") as fh:
            image = "data:image/svg+xml;base64," + base64.b64encode(fh.read()).decode("ascii")
        embedded = {"data": locations, "image": image}
        try:
            with open(os.path.join(asset_root, "maps", "floor-plans.json"), encoding="utf-8") as fh:
                embedded["plans"] = json.load(fh)
        except (OSError, ValueError):
            pass
        map_payload = "window.BIG_COPILOT_MAP=" + script_json(json.dumps(embedded, separators=(",", ":"))) + ";"
    wiki_payload = ""
    if wiki_script and not live:
        catalogue = optional_asset("wiki-data.json")
        if catalogue:
            wiki_payload = ("window.BIG_COPILOT_WIKI="
                            + script_json(compact_wiki(catalogue)) + ";")
    return "<!doctype html>" + chr(10) + '<html lang="en">' + chr(10) + '<meta charset="utf-8">' + chr(10) + head + (
        load_template().replace("/*__DATA__*/null", DATA_SLOT)
        .replace("/*__WIKI_PAYLOAD__*/", WIKI_SLOT, 1)
        .replace("/*__MAP_PAYLOAD__*/", MAP_SLOT, 1)
        .replace("/*__SECTION_META__*/{}", script_json(json.dumps(section_metadata(), separators=(",", ":"))), 1)
        .replace("/*__MAP_CSS__*/", map_css)
        .replace("/*__MAP_SCRIPT__*/", map_script)
        .replace("/*__WIKI_CSS__*/", wiki_css)
        .replace("/*__WIKI_SCRIPT__*/", wiki_script)
        .replace("/*__HOOD_TAGS__*/{}", json.dumps(HOOD_TAG, separators=(",", ":")))
        .replace("/*__HOOD_NAMES__*/{}", json.dumps(HOOD_LABEL, separators=(",", ":")))
        .replace("/*__NAMES__*/null", names_json)
        .replace("<!--__CHANGELOG__-->", changelog)
        .replace("__CHANGELOG_SRC__", "changelog.json" if site else "", 1)
        .replace("/*__LIVE__*/false", "true" if live else "false")
        .replace("__TITLE__", html_escape(title))
        .replace("<!--__FOOTER__-->", footer_html(site=site))
        .replace("<!--__BANNER__-->", banner)
        .replace("<!--__BEFORE_SCRIPT__-->", before_script)
        .replace(WIKI_SLOT, wiki_payload, 1)
        .replace(MAP_SLOT, map_payload, 1)
        .replace("/*__I18N_SCRIPT__*/", i18n_script, 1)
        .replace(DATA_SLOT, payload, 1)
    )


_template = None
BOARD_SCRIPT_SLOT = "/*__BOARD_SCRIPT__*/\n"


def splice_board_script(page: str, script: str, slot: str = BOARD_SCRIPT_SLOT,
                        where: str = "template/board.html") -> str:
    if page.count(slot) != 1:
        raise ValueError("%s must carry %r once" % (where, slot.strip()))
    return page.replace(slot, script, 1)


def load_template() -> str:
    global _template
    if _template is None:
        folder = os.path.join(os.path.dirname(os.path.abspath(__file__)), "template")

        def read(name: str) -> str:
            with open(os.path.join(folder, name), encoding="utf-8") as fh:
                return fh.read()

        board = read("board.js")
        for slot, name in (("/*__BOARD_STAFF__*/\n", "board-staff.js"), ("/*__BOARD_WRITE__*/\n", "board-write.js")):
            board = splice_board_script(board, read(name), slot, "template/board.js")
        scripts = [read(name) for name in ("mod-economy-model.js", "mod-demand-model.js", "open-store-model.js",
                                          "open-factory-model.js", "street-food-model.js")]
        _template = splice_board_script(read("board.html"), "\n".join(scripts + [board]))
    return _template


class SaveShapeError(Exception):
    pass


def safe_extract(save: Save, names: Names, history_path: str | None) -> dict:
    """extract(), with a game-patch failure turned into one readable sentence.

    The format is reverse-engineered, so a renamed field surfaces as a KeyError
    deep inside a helper. Nobody can act on that; the game build and the build
    this tool was checked against are what a report needs.
    """
    return _safely(save, lambda: extract(save, names, history_path))


def safe_build(save: Save, names: Names, history_path: str | None, generation=None, *, planning_cache=None) -> Build:
    return _safely(save, lambda: build_core(save, names, history_path, generation, planning_cache=planning_cache))


def safe_section(build: Build, name: str) -> dict:
    return _safely(build.save, lambda: section(build, name))


def _safely(save: Save, work):
    build = save.root.get("buildNumberAtLastSave")
    if build is not None and build < MIN_BUILD:
        raise SaveShapeError(
            f"this save is from game build {build}; the board understands saves "
            f"from build {MIN_BUILD} onward. Load the game and save again to bring it "
            "up to date"
        )
    try:
        return work()
    except (KeyError, TypeError, AttributeError, IndexError, ValueError) as exc:
        newer = build is not None and build > VERIFIED_BUILD
        raise SaveShapeError(
            "the save does not have the shape this board expects "
            f"({type(exc).__name__}: {exc}{_raised_at(exc)}). Game build {build}, board checked on "
            f"build {VERIFIED_BUILD}"
            + (": the game has probably changed its save format" if newer else "")
        ) from exc
    except Exception as exc:
        raise SaveShapeError(
            f"the board hit a bug reading this save ({type(exc).__name__}: {exc}{_raised_at(exc)}). "
            f"Game build {build}"
        ) from exc


def _raised_at(exc: BaseException) -> str:
    where = ""
    tb = exc.__traceback__
    while tb is not None:
        code = tb.tb_frame.f_code
        if os.path.basename(code.co_filename) in ("ba_dashboard.py", "ba_msg.py", "ba_alerts.py", "ba_save.py"):
            where = f", in {code.co_name}, {os.path.basename(code.co_filename)} line {tb.tb_lineno}"
        tb = tb.tb_next
    return where


_BROWSER_BUILD = {"build": None}
_BROWSER_PLANNING_CACHE = PlanningCache()


class StaleBuild(Exception):
    pass


def browser_build(
    save_path: str, locale_path: str, history_path: str, names_path: str | None = None,
    generation=None, live_source=False, facts_path: str | None = None,
) -> str:
    _BROWSER_BUILD["build"] = None
    locale = dict(load_locale(names_path)) if names_path else {}
    own = load_locale(locale_path)
    if english_text(own):
        locale.update(own)
    names = Names(locale)
    try:
        save = load_save(save_path, facts_path=facts_path) if facts_path else load_save(save_path)
    except Exception as exc:
        raise SaveShapeError(
            f"{os.path.basename(save_path)} is not a Big Ambitions save this board can "
            f"read ({type(exc).__name__}: {exc})"
        ) from exc
    save.live_source = live_source
    build = safe_build(save, names, history_path, generation)
    build.planning_cache = _BROWSER_PLANNING_CACHE
    character = save.root.get("characterId") or "default"
    if os.path.exists(history_path):
        history = History(history_path)
        history.keep_recent(character, BROWSER_HISTORY_DAYS, BROWSER_HISTORY_CHARACTERS, save.root.get("Day"))
        history.write()
    with open(history_path + ".character", "w", encoding="utf-8") as fh:
        fh.write(character)
    _BROWSER_BUILD["build"] = build
    return json.dumps(build.core, separators=(",", ":"))


def browser_section(name: str, generation, have=None) -> str:
    build = _BROWSER_BUILD["build"]
    if build is None or build.generation != generation:
        raise StaleBuild(f"build {generation} is no longer held")
    if name not in SECTIONS:
        raise ValueError(f"no section {name!r}")
    safe_section(build, name)
    chain = _section_chain(name) - set(have or ()) | {name}
    sent = {done: build.sections[done] for done in SECTIONS if done in chain}
    return json.dumps({"generation": generation, "sections": sent}, separators=(",", ":"))


def _section_chain(name: str) -> set:
    out = {name}
    for need in SECTIONS[name]["needs"]:
        out |= _section_chain(need)
    return out


def browser_name(history_path: str, rid: str, slug: str | None) -> None:
    try:
        with open(history_path + ".character", encoding="utf-8") as fh:
            character = fh.read().strip() or "default"
    except OSError:
        character = "default"
    history = History(history_path)
    history.named(character, {rid: slug})
    history.write()


def game_text() -> tuple[str | None, dict[str, str]]:
    try:
        return load_best_locale()
    except NotEnglishText as exc:
        raise SystemExit(str(exc)) from None


def locale_note(source: str | None, locale: dict[str, str]) -> str:
    if not locale:
        return "game text: none found, so names fall back to raw slugs"
    if bundled_locale(source):
        return (
            "game text: the English bundled with the board, not your install; "
            "set BA_LOCALE to your game's en.json for the names your build uses"
        )
    return f"game text: {source}"


from ba_alerts import (  # noqa: E402
    ALERT_UNITS as ALERT_UNITS, CONDENSE_AT as CONDENSE_AT, SUMMARIES as SUMMARIES,
    WORST_FIRST as WORST_FIRST, _alert_id as _alert_id, _alerts as _alerts, _amt as _amt,
    _condense as _condense, _demand_priority as _demand_priority, _fact_labels as _fact_labels,
    _feed_notes as _feed_notes, _feed_target_text as _feed_target_text, _finding as _finding,
    _idle_notes as _idle_notes, _import_notes as _import_notes, _lasts_msg as _lasts_msg,
    _msg_list as _msg_list, _notrouted_text as _notrouted_text, _order_says as _order_says,
    _order_text as _order_text, _runs_dry_when as _runs_dry_when, _shelf_notes as _shelf_notes,
    _shortfall_note as _shortfall_note, _shown as _shown, _staff_notes as _staff_notes,
    _unnamed_notes as _unnamed_notes, _unsourced_note as _unsourced_note, _worked_over as _worked_over,
)


if __name__ == "__main__":
    from ba_cli import main

    main()
