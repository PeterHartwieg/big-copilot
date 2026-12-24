# Supporting a new game build

What to check, change and rebuild when Big Ambitions ships a new build, so the board can say
it was checked against it. The scripts are in `tools/game_update/`; run every command from
the repository root. None of them writes to the repository, and none has a test: run a
script against the installed game to check it. Write their output files to a scratch folder
outside the repository.

## The short version

1. What changed: find the build number, read the patch notes, and hash the game's text files
   to see whether the help text changed.
2. Static checks: save fields, presets, building capacity, the game tables, layout versions
   and floor plans.
3. Rebuild against the new install and read what changed.
4. Check a real save (owner, needs the game): load and save a game once in the new build,
   run `check_saves.py` on that save, and read the rent fit and the office customer rate.
5. Bump `VERIFIED_BUILD` and the README line.
6. Fix any pinned test and run the tests.

A bump that changes nothing else is a compatibility bump and gets no changelog entry.

## 1. What changed

**The build number.** The game's build number (such as 3682) is not Steam's build id. It
shows in two places:

- The Steam news feed, whose titles name the build ("Big Ambitions Build 3682 - Hotfix"):
  `https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid=1331550&count=6&maxlength=0`.
  The patch notes are each item's `contents`. steamdb.info refuses scripted requests and the
  Steam announcements page fetches empty, so use the API.
- `Player.log` once the game has started after the update, on Windows at
  `%USERPROFILE%\AppData\LocalLow\Hovgaard Games\Big Ambitions\Player.log`:
  `Loaded Big Ambitions (Build 3682)`. The install has no readable version string.

Steam's build id is `"buildid"` in `steamapps/appmanifest_1331550.acf`, recorded at the last
wiki build as `provenance.steam.buildId` in `web/wiki-data.json`. A new one says the install
changed, not which game build it is. The save's `buildNumberAtLastSave` is the game build the
save was written by.

The game has to be detected for everything below. `python -c "import ba_save;
print(ba_save.find_game_locale())"` prints the `en.json` it found. If it prints `None`, set
`BA_LOCALE` to the install's `StreamingAssets/locale/en.json`.

**Did the help text change?** Steam rewrites nearly every file on an update, so file dates
say nothing. Compare the hashes of `en.json` and `helpstructure.json` with those the
committed `web/wiki-data.json` recorded:

```
python -c "import hashlib, json, os, ba_save; loc = ba_save.find_game_locale(); sa = os.path.dirname(os.path.dirname(loc)); prov = json.load(open('web/wiki-data.json', encoding='utf-8'))['provenance']['sources']; [print(name, hashlib.sha256(open(path, 'rb').read()).hexdigest() == prov[key]['sha256']) for name, key, path in (('en.json', 'locale', loc), ('helpstructure.json', 'helpStructure', os.path.join(sa, 'helpstructure.json')))]"
```

`False` means that file changed.

## 2. Static checks

These need only the installed game and saves from the previous build. `presets.py`,
`caps.py`, `bundles.py` and `recipes.py` find the game through `BA_LOCALE`, then
`ba_save.find_game_locale()`.

### Save fields

The save is the game's own objects serialized by field name, so a renamed field breaks the
reader:

```
python tools/game_update/savekeys.py <scratch>/keys.json [--root DIR] [--min-build N] [--saves N]
powershell -File tools/game_update/dllfields.ps1 -KeysPath <scratch>/keys.json -OutPath <scratch>/fields.txt [-ManagedDir DIR]
```

`savekeys.py` lists every `$type` and field name in the newest save of up to four character
folders at `VERIFIED_BUILD` or later; the save root defaults to `SAVE_ROOT`. `keys.json` holds
names only, but what the script prints names the character folders and save files, so never
paste that output into an issue. `dllfields.ps1` (Windows PowerShell 5.1) checks the fields
against `Managed/*.dll` by reflection, from the folder beside `BA_LOCALE`'s `en.json`; without
`BA_LOCALE` it tries only the default Steam library, so pass `-ManagedDir` otherwise. In
`fields.txt`:

- `NOFIELD` is a field the save holds that the type no longer has. Find the new name and
  check whether `ba_save.py` or `ba_dashboard.py` reads the old one.
- `NOTYPE` and `NOASM` are a type or an assembly that moved.
- `NEWFIELD?` is a field no save holds yet. The reader parses unknown fields, so it needs no
  change unless the board should read it.

No `NOFIELD`, `NOTYPE` or `NOASM` line means the save shape the board reads is intact.

### Difficulty presets

```
python tools/game_update/presets.py [--data-dir DIR]
```

It prints the Easy, Normal and Hard `DifficultySetting` rows from
`Big Ambitions_Data/sharedassets1.assets` (the three with slots 1 to 3; the byte pattern also
matches unrelated data). `HOUSE_RULES` in `ba_dashboard.py` holds Normal's values and
`PRESETS` in `tests/test_house_rules.py` all three. At builds 3675, 3680 and 3682:

| | Money | Tax | Market | Salary | Interest | Rivals | Base customers | Wholesale urgent | Importer urgent | Export | Selling |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Easy (1) | 15000 | 2% | 0.7 | 0.5 | 0.7 | 0.7 | 0.75 | 0.1 | 0.5 | 0.8 | 0.8 |
| Normal (2) | 10000 | 5% | 0.7 | 0.7 | 0.7 | 1.0 | 0.55 | 0.2 | 0.75 | 0.65 | 0.75 |
| Hard (3) | 4200 | 30% | 1.3 | 1.0 | 1.3 | 1.2 | 0.5 | 0.3 | 1.0 | 0.5 | 0.5 |

If a value changed, update `HOUSE_RULES` and `PRESETS` together. The board always reads the
settings off the save and uses these only to say what is harder or easier than Normal. The
save's `difficulty` is the `Difficulty` enum in `HGExtensions.dll` (0 Custom, 1 Easy,
2 Normal, 3 Hard), mirrored by `DIFFICULTY_SLOTS`; a new slot shows as "Unknown" until it is
added. A new custom-game slider shows as a new `main_menu_custom_*` key in `en.json` with a
`_tooltip` beside it; `HOUSE_RULES` paraphrases those tooltips, so read a changed tooltip
against its row.

### Building capacity

`_door_caps()` parses each building size's customer capacity from the help page
`help_building_types_content`, starting from `FALLBACK_CAPS` and overwriting what the page
yields, so a page that no longer parses still returns the old table.

```
python tools/game_update/caps.py
```

It reads the installed game's text only, never the bundled copy, and exits 0 only when every
category parsed and the table equals `FALLBACK_CAPS`. At build 3682 it prints
`rows: {'retail': 6, 'office': 6, 'cinema': 3, 'theater': 3}`,
`other headings: ['warehouse / factory', 'residential']` and `same as FALLBACK_CAPS: True`.
A non-zero exit says why:

- Game not found: set `BA_LOCALE`.
- Page missing: the key was renamed. Update every use (`git grep help_building_types_content`
  and `RETAIL_SIZES_PAGE` in `tools/build_wiki_data.py`), then run `python build_web.py`.
- No size rows for a category: the wording changed. If its heading shows under
  `other headings` with a new name, ask the owner: the `CAP_CATEGORIES` and `FALLBACK_CAPS`
  keys are also the building table's `t`, and `VENUE_TYPES` values must equal `t` too
  (`_premises_demand()`), so renaming drops that type's capacity everywhere. If the heading
  is no longer a bold line of letters, spaces and slashes, widen `_CAP_SECTION_RE` so it
  still captures the key; if it captures the key and the count is zero, fix `_CAP_SIZE_RE`.
- The table differs: fewer rows than the page lists means `_CAP_SIZE_RE` lost rows;
  otherwise update `FALLBACK_CAPS` and `CAPS_HELP` in `tests/test_premises.py`.

### The game tables

Five tables in `ba_dashboard.py` come from the Addressables bundles under
`Big Ambitions_Data/StreamingAssets/aa/StandaloneWindows64/`:

| Table | Bundle | Fields | What it decides |
| --- | --- | --- | --- |
| `DEMANDS_NOT_MADE` | `defaultlocalgroup_assets_businesstypes_*` | `businessTypeName`, `customerDemandSets[].type` | the amenity and uniform demands a retail type's customers never make |
| `STATION_SKILLS` | `defaultlocalgroup_assets_items_*` | `itemName`, `suitableSkills`, in order | which uniform a worker at each station owes |
| `JOB_DEMANDS` | `defaultlocalgroup_assets_jobdemands_*` | `demandName`, `priority`, `itemNames`, and the hour, day and minimum fields | the rules behind the unmet staff demand warnings |
| `MARKETING_STRENGTH` | `defaultlocalgroup_assets_neighborhoods_*` | `neighbourhood`, `marketingStrength` | how much of a site's marketing counts toward promotion |
| `MARKETING_REACH` | `defaultlocalgroup_assets_buildingtypes_*` | `buildingType`, `marketingReachMultiplier`, tag `ba:buildingtypetag_hasmarketingpromotion` | which building types campaigns promote, and how far |

`JOB_DEMANDS` rules (`Fulfilled()` in `Entities.Employee.JobDemands.Requirements`), the six
campaign types in `MARKETING_TYPES` (`MarketingTypeSettings..cctor`) and the formula
`marketing_score()` repeats (`BuildingRegistration.GetMarketingEfficiency`,
`BusinessHelper.UpdatePromotion`) are in `BigAmbitions.dll`. `tests/test_marketing_plan.py`
and `python tools/check_marketing.py` hold the formula against the promotion each save stores,
so run them after saving a game on the new build. `MARKETING_AGENCIES`
(`MarketingAgencySettings` in `defaultlocalgroup_assets_buildings_*`) and `open_at()`
(`BusinessHelper.IsBusinessOpen`) were read by hand at build 3682.

`bundles.py` re-reads the five bundles and prints one line per difference. It needs UnityPy,
installed outside the repository:

```
python -m pip install --target <scratch> UnityPy
export PYTHONPATH=<scratch>
python tools/game_update/bundles.py
```

(In PowerShell, `$env:PYTHONPATH = '<scratch>'`.) It also reports every business type the board
does not know: one in none of `RETAIL_TYPES`, `OFFICE_TYPES`, `COST_CENTRE_TYPES` or the
script's own `OTHER_TYPES` (the 19 city businesses the board does not model at build 3682).
Classify a new one by what the player can do with it:

- a walk-in shop: `RETAIL_TYPES`, with its `DEMANDS_NOT_MADE` row. A ticket issued at a kiosk
  or booth goes in `ISSUED_ITEMS`. A building class of its own, as the cinema and theater
  have, also needs a `VENUE_TYPES` entry and a `CAP_CATEGORIES` category with its
  `FALLBACK_CAPS` row;
- an office: `OFFICE_TYPES`;
- a factory: the literal set in the `COST_CENTRE_TYPES` definition;
- a warehouse, distribution centre or headquarters-like site: `OVERHEAD_TYPES` only;
- a city business the player cannot run: `OTHER_TYPES` in `bundles.py`.

`0 difference(s)` means all five tables match and every business type is classified. `note:`
lines (demands beyond the six the board models) are expected. Only `JOB_DEMANDS` names,
priorities and item lists are compared; when a demand changes, read `betweenHours`,
`shiftPeriod`, `daysWorkingPerWeek`, `freeDays`, `minimumCleanlinessPercentage`,
`minimumPlayerHappiness` and `healthInsurancePlan` by eye. Update a changed table with its
[pinned test](#pinned-tests).

Recipe identities, with the same UnityPy setup:

```
python tools/game_update/recipes.py
```

It requires exactly one `*/defaultlocalgroup_assets_factories/recipes_*.bundle` under
`StreamingAssets/aa/` (Windows and macOS layouts), resolves each asset's script to
`BigAmbitions.Factories.Recipes.Recipe` and compares `id` → `output.item` with `RECIPE_ITEMS`.
`machineVisuals` is never a source of identity. It prints the bundle path and SHA-256 (keep the
fingerprint with the result; it does not establish the build) and exits non-zero on any
difference, missing or ambiguous bundle, unreadable asset, unexpected script, malformed
identity or duplicate id. It does not update the table: review the pairs, update
`RECIPE_ITEMS`, and run `npm run test:python -- tests.test_recipe_identity`. Workstations,
rates and ingredients still come from the help text, and a machine-selection problem needs the
in-game check in [Which recipe a machine runs](dashboard-reference.md#which-recipe-a-machine-runs).

The generated tables, each with UnityPy on `PYTHONPATH` (owner only); a diff is the change, so
commit it and rebuild:

- `python make_demand_curves.py`, then `git diff --stat ba_demand_curves.json`.
- `python make_item_prices.py`, then `git diff --stat ba_item_prices.json` and
  `python -m unittest tests.test_payback`. It also reads the `BusinessLayouts` furniture and
  building-type valuation tags behind takeover estimates; recheck
  `CompetitionHelper.CalculateAiOwnedValuation` and `BusinessLayoutSet.GetValuation` too
  (`tests/test_takeover_price.py`).
- `python make_store_rules.py` after the wiki data is rebuilt (furniture vendors come from
  `web/wiki-data.json`), then `git diff --stat ba_store_rules.json`.
- `python make_buildings.py --versions`, then `python make_floor_plans.py`, then
  `git diff --stat ba_buildings.json web/maps/floor-plans.json`. `build_web.py` refuses a
  floor-plan set missing a layout `ba_buildings.json` uses.

### Hand-read tables no script checks

A patch can change these without anything failing:

- `ASSIGN_SKILLS` with `_SHOP_SKILLS`: which skills a business accepts on assignment, so the
  Staff page never proposes a hire the mod refuses (`no_skill`). Re-read
  `employeePrimarySkills` in `defaultlocalgroup_assets_businesstypes_*` and
  `requiredBuildingSkills` and the `allowtheft` tag in `defaultlocalgroup_assets_buildingtypes_*`
  for every type, by eye. `tests/test_staff_hire.py` pins three sites' results and that each
  type is one the board knows, not the game's values.
- `SHIFT_CAP` against `ScheduleHelper.ShiftLengthCap` and
  `ScheduleAutoFiller.MaxEmployeeHoursPerDay`, `FULL_TIME` against the fulltime demand in
  `JOB_DEMANDS`, and `WEEKEND_WEEKDAYS` against the game's day numbering and its freeweekends
  demand. [Scheduling rules](dashboard-reference.md#scheduling-rules) lists each with its
  source. `SLACK_SHARE`, `MIN_SPLIT` and `COVER_STATIONS` are the board's own choices.
- The planners' constants:

  | Constant | Read from |
  | --- | --- |
  | `BOAT_PRICES` | `BoatTypes..cctor`, each `BoatData.type`'s price (counted as wealth) |
  | `LOAN_MINIMUM` | `Dialogs.BankDialog`, the smallest loan it accepts |
  | `TUTORIAL_LOAN_FLOOR` | `Dialogs.BankDialog`, what a bank lends while the tutorial's first-loan objective is open |
  | `FURNITURE_DELIVERY_FEE` | `FurnitureStoreManagerDialog`, the flat fee per delivery contract |
  | `INSTALL_FEE_PER_M2` | `InteriorInstallationFirmHelper.GetInstallationFee` |
  | `DRIVER_DAY_HOURS` | `EmployeeHelper.PayDailyWages` → `PayWage`, the flat hours a driver is paid a day |
  | `CAPPED_INITIAL_BUILD` | `CustomerEntriesCalculatorRetail.BuildNumberToStartCappingInitialCustomers` |
  | `PRICE_ACCEPTANCE` | `CitizenHelper.Init`, the price each customer class accepts |
  | `MONOPOLY_PRICE_BONUS`, `PRICE_LIMIT` | `ItemHelper.CalculateMaxAcceptablePriceByNeighborhood`, the player-monopoly bonus; the highest price BizMan takes |
  | `DAYS_PER_YEAR` | `GameVariables.daysPerYear` on the presets; used only when a save holds none |

  `MARKETING_STRENGTH`, `PLAN_WAGES`, `PLAN_OFFICE_WAGES` and `PALLET_SHELF_BOXES` are pinned
  against `ba_store_rules.json`, and the game-variable fallbacks against `HOUSE_RULES`
  (`tests/test_open_store.py`), so re-run `make_store_rules.py` instead of editing them.
  `HQ_WEEK_HOURS`, `MATERIAL_FLOOR`, `RAMP` and the `OFFICE_*` default are the board's own.
  The planner models keep no copy: they read the `openStore` and `openFactory` payloads.

### Values measured from saves

- The rent formula (`RENT_RATES`, `RENT_TRAFFIC_OFFSET`, `RENT_OFFICE_FACTOR`) and
  `DEPOSIT_FACTORS`, fitted at build 3675. Check them in section 4.
- `OFFICE_POST_RATE`, one office customer per professional per hour, measured on a law firm
  at build 3680. Re-check it on every update (section 4).

## 3. Rebuild against the new install

```
python build_web.py
python tools/game_update/textdiff.py [--rev REV] [--to REV]
```

`build_web.py` needs the installed game and refuses the bundled text. It regenerates
`web/py/gametext.json`, `web/wiki-data.json` and `web/names/`, then assembles the rest; commit
the game-derived files it changed. It stops when the wiki would lose a guide or authored copy
whose `when` clause no longer matches, or a guide UI string is missing from `guideUi`; fix
`tools/wiki_sample.json` or confirm the loss with `python build_web.py --allow-fewer-guides`.

`textdiff.py` compares both game-derived files with `HEAD` (or two commits) by key and page,
leaving out the guides' `SOURCES` and the Steam build id. `0 change(s) outside provenance`
means the shipped game text did not change. Most changes are content and need only the
rebuild. A help page whose wording changed may no longer parse: the wiki builder and the
parsers in `ba_dashboard.py` read help text by its phrasing. A new recipe, station or building
size changes a pinned count.

Review every hand-written topic in `tools/wiki_topics.json` against the patch notes; nothing
rebuilds them.

## 4. Check a real save (owner, needs the game)

Load a game in the new build and save it once: loading alone only migrates the save in memory.
Then:

```
python check_saves.py
```

It parses, extracts and renders every save under the save root (another folder as an argument,
`-v` for tracebacks) and spot-checks the newest against its raw fields. It exits 1 if a save at
or above `MIN_BUILD` or a spot check failed. The newest save must be from the new build.

The rent fit on that save:

```
python -c "from ba_save import Names, load_locale, load_save; from ba_dashboard import SAVE_ROOT, extract; from check_saves import find_saves; rent = extract(load_save(find_saves(SAVE_ROOT)[-1]), Names(load_locale()))['premises']['rent']; print(rent['check'], rent['deposit']['check'])"
```

`leases` is how many current leases were compared and `worst` the largest relative miss
(0.0097 is 0.97%). At build 3682 it was under 1% on every lease and under 2% on deposits. A
jump to several percent means the patch rebalanced rents: refit `RENT_RATES`, and update the
`how-rent-works` topic's rates, date and build.

The office customer rate, if the company runs an office: on the office's page, each hour reads
"N of M workstations staffed". In hours marked "at the ceiling" (skip those "at building
capacity"), customers should equal N × `OFFICE_POST_RATE`. A lower real rate can hide the mark
altogether: customers stay at the same fraction of N across hours with different N. Ask the
owner before changing `OFFICE_POST_RATE`.

## 5. Bump the build

Before advancing the verified build, check the calculations as well as the save shape: review
the marketing model, registered vehicle prices and the economy provider observations in
[Runtime building values](architecture.md#runtime-building-values). Exercise a supported fixture
and a valid unknown-model fixture: recorded data stays available while unsupported estimates
and writes are withheld. A public Link contract change advances its wire schema in the mod, the
mock, both clients and `docs/game-link-api.md` together.

- `VERIFIED_BUILD` in `ba_dashboard.py`: the build the board says it was checked against. A
  newer save shows `BUILD N UNCHECKED` in the masthead.
- The README line `Checked against game build **N**.`
- Docs citing a build for a fact you re-read and that still holds. Code carries no comments,
  so a build a fact was measured on goes in the docs or an issue.
- `MIN_BUILD` stays unless the board starts relying on a field older saves lack.
- No changelog entry.

Then run `python build_web.py --assemble` again: `VERIFIED_BUILD` is baked into the page.

The Link mod is versioned apart. `Made for game build N` in `mod/workshop/description.bbcode`
and the heading `The game members it uses (build N)` in `mod/BigCopilotLink/README.md` move only
after checking those members still exist in the new build (by reflection, below) or after
rebuilding the mod in the SDK. A Workshop upload sets **Target Build** to the build it was built
against.

## 6. Run the tests

```
python -m unittest discover -s tests
node --test --test-concurrency=2 tests/wiki*.test.cjs
python build_web.py
python build_web.py --check
```

If something the board shows changed, also run `node --test --test-concurrency=2 tests/*.test.cjs`.
Release with the [Deployment baseline](contributing.md#deployment-baseline).

### Pinned tests

These pin counts or tables a content change breaks on purpose. When one fails after a rebuild,
check the game first, then update the table and the test together.

| Test | What it pins | Breaks when |
| --- | --- | --- |
| `tests/test_uniform_alerts.py` | the sixteen checked `RETAIL_TYPES`, `DEMANDS_NOT_MADE` naming only them, `len(STATION_SKILLS) == 33`, `OFFICE_SKILLS` and its order | a retail type or station is added |
| `tests/test_job_demands.py` | `len(JOB_DEMANDS) == 35`, each kind and priority | a demand is added or removed |
| `tests/test_recipe_identity.py` | `len(RECIPE_ITEMS) == 62`, matching the recipes in `web/py/gametext.json` | the game text gains or loses a recipe |
| `tests/test_stations.py` | the 17 serving stations with skill and rate | a station, skill or capacity changes in the help |
| `tests/test_house_rules.py` | `PRESETS` | a preset changes |
| `tests/test_premises.py` | `CAPS_HELP` and `FALLBACK_CAPS` matching it | `FALLBACK_CAPS` changes |
| `tests/fold_views.test.cjs` | fixture `meta.build` and `meta.verifiedBuild` (3682) and `FLAGS.build` (3683) | nothing in a bump: they are literals; keep `FLAGS.build` above the fixture's build |

`tests/search.test.cjs`, `tests/chart_hover.test.cjs`, `tests/fixtures/r8_supply.json` and the
mock health in `tests/game_link.test.cjs` also carry build literals that never read
`VERIFIED_BUILD`.

## Reading the game's code

Some answers are only in `Big Ambitions_Data/Managed/`. Without a dotnet SDK, Windows
PowerShell 5.1 reads them by reflection, as `dllfields.ps1` does:

- `[Reflection.Assembly]::LoadFrom("<Managed>\BigAmbitions.dll")` finds the other assemblies in
  the folder. Do not add an `AssemblyResolve` scriptblock; it overflows the stack.
- `GetTypes()` throws `ReflectionTypeLoadException` on types referencing Unity assemblies it
  cannot load; catch it and use `.Types`, skipping nulls.
- For a method body, `GetMethodBody().GetILAsByteArray()` gives the IL, decoded with a table
  built from `[Reflection.Emit.OpCodes]`.
- With `powershell -File`, an array parameter arrives as one comma-separated string.

The `Difficulty` enum is in `HGExtensions.dll`; almost everything else is in `BigAmbitions.dll`.
