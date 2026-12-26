# Big Copilot

Big Ambitions save dashboard with two front doors over one Python extraction: a local CLI writing `dashboard.html` and the hosted Pyodide site at bigcopilot.com, plus a Cloudflare Worker (`server/`) for community features and the in-game mod (`mod/BigCopilotLink/`).

## Commands

- Assemble generated `web/` files (no game needed; required before running tests): `python build_web.py --assemble`
- Full game-data build (updates committed `web/py/gametext.json`, `web/names/`, `web/wiki-data.json`; needs installed game or `BA_LOCALE`): `python build_web.py`
- Lint (Ruff, ESLint, `tools/comment_check.mjs`, `tools/md_ban.mjs`): `npm run lint`
- Targeted tests: `npm run test:python -- tests.test_name` and `npm test -- tests/name.test.cjs`
- Full local CI gate: `npm run verify` (`npm run check:worker` and `python build_web.py --check` run inside it)
- Update payload snapshots after an intended payload change: `python tests/test_payload_snapshot.py --update`
- Prune unused i18n keys after removing or renaming UI text: `python tools/i18n.py prune`
- Deploy (only when authorized; never run bare `wrangler deploy`): `npm run deploy` ([Deployment baseline](docs/contributing.md#deployment-baseline))

## Hard rules & CI guards

- **No code comments or docstrings**: `tools/comment_check.mjs` rejects comments except tooling directives and existing entries in `tools/comment_excuses.tsv`. Override false-positive lint rules in config, never inline.
- **No new markdown files**: `tools/md_ban.mjs` and the `md-ban` workflow fail PRs that add `.md` files without Peter's `docs-approved` label. Put status and plans in the PR description or issue.
- **No hand-editing generated files**: edit sources and run `python build_web.py --assemble` (or full `python build_web.py` for game-derived tables; `topics` conflicts in `web/wiki-data.json` resolve via `--assemble`).
- **UI/wiki/docs vocabulary** (enforced by `tests/test_ui_vocabulary.py`): say "building capacity" (not "door cap"), avoid "roster"/"shift"/"post" (say staffing/scheduling, hours/days, station names; quote literal game text as-is), and do not advise relocating because a site is at building capacity.
- **Private data & security**: tests use synthetic fixtures only—never commit real saves, exported history, local reports, or personal data, never ship third-party requests from the page, and never print or store API keys or tokens.
- **Link writes & schema**: Link writes require player approval, explicit review + Apply, and session/ownership/state rechecks ([docs/game-link-api.md](docs/game-link-api.md)). Contract changes bump `schemaVersion` across doc, mock, mod, and both clients in one commit; `mod/BigCopilotLink/` builds externally in Unity ([mod README](mod/BigCopilotLink/README.md)).
- **Changelog**: add a `web/changelog.json` entry only for new user-facing features ([Changelog](docs/contributing.md#changelog)).

## Codebase traps

- **Global CSS & JS scope**: CSS classes are board-wide (prefix or scope under page root). `template/board*.js`, `web/map.js`, `web/wiki.js`, and `web/i18n.js` share one global scope (`tests/global_names.test.cjs` fails on duplicate top-level names).
- **Popovers inside sections**: `section{content-visibility:auto}` clips absolute children; attach popovers to `<body>` with `position:fixed` via `bodyPopover()` (do not use `section.measured`).
- **On-demand sections**: `staffing`, `premises`, `products`, `hiring` are absent until requested—read via `odNeed()`/`odReady()` and show `odWaitHtml()`, never treat `D.hiring || {}` as empty for writes or progress checks.
- **Pyodide worker constraints**: the worker fetches only `PY_CODE`/`PY_DATA` in `build_web.py`; `ba_dashboard`, `ba_msg`, and `ba_alerts` must not open files at import time or import `ba_cli`, and avoid new module-level mutual imports between `ba_alerts` and `ba_dashboard`.
- **Determinism & shared dicts**: iterate sets affecting payload order through `_in_order()` with explicit tie-breaks; freeze shared `defaultdict`s with `_frozen()` and read via `.get()`.
- **Planners, models & stored records**: planners access mod adapters only through `ModRules` (`Build.mod_rules`); `template/*-model.js` take explicit inputs with no globals/storage/DOM and treat missing inputs as unknown (not zero); stored plans/filters use `keptRecord()`/`KEEP` in `template/board.js` (`ALERT_DEFAULTS_V1` is frozen).
- **i18n & source-slicing tests**: every UI sentence uses one i18n key (`tt()` / `data-tt` / `msg()`); do not concatenate `Msg`, and read Python English via `enOf(row, field)`. Renaming declarations in `template/board*.js` or `web/app.js` can break anchor-slicing tests (`tests/_slice.cjs`, `tests/_board.cjs`, `BigCopilotShell.scope`).

## Deeper docs (read on demand)

- [docs/architecture.md](docs/architecture.md) — sections, supply stages, i18n, template placeholders, routes, progress states, screen-to-code names, Pyodide, and the **Registries** checklist (required for new finding kinds, views, payload keys, filters, footer links, or news items)
- [docs/dashboard-reference.md](docs/dashboard-reference.md) — game rules, assumptions, Open a store, Payback
- [docs/contributing.md](docs/contributing.md) — environment setup (`PYTHON`, `NODE_PATH`, `PLAYWRIGHT_CHANNEL`), test harness (`tests/_page.cjs`), changelog/badges, deployment, map/floor-plan assets, and Agent CLI
- [docs/game-update.md](docs/game-update.md) — updating tables and checks for a new game build
- [docs/game-link-api.md](docs/game-link-api.md) — Big Copilot Link wire contract and write flow
- [docs/community-features.md](docs/community-features.md) & [docs/community-translations.md](docs/community-translations.md) — Worker API, bug reports, Discord, translations
- [docs/wiki-data-pipeline.md](docs/wiki-data-pipeline.md), [docs/hart-companion.md](docs/hart-companion.md), [docs/rlo-companion.md](docs/rlo-companion.md) — wiki pipeline and companion mod reporting
