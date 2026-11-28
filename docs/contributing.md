# Contributing

For setup, see the [README](../README.md). File paths below are relative to the repository root.

## Files

The map of where each part of the code lives, and which tests a change to it needs, is
`AGENTS.md`: "Where changes go", "Sources and generated files" and "Finishing a change".
Beside it:

| File | What it does |
| --- | --- |
| `check_saves.py` | Parses and extracts every save under the save root and prints a table, plus spot-checks of known numbers. Run `python check_saves.py [folder]`. |
| `wrangler.jsonc` | Cloudflare assets and community Worker config. `npm run deploy` assembles `web/` and publishes it with the server ([Deployment baseline](#deployment-baseline)). |
| `market_history.json` | Rolling demand snapshots and the cash/net-worth ledger, per character, from local runs. Safe to delete; it rebuilds, but the accumulated trend history is lost, so back it up rather than deleting it. |
| `LICENSE` | MIT. |

## Contributing, and reporting a save that will not build

The save format is reverse-engineered from the game's own files, so a game update can
break it. If a save is refused or the board fails to build, open a GitHub issue with:

- The one sentence the tool printed. It names the field, the game build the save came
  from and the build the board was checked on, which is most of the diagnosis.
- Whether you were in the browser or running from source.
- The game build number, if the message did not carry it.

Please do not attach a save file to a public issue unless you are happy for it to be
public. A save holds your whole company.

Before sending a change, run `python check_saves.py` over your own save folder. It parses
and extracts every save it finds and prints a table, which catches a parse that succeeds
while producing plausible wrong figures.

The code-derived site under `web/` (`index.html`, `version.json`, the `web/py/` copies,
`web/i18n/`, the static wiki pages, `sitemap.xml`, `robots.txt`) is not committed.
`python build_web.py --assemble` writes it from the committed sources without the installed
game; run it before the tests, since many of them read the built page. `python build_web.py
--check` confirms that `web/` matches the sources, and `tests/test_web_fresh.py` runs the same
check. The game-derived files (`web/py/gametext.json`, `web/wiki-data.json`, `web/names/`)
are committed; a change that reaches them, such as to the wiki generator or to how
`ba_dashboard.py` builds the name tables, needs the full `python build_web.py` with the game,
and the rebuilt files are committed with it.

Install Python 3 and Node.js 24, then run `npm ci` and
`npx playwright install chromium` (on Linux, use `--with-deps` if system browser
libraries are missing). Run `npm run verify` for the complete CI gate: assembly,
Python unittest discovery, all Node suites with concurrency 2, the optimized
release smoke test, the Worker dry-run, and the assembled-file check. The runner
restores readable assembly before the final freshness check. It needs no game, real saves or production credentials,
and works in a dirty development checkout. Each failure stops later stages.

Except for the standalone Worker check, Python is selected from `PYTHON`, then
`python3`, `python` or the Windows `py`
launcher. An explicit invalid `PYTHON` fails without falling back. Set `PYTHON` to
an executable path, without command arguments; paths with spaces are supported.
The resolved interpreter is passed to every child, including the Node suites.

Focused commands also assemble first:

- `npm test` runs all Node suites; `npm test -- tests/map.test.cjs` selects a suite
  (multiple filenames and quoted `*` filename patterns are accepted). Focused
  `npm test` accepts filenames/patterns, not raw Node test flags.
  `npm test -- --shard=1/6` reproduces one CI lane. The lanes split the complete
  suite list by the seconds in `tests/shard-weights.json` (`assignShards()` in
  `tools/verify.mjs`: longest first, onto the lane that would finish soonest as
  `node --test` really runs it, name order on two workers), so every file runs
  once, and a new suite with no weight yet counts as the median. Sharding cannot
  be combined with focused filenames; `npm test` and `npm run verify` still run
  the full list.
- `npm run test:python` runs Python discovery;
  `npm run test:python -- tests.test_premises` selects a module. Arguments after
  `--` are passed to unittest, including discovery options.
  `npm run test:python -- --shard=1/2` runs one CI lane: the discovered modules,
  split the same way (`tools/python_shard.py`).
- `node tools/shard_weights.mjs <run id>` refreshes `tests/shard-weights.json`
  from a green CI run: every lane prints a `shard-weight` line per suite. Refresh
  after adding or growing a slow suite and review the predicted lane sums.
- `npm run test:optimized` assembles, optimizes the hosted page, checks its actual
  emitted assets with `node tools/optimize_web.mjs --check`, runs the release smoke
  journey against that artifact, then restores readable assembly
  on success. If optimization or a hosted test fails, later stages stop; run
  `npm run verify:assemble` to restore readable output before inspecting it.
- `npm run test:community` runs the community API and browser suites.
- `npm run check:worker` checks the Worker bundle without publishing it.
- `npm run verify:assemble` assembles only; `npm run verify:check` checks the
  existing assembly without rebuilding it.

CI uses GitHub-hosted Ubuntu runners: six Node lanes (concurrency 2 each), two
Python lanes and a freshness job that checks assembly on its own runner. Node lane
6 also runs the short optimized release smoke and Worker dry-run. At most nine
runners are active per workflow, leaving room for two runs within 20 slots.
The small aggregate jobs start after their dependencies release their runners.
The stable `Node suites` and `Python suite` checks require every lane of their
kind to succeed, and the freshness check never depends on the tests.
A failed lane does not cancel its siblings. The translation layout sweep is split into
board/shell, planner breakpoints, and planner languages so no one file serializes
all of that coverage. Browser installation needs only Chromium's
headless shell. The ordinary Node suite already tests optimized-page CSP/Pyodide
loading and the optimizer's script boundaries; those run once. The separate
optimized stage checks the deployed artifact with `release.test.cjs`, rather than
repeating every functional journey.

Layout coverage samples phones, actual breakpoint boundaries and desktop widths,
with expanded pseudo text plus Russian and Korean wrapping. Catalogue and
placeholder validation still cover every shipped language. Preserve regression
cases for unreadable/overflowing content, but avoid exact pixel sizes, decorative
inventory counts and exhaustive width/language combinations. Related assertions
can share one scenario's page; independent tests retain isolated browser state.

CI additionally requires assembly to leave no committed changes
or untracked files. Local verification does not require
a clean working tree. Worktrees can reuse installed dependencies by setting
`NODE_PATH` to the canonical checkout’s `node_modules` instead of running `npm ci`
again; this also supplies Wrangler for the dry-run and esbuild for the optimizer.

The UI regressions run in a real browser. Set `PLAYWRIGHT_CHANNEL=msedge` or
`chrome` to use an installed browser instead of downloaded Chromium.
Set `BOARD_TARGET=web` to check the generated browser page after rebuilding it.
The layout fixtures are synthetic; no game or save is needed. They cover desktop
table sizing, crowded planner controls, keyboard access to downtime, and scrolling
inside tables on narrow screens.

Community checks use real local D1 via Miniflare and browser fixtures with synthetic
identities. Run `npm run test:community`, and
`npm run check:worker` to validate the deployment bundle without publishing it.
See [Community features](community-features.md) for database/secret setup and the
first production release steps. No live API credentials are needed for tests.

Keep layout changes in the shared template, `template/board.html` and `template/board.js`: let section
controls wrap, let text cells grow and wrap while keeping amounts intact, and put
lengthy per-machine detail behind a disclosure. Do not reintroduce a fixed board
width or use an unbroken note to size a metric column. Issue #7's screenshots show
why both the shared layout and the displayed content need regression coverage.

## Linting

`npm run lint` runs Ruff over the Python with the pyflakes rules only (`ruff.toml`), then
ESLint over the JavaScript (`eslint.config.mjs`, `eslint:recommended` with unused names
counted and parameters and caught errors left alone). `npm run verify` runs the same
stage after assembly and before the suites, and CI runs it in the Lint job. ESLint comes
with `npm ci`. Ruff does not: install the version CI pins with `pip install ruff==0.16.10`.
The stage runs `ruff` from PATH or `python -m ruff`, and stops with that install command
when it finds neither. The board's scripts share one global scope, so the ESLint config
reads their top-level declarations the way `tests/global_names.test.cjs` does and gives
each script the names the others declare. That test still catches a name declared in two
files. Fix a finding in the code. When the linter is wrong about a file, override the rule
for that file in the config, rather than with an inline disable comment, and open an issue
that says why.

The stage ends with `tools/md_ban.mjs`, which fails when the branch adds a markdown file
that `origin/main` does not have. The `md-ban` workflow runs the same check on every pull
request; a new markdown file passes only when Peter adds the `docs-approved` label.

## Adding text to the page

Every word Big Copilot writes itself goes through a key, so it can be translated: the
call forms, keys, placeholders and the one-key-per-sentence rule are in
[UI text](architecture.md#ui-text). After adding or changing such text, run
`python build_web.py --assemble`, then `python -m unittest discover -s tests -p "test_i18n*.py"`
and `node --test tests/i18n_*.test.cjs`. The German for a new key comes later, from a translation pass;
until then the page shows the English.

## Changelog

Add an entry to `web/changelog.json` only for a new feature or a new
user-facing capability. A change that adds neither gets no entry and is not
announced to players: refactors, tooling, tests, documentation, build changes
and internal fixes all stay out of the changelog. An entry carries its PR
number, merge date (`YYYY-MM-DD`), a short title and a plain-language summary
of what changed for the player. `python build_web.py --assemble` (and so the next
deploy) includes the entry in the footer changelog on both the landing screen and the
dashboard.
Entries appear newest first and link to their PR; reading them does not require
GitHub access.
A PR that ships more than one feature may carry one entry for each, with the same PR
number and date.

## Deployment baseline

`python build_web.py --assemble` also writes `web/version.json` with the same content
fingerprint embedded in the page and the latest changelog entry. Deploy the whole
`web/` directory together, which `npm run deploy` does. Rebuilding identical inputs keeps the same version;
shell, Python, map and changelog changes update it.

Open browser tabs check this small, uncached file once a minute while visible,
and on return to the tab or reconnection. A different version shows a compact
top banner with Reload and Dismiss. The latest changelog title expands to its
summary only when it is new or changed relative to the loaded page. Dismissal
lasts for that version in that tab (with an in-memory fallback if storage is
blocked); a later version can notify again. Reload is always manual and uses
the existing save restoration flow. Single-file imports may need selecting
again. Existing tabs from before this feature need one manual reload first.

Deploy with `npm run deploy` from an up-to-date main checkout (`tools/deploy.mjs`); it
also accepts a branch that contains origin/main. It refuses a working tree with any
modified, staged or untracked file, runs `git fetch origin`
and stops unless `git merge-base --is-ancestor origin/main HEAD` passes, runs
`python build_web.py --assemble` and stops if that changed a committed file, runs
`python build_web.py --check`, minifies the generated page's inline JavaScript and CSS
through `tools/optimize_web.mjs`, externalizes its largest classic board script and
stylesheet as `web/assets/board-<sha256>.js` and `.css` with SRI, checks the emitted
HTML and content assets with `checkOptimized`, and then runs
`wrangler deploy --config wrangler.jsonc`.
Whether wrangler succeeds or fails, it then runs `python build_web.py --assemble` again,
so a deploy leaves the readable page in `web/` and `--check` clean, also after Ctrl-C stops wrangler.
The transform uses the existing esbuild dependency, preserves shared global names
and escapes inline script terminators; blocks with HTML comment openers keep their
original escaping. Its source and esbuild’s lock entry in `package-lock.json` are
build stamp inputs. Python assembly stays independent of Node: `--assemble` restores the
readable output, which is what `--check` compares. Run `node tools/optimize_web.mjs`
after assembly to preview the deployment artifact locally; assemble again before
running tests or `--check`. `npm run test:optimized` manages this sequence and
runs the emitted-asset check and the same optimized release smoke test as CI.
`tests/csp.test.cjs` serves the optimized page with real Pyodide,
map, guide and game-link loading, and `tests/optimize_web.test.cjs` guards script
boundaries and shared globals.
Arguments after `--` go to wrangler: `npm run deploy -- --dry-run` does everything but the
upload. Never deploy with a bare `npx wrangler deploy`: the code-derived files under `web/`
are not committed, so without the assemble step it publishes whatever an earlier
assemble left there, or nothing. Check the previous release for changes that have
not reached main yet, and preserve them too. A passing suite on an older feature
branch does not establish that newer live features are preserved.

Verify the generated page on the live domain after deployment, including the
map's layer chips, rented homes and interactive ball, plus the feature being
released. The map code is embedded in `index.html`, so checking the standalone
`map.js` file alone is insufficient.

Run `node --test tests/release.test.cjs` before deploying, after `python build_web.py --assemble`; set `RELEASE_URL` to
`https://bigcopilot.com/` and run it again afterwards. It checks the generated
page's map and guide loading, displayed prices, and persistent feature badges together.
When this checkout has changelog entries the live site lacks, a `RELEASE_URL` run fails
within about 30 seconds and names both counts.

## Supporters list

`/supporters` (`web/supporters.html`) lists donors in order of everything each has
given, with no amounts. Its data, `web/supporters.json`, holds only that order and the
names donors agreed to show; everyone else is `null`, shown as Anonymous. The privacy
notice (section 8) promises exactly this, so never put an amount or an email in it.

The amounts live in a private ledger outside the repository,
`~/Documents/Big Copilot/donations.csv`, one row per PayPal payment
(`date,email,paypal_name,amount_eur,thanked,listed_as`). When a donation arrives
(Gmail: `from:paypal (Spende OR "Zahlung erhalten")`):

1. Add a row.
2. A new donor gets the thank-you email (`~/Documents/Big Copilot/thank-you-email.html`)
   asking whether to stay Anonymous; fill in `thanked` with the date.
3. When they answer, put the name they agreed to (first name and the initial of the
   last name, or the nickname they chose) in `listed_as` on any of their rows, or
   `anonymous` to take it back. No answer means Anonymous.
4. `python tools/supporters.py` rewrites `web/supporters.json` and lists anyone not yet
   thanked. Commit only that file and deploy; it gets no changelog entry.

## New feature badges

New user-facing features get a small `New` badge on their navigation link or
entry button until the player first opens them, or until 45 days after the
feature shipped, whichever comes first. Reuse the shared `featureDiscovery`
helper in `template/board.html`; keep a stable feature ID across releases so
routine updates do not reannounce an already visited feature.

Register every feature ID in `NEW_SINCE` in that helper, with the date of its
`web/changelog.json` entry. The 45 days (`NEW_DAYS`) are counted to the newest
changelog date the page ships with, not to the visitor's clock, so a badge
retires with the first build after its window and a first-time visitor sees
only the recent ones. An ID without a date keeps its badge;
`tests/feature_badges.test.cjs` fails until it has one, and also fails on a date
no badge uses any more, so delete the row when you remove a badge. Tests that
need a badge on screen pin the day with `featureDiscovery.asOf(date)`.

For a top-level page, add `newFeature: "your-feature-id"` to its `PAGES` entry;
navigation renders the badge and records the visit automatically, including
direct links and restored pages. For other entry buttons, add
`<span class="feature-new" data-new-feature="your-feature-id" hidden>New</span>`
and call `featureDiscovery.visit('your-feature-id')` after opening the feature.
Call `featureDiscovery.refresh()` after inserting badges dynamically. Reuse the
same ID on all entry points so their badges disappear together.

Visits are stored per browser under `ba_dash_feature_seen:<id>`, independently
of the loaded save. If storage is unavailable, dismissal lasts for the current
page session. Map and Changelog are the first examples; new changelog entries
do not reset the Changelog feature badge. A Wiki topic's badge is the same
helper: list its slug in `WIKI_NEW` in `web/wiki.js` and date
`wiki-topic-<slug>` in `NEW_SINCE`. Assemble with `python build_web.py --assemble` to see them.

## Map assets

`python export_map.py --geometry PATH/geometry.json --recipe PATH/recipe.json`
exports `web/maps/locations.json` and `map-background.svg` against the approved
`web/maps/full-map.svg`. Use the corresponding canonical snapshot and recipe;
never hand-trace or independently edit the overlay coordinates. `locations.json`
also carries each panel's `worldBounds` and each building's entrance `world` X/Z;
Street Food route planning uses these same transforms. The approved 12 September
snapshot can be recovered from Peter's PC under
`Coding_Projects/Big Ambitions/research/map-runs/20260912T195445397597Z/full-map/`;
verify its geometry and recipe hashes against the published asset before exporting. The exporter reads
the SVG's actual panel clip rectangles, checks matching aspect ratios and address
coverage, and records source/background hashes. It moves poster district labels
into screen-sized overlay text so they cannot obscure buildings when zoomed in.
The original PNG/SVG remain unchanged. All snapshot paths are explicit inputs;
no player save or installed-game access is required for this export.

Street Food's selectable stopping places are `ba_street_food_stops.json`.
They are a catalogue of places checked by the mod's native `StopPicker.Snap`,
not arbitrary points inferred from the drawing and not a live vacancy map.
To regenerate on the isolated PC test rig, load a disposable `FT` save and
collect the test bridge's read-only `route` operation `catalogue` in batches
(`start: 0`, `count: 8`, then each response's `next`, until `total`). Combine
the `rows` with `total` and `complete: true` in a local JSON file, then run
`python tools/build_street_food_stops.py EXPORT.json --game-build BUILD --mod-source COMMIT`.
The export contains public city positions only. It probes both vehicle kinds
at every building entrance; it is not an exhaustive grid of every legal place.
The current checked catalogue covers Manhattan; Industry City and the Hamptons
returned no usable stops in this test-rig export, so they are not inferred from
the map. Imported in-game routes in those regions still retain their stops.
Regenerate after city or native placement-rule changes. Trucks use the game's
wheel parking test and hatch direction; carts use the mod's pavement checks.
Both are filtered against permanent obstacles using their actual prefab hulls.
Planning offers these exact positions, while Game Link still reviews the route
against the live game. Existing saved stops stay at their recorded coordinates.

Run `python build_web.py --assemble` after map UI or asset changes. Browser and local watch
views load the same runtime assets lazily; standalone HTML embeds them so opening
it through `file://` works. A standalone file is therefore larger than the browser
shell. The watch server allowlists the three runtime asset routes.
The decoded background and a 3600-pixel bitmap are shared by both viewers.
Dragging and zooming use the bitmap with animation-frame updates; after movement
settles, the original SVG returns for sharp detail. Filters only update overlays.

### Floor plans

The finder shows each building's layout: its size code plus its version ("C2"),
which is how the game picks the interior. Both steps are owner-side and need the
installed game and UnityPy
(`py -m pip install --target <scratch folder outside the repo> UnityPy`, then put
that folder on `PYTHONPATH`):

1. `python make_buildings.py --versions` writes each building's version into
   `ba_buildings.json` as `v`, from the game's buildings bundle. It stops if the
   game and the table disagree on a building's type or size.
2. `python make_floor_plans.py` draws one plan for each layout the retail, office,
   warehouse, cinema and theatre buildings use (27 at build 3682; an office C1,
   C2 or D2 is the same shell as a shop's) into `web/maps/floor-plans.json`, under
   80 KB. Cinema and theatre plans include their stepped floors. Only warehouse
   floor gaps count as vehicle bays. The generator finds the bundles beside the
   installed locale on Windows, macOS and Linux.

Rerun both after a game update that adds a building or a layout, then
`python build_web.py`, which refuses a plan set that misses a layout the table
uses. The plans are shown as the game stores them, not turned to the street.

Map regressions: `node --test tests/map.test.cjs` and
`python -m unittest discover -s tests -p test_map_assets.py`. Use the browser channel
setting above if Playwright's bundled Chromium is absent. The separate private
map-pipeline tests need the map development environment and its geometry libraries.
