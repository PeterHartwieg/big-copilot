# Project agent instructions

Big Copilot is a dashboard for Big Ambitions save files. It has two front doors over one
codebase: a local Python CLI that writes `dashboard.html`, and the static site at
bigcopilot.com, which runs the same Python in the browser through Pyodide. A small
Cloudflare Worker API adds the community features.

## Where changes go

The board's main files are `ba_dashboard.py` (the Python, with the findings in
`ba_alerts.py`, the sentences in `ba_msg.py` and the command line in `ba_cli.py`),
`template/board.html` (the page `render()` fills in: markup, CSS and the small head scripts)
and `template/board.js` (the board script, with the game writes in `template/board-write.js`).
The calculation models beside them, `template/open-store-model.js`,
`template/open-factory-model.js`, `template/mod-economy-model.js`,
`template/mod-demand-model.js` and `template/street-food-model.js`, are explicit-input
arithmetic that `load_template()` embeds ahead of the board script. The ninth file in
`template/`, `translate.html`, is the translation page (below).
Find each part by its anchor, never by line number — the files are long and
the numbers drift.

| Part | Anchor |
| --- | --- |
| Extraction (save → numbers) | `def build_core(` (the core), `SECTIONS` (the sections) and the `_` helpers before `def render(`, in `ba_dashboard.py`; `def extract(` is both. The findings are `ba_alerts.py`'s (below) |
| The findings (save numbers → what to act on) | `ba_alerts.py`: `ALERT_UNITS` and `def _finding(` at the top, `def _alerts(` (the coordinator) with the helpers it runs, then `SUMMARIES` and `def _condense(` |
| Big Copilot's own sentences and game-name tokens | `ba_msg.py`: `def msg(`, `class Msg`, `def tok(`, `def plain(`, `def _wire_msgs(`; `ba_dashboard` re-exports them |
| The board's HTML and CSS | `template/board.html`, read on the first `render()` by `load_template()` |
| The board script | `template/board.js`, which `load_template()` splices into `/*__BOARD_SCRIPT__*/`, the body of the page's last `<script>` block, before any other placeholder is filled. Parts of it live in files of their own and go back in at a placeholder line where they were taken out (below). A branch from before the split (1 Oct 2026), with the script still inline in `board.html`, needs the retired tool and its `--resolve` from history: `git show ecabe57c:tools/split_board_script.py` |
| Company › Staff (the `hr*` names: hiring for every site, Quick hire, Change picks, the hire review, Payroll) | `template/board-staff.js`, a part of the board script that `load_template()` splices back into `template/board.js` at its `/*__BOARD_STAFF__*/` line, where the block was |
| Writing to the game (the `gw*` names: each write's dialog, imports, schedules, the checks a week passes) | `template/board-write.js`, a part of the board script that `load_template()` splices back into `template/board.js` at its `/*__BOARD_WRITE__*/` line, where the block was. A new part is a run of whole top-level declarations moved as one block, with its own placeholder line, a row in `load_template()` and in `BOARD_PARTS` in `tests/_board.cjs`, and the lists in docs/architecture.md, "Template placeholders" |
| Open a store calculations | `template/open-store-model.js`: an explicit-input calculation module, embedded before the board script by `load_template()` and imported directly by its arithmetic tests and `check_profit_model.py` |
| Plan a factory calculations | `template/open-factory-model.js`: explicit-input prices, storage, investment and running costs; the board owns plan selection and persistence |
| Where `web/map.js` and `web/wiki.js` are spliced in | `/*__MAP_SCRIPT__*/`, `/*__WIKI_SCRIPT__*/` in `template/board.js` |
| CLI, save catalogue, watch server and game-link client | `ba_cli.py`: `def main(` and the functions around it. `python ba_dashboard.py` runs it from the `if __name__ == "__main__":` block at the end of `ba_dashboard.py` |

Everything else:

- the payload's sections, computed on demand: `SECTIONS`, `Build`, `build_core()`,
  `section()` and `materialize_all()` in `ba_dashboard.py`; `browser_section()` and the
  worker's `section` message; `OD_SECTIONS`, `odNeed()` and `odWaitHtml()` in the board
  script. The rules, and what a new feature declares, are in `docs/architecture.md`,
  "Sections", including dependency declarations, refresh behavior and the core rationale.
- save parser: `ba_save.py`
- runtime building facts, portable `.bcsave` snapshots and the Alcware renovation adapter:
  `ba_facts.py`; the table is resolved per Save through `load_buildings(save)`
- mod adapters (which mods a save carries, the `mods` payload key, the Alcware Seasons
  calendar and sales-ratio factors): `ba_mods.py`; the planners ask them through
  `ModRules` in `ba_dashboard.py` (`class ModRules`, `Build.mod_rules`), so a new mod
  answer goes there, not into a planner
- linters: `ruff.toml` (Ruff, pyflakes rules only) and `eslint.config.mjs` (ESLint, with
  the page scripts' shared global scope built from their top-level declarations); the
  `lint` stage of `tools/verify.mjs` runs both, then `tools/comment_check.mjs` (no code
  comments; the excuses it still allows are `tools/comment_excuses.tsv`) and
  `tools/md_ban.mjs` (`npm run md:ban`, no new markdown files; `.github/workflows/md-ban.yml`
  runs it on every pull request and lets the `docs-approved` label through)
- remembered records (the Open a store, Plan a factory and Street Food plans, the finder's
  filters): `keptRecord()`, `rememberedRecord()` and the `KEEP` rules beside the storage
  functions at the top of `template/board.js`; each reader's field table sits beside it
  (`OS_RECORD`, `OF_RECORD`, `SF_RECORD`, and `FINDER_KEPT` in `web/map.js`). A field
  with a coercion of its own takes a rule of its own. `ALERT_DEFAULTS_V1` is a frozen
  migration with its own reader
- web build: `build_web.py`; deploy: `npm run deploy` (`tools/deploy.mjs`), which assembles
  `web/` and runs `wrangler deploy`
- landing screen markup and CSS, the news strip included: `BANNER` in `build_web.py`;
  `BEFORE_SCRIPT` beside it lists the scripts loaded ahead of the board's
- browser shell behaviour (save picking, the three sources, owns the worker): `web/app.js`.
  It holds no static landing markup, but at runtime it builds the save picker and fills in
  the recover and folder buttons and the link button's New badge
- Pyodide worker: `web/worker.js`
- update banner: `web/update.js`
- map: `web/map.js`, `web/map.css`, with assets from `export_map.py`
- wiki pipeline: `tools/build_wiki_data.py`, `tools/wiki_data.py` and `tools/wiki_paths.py`,
  with the authored wording in `tools/wiki_sample.json` and the hand-written articles in
  `tools/wiki_topics.json`. The rest of `tools/` is not the wiki: the translation page's
  `translation_catalogue.py` and `translation_moderate.mjs`, the feature list's
  `feature_moderate.mjs`, `supporters.py`, `i18n.py`, the owner-only save sweeps
  `payload_diff.py` and `check_marketing.py`, `game_link_mock.py` and `game_update/`,
  the deploy script
  `deploy.mjs`, the local CI gate `verify.mjs` with its sharding helpers
  (`python_shard.py`, `shard_times.mjs`, `shard_weights.mjs`), the hosted page's optimizer
  `optimize_web.mjs`, the measurement script `profile_store_planner.py`, and the GLM
  launcher `Invoke-ZaiClaude.ps1`
- static wiki pages for search engines (`/wiki/...`, the sitemap, robots.txt):
  `tools/wiki_pages.py`, from `web/wiki-data.json`
- location finder: `web/map.js` hosts it as a mode of the Map page, over the `premises`
  payload key from `_premises()` in `ba_dashboard.py`; its floor plans are
  `web/maps/floor-plans.json` from `make_floor_plans.py`, keyed by each building's
  `layout` (size code plus version)
- payback (investment and break-even day): `_payback()` and `setup_cost()` in
  `ba_dashboard.py`, the `payback` payload key, drawn as the Payback column of
  Businesses › Results and a line in the site panel; prices from `ba_item_prices.json`
  (`make_item_prices.py`); the rules are in `docs/dashboard-reference.md`, "Payback"
- open a store (Expansion › Open a store: investment and break-even for a store not yet
  rented): the facts are `_open_store()` in `ba_dashboard.py` (the `openStore` payload key,
  over `ba_store_rules.json` from `make_store_rules.py`); the model and loan calculations are
  in `template/open-store-model.js`; `drawOpenStore()` and the `os*` adapters in the board
  script own the steps and UI state; step 2 is the finder's plan
  mode (`options.plan` in `web/map.js`); a Demand cell's popover is `demCellPop()`. The rules
  are in `docs/dashboard-reference.md`, "Open a store"; `check_profit_model.py` checks the
  model against the player's own shops on every save on the machine
- community API: `server/`, `migrations/`, `web/community.js`
- translation page (`/translate/`, community wording and votes): `template/translate.html`,
  `web/translate.js`, `web/translate.css`; its catalogues come from
  `tools/translation_catalogue.py`, moderation is `tools/translation_moderate.mjs`, the
  tables are `migrations/0002_translations.sql`; `docs/community-translations.md`
- bug report form: `web/report.js`, `web/report.css` (loaded by `web/app.js`), the route `POST /api/report` in `server/worker.mjs`; `docs/community-features.md`, "Bug reports"
- supporters page: `web/supporters.html`, its list `web/supporters.json`, written by
  `tools/supporters.py` (not part of the wiki pipeline) from a private ledger outside the
  repo (`docs/contributing.md`, "Supporters list")
- changelog: `web/changelog.json`
- UI text in other languages: `tt()` and the loader in `web/i18n.js`, `msg()` in
  `ba_msg.py` (re-exported by `ba_dashboard`), the catalogue tool `tools/i18n.py`, the
  translations in `i18n/` (`<lang>.json` each, and `base.json`, every language's English
  and draft marks in one file).
  The languages themselves (code, number locale, plural categories, drafted) are one
  table, `UI_LANGUAGES` in `ba_dashboard.py`; `tests/test_i18n_languages.py` holds
  `web/i18n.js`, `i18n/` and Intl to it, and the Node tests read `UI_LANGS` from
  `tests/_i18n.cjs`
- supporting a new game build: `docs/game-update.md`, with its scripts in `tools/game_update/`
- game link: the wire contract is `docs/game-link-api.md`; the mod is `mod/BigCopilotLink/`
  (C#, built only inside the modding SDK's Unity project, never here); the mock that
  serves the contract from a save on disk is `tools/game_link_mock.py`; the clients are
  the third source in `web/app.js` and `GameLink` with `--game` in `ba_cli.py`

Searching:

- A root `.ignore` hides the generated copies (`web/py/`, `web/index.html`, `web/wiki/`,
  `web/wiki-data.json`) and the 8 MB `web/maps/full-map.svg` from `rg`; `.gitignore` hides
  the design canvases. `rg -uu` searches them too.
- `rg -n --sort path "^(def|class) |^(async )?function |^</?style>" ba_dashboard.py ba_alerts.py template/`
  lists the top-level definitions in file order, a table of contents: the Python, then the
  board's CSS between `<style>` and `</style>`, then the board script. `template/board-write.js`
  sorts ahead of `board.html` and `board.js`, so its functions print first; they run at the
  `/*__BOARD_WRITE__*/` line of `board.js`.

## Names on screen and in code

The board's words and the code's ids often differ, so grep the id, not the word.

| On screen | In code |
| --- | --- |
| Staffing (a site's week of hours) | `roster`: `spRoster*` in the board script; `_staffing()` (the `staffing` payload key) and `_current_roster()` in Python |
| Idle stock | finding kind `dead` |
| Overstaffed hours | finding kind `idlestaff` |
| Demand wave ending | finding kind `hype`; the site panel's promotion row is `spHypeRow`, over the `hypeExposure` payload key |
| Satisfaction (site panel block) | block `standards` |
| Promotion (site panel block) | block `pull`, drawn by `spPull()` |
| At capacity, building capacity | finding kind `atcap`; the capacities are `_door_caps()` and `FALLBACK_CAPS` |
| Milestones | `secGoals`, drawn by `drawGoals()` |
| Staffing for factory lines | `drawFactoryStaffing()`, over the `factoryStaffing` payload key from `_factory_staffing()` |
| Plans & contracts (Supply: every delivery plan and import contract) | `roles`: route `supply/roles`, `secRoles`, `drawRolesView()` and the `sr*` helpers in the board script, over `supply.roles` from `_supply_roles()`; an importer's name is `_importer_name()` |

Words the board does not use, in UI text, wiki text and docs alike (code ids keep their
names):

- Say "building capacity", not "door cap". The game's own label is "Customer capacity".
- No "roster", "shift" or "post". Say staffing or scheduling, talk in hours and days, and
  name the station (Cash register, Cleaning station, Security guard locker). Hiring is
  counted in people. The game's own demand text ("No evening shifts") is quoted as it is.
- Never advise opening a second location or a bigger site because one is at building
  capacity. Being at capacity is normal in a good setup, not a finding.

Older design docs (the `*-scope.md` files) still use "door cap" and "shift"; follow the
rule in new text and leave historical docs as they are.

## Sources and generated files

Change the source, then rebuild. The code-derived site under `web/` (the `web/` rows below
marked gitignored) is not committed: `python build_web.py --assemble` writes it from the committed sources
without the game, and CI and `npm run deploy` run it, so there is nothing to commit for it.
The game-derived files stay committed. A merge conflict in `web/py/gametext.json`,
`web/names/` or the game's part of `web/wiki-data.json` needs the full `python build_web.py`
with the installed game, since `--assemble` keeps whichever side you took. A conflict only in
the `topics` of `web/wiki-data.json` (the hand-written articles) is resolved by taking either
side and running `--assemble`.

| Generated file(s) | Regenerated by |
| --- | --- |
| `web/index.html`, `web/version.json`, and in `web/py/` the files `PY_CODE` and `PY_DATA` in `build_web.py` name, all but `gametext.json` | `python build_web.py --assemble`, which needs no game (`python build_web.py` writes them too); the `ba_dashboard.py` copy has no comments or docstrings but keeps every line; gitignored |
| `web/assets/` | `python build_web.py --assemble` writes the content-hashed worker, the Python and data files `PY_CODE` and `PY_DATA` name, and the manifest; `node tools/optimize_web.mjs` adds the hosted board JS/CSS after optimization; gitignored |
| `web/i18n/<lang>.json` | `python build_web.py --assemble`, from `i18n/<lang>.json` and `i18n/base.json` (`python tools/i18n.py ship` alone); no game needed; gitignored |
| `web/translations/<lang>.json`, `web/translations/<lang>.manifest.json`, `web/translate/index.html` | `python build_web.py --assemble`, the catalogues through `tools/translation_catalogue.py` and the page from `template/translate.html`; no game needed; gitignored |
| `web/py/gametext.json`, `web/wiki-data.json` | `python build_web.py`, which needs the installed game. `--assemble` carries `tools/wiki_topics.json` (the hand-written articles) into the committed `web/wiki-data.json` without it |
| `web/names/<lang>.json`, the game names in each other language the game ships | `python build_web.py`, which needs the installed game; the language list is `GAME_NAME_LANGS` in `ba_dashboard.py`, and the build stops when the game's `locale.json` disagrees with it |
| `web/wiki/**/index.html`, `web/sitemap.xml`, `web/robots.txt` | `python build_web.py --assemble`, from the committed `web/wiki-data.json` through `tools/wiki_pages.py`; `python tools/wiki_pages.py` alone needs no game; gitignored |
| `web/wiki-data.min.json`, the compact copy the page fetches | `python build_web.py --assemble`, from the committed `web/wiki-data.json`, which stays indented for its diff; gitignored |
| `web/maps/locations.json`, `web/maps/map-background.svg` | `export_map.py`, from private geometry; owner only |
| `ba_buildings.json` | `make_buildings.py`; the `v` (version) key comes from `make_buildings.py --versions`, which reads the installed game's buildings bundle with UnityPy; owner only |
| `web/maps/floor-plans.json` | `make_floor_plans.py`, which draws the building shells out of the installed game's Addressables bundles with UnityPy; owner only. `build_web.py` refuses a set that misses a layout `ba_buildings.json` uses |
| `ba_demand_curves.json` | `make_demand_curves.py`, which reads the installed game's Addressables bundles with UnityPy; owner only |
| `ba_item_prices.json` | `make_item_prices.py`, the furniture prices and wall and floor materials out of the installed game's Addressables bundles with UnityPy; owner only, and re-run on a game update |
| `ba_store_rules.json` | `make_store_rules.py`, what each business type sells and needs, product and furniture facts, neighbourhoods and bank terms out of the installed game's Addressables bundles with UnityPy, and furniture vendors from the committed `web/wiki-data.json`; owner only, and re-run on a game update |
| A design canvas: `mockup/*/*.dc.html`, `mockup/*/project/` and their `canvas.json` | the `build_*.py` generator in the same folder, such as `mockup/revamp/build_canvas.py`; gitignored, so rerun it to see the canvas |
| `mockup/find-location/data.json` | `mockup/find-location/make_data.py`, which reads a real save and a session-scratchpad `hart.json` at hard-coded paths, so it does not run as committed; owner only |
| `mockup/floor-plans/plans.json` | `mockup/floor-plans/make_plans.py`, from the committed `plans/*.png`, which an uncommitted render script drew from the game; owner only. Every other file under `mockup/` is hand-made or owner-supplied, `mockup/ui-mockup.html`, `mockup/map-revamp/data.json` and the `city.jpg` backdrops included |
| `tests/fixtures/payload_snapshot/*.json` | `python tests/test_payload_snapshot.py --update`; they move with `ba_dashboard.py`, `ba_save.py`, `ba_buildings.json`, `ba_demand_curves.json`, `ba_item_prices.json`, `ba_store_rules.json`, `tests/es3_fixture.py` and `tests/save_fixtures.py` |
| `dashboard.html`, `market_history.json` | local runs; gitignored |

## Finishing a change

CI is the test gate. `.github/workflows/tests.yml` runs the Python suite, the Node suites
(Chromium on Linux), `npm run check:worker` and `python build_web.py --check` on every pull
request and push to main, each after `python build_web.py --assemble`; a Lint job runs
`npm run lint` once the freshness job frees its runner. Push the branch, open
the PR and let CI run the full suites; read its result, and reproduce a failure locally only
to fix it.

While you work, run the focused suites the table below names for your change. Where a row
names a whole suite (`discover -s tests`, `tests/*.test.cjs`) or `npm run verify`, that is
CI's coverage: locally, run the focused files in the same row, or none. The owner-only
checks in the table (`tools/payload_diff.py`, `check_profit_model.py`,
`tools/check_marketing.py`, and `python build_web.py` with the installed game) never run in
CI, so run them locally when a row asks for them.

To reproduce a CI failure, `npm run verify` runs the same gate locally through
`tools/verify.mjs` after dependency and browser setup: assembly, lint (Ruff, ESLint, the comment check, then the markdown ban), Python, Node (concurrency 2),
optimized hosted-page tests, the Worker dry run and the freshness check. It needs no
installed game, production credentials or clean working tree.
`npm test` runs the assembled Node suite; `npm test -- tests/name.test.cjs` selects a suite
(quote wildcard patterns for portability). `npm run test:optimized` checks the optimized
hosted page and restores the raw assembly on success. `npm run test:python -- tests.test_name` runs
an assembled Python subset. Both use the same stages as CI. `PYTHON` selects an executable;
otherwise the runner tries `python3`, `python`, then `py`, resolves the executable and
passes it to subprocesses. Prefer these commands over raw test commands when working
across platforms. The table below maps each change to the suites that cover it.

The site under `web/` is assembled, not committed, so run `python build_web.py --assemble`
before the tests below and again after each change you test: about twenty suites read or
serve the built page (`web/index.html`, `web/version.json`, `web/i18n/`), and a missing or
stale one fails them.

| You changed | Covered by |
| --- | --- |
| `SECTIONS`, `build_core()`, `section()`, `materialize_all()`, `browser_section()`, the worker's `section` message or the board's `od*` functions (what is core and what is computed on demand) | `python -m unittest tests.test_sections tests.test_browser_build tests.test_payload_snapshot` and `node --test tests/on_demand.test.cjs tests/worker_history.test.cjs tests/worker_startup.test.cjs`; then the `tools/payload_diff.py` dump and compare below, since a payload with every section computed must not change |
| `ba_save.py`, `ba_dashboard.py` (extraction) | `python -m unittest discover -s tests`. Premises extraction is `tests/test_premises.py`. `tests/test_payload_snapshot.py` compares whole `extract()` payloads with `tests/fixtures/payload_snapshot/`; after an intended change regenerate them with `python tests/test_payload_snapshot.py --update` and review the diff. A change meant to leave the payload alone also runs `python tools/payload_diff.py dump research/<name>` on main and on the branch and `compare`s the two (owner only: it reads every save on the machine) |
| `template/board.html`, `template/board.js`, `template/board-staff.js` or `template/board-write.js` (the board's markup, CSS or script) | `python -m unittest discover -s tests` and `node --test tests/*.test.cjs` |
| `ba_cli.py` (the CLI, `--list`, the watch server, the game-link client) | `python -m unittest tests.test_cli_target tests.test_watch_server tests.test_watch_game tests.test_locale_detect tests.test_map_assets tests.test_wiki_assets tests.test_game_names tests.test_building_facts`; run `python ba_dashboard.py <save> -o <out>` once by hand |
| `ba_alerts.py` (the findings) | the `ba_dashboard.py` (extraction) row's suites, plus `python -m unittest tests.test_doc_registries` and `node --test tests/alert_kinds.test.cjs tests/site_panel.test.cjs` |
| `ba_msg.py` (the message layer) | `python -m unittest discover -s tests -p "test_i18n*.py"` and `node --test tests/i18n_*.test.cjs` |
| `class ModRules` in `ba_dashboard.py` (what the planners ask the mod adapters) | `python -m unittest tests.test_mods tests.test_open_store tests.test_payback tests.test_marketing_plan tests.test_street_food tests.test_mod_staffing tests.test_open_factory` |
| `keptRecord()`, `KEEP`, or a reader's field table (`OS_RECORD`, `OF_RECORD`, `SF_RECORD`, `FINDER_KEPT`) | `node --test tests/remembered.test.cjs`, then the reader's own suites: `tests/open_store*.test.cjs`, `tests/open_factory.test.cjs`, `tests/street_food*.test.cjs` or `tests/finder*.test.cjs` |
| Any `.py`, `.js`, `.mjs` or `.cjs` file, `ruff.toml` or `eslint.config.mjs`, or any other tracked source file (`tools/comment_check.mjs` lists the kinds) | `npm run lint` (`node tools/verify.mjs lint`: Ruff, ESLint, `tools/comment_check.mjs`, then `tools/md_ban.mjs`). Fix a finding in the code. When the linter is wrong about a file, override the rule for that file in the config, never with an inline disable comment, and open an issue that says why |
| `template/open-store-model.js` (Open a store arithmetic) | `npm run verify`; its direct arithmetic tests are `tests/open_store_model.test.cjs`, and its board integration uses `tests/open_store.test.cjs`, `tests/open_store_checklist.test.cjs`, `tests/open_store_opened.test.cjs` and `tests/finder_plan.test.cjs`. Compare `python check_profit_model.py <save-root>` before and after locally when owner saves are available; never commit its private outputs |
| `template/open-factory-model.js` (Plan a factory arithmetic) | `npm run verify`; direct arithmetic: `tests/open_factory_model.test.cjs`, browser flow and persistence: `tests/open_factory.test.cjs` |
| `tools/verify.mjs`, its sharding helpers, npm verification scripts or the CI stage wiring | `npm test -- tests/verify.test.cjs`, then `npm run verify` |
| `tools/optimize_web.mjs` (the hosted page's optimized board JS and CSS) | `npm test -- tests/optimize_web.test.cjs tests/verify.test.cjs`, then `npm run test:optimized` |
| `web/app.js`, `web/worker.js`, `web/update.js` | `node --test tests/*.test.cjs` |
| `build_web.py` `BANNER` or `BEFORE_SCRIPT` (landing screen, news strip) | `python build_web.py --assemble` first, since the Node tests and `tests.test_privacy_promises` read the built page; then `node --test tests/news.test.cjs tests/release.test.cjs tests/update.test.cjs` and `python -m unittest tests.test_privacy_promises tests.test_footer` |
| `web/changelog.json` | `python build_web.py --assemble`, then `python -m unittest tests.test_release_latest`: the file is a build stamp input |
| A new finding kind, view, payload key, finder filter, footer link or news item | the matching checklist in the Registries section of `docs/architecture.md`, and the tests it names. `python -m unittest tests.test_doc_registries` holds the doc's payload table and private build tokens, and the finding groups, to the code; `node --test tests/alert_kinds.test.cjs tests/navigation.test.cjs` checks each `FINDING_KINDS` record and holds the view tables to each other |
| `web/map.js`, `web/map.css` | `node --test tests/map.test.cjs tests/finder.test.cjs tests/finder_saved.test.cjs tests/finder_layout.test.cjs tests/finder_plan.test.cjs tests/global_names.test.cjs` and `python -m unittest discover -s tests -p test_map_assets.py`. The finder lives in `web/map.js`; `tests/finder.test.cjs` also covers `drawFindLocation` in `template/board.js`, and `tests/finder_layout.test.cjs` covers `finderPreset`, through a Growth › Demand cell opening the finder |
| The wiki pipeline (`tools/build_wiki_data.py`, `tools/wiki_data.py`, `tools/wiki_paths.py`, `tools/wiki_pages.py`), `tools/wiki_sample.json`, `tools/wiki_topics.json`, `web/wiki.js`, `web/wiki.css` | `python -m unittest discover -s tests -p "test_wiki*.py"` (the hand-written articles are `tests/test_wiki_build.py`) and `node --test tests/wiki*.test.cjs tests/global_names.test.cjs`, then `python build_web.py` with the installed game, which rebuilds `web/wiki-data.json` (an edit to `tools/wiki_topics.json` alone needs only `--assemble`) |
| `server/`, `migrations/`, `tools/feature_moderate.mjs` | `npm run test:community` and `npm run check:worker` |
| The translation page: `template/translate.html`, `web/translate.js`, `web/translate.css`, `tools/translation_catalogue.py`, `tools/translation_moderate.mjs` | `python build_web.py --assemble`, then `python -m unittest tests.test_translation_catalogue tests.test_catalogue_scan`, `node --test tests/translation_ui.test.cjs` and `npm run test:community` |
| `web/community.js`, `web/community.css` | those two npm commands, after `python build_web.py --assemble` — community.js is cache-busted by the build stamp, and community.css is inlined into the page |
| `make_buildings.py`, `make_floor_plans.py` or what they write | `python -m unittest tests.test_floor_plans tests.test_premises`, then `python build_web.py` with the installed game: `ba_buildings.json` feeds `web/wiki-data.json` |
| `marketing_score()`, `MARKETING_REACH` or the neighbourhood factors (the promotion formula) | `python -m unittest tests.test_marketing_plan`; then `python tools/check_marketing.py`, which holds the formula against the promotion each save stores (owner only: it reads every save on the machine; never commit its output) |
| `_open_store()` and its helpers, `ba_store_rules.json`, or the board's `os*` functions (Open a store) | `python -m unittest tests.test_open_store` and `node --test tests/open_store.test.cjs tests/open_store_checklist.test.cjs tests/open_store_opened.test.cjs tests/finder_plan.test.cjs`; after a change to the profit model, `python check_profit_model.py` and compare its numbers with `docs/dashboard-reference.md`, "Open a store" |
| `make_item_prices.py`, `ba_item_prices.json`, or the payback figures (`_payback()`, the Payback column, `spPayback()`) | `python -m unittest tests.test_payback` and `node --test tests/payback.test.cjs` |
| Added or changed UI text (`tt()`, `data-tt*`, `msg()`), `web/i18n.js`, `tools/i18n.py`, `i18n/` | `python -m unittest discover -s tests -p "test_i18n*.py"` and `node --test tests/i18n_*.test.cjs tests/global_names.test.cjs`, plus the rows for the files the text is in; after removing or renaming a key, run `python tools/i18n.py prune`. A branch from before `i18n/base.json` runs `python tools/i18n.py fold` while its merge of main is still open, before committing it: fold reads the branch's old `i18n/<lang>.base.json` and `.ai.json` from git and folds their marks into `base.json` |
| `tools/Invoke-ZaiClaude.ps1` | `python -m unittest tests.test_agent_cli` |
| `tools/game_update/` | no tests: run the script you changed against the installed game (`docs/game-update.md`) |
| `tools/game_link_mock.py`, `docs/game-link-api.md` | `python -m unittest tests.test_game_link_mock tests.test_watch_game` and `node --test tests/game_link.test.cjs`; a contract change bumps `schemaVersion` in the doc, the mock, the mod and both clients in one commit |
| `mod/BigCopilotLink/` | nothing runs here: Peter builds it in the SDK's Unity project on the Mac (its README) and checks `curl http://127.0.0.1:8322/health` |

`python build_web.py --check` verifies that `web/` matches the sources without needing the
installed game. `python build_web.py --assemble` writes everything `--check` compares, also
without the game. It keeps `web/py/gametext.json`, `web/names/` and the game's part of
`web/wiki-data.json` as committed, so a change to what shapes those — the wiki generator
(`tools/build_wiki_data.py`, `tools/wiki_data.py`, `tools/wiki_paths.py`,
`tools/wiki_sample.json`), `ships()` in `build_web.py`, or the name-table code in
`ba_dashboard.py` — still needs the full `python build_web.py` with the game.

Changelog: only a new feature or a new user-facing capability gets an entry in
`web/changelog.json`; the rule and the format are in `docs/contributing.md`, "Changelog".

Saves are private company data. Tests use synthetic fixtures only — never add a real save,
and never attach one to an issue.

## Environment

- `build_web.py` needs the installed game (`--assemble` and `--check` do not). `ba_save.find_game_locale()` detects it in the
  usual Windows, macOS and Linux Steam locations; `BA_LOCALE` names its `en.json` when it
  lives elsewhere, and has to be the copy inside the install, at
  `<game>/.../StreamingAssets/locale/en.json`, because the wiki reads `helpstructure.json`
  beside it. The build refuses the text bundled at `web/py/gametext.json`.
- A worktree without `node_modules` either points `NODE_PATH` at the canonical checkout's
  `node_modules`, or runs `npm ci` and then `npx playwright install chromium`.
- `PLAYWRIGHT_CHANNEL=msedge` (or `chrome`) uses an installed browser instead.
- Browser suites share `tests/_page.cjs` (#340): `suiteBrowser()`/`launch()`, `abortExternal()`,
  `collectErrors()`, `renderBoard()` (memoised) and `boardHtml()` (honours `BOARD_TARGET`),
  `serveWeb()`, `openPage()`, `loadPayload()` and `MIME`. A new browser suite uses it; an old
  one moves onto it when you touch it, keeping its viewport, storage and motion; its host
  may change where the harness serves it more simply.
- The Python tests need `node` on PATH: `tests/test_plan_orders.py` runs the board script.
- On a machine with `python3` but no `python` on PATH, set `PYTHON=python3` for `node --test`
  runs as well: `tests/_i18n.cjs` and the suites that spawn Python read it.
- `npm run lint` needs Ruff, which `npm ci` does not install: `pip install ruff==0.16.10`, the
  version CI pins (`RUFF_VERSION` in `tools/verify.mjs`). The stage runs `ruff` from PATH or
  `python -m ruff`, and stops with that install command when it finds neither. ESLint comes
  with `npm ci`.

## Traps

- CSS classes are global across every page of the board, so give a new class a feature
  prefix or scope it under its page's root class. `.site` and `.chip` have collided before.
- `web/map.js` and `web/wiki.js` are spliced into the board script (`template/board.js`, with
  `template/board-staff.js` and `template/board-write.js` spliced back in at their lines) and
  run in its global scope, reusing its helpers (`attr`, `icon`, `wireTips`, `ICON`, `shortName`,
  `ssEsc`, `spEsc`, `hrNum`). A new top-level name must be unique across all five files, and
  `web/i18n.js`, which runs in the same
  global scope from the head (its names start `tt`/`TT_`). `tests/global_names.test.cjs`
  fails on a column-0 name declared twice across them, `template/board.html`'s inline
  scripts and the site's scripts.
  `template/open-store-model.js` is embedded ahead of the board and exposes only the
  `OpenStoreModel` namespace; `template/open-factory-model.js` follows it and exposes
  `OpenFactoryModel`, reusing its vendor grouping. Keep their arithmetic independent of
  board globals, persistence and the DOM.
- `section{content-visibility:auto}` clips absolutely positioned children, so a popover
  rendered inside a section is cut off. Hang it off `<body>` with `position:fixed` and
  place it against its anchor, the way `#tip` and `#alertPop` do; `bodyPopover()` in
  `template/board.js` gives a new one the shared outside-press, Escape, resize, scroll
  and focus-return handling. The
  `section.measured{content-visibility:visible}` escape hatch is for the Playwright tests,
  which add `measured` to measure a section that is off screen; it is not the fix.
- Tests run `web/app.js` and the board script whole rather than slicing them. `loadShell()` in
  `tests/_shell.cjs` runs `web/app.js` in a VM: a test calls its helpers on
  `window.BigCopilotShell`, and reaches the file's other names through `BigCopilotShell.scope`,
  where it reads and sets a `let`, calls a function or puts a stand-in in its place, and reads a
  `const`; `run()` runs a test's code among them. A test that needs another name adds it to that
  list in `web/app.js`. `loadBoard()` in `tests/_board.cjs` runs the board script, and its `edit`
  hook fills a placeholder the way `render()` does (`/*__WIKI_SCRIPT__*/` with `web/wiki.js`); a
  browser test hands its page a board function's own text (`String(board.bodyPopover)`). Some
  tests still read source files as text: the scans over every script
  (`tests/global_names.test.cjs`, `tests/number_locale.test.cjs`, `tests/feature_badges.test.cjs`),
  `tests/test_doc_registries.py` over `ba_dashboard.py` and `ba_alerts.py`, and slices between
  anchors through `between()`/`at()` in `tests/_slice.cjs` or a bare `indexOf`
  (`template/board.html`'s markup, `web/worker.js`, `web/wiki.js`). When you change a
  declaration in a source file, update the tests that read it:
  `rg -l "board\.js|board-staff\.js|board-write\.js|_board\.cjs" tests` lists them (put the file's name in the
  pattern: `board\.html`, `app\.js`, `map\.js`, `worker\.js`, `ba_dashboard\.py`, `ba_alerts\.py`);
  a name a test reaches through `BigCopilotShell.scope` is renamed there too.
  `check_profit_model.py` imports `template/open-store-model.js` directly. A reworded
  `_slice.cjs` anchor fails loudly; a bare `indexOf` can slice the wrong span.
- Text on the page goes through a key, one per sentence (`docs/architecture.md`, "UI
  text"). A `Msg` that is concatenated or `.replace()`d becomes a plain `str` and stays
  English; board code that parses Python's English reads `enOf(row, field)`, not the field.
- Set iteration order follows Python's per-process hash seed, so when a set decides the
  order of anything that reaches the payload, iterate it through `_in_order()`, which sorts
  `None` last because real saves hold items with no name. When a set decides a winner
  (`most_common()`, first-wins), break the tie explicitly, as `_chains()` does.
- In the browser a section's keys (`staffing`, `premises`, `products`, `hiring`; `SECTIONS`)
  are missing from the board until a page asks for them. Read one through `odNeed()` (on
  screen) or `odReady()`, and draw `odWaitHtml()` while it is missing: `D.hiring || {}`
  reads a section not yet computed as an empty one, and a write or a progress check must
  never be judged on that. A new key is core only when the warnings need it
  (`docs/architecture.md`, "Sections").
- A `defaultdict[key]` read inserts the key. If another loop is iterating that dict at the
  time, Python raises "dictionary changed size during iteration" (PR #210). Once other
  functions read a built defaultdict by key, freeze it with `_frozen()` and read it with
  `.get()`.
- The Pyodide worker's virtual filesystem holds only the files `web/worker.js` fetches from
  the page's content-addressed `web/assets/` manifest (`web/py/` in unstamped development)
  and the few it writes at runtime (`docs/architecture.md`, "Pyodide"), so
  `ba_dashboard`, `ba_msg` and `ba_alerts` must not open any other file at import time.
  `ba_cli.py` is never fetched, so nothing the worker imports may import it. `ba_alerts` and
  `ba_dashboard` import each other's names at their ends, so a new module-level use of the
  other module's names in either breaks the import. The fetched files are the
  ones `PY_CODE` and `PY_DATA` in `build_web.py` name; the worker names each one itself,
  `tests/test_web_fresh.py` fails when the two disagree, and `tests/worker_startup.test.cjs`
  reads its list from the same tuples. Read a file lazily, inside a function, as
  `load_buildings()`, `load_demand_curves()` and `load_template()` (through `render()`) do.
  `template/board.html`, `template/board.js`, `template/board-write.js` and the
  calculation models are not among the fetched files: the worker never renders.

## Where to read more

- Changing how Python data reaches the page, or adding a payload key, a page or a template
  placeholder → `docs/architecture.md`
- Adding a finding kind, view, payload key, finder filter, footer link or news item → the
  Registries section of `docs/architecture.md`
- Supporting a new game build → `docs/game-update.md`
- Releasing, deploying, adding a feature badge, writing a changelog entry or exporting map
  assets → `docs/contributing.md`
- Working out what a number on the board means → `docs/dashboard-reference.md`
- Touching the wiki build → `docs/wiki-data-pipeline.md`
- Touching presence, voting or the feature list → `docs/community-features.md`
- Adding or translating text on the page, or converting an area to `tt()`/`msg()` →
  `docs/architecture.md`, "UI text"

Finished scopes and plans are in `docs/archive/`, for history only.

<!-- Planned, not yet written: docs/domain-notes.md (Big Ambitions game rules the board
     relies on), docs/agent-workflow.md (the coordinator's worktree and review loop).
     Link them here when they land. -->

## No code comments

Write no comments or docstrings in code: fix the problem, or open an issue, instead of
leaving an explanation or an excuse in the source. `tools/comment_check.mjs` fails on any
comment except tooling directives and the excuses `tools/comment_excuses.tsv` already lists.

## Working alongside other agents

Preserve pre-existing changes in any working directory you are given; they may be another
worker's.

Each task gets its own git worktree, branched from `origin/main`, plus explicit
non-overlapping file ownership. The worktree is removed after the merge; the main folder
stays on `main`. Edit only the files your task names.

Do not set execution timeouts or time limits for CLI commands or subagents. Let them
finish; non-terminating polling or output-yield intervals are fine.

Implementation workers run Opus 5.5 (`claude-opus-5-5`) through the normal Claude Code
login, as a subagent or as `claude -p --model claude-opus-5-5`. GLM through
`tools/Invoke-ZaiClaude.ps1` (default `glm-5.3-flash`, key fetched from 1Password at runtime)
is still available when a task asks for it. Both are covered in `docs/agent-cli.md`. Never
print or persist an API key, and never silently substitute a model. Delegate only when the
user asks.

Add no new markdown file unless Peter explicitly asks for one (a plan or a review); put status
in the PR description or the issue instead.

Commit, push and deploy only when your task authorizes it.
