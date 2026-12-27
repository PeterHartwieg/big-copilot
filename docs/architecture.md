# Architecture

The seams where a change can break the board without a test noticing at once, the
checklists for adding a registered thing, and the standing decisions. Commands, CI guards
and core traps are in [AGENTS.md](../AGENTS.md).

## The two front doors

Both doors run one extraction. Locally, `ba_cli.main()` calls `load_save()`, `extract()`
(`build_core()` plus every section through `materialize_all()`) and `render(data)` into
`dashboard.html`; `--watch` serves `data.json` to the same page. In the browser,
`web/app.js` owns `web/worker.js`, which runs the same Python on Pyodide:
`browser_build()` returns the core and `browser_section()` one section on request; the board
reads them through `window.LEDGER_SOURCE`. A third source, Big Copilot Link, serves the
running game's own save bytes on loopback ([game-link-api.md](game-link-api.md)); `--game`
and "Link running game" take them from there, and they are an ordinary `.hsg` downstream.

## Sections

The **core** is computed on every build: the findings and what they read, plus a few cheap
shared keys with a stated reason (the map layers, payroll, the plan's item names, the
masthead's mods flag, the real-estate counts). Everything else is a **section**, computed
only when a page asks.

- `SECTIONS` in `ba_dashboard.py` declares each section's keys, the sections it needs first,
  its producer and its progress words; `PAYLOAD_KEYS` is the key order. `OD_SECTIONS` in the
  board is generated from it by `section_metadata()` at `render()`; never edit it.
- `section(build, name)` never parses the save again, never writes the history and never
  changes a core object; `tests/test_sections.py` compares the core JSON after every
  producer. A private part goes on `build.private`, never on a payload object.
- Planning keeps its order: shops, then offices, then factories, then hiring, each stage
  planning over a copy of the previous stage's world, so a failed stage cannot change an
  earlier one.
- In the browser a section's keys are missing until asked for. Read one with `odNeed()` (on
  screen) or `odReady()`, and draw `odWaitHtml()` while it is missing. A missing section is
  pending, never empty. A write (`gwConfirm()` with `needs`) and a progress check wait for
  their sections. A reply for an older generation is dropped; a new build is a new
  generation, so every section comes again after a refresh.
- `PlanningCache` may reuse the three staffing stages across browser builds, keyed by
  SHA-256 over typed canonical inputs; a change to planning semantics bumps
  `PLANNING_CACHE_VERSION`.

`tests/test_sections.py`, `tests/test_browser_build.py`, `tests/test_payload_snapshot.py`,
`tests/on_demand.test.cjs`, `tests/worker_history.test.cjs` and
`tests/worker_startup.test.cjs` cover this.

## Supply stages

`_supply()` runs four stages in order: the save's facts (`_supply_plans()`,
`_supply_imports()`, `_supply_wholesale()`, `_DeliveryLog`), the network's ends
(`_supply_leaves()`, where `SUPPLY_MARGIN` is added and nowhere else), sizing
(`_supply_walk()`, `_DemandSizing`, `_supply_factory_flow()`, `_supply_idle()`), and
presentation (`_supply_reconcile()`, `_supply_facts()`). A stage takes what it reads as
arguments and never reads a later stage. Iteration keeps the order the code had, and a set
that orders anything in the payload goes through `_in_order()`.
`tests/test_supply_stages.py` checks that stages composed by hand give `_supply()`'s rows.

The deferred `wholesale` section is separate (`_wholesale_shopping()`). Beside its rows and
suppliers it carries `contracts` from `_wholesale_contract_list()`: every delivery contract with
a positive line, in the save's order, as `{id, shop, s, supplier, supplierName, mode, enabled,
next, fee, items}`. `mode` is weekly, once or urgent, and each item is `{slug, item, amount,
price}` with the catalogue wholesale price. `poContractsHtml()` lists them on Deliveries and on
Plans & contracts for Edit, copy and restore. Edits use the wholesale and imports
writes. `poGate()` decides what is offered: with the Link feature `wholesale.edit`, running
weekly and one-off orders can change and a wholesale line can go to 0 (`mode: "edit"`); without
it, only weekly amounts through `mode: "weekly"`. Stopped and urgent orders stay read-only. `tests/order_edit.test.cjs` covers this.

## UI text

Every word Big Copilot writes itself goes through a key; the English stays at the call site:

- scripts: `tt("sp.tile.size", "Size")`, `tt("f.x", "{n:,} units short", {n})`, plurals as
  `tt("f.m", {one: "{n} machine", other: "{n} machines"}, {n})`;
- markup: `<span data-tt="nav.today">Today</span>`, and `data-tt-title`,
  `data-tt-aria-label`, `data-tt-placeholder`, `data-tt-tip` beside the attribute they fill;
- Python: `msg("f.loss", "Lost {w:$} yesterday", w=...)` in `ba_alerts.py` or
  `ba_dashboard.py`. `_wire_msgs()` attaches `[key, params]` to each field holding a `Msg`.

Rules:

- Keys are `<area>.<thing>[.<part>]`; `AREAS` in `tools/i18n.py` lists the areas. A key never
  ends in a plural category.
- One key per sentence, with its numbers and names as params. Never build a sentence from
  pieces. A `Msg` that is concatenated or `.replace()`d becomes a plain `str` and stays
  English; `CONVERTED` in `tests/test_i18n_msg.py` catches it for a converted area.
- Placeholders: `{x}`, `{x:,}`, `{x:.1f}`, `{x:,.0f}`, `{w:$}`, `{w:$c}`, `{d:day}`. Each writes
  in English exactly what the code it replaced wrote; ties round half away from zero on both
  sides.
- Game names travel as token params (`tok()`), so the translation places them. No article or
  case ending goes before a name.
- The page never reads a number or kind back out of Python's words: it reads data beside the
  sentence (`amt`, `heldBy`), or `enOf(row, field)` for the English.
- `extract` builds the English catalogue from the call sites and fails on a key with two
  English defaults or a non-literal key. A missing or stale translation falls back to English
  per key and never fails a build. After removing or renaming a key, run
  `python tools/i18n.py prune`; `status --strict` fails on orphans and placeholder mismatches.
- `i18n/<lang>.json` holds each language; `i18n/base.json` holds every language's recorded
  English and draft marks. A branch from before `base.json` runs `python tools/i18n.py fold`
  while its merge of main is open. `glossary` and `draft-sheet` read the installed game's text
  and refuse to write inside any git work tree.
- The Wiki guides' labels are the one built key: `wiki.ui.<name>` from `guideUi` in
  `tools/wiki_sample.json`.

Community wording is in [Community translations](community-translations.md).

## Template placeholders

`load_template()` reads `template/board.html` and `template/board.js` on the first `render()`,
never at import time. It first splices each part back into `board.js` at its line
(`template/board-staff.js` at `/*__BOARD_STAFF__*/`, `template/board-write.js` at
`/*__BOARD_WRITE__*/`), then puts the calculation models
(`template/mod-economy-model.js`, `template/mod-demand-model.js`,
`template/open-store-model.js`, `template/open-factory-model.js`,
`template/street-food-model.js`) and then `board.js` into `/*__BOARD_SCRIPT__*/`, before any
other placeholder is filled. A part lands exactly where its text was, because a top-level
`const` read before its line throws. Every list that names the board's files names a new
part too: `load_template()`, `BOARD_PARTS` in `tests/_board.cjs`, `STAMP_INPUTS` in
`build_web.py`, `calls()` in `tools/i18n.py`, `tests/global_names.test.cjs`, and the scans in
`tests/number_locale.test.cjs` and `tests/feature_badges.test.cjs`.

`render()` fills the template's tokens (`__TITLE__`, `/*__DATA__*/null`,
`/*__SECTION_META__*/{}`, `/*__MAP_SCRIPT__*/`, `/*__WIKI_SCRIPT__*/`, `/*__I18N_SCRIPT__*/`
last, and the rest). `__TITLE__` is HTML-escaped and `/*__DATA__*/` escapes `</`, because both
carry the player's text. Only the wiki files are optional; a missing `web/map.js` or
`web/map.css` makes `render()` raise. `build_web.py` has private tokens of its own, filled in
`BANNER`, `BEFORE_SCRIPT` and `template/translate.html` before rendering;
`tests/test_web_fresh.py` fails if one survives into the assembled pages.

The models expose only `OpenStoreModel` and `OpenFactoryModel` (and the mod helpers), take
every input explicitly and read no board global, storage, translation or DOM;
`check_profit_model.py` and the model tests import them directly.

## Routes

The URL hash is the board's address. `ROUTES` and `AREAS` define the routes;
`ROUTE_ALIASES`, `ROUTE_ALIAS_INTO`, `PAGE_ALIASES`, `SEC_PAGE`, `SEC_MOVED` and `SUPPLY_WAS`
keep old hashes, saved routes and search links reaching the same task. Renaming or moving a
view adds an alias; it never drops one. A site's page is `#site/<slug>`, where
`siteSlugOf(key)` is reversible (drop `ba:street_`, keep `a-z0-9`, write `#` as `-`,
percent-encode the rest) and `siteHref(key)` is the one way to link to a site. Closing a layer
or going Back restores the view and focus the reader came from (`ssFrom`, `nxRoute`, `nxArr`).
`tests/navigation.test.cjs` and `tests/shell_routes.test.cjs` cover this.

## Progress: marked, applied, confirmed

| State | Set by | Means |
| --- | --- | --- |
| Marked by you (`marked`) | the player's tick | a local note, never the game's word |
| Applied · awaiting refresh (`applied`) | `pgRecord()`, only from a successful game-link write answer | the game accepted the write |
| Confirmed · day N (`confirmed`) | `pgEvaluate()`, when a later board shows the write's postcondition (`PG_CHECK`) | a later read of the same company's game holds the change |

A board is later when its board count is past the write's and its game clock, in whole
minutes, is not earlier. At the write's own minute a read can confirm but never says Not
confirmed. A dry run, a refusal, a failure, a cancel or no answer records nothing. Missing
evidence keeps a record pending. Records are per character
(`localStorage["ba_progress_v1:<character>"]`), and a mark clears when its figure changes.
`tests/progress.test.cjs` covers this.

## Names on screen and in code

The board's words and the code's ids often differ, so grep the id when the UI label does not match:

| On screen | In code |
| --- | --- |
| Staffing (a site's week of hours) | `roster`: `spRoster*` in the board script; `_staffing()` and `_current_roster()` in Python |
| Idle stock | finding kind `dead` |
| Overstaffed hours | finding kind `idlestaff` |
| Demand wave ending | finding kind `hype`; `spHypeRow`, `hypeExposure` |
| Satisfaction (site panel block) | block `standards` |
| Promotion (site panel block) | block `pull`, `spPull()` |
| At capacity, building capacity | finding kind `atcap`; `_door_caps()`, `FALLBACK_CAPS` |
| Milestones | `secGoals`, `drawGoals()` |
| Staffing for factory lines | `drawFactoryStaffing()`, `factoryStaffing` |
| Plans & contracts | `roles`: route `supply/roles`, `secRoles`, `drawRolesView()`, `sr*`, `_supply_roles()` |

## Registries

A missing row often fails quietly, so add a new thing to every table its kind needs:

- **A finding kind**: its group from `note()` or `_finding()` in a `ba_alerts.py` helper (or
  `AMENITY_DEMANDS`); one record in `FINDING_KINDS` (labels as getters over `tt()`, noisy
  kinds `on: false`, a `link` and `route` that land on the evidence); a unit in
  `ALERT_UNITS` or a name in `NOT_MONEY`; `SUMMARIES` and `WORST_FIRST` only if three or more
  should merge. Never add to `ALERT_DEFAULTS_V1`, the frozen migration. Tests:
  `tests/alert_kinds.test.cjs`, `tests/test_doc_registries.py` (the board's `ALERT_GROUPS`
  against the groups Python emits).
- **A view or page**: the host markup in `template/board.html`; one `VIEW_META` record (its
  route, host, section and every section it `needs`), from which `SUBS` items, `SEC_PAGE`,
  `ROUTES` and `HOST_ROUTES` derive; a `PAGE_DRAWS` row; `PAGES` and `ICON` for a page;
  `ROUTE_ALIASES` when an old name becomes a route. Test: `tests/navigation.test.cjs`.
- **A payload key**: `PAYLOAD_KEYS`, and either the core in `build_core()` with a stated
  reason or a section in `SECTIONS`. It must be JSON-serialisable, sets ordered through
  `_in_order()`; a key only some saves carry also goes in `OPTIONAL_KEYS`. Readers survive a
  missing key. Tests: `tests/test_doc_registries.py` (extract()'s keys against
  `PAYLOAD_KEYS`), `tests/test_payload_snapshot.py`.
- **A finder filter**: `finderDefaults()`, `setFinder()`, the panel control, the predicate in
  `finderRows()`, and a `FINDER_KEPT` rule only if its stored value needs coercion (remembered
  planner/finder records use `keptRecord()` and `KEEP` with `OS_RECORD`, `OF_RECORD`,
  `SF_RECORD`, and `FINDER_KEPT` at the top of `template/board.js`); a new field
  per row goes in `_premises()`. It also gets a changelog entry. Tests:
  `tests/finder*.test.cjs`, `tests/remembered.test.cjs`.
- **A footer link**: a URL constant and `footer_html()` (one builder for the board and the
  landing), and the provider's name in `web/privacy.html` section 8. Never put a URL in
  `web/*.js`. Tests: `tests/test_footer.py`, `tests/test_privacy_promises.py`.
- **A news item**: a new `data-news-id` on the strip in `BANNER`, then
  `python build_web.py --assemble`. Test: `tests/news.test.cjs`.

## Pyodide

Pyodide 314.0.6 is served from `web/pyodide/v314.0.6/` (committed, so no visitor's IP reaches
a CDN). The worker fetches only the files `PY_CODE` and `PY_DATA` in `build_web.py` name,
from the content-addressed `web/assets/` manifest embedded in the page as
`window.LEDGER_ASSETS`; every body is checked against its SHA-256 before anything is installed
or Python is imported, and a missing or bad file is a hard failure that asks for a reload.
`tests/test_web_fresh.py` and `tests/worker_startup.test.cjs` hold the worker's list to those
tuples. `ba_cli.py` is never fetched, so nothing the worker imports may import it, and
`ba_dashboard`, `ba_msg` and `ba_alerts` must not open a file at import time. The shipped
`ba_dashboard.py`, `ba_msg.py` and `ba_alerts.py` are stripped copies that keep every line, so
tracebacks name the source line.

When interpolating a nullable argument into a `runPython` string, write `None` yourself;
`JSON.stringify(null)` is not Python. `FS.utime` takes milliseconds.

## Runtime building values

`ba_facts.py` validates and resolves building values per parsed `Save`:
`load_buildings(save)` returns that table, and `load_buildings()` the bundled baseline. Live
facts and portable `.bcsave` snapshots are bound to the exact save bytes
([Building facts](game-link-api.md#building-facts-schema-2)); a plain save can resolve Alcware
renovations ([Dashboard reference](dashboard-reference.md#alcware-retail-expansion-renovations)).
`ba_mods.py` detects which mod adapters a save needs; each switches on only when the save
carries that mod's data. `capabilities(save)` is the one registry of unsupported calculations
(`storeProfit`, `officeProfit`, `factoryRunning`, `factoryOpening`, `marketing`): an adapter
declares the capabilities it affects there, never infers active settings from an assembly name
or a retained record, and is tested with enabled, disabled, unavailable and unknown-version
fixtures. `ba_companion.py`, `ba_hart.py`, `ba_rlo.py`, `ba_rlo_planning.py` and
`ba_economy.py` read the companion reports ([HART](hart-companion.md), [RLO](rlo-companion.md));
`ba_street_food.py` reads Street Food. Effective runtime facts are cache inputs, so a changed
rule never reuses an old plan. Live write permission always comes from the current owner
query, never from saved observations.

The community API is `server/worker.mjs` ([Community features](community-features.md)); the
wiki build is in [Wiki data pipeline](wiki-data-pipeline.md).

## Decision register

- Keep both entry points on the same extraction. File and folder imports and the hosted
  dashboard process saves locally. Link reads the native save bytes on loopback. The only
  hosted save transfer is the player's explicit bug report with its save attachment selected,
  to private EU R2.
- Keep last-good data visible during a failed read and say which source and snapshot is on
  screen. A remembered folder is permission, not a loaded save. An unavailable Link may fall
  back to the remembered folder and stops Link writes until the player reconnects explicitly.
- Put actionable findings first, with evidence and a direct action. Keep one canonical editor
  per task, the staffing planner included; business pages summarize and link to it. Old
  hashes, saved routes and search links still reach the same task. Closing a layer restores
  the originating view and focus. A redesign alone does not retire a function.
- A manual tick is Marked by you. Only a successful Link write records Applied. Only a later
  matching read of the same company's game confirms the particular change; missing evidence
  leaves it pending, and a read at the same game minute can confirm but not disprove. Errors,
  refusals and withdrawals record no success. Records are per character and are reset when
  their facts change.
- Read a feature's deferred data before drawing or judging it. A missing section is pending.
  Core is reserved for findings and cheap shared information. Deferred data is invalidated on
  refresh, old-generation replies are ignored, and write and progress checks wait for their
  evidence.
- Share input contracts between board targets and keep layout and persistence out of planner
  arithmetic. Keep stable aliases and stored-record migrations. Unknown input stays unknown:
  document units and basis, and fail closed on the affected forecast instead of substituting
  zero.
- Keep idle and offscreen work quiet: schedule expensive reading only as needed, pause hidden
  animations, respect reduced motion, and keep heavy asset fetches independent of Pyodide
  start-up where possible. Build a catalogue index once per build. The readable build is the
  freshness baseline, and tests run against the actual optimized artifact.
- Finder vacancy follows the native `AvailableForRent` flag and a valid type and owner status;
  vacancy is never inferred from a missing owner or rent. Floor plans use the prefab
  orientation and exact layout, and unknown geometry stays unavailable. Footprints stay aligned
  with the canonical map geometry; the map draws a cached bitmap while moving and the vector
  once settled. Building capacity is normal and never grounds advice to relocate.
- An unknown or incompatible selected recipe needs a compatible recorded manual name or a
  player choice. A reliable recipe identity names a line before its first delivery; delivery
  observations never name a line.
- Plan demand from measured hours and mark missing or censored hours explicitly. The game
  records only arrivals served, so lost demand above the ceiling is unknown. Cleaning and
  security cover eligible stations through every opening hour. Shops may use Full cover 24/7
  as a temporary measuring plan.
- Offices default to measured demand where available and the office default elsewhere. Every
  open hour is opt-in: all installed computers during saved opening hours, cleaning and other
  duties preserved, no inferred opening hours. Review and hiring use the same selected plan.
  Offering the option reserves no other site's staff. Native and mod eligibility checks stay.
- Prefer eligible same-role moves before new hires. Unmet candidate demands at the target are
  warnings and do not bar selection. Review candidates, moves, destination and hours before
  applying. Quick hire uses the site's selected plan where available. A source week is not
  rewritten just because the game cleared the mover's hours there.
- Keep actual routed goods and proposed actions distinct. Warehouse stock targets are stock
  kept; weekly purchases are units per week. Show plan destinations and product rows in native
  order and importers by the game's localized name, the pier as secondary. Flag unstaffed
  contracts and stocked warehouses with no plan. Label the vehicle limit and claim nothing
  about manager capacity. The narrow Goods flow reads without sideways scrolling.
- The Open a store checklist needs evidence of the intended business at its address and a
  separate postcondition for each item. A new shop's forecast is compared with its own sales
  from its first trading day. A previous occupant's data and a hand tick prove nothing about
  it. A planned or typed secondary-product rate never substantiates an observed supply saving.
- Live writes need an approved browser plus explicit review and Apply. Recheck the session,
  the expected current state and every touched site and owner when applying or undoing. Reject
  stale reviews and locked periods. Never queue a write to take effect later. Show what
  happened before refreshing. Undo stays scoped to what the contract offers.
- Capture installed mods through pure owner APIs. Pair reports with the exact clock and bytes,
  and with fresh provider markers for live or portable use. A retained file report cannot prove
  installation or authorize a write; only a fresh native ownership answer authorizes contested
  changes. Apply adjustments once, and withhold only the forecasts a missing model affects.
  Keep HART's reviewed RLO hash and body gate.
- Wiki provenance keeps shipped help, asset observations, authored inference and the player's
  save apart. Public slugs are preserved, unknown values stay unfilled, and no per-save value
  enters the reference catalogue.
- Keep public and private data apart in reports, translations and diagnostics. Vote identity is
  connection-scoped, and diagnostics carry no request data or secrets. Discord needs an
  explicit channel check before an uncertain send is retried. Changelog entries are only for new
  user-facing capabilities.
