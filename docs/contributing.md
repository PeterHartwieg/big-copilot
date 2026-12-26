# Contributing

Running the board is in the [README](../README.md). Commands, CI guards and core traps
are in [AGENTS.md](../AGENTS.md). Paths below are relative to the repository
root.

## Reporting a save that will not build

The save format is reverse-engineered, so a game update can break it. Use **Report a
bug** on bigcopilot.com: it can attach the save privately (see
[Bug reports](community-features.md#bug-reports)). A public GitHub issue carries only the
sentence the tool printed (it names the field, the save's game build and the build the board
was checked on), whether you used the browser or the CLI, and the game build. Never attach a
save to a public issue: it holds your whole company.

Before sending an extraction change, run `python check_saves.py [folder]` over your own
saves. It parses and extracts every save it finds and prints a table with spot checks,
which catches a parse that succeeds while producing plausible wrong figures.
`market_history.json` (local runs only) holds rolling demand snapshots and the cash and
net-worth ledger per character; back it up rather than deleting it, since the trend history
does not rebuild.

## Setup and tests

Install Python 3 and Node.js 24, run `npm ci`, then `npx playwright install chromium` (on
Linux add `--with-deps` when browser libraries are missing). `npm run verify` runs the CI
gate locally (`tools/verify.mjs`): assembly, lint, Python, Node, the optimized hosted page,
the Worker dry run and the freshness check. It needs no game, real saves or production
credentials, and works in a dirty checkout. Each failure stops later stages.

Python comes from `PYTHON`, then `python3`, `python` or the Windows `py` launcher. An
invalid `PYTHON` fails without falling back. Give it an executable path without
arguments; paths with spaces work. The resolved interpreter is passed to every child,
including the Node suites; the Python tests in turn need `node` on PATH. A worktree can set `NODE_PATH` to the canonical checkout's
`node_modules` instead of running `npm ci`; that also supplies Wrangler and esbuild.
`PLAYWRIGHT_CHANNEL=msedge` or `chrome` uses an installed browser, and `BOARD_TARGET=web`
checks the generated browser page.

Focused commands assemble first:

- `npm test -- tests/map.test.cjs` selects Node suites (filenames or quoted `*` patterns,
  not raw `node --test` flags). `npm test -- --shard=1/6` reproduces one CI lane; lanes are
  split by `tests/shard-weights.json`, which `node tools/shard_weights.mjs <run id>`
  refreshes from a green CI run after adding or growing a slow suite.
- `npm run test:python -- tests.test_premises` selects a Python module; arguments after `--`
  go to unittest. `npm run test:python -- --shard=1/2` runs one lane.
- `npm run test:optimized` assembles, optimizes the hosted page, checks its emitted assets
  with `node tools/optimize_web.mjs --check`, runs `tests/release.test.cjs` against it and
  restores the readable assembly on success. After a failure run `npm run verify:assemble`
  before inspecting `web/`.
- `npm run test:community` runs the community API and browser suites against local D1
  through Miniflare; `npm run check:worker` checks the Worker bundle without publishing.
- `npm run verify:assemble` only assembles; `npm run verify:check` checks the existing
  assembly.
- `python3 tools/profile_store_planner.py --iterations 30`, and again with
  `--root <baseline checkout>` in a separate process, profiles `extract()` and
  `_open_store_section()` on the synthetic `tests.es3_fixture.link_company()` save.
  Profiled cumulative times include profiler overhead and are not wall times.
- Browser suites share `tests/_page.cjs` (`suiteBrowser()`, `renderBoard()`, `serveWeb()`,
  `openPage()`, `loadPayload()`). New suites use it, and touched older suites migrate onto
  it while keeping their viewport, storage and motion settings.
- Owner-only regression checks (read local saves; never commit output):
  `python tools/payload_diff.py dump research/<name>` / `compare` (verify payload
  invariance), `python check_profit_model.py` (when changing `template/open-store-model.js`
  or `_open_store()`), and `python tools/check_marketing.py` (after `marketing_score()`,
  `MARKETING_REACH`, or neighbourhood factor changes).
- Design canvases under `mockup/` regenerate via the `build_*.py` beside each (output
  gitignored). `mockup/find-location/make_data.py` reads private save paths and does not
  run as committed.

CI also requires assembly to leave no committed changes or untracked files; local
verification does not. Keep layout changes in the shared template: let section controls wrap,
let text cells grow and wrap while keeping amounts intact, put long per-machine detail behind a
disclosure, and never reintroduce a fixed board width or size a metric column by an unbroken
note. Layout tests sample phones, breakpoint boundaries and desktop
widths with pseudo, Russian and Korean text. Keep regression cases for unreadable or
overflowing content, but avoid exact pixel sizes and exhaustive width and language
combinations.

A branch from before the board script left `template/board.html` (1 Oct 2026) merges main
with the retired splitter: `git show ecabe57c:tools/split_board_script.py`, then its
`--resolve`.

## Linting

`npm run lint` runs Ruff over the Python with the pyflakes rules only (`ruff.toml`), then
ESLint over the JavaScript (`eslint.config.mjs`), then `tools/comment_check.mjs` and
`tools/md_ban.mjs`. `npm run verify` runs the same stage, and CI runs it in the Lint job.
ESLint comes with `npm ci`. Ruff does not: install the version CI pins with
`pip install ruff==0.16.10`. The stage runs `ruff` from PATH or `python -m ruff`, and stops
with that install command when it finds neither. The board's scripts share one global
scope, so the ESLint config reads their top-level declarations the way
`tests/global_names.test.cjs` does. Fix a finding in the code. When the linter is wrong
about a file, override the rule for that file in the config, rather than with an inline
disable comment, and open an issue that says why.

`tools/comment_check.mjs` fails on any code comment except tooling directives and the
excuses `tools/comment_excuses.tsv` already lists. `tools/md_ban.mjs` fails when the branch
adds a markdown file that `origin/main` does not have. The `md-ban` workflow runs the same
check on every pull request; a new markdown file passes only when Peter adds the
`docs-approved` label.

## Adding text to the page

Every word Big Copilot writes itself goes through a key, so it can be translated: the call
forms, keys, placeholders and the one-key-per-sentence rule are in
[UI text](architecture.md#ui-text). The translations workflow is in
[Community translations](community-translations.md). Until a language's translation of a
new key arrives, the page shows the English.

## Changelog

Add an entry to `web/changelog.json` only for a new feature or a new user-facing
capability. Refactors, tooling, tests, documentation, build changes and internal fixes get
no entry. An entry carries its PR number, merge date (`YYYY-MM-DD`), a short title and a
plain-language summary of what changed for the player. A PR that ships more than one
feature may carry one entry for each, with the same PR number and date.
`python build_web.py --assemble` puts the entries, newest first, in the footer changelog of
the landing screen and the board.

## New feature badges

A new user-facing feature gets a `New` badge on its navigation link or entry button until
the player first opens it, or until 45 days after it shipped. Use the shared
`featureDiscovery` helper in `template/board.html`, and keep a stable feature ID across
releases so routine updates do not reannounce a visited feature.

Register every ID in `NEW_SINCE` with the date of its `web/changelog.json` entry. The 45 days
(`NEW_DAYS`) count to the newest changelog date the page ships with, not the visitor's
clock. `tests/feature_badges.test.cjs` fails on an ID without a date and on a date no badge
uses, so delete the row when you remove a badge. Tests pin the day with
`featureDiscovery.asOf(date)`.

For a top-level page, add `newFeature: "your-feature-id"` to its `PAGES` entry. For another
entry button, add `<span class="feature-new" data-new-feature="your-feature-id" hidden>New</span>`
and call `featureDiscovery.visit('your-feature-id')` after opening the feature; call
`featureDiscovery.refresh()` after inserting badges dynamically. Reuse the same ID on every
entry point. A Wiki topic's badge lists its slug in `WIKI_NEW` in `web/wiki.js` and dates
`wiki-topic-<slug>` in `NEW_SINCE`. Visits are stored per browser under
`ba_dash_feature_seen:<id>`.

## Deployment baseline

Deploy only when the task authorizes it, with `npm run deploy` (`tools/deploy.mjs`) from an
up-to-date main checkout or a branch that contains `origin/main`. It refuses a working tree
with any modified, staged or untracked file, fetches `origin` and stops unless
`git merge-base --is-ancestor origin/main HEAD` passes, runs
`python build_web.py --assemble` and stops if that changed a committed file, runs
`python build_web.py --check`, optimizes the page through `tools/optimize_web.mjs`
(minified inline scripts and CSS, the board script and stylesheet externalized as
`web/assets/board-<sha256>.js` and `.css` with SRI), checks the result with `checkOptimized`
and runs `wrangler deploy --config wrangler.jsonc`. Whether wrangler succeeds, fails or is
stopped with Ctrl-C, it assembles again, so `web/` is readable and `--check` clean
afterwards. `npm run deploy -- --dry-run` does everything but the upload. Never run a bare
`npx wrangler deploy`: the code-derived files under `web/` are not committed, so it would
publish whatever an earlier assemble left there.

Before deploying, check the live release for changes that have not reached main, and keep
them. Run `node --test tests/release.test.cjs` after `python build_web.py --assemble`, then
again with `RELEASE_URL=https://bigcopilot.com/` after the deploy. It checks map and guide
loading, displayed prices and feature badges; a live run fails and names both counts when
this checkout has changelog entries the live site lacks. Then check the feature being
released, and the map's layer chips, rented homes and interactive ball, on the live domain.
The map code is embedded in `index.html`, so checking `map.js` alone is not enough.

`web/version.json` carries the page's content fingerprint and the latest changelog entry.
Open tabs check it once a minute while visible and offer Reload; deploy the whole `web/`
directory together so the two agree.

## Supporters list

`/supporters` (`web/supporters.html`) lists donors in order of everything each has given,
with no amounts. Its data, `web/supporters.json`, holds only that order and the names donors
agreed to show; everyone else is `null`, shown as Anonymous. The privacy notice (section 8)
promises exactly this, so never put an amount or an email in it.

The amounts live in a private ledger outside the repository,
`~/Documents/Big Copilot/donations.csv`, one row per PayPal payment
(`date,email,paypal_name,amount_eur,thanked,listed_as`). When a donation arrives (Gmail:
`from:paypal (Spende OR "Zahlung erhalten")`):

1. Add a row.
2. A new donor gets the thank-you email (`~/Documents/Big Copilot/thank-you-email.html`)
   asking whether to stay Anonymous; fill in `thanked` with the date.
3. When they answer, put the name they agreed to (first name and the initial of the last
   name, or the nickname they chose) in `listed_as` on any of their rows, or `anonymous` to
   take it back. No answer means Anonymous.
4. `python tools/supporters.py` rewrites `web/supporters.json` and lists anyone not yet
   thanked. Commit only that file and deploy; it gets no changelog entry.

## Map assets

`python export_map.py --geometry PATH/geometry.json --recipe PATH/recipe.json` exports
`web/maps/locations.json` and `map-background.svg` against the approved
`web/maps/full-map.svg`. Use the matching canonical snapshot and recipe; never hand-trace or
edit the overlay coordinates. The approved 12 September snapshot is on Peter's PC under
`Coding_Projects/Big Ambitions/research/map-runs/20260912T195445397597Z/full-map/`; verify
its geometry and recipe hashes against the published asset before exporting. The exporter
reads the SVG's panel clip rectangles, checks aspect ratios and address coverage, records
source and background hashes, and moves district labels into screen-sized overlay text.
`locations.json` carries each panel's `worldBounds` and each building entrance's `world`
X/Z, which Street Food route planning uses too. No save or installed game is needed.

Street Food's stopping places are `ba_street_food_stops.json`: places checked by the mod's
native `StopPicker.Snap`, not points inferred from the drawing and not a vacancy map. To
regenerate on the PC test rig, load a disposable `FT` save and collect the test bridge's
read-only `route` operation `catalogue` in batches (`start: 0`, `count: 8`, then each
response's `next`, until `total`). Combine the `rows` with `total` and `complete: true` in a
local JSON file and run
`python tools/build_street_food_stops.py EXPORT.json --game-build BUILD --mod-source COMMIT`.
The export probes both vehicle kinds at every building entrance; Industry City and the
Hamptons returned no usable stops, so none are inferred there. Regenerate after city or
native placement-rule changes.

The map draws a cached 3600-pixel bitmap while dragging and zooming and the vector SVG once
movement settles. Standalone HTML embeds the map assets; the browser and watch server load
them lazily.

### Floor plans

The finder shows each building's layout, its size code plus version ("C2"). Both steps need
the installed game and UnityPy (`python -m pip install --target <scratch> UnityPy`, then put
that folder on `PYTHONPATH`):

1. `python make_buildings.py --versions` writes each building's version into
   `ba_buildings.json` as `v`, and stops if the game and the table disagree on a building's
   type or size.
2. `python make_floor_plans.py` draws one plan for each layout the retail, office,
   warehouse, cinema and theatre buildings use into `web/maps/floor-plans.json`, under
   80 KB. Only warehouse floor gaps count as vehicle bays. Plans keep the game's prefab
   orientation, not turned to the street.

Rerun both after a game update that adds a building or layout, then `python build_web.py`,
which refuses a plan set that misses a layout the table uses. A building whose layout has
no plan shows no floor plan.

### Workshop artwork

`web/mods/*.webp` are the Mods catalogue covers, kept on the site so opening the catalogue
sends no request to Steam; standalone exports embed them. Each was fetched on 21 October
2026 from the item's `preview_url` through Steam's public
`ISteamRemoteStorage/GetPublishedFileDetails/v1/` API and converted with
`cwebp -q 85 -resize 640 0 -metadata none <source> -o <file>`. The artwork belongs to each
mod's creator; Steam hosting grants no licence. Titles and descriptions in
`template/board.js` are shortened from the Workshop listings.

| File | Mod | Creator |
| --- | --- | --- |
| `street-food.webp` | [HART. Street Food](https://steamcommunity.com/sharedfiles/filedetails/?id=3822355169) | Peter Hartwieg |
| `seasons.webp` | [Alcware - Seasons](https://steamcommunity.com/sharedfiles/filedetails/?id=3803289067) | Alcsaar |
| `retail-expansion.webp` | [Alcware - Retail Expansion](https://steamcommunity.com/sharedfiles/filedetails/?id=3801675050) | Alcsaar |
| `economy-expansion.webp` | [Economy Expansion](https://steamcommunity.com/sharedfiles/filedetails/?id=3811945186) | Andre1408 |
| `big-copilot-link.webp` | [Big Copilot Link](https://steamcommunity.com/sharedfiles/filedetails/?id=3806322395) | Peter Hartwieg |
| `campaign-objectives.webp` | [Campaign Objectives](https://steamcommunity.com/sharedfiles/filedetails/?id=3807225297) | Peter Hartwieg |
| `free-camera.webp` | [HART Free Camera](https://steamcommunity.com/sharedfiles/filedetails/?id=3806807684) | Peter Hartwieg |
| `self-driving.webp` | [HART. Self Driving](https://steamcommunity.com/sharedfiles/filedetails/?id=3819853552) | Peter Hartwieg |
| `rdstr.webp` | [HART. RDSTR](https://steamcommunity.com/sharedfiles/filedetails/?id=3821783833) | Peter Hartwieg |

## Agent CLI

Claude Code reads `CLAUDE.md`, which imports `AGENTS.md`; Codex reads `AGENTS.md`. Claude
subagents load the project `CLAUDE.md` but not the parent's auto memory.

Opus 5.5 workers run through the normal Claude login, as a subagent or with
`claude -p <prompt> --model claude-opus-5-5 --permission-mode acceptEdits --no-chrome --output-format stream-json --verbose`.
Name the full model ID. Add `--add-dir` for authorized directories outside the project and
set `--tools` or `--allowedTools` for the task. If a model is unavailable, report it instead
of substituting. In a stream-json log, `system/init` gives the session and requested model,
`assistant.message.model` the model that answered, and `result` success, errors and
permission denials. A launched process is not proof of success. Resume with the same session
UUID and a new log path.

GLM runs only on request, through `tools/Invoke-ZaiClaude.ps1` (default `glm-5.3-flash`):

```powershell
powershell -NoProfile -File tools/Invoke-ZaiClaude.ps1 -PromptFile <task.md> -LogPath <new-log.jsonl>
```

Other parameters: `-WorkingDirectory`, `-Model`, `-AddDirectory`, `-Resume` (session UUID),
`-OutputFormat text|json|stream-json`, `-NoTools` for a connection check, `-Prompt` instead
of `-PromptFile`, `-InstructionsFile`, `-NoInstructions` and `-SecretReference`. The log path
must be new, and logs can hold project data, so keep them private. The installed copy at
`$env:USERPROFILE/.config/agent-cli/Invoke-ZaiClaude.ps1` is refreshed by hand with
`Copy-Item -LiteralPath tools/Invoke-ZaiClaude.ps1 -Destination "$env:USERPROFILE/.config/agent-cli/Invoke-ZaiClaude.ps1"`.

- The key comes from `op read`, with the reference from `-SecretReference`, then
  `ZAI_API_KEY_REF`, then `secretReference` in `$env:USERPROFILE/.config/agent-cli/zai.json`
  (configured as `op://Dev-Automation/ZAI_API_KEY/credential`). Never print the key or put
  it in settings, prompts, arguments, logs or files, and never switch to another credential
  mechanism when access fails.
- The endpoint is `https://api.z.ai/api/anthropic`. Provider variables change only for the
  launcher's process. Every Claude model alias is pinned to the requested GLM model, with no
  fallback provider. Saved settings sources, external MCP connectors and agent-spawning
  tools are excluded, so the project `CLAUDE.md` does not load: the launcher passes the
  working directory's `AGENTS.md` (or `-InstructionsFile`) by path with
  `--append-system-prompt-file` and prints `Instructions: <path> (<n> lines)`. A missing
  `AGENTS.md` is allowed; a missing `-InstructionsFile` stops the run. Report a tool denial
  to the coordinator instead of working around it.
- It runs under Windows PowerShell 5.1 and PowerShell 7. Before 7.3, native calls drop empty
  arguments and strip embedded quotes, so the launcher passes `--setting-sources=` and
  `--tools=` and reproduces 5.1's quoting rule for every other value. A value whose every
  space follows an odd number of double quotes (a prompt of exactly `"hello world"`) cannot
  be encoded on those hosts, and the launcher stops with an error instead of passing it.
  PowerShell 7.3 and later pass arguments verbatim; that path has not been run.
- `python -m unittest tests.test_agent_cli` runs the launcher's tests with fake `op` and
  `claude` commands, under each installed shell, with no network or secrets.
