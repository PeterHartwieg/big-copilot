# Project agent instructions

Big Copilot is a dashboard for Big Ambitions save files. It has two front doors over one
codebase: a local Python CLI that writes `dashboard.html`, and the static site at
bigcopilot.com, which runs the same Python in the browser through Pyodide. A small
Cloudflare Worker API adds the community features. Big Copilot Link (`mod/BigCopilotLink/`)
serves the running game's save to both.

## Where to look

Find code by searching for its declaration, never by line number: the files are long and
the numbers drift.

- Python: `ba_dashboard.py` (extraction: `def build_core(`, `SECTIONS`, `def render(`),
  `ba_alerts.py` (the findings), `ba_msg.py` (`msg()`, `tok()`), `ba_cli.py` (CLI, watch
  server, game-link client), `ba_save.py` (save parser), `ba_facts.py`, `ba_mods.py` and the
  companion readers (`ba_companion.py`, `ba_hart.py`, `ba_rlo.py`, `ba_economy.py`).
- The board: `template/board.html` (markup and CSS), `template/board.js` (the script), with
  `template/board-staff.js` and `template/board-write.js` spliced back in at their
  placeholder lines, and the calculation models `template/*-model.js`. A new part of the board
  script is a run of whole top-level declarations with its own placeholder line, a row in
  `load_template()` and in `BOARD_PARTS` in `tests/_board.cjs`.
- The site: `build_web.py` (`BANNER`, `BEFORE_SCRIPT`), `web/app.js` (shell and sources),
  `web/worker.js` (Pyodide), `web/map.js`, `web/wiki.js`, `web/i18n.js`, `server/` (Worker).
- `rg -n --sort path "^(def|class) |^(async )?function |^</?style>" ba_dashboard.py ba_alerts.py template/`
  prints a table of contents. A root `.ignore` hides generated copies from `rg`; `rg -uu`
  searches them.
- Docs: [architecture](docs/architecture.md) (seams, registries, decisions),
  [dashboard reference](docs/dashboard-reference.md) (game facts, assumptions and limits,
  including "Open a store" and "Payback"), [contributing](docs/contributing.md) (setup,
  release, agent CLI), [game update](docs/game-update.md),
  [game link API](docs/game-link-api.md) (the wire contract),
  [community features](docs/community-features.md),
  [community translations](docs/community-translations.md),
  [wiki pipeline](docs/wiki-data-pipeline.md), [HART](docs/hart-companion.md) and
  [RLO](docs/rlo-companion.md) reporting.

## Names on screen and in code

The board's words and the code's ids often differ, so grep the id, not the word.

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

Words the board does not use, in UI text, wiki text and docs alike (code ids keep their
names):

- Say "building capacity", not "door cap". The game's own label is "Customer capacity".
- No "roster", "shift" or "post". Say staffing or scheduling, talk in hours and days, and
  name the station (Cash register, Cleaning station, Security guard locker). Hiring is
  counted in people. The game's own text ("No evening shifts") and wire identifiers are
  quoted as they are.
- Never advise opening a second location or a bigger site because one is at building
  capacity. Being at capacity is normal in a good setup, not a finding.

## Sources and generated files

Change the source, then rebuild; never hand-edit a generated file.

- **Code-derived site** (everything under `web/` that `build_web.py` writes from committed
  sources): `python build_web.py --assemble`, no game needed; gitignored. CI and
  `npm run deploy` assemble it, and `npm run deploy` also optimizes the hosted board.
- **Game-derived data** (`web/py/gametext.json`, `web/names/`, the game's part of
  `web/wiki-data.json`): the full `python build_web.py` with the installed game; committed.
  `--assemble` keeps whichever merge side you took, so a conflict in them needs the full build. A
  conflict only in `topics` (from `tools/wiki_topics.json`) is resolved by taking either side
  and running `--assemble`.
- **Owner-only tables** (`ba_*.json`, floor plans, map assets): the `make_*.py` and
  `export_map.py` generators with the installed game or private geometry
  ([game update](docs/game-update.md), [map assets](docs/contributing.md#map-assets)).
- **Payload snapshots**: `python tests/test_payload_snapshot.py --update`, only after an intended
  payload change, reviewing the diff.
- **Design canvases** under `mockup/`: the `build_*.py` beside each; output gitignored.
  `mockup/find-location/make_data.py` reads Peter's private save data at hard-coded paths and does
  not run as committed. Never move personal data into the repository to make a generator run.

## Finishing a change

CI is the test gate. `.github/workflows/tests.yml` runs the Python suite, the Node suites
(Chromium), `npm run check:worker`, `python build_web.py --check` and the Lint job on every
pull request and push to main, each after `python build_web.py --assemble`. Push the
branch, open the PR and read CI's result; reproduce a failure locally only to fix it.
`npm run verify` runs the same gate locally (`tools/verify.mjs`).

While you work, run `python build_web.py --assemble`, then the suites that cover what you
changed: `rg -l <changed name or file> tests` finds them; run them with
`npm run test:python -- tests.test_name` and `npm test -- tests/name.test.cjs`. Assemble again
after each change you test: about twenty suites read the built page. The rows below add what a
search would not find.

- Any source file: `npm run lint` (Ruff, ESLint, `tools/comment_check.mjs`, `tools/md_ban.mjs`).
  Fix a finding in the code. When the linter is wrong about a file, override the rule for that
  file in the config, never with an inline disable comment, and open an issue that says why.
- Sections or the core (`SECTIONS`, `build_core()`, `section()`, `browser_section()`, the
  board's `od*`): `tests.test_sections tests.test_browser_build tests.test_payload_snapshot` and
  `tests/on_demand.test.cjs tests/worker_history.test.cjs tests/worker_startup.test.cjs`.
- A change meant to leave the payload alone: `python tools/payload_diff.py dump research/<name>`
  on main and on the branch, then `compare` (owner only: it reads every save on the machine).
- `template/open-store-model.js` or `_open_store()`: also compare `python check_profit_model.py`
  before and after (owner only; never commit its output).
- `marketing_score()`, `MARKETING_REACH` or neighbourhood factors: `tests.test_marketing_plan`,
  then `python tools/check_marketing.py` (owner only).
- Name tables, locale handling, the wiki generator or a game-derived table: the full
  `python build_web.py` with the installed game.
- `ba_cli.py`: run `python ba_dashboard.py <save> -o <out>` once by hand.
- A new finding kind, view, payload key, finder filter, footer link or news item: the
  [Registries](docs/architecture.md#registries) checklist.
- UI text: [UI text](docs/architecture.md#ui-text); after removing or renaming a key run
  `python tools/i18n.py prune`. A branch from before `i18n/base.json` runs
  `python tools/i18n.py fold` while its merge of main is open.
- `docs/game-link-api.md` or `tools/game_link_mock.py`: `tests.test_game_link_mock
  tests.test_watch_game` and `tests/game_link.test.cjs`. A contract change bumps
  `schemaVersion` in the doc, the mock, the mod and both clients in one commit.
- `mod/BigCopilotLink/`: nothing builds here. Peter builds it in the modding SDK's Unity
  project on the Mac and checks `curl http://127.0.0.1:8322/health`; native write changes also
  need the in-game checks in the mod README.

Only a new feature or user-facing capability gets a `web/changelog.json` entry
([Changelog](docs/contributing.md#changelog)).

## Environment

Setup (Python, Node, Playwright, Ruff 0.16.10, `PYTHON`, `NODE_PATH`, `PLAYWRIGHT_CHANNEL`) is in
[Setup and tests](docs/contributing.md#setup-and-tests). `python build_web.py` needs the
installed game, found in the usual Steam locations or through `BA_LOCALE` (the `en.json` inside
the install); `--assemble` and `--check` do not.

## Traps

- CSS classes are global across the board, so prefix a new class with its feature or scope it
  under its page's root class.
- The board script, its parts, `web/map.js`, `web/wiki.js` and `web/i18n.js` share one global
  scope. A new top-level name must be unique across them; `tests/global_names.test.cjs` fails
  on a duplicate.
- `section{content-visibility:auto}` clips absolutely positioned children. Hang a popover off
  `<body>` with `position:fixed` through `bodyPopover()`. `section.measured` is only for the
  Playwright tests that measure an offscreen section; it is not the fix.
- Browser suites share `tests/_page.cjs` (`suiteBrowser()`, `renderBoard()`, `serveWeb()`,
  `openPage()`, `loadPayload()`). A new browser suite uses it, and an old one moves onto it when
  you touch it, keeping its viewport, storage and motion settings.
- Remembered records (the planners' plans, the finder's filters) are read through
  `keptRecord()` and the `KEEP` rules at the top of `template/board.js`, with each reader's field
  table (`OS_RECORD`, `OF_RECORD`, `SF_RECORD`, `FINDER_KEPT`). A field with a coercion of its own
  takes a rule of its own; `ALERT_DEFAULTS_V1` is a frozen migration.
- What a planner asks a mod adapter goes through `class ModRules` in `ba_dashboard.py`
  (`Build.mod_rules`), never into the planner itself.
- Tests run `web/app.js` and the board script whole (`loadShell()` in `tests/_shell.cjs`,
  `loadBoard()` in `tests/_board.cjs`), and some read source files as text or slice between
  anchors (`tests/_slice.cjs`). When you change a declaration, update the tests that read it:
  `rg -l "board\.js|board-staff\.js|board-write\.js|_board\.cjs" tests` (put the file's name in
  the pattern). A name a test reaches through `BigCopilotShell.scope` is renamed there too.
- Set iteration follows the hash seed: iterate a set that orders anything in the payload
  through `_in_order()`, and break ties explicitly where a set picks a winner.
- A section's keys (`staffing`, `premises`, `products`, `hiring`) are missing until a page asks.
  Read one with `odNeed()` or `odReady()` and draw `odWaitHtml()`; `D.hiring || {}` reads a
  section not computed yet as empty, and a write or progress check must never judge on that.
- A `defaultdict[key]` read inserts the key; freeze a shared one with `_frozen()` and read it
  with `.get()`.
- The Pyodide worker fetches only the files `PY_CODE` and `PY_DATA` in `build_web.py` name, so
  `ba_dashboard`, `ba_msg` and `ba_alerts` open no other file at import time, nothing the worker
  imports may import `ba_cli`, and a new module-level use of the other module's names in
  `ba_alerts` or `ba_dashboard` breaks their mutual import.
- Text on the page goes through a key, one per sentence. A `Msg` that is concatenated or
  `.replace()`d stays English; board code that parses Python's English reads
  `enOf(row, field)`.
- Calculation models take explicit inputs and read no board globals, persistence or DOM; a
  missing input is unknown, never zero.

## No code comments

Write no comments or docstrings in code: fix the problem, or open an issue, instead of
leaving an explanation or an excuse in the source. `tools/comment_check.mjs` fails on any
comment except tooling directives and the excuses `tools/comment_excuses.tsv` already lists.

## Data, security and the game

- Saves are private company data. Tests use synthetic fixtures only. Never commit a real
  save, a local report or exported history, and never attach one to a GitHub issue.
- Never ship a direct third-party request from the page or a log that carries secrets.
- Never print or persist an API key or token, in prompts, files, output or logs.
- A Link write needs the player's approval, an explicit review and Apply, and rechecks the
  session, ownership and current state; the contract lives in `docs/game-link-api.md`.

## Working alongside other agents

Preserve pre-existing changes in any working directory you are given; they may be another
worker's.

Each task gets its own git worktree, branched from `origin/main`, plus explicit
non-overlapping file ownership. The worktree is removed after the merge; the main folder
stays on `main`. Edit only the files your task names.

Do not set execution timeouts or time limits for CLI commands or subagents. Let them
finish; non-terminating polling or output-yield intervals are fine.

Implementation workers run Opus 5.5 (`claude-opus-5-5`) through the normal Claude Code
login. GLM through `tools/Invoke-ZaiClaude.ps1` (default `glm-5.3-flash`, key fetched from
1Password at runtime) is available when a task asks for it
([Agent CLI](docs/contributing.md#agent-cli)). Use the exact model and file ownership the
coordinator assigns, and never silently substitute a model. Delegate or launch additional
agents only when the user or your task explicitly authorizes it.

Add no new markdown file unless Peter explicitly asks for one (a plan or a review); put status
in the PR description or the issue instead.

Commit, push and deploy only when your task authorizes it. Deploy with `npm run deploy`,
following the [Deployment baseline](docs/contributing.md#deployment-baseline).
