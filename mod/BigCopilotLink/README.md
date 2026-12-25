# Big Copilot Link — the game mod

This mod lets [Big Copilot](https://bigcopilot.com) read the game you are playing instead of
a save file you picked by hand. While a city is loaded it serializes the running game with the
game's own serializer settings and serves the bytes, a `.hsg` as the game would write it, over
loopback HTTP. It holds no model of the game. It also makes the changes the board proposes,
and only when you confirm them on the board from a browser you approved in the game.

**Players:** subscribe on the Steam Workshop,
[Big Copilot Link: Live Business Dashboard](https://steamcommunity.com/sharedfiles/filedetails/?id=3806322395)
(item 3806322395), enable it in the game's Mods menu, load a save, then click **Link to the
game** on bigcopilot.com. Chrome and Edge ask once for permission to reach your own computer;
allow it. The rest of this file is for building and checking the mod.

The wire contract is
[docs/game-link-api.md](https://github.com/PeterHartwieg/big-copilot/blob/main/docs/game-link-api.md).
The mod builds only inside the official
[Big Ambitions modding SDK](https://github.com/hovgaardgames/bigambitions)'s Unity project, not
in the Big Copilot repository. Version 0.9.0 speaks wire schema 5; the dashboard still accepts
older Link schemas and portable snapshots.

## What it shares, and with whom

- **Loopback only.** The listener binds `http://127.0.0.1:<port>/` and nothing else.
- **A host allowlist.** The mod allows `127.0.0.1:<port>` or `localhost:<port>` for this
  listener's port. On Windows/Mono, `HttpListener` rejects foreign host names, and
  `localhost:<port>` too, with its own 400 before the mod; a wrong port or other disallowed Host
  that reaches the mod gets `403 {"error":"host_not_allowed"}` with no CORS headers. Use
  `127.0.0.1:<port>`.
- **An origin allowlist.** Browser requests are answered only for `https://bigcopilot.com`,
  `https://www.bigcopilot.com` and `http://127.0.0.1` or `http://localhost` pages; any other
  origin gets `403 origin_not_allowed` before the mod does any work. A request with no `Origin`
  (curl, the CLI watcher) is served when its `Host` is this listener.
- **It is the whole save.** `/save` serves your entire company. Big Copilot reads it in your own
  browser and does not upload it; anything else that can reach loopback on your machine could
  read it too.
- **Saves made with the mod enabled are modded saves**, as with any mod. Loading an unmodded save
  with the mod on writes a copy, `<name> (Modded).hsg`, leaving the original untouched; the
  game's bug reporting is off for it, and `/health` reports the company as "<name> (Modded)".
- **Almost nothing on disk.** The save bytes stay in memory. The mod stores only the browsers you
  approved: for each, the SHA-256 of its token (never the token), its origin, the short name the
  page gave it, and when it was approved and last used, in the game's PlayerPrefs under
  `BigCopilotLink.approved` (the Windows registry under
  `HKEY_CURRENT_USER\Software\Hovgaard Games\Big Ambitions`, a plist on a Mac). **Forget
  approved browsers** in the mod's options empties it.

## What it changes

Every write is a `POST` in the contract's "Writes" section:

| Endpoint | What it changes |
| --- | --- |
| `/write/uniforms` | Puts a preset ("Default" unless the page names another) on every skill of a business's Uniforms window that has none. A skill you dressed yourself is never touched. |
| `/write/imports` | Sets purchasing-agent contract amounts, switches a stopped contract back on (with Repeating) and reorders contracts. It never stops a contract and never adds or removes a product. |
| `/write/schedule` | Replaces one business's seven days of hours; with `openAllHours`, also opens every day 0 to 24. Never at a headquarters. |
| `/write/hire` | Hires headhunter candidates into businesses, moves employees between businesses and writes the weeks of the businesses involved (and of others, `hire.reschedule`), in one call, as MyEmployees' "Assign business and hire" and "Assign business" do. A candidate who has left the game's list is skipped and their hours left empty. Undoable on the same game day (`hire.undo`). |
| `/write/marketing` | Switches each business's campaigns to the set the board sends, disabling the rest (never removing one), and adds a switch for every type each usable agency sells. An existing switch flips at any time; a new one needs an agency already in your phone's contacts and open now. Never adds a contact or a chat message. |
| `/write/rent` | Sets the rent price a m² of buildings you own as BizMan's Real estate page does: the new price waits seven days, held to the slider's 80% to 120% of market rent. Hamptons villas are refused. |
| `/write/wholesale` | Creates or updates a weekly wholesale delivery, or a one-off order on a new or inactive contract, or edits a running one in place (`wholesale.edit`: change, add or remove products; never the last one, an urgent or a stopped order), through an open wholesaler in your contacts, within live storage and limits. Normal Monday 08:00 delivery; never rushes an order or moves money itself. |
| `/write/streetFoodRoute` | With the Street Food mod's `RouteV1` provider: replaces one vehicle's stops for one weekday after a reviewed quote. Other days and crew hours are kept; no undo. |
| `/write/undo` | Puts back the last write of a kind in this city session, where the game still holds what that write left. A hire, rent or wholesale undo only works on the game day it was made. |

- **Approving a browser.** Every write needs `Authorization: Bearer <token>`, issued once you
  allow the browser in the game's own confirm popup ("Allow Big Copilot to change your game?",
  naming the page's origin and browser). Allow lasts across launches. Deny, Escape or opening
  the phone refuses; a popup left 60 seconds closes; a confirm within a second of the popup
  opening counts as Deny; no popup shows over the city map. After a refusal the page waits 10,
  then 30, then 120 seconds before asking again. A token works only from its origin. At most 10
  browsers are kept, and one unused for 90 days expires.
- **The game's own rules.** Every write is checked on the main thread against the rules the
  game's own screens enforce, and is all or nothing. A dry run runs every check and changes
  nothing. Each write carries what the board read (compare-and-set); if the game has moved on,
  it answers `changed`.
- **Not while you are looking at it.** A schedule write is refused while BizMan's schedule is
  open on that business or its auto-fill runs; an imports write while the plan screen shows that
  contract; a hire while MyEmployees is open anywhere.
- **After a write** the mod marks the game as changed, shows "Big Copilot updated … at …", and
  refreshes the served bytes. It does not save the game.
- **Threading.** A write never runs while a refresh walk is in flight: the request retries every
  100 ms for up to three seconds, then answers `503 busy`. A write the main thread has started is
  always answered with its result.

## How a refresh runs

The main thread checks the guards (nothing saving, `CanSave()`, a loaded city) and captures the
clock, then a worker thread walks `SaveGameManager.Current` with a private `SerializationContext`
configured like the game's helper (`Player.SaveSystem.SaveGameSerializationPolicy`,
`ErrorHandlingPolicy.ThrowOnErrors`, `DataFormat.Binary`) and gzips with `CompressBytes`. The
game's own save serializes on the main thread, so a background walk can mix moments a few hundred
milliseconds apart, and a collection that changes under it makes OdinSerializer throw. The walk
then keeps the previous bytes and retries; two failures in a row switch the city session to the
main thread (a stall per refresh, logged `… on the main thread`), with the worker retried after
ten such refreshes. Automatic refreshes wait 15 seconds apart; the page's Update waits three on
the worker path. Every log line carries the `[BigCopilotLink]` prefix.

Before serialization, `CompanionSnapshots` copies the root and `modData` once and composes the
optional providers into that copy: Street Food (`FoodTrucks.BigCopilotSnapshot.CaptureV1`), RLO
(`RealLifeOverhaul.Companion.CaptureV1`) and HART (`HARTModPack.Companion.CaptureV1`), each with a
fresh-or-unavailable marker. It never fires save events or edits the live game. Schedule, hire,
wholesale and rent writes ask RLO's `OwnershipV1` at review, apply and undo, and proceed only on
`allowed`. The details are in the contract's "Companion save metadata" and "Fresh mod ownership";
the reports are described in
[HART](https://github.com/PeterHartwieg/big-copilot/blob/main/docs/hart-companion.md) and
[RLO](https://github.com/PeterHartwieg/big-copilot/blob/main/docs/rlo-companion.md) reporting.

## Build and install (in the SDK's Unity project)

1. **Get the SDK** at the pinned commit `1e03ddd5071b77a32cfd8bba89f0c130ba6c7d73`
   (`git clone https://github.com/hovgaardgames/bigambitions`) and open it with Unity
   **2022.3.62f2**.
2. **Import the game DLLs** (Big Ambitions → Welcome → Import DLLs from Steam). The dialog wants
   a Windows-layout `<install>/Big Ambitions_Data/Managed` with a
   `Facepunch.Steamworks.Win64.dll`. On a Mac the DLLs are in
   `…/Big Ambitions.app/Contents/Resources/Data/Managed` with `Facepunch.Steamworks.Posix.dll`
   instead, so make a shim: a real folder
   `~/Library/Application Support/BigCopilotLink/dll-shim/Big Ambitions_Data/Managed` holding a
   symlink to each DLL in the bundle plus one named `Facepunch.Steamworks.Win64.dll` pointing at
   the Posix one, and give the dialog the shim's `Big Ambitions_Data` parent. Never write inside
   the `.app`: it is signed.

   The SDK commits `BA_GAME_DLLS_IMPORTED`, so a fresh clone opens with "type not found" errors
   and the Welcome window cannot run until an import has happened once. Then do what it does:
   copy the canonical DLLs into `Assets/_BaDependencies/GameDlls/`, give each a `.dll.meta`
   PluginImporter with `isExplicitlyReferenced: 1`, `validateReferences: 0`, Editor and
   Standalone enabled and the SDK's GUID (`md5("BAModTemplate.GameDllGuid:" + name.ToLowerInvariant())`,
   which `mod/build/write-dll-metas.py` writes), and call `GameDllImporter.Import(<shim parent>)`
   from a batch-mode editor method (`mod/build/BclBatch.cs`). Without explicit referencing Unity
   references the game DLLs everywhere and the game's `PlayerPrefs` type breaks the Addressables
   and VFX packages. Unity Hub must be running, or the editor stops for want of a licence.
3. **Link the folder in** as `Assets/Mods/BigCopilotLink/`:
   `ln -s <repo>/mod/BigCopilotLink <sdk>/Assets/Mods/BigCopilotLink` (Windows:
   `mklink /J <sdk>\Assets\Mods\BigCopilotLink <repo>\mod\BigCopilotLink`).
4. **The manifest is committed.** `ModManifest.asset` (ModId `BigCopilotLink`, version 0.9.0) and
   every `.meta` file are in the repository because their GUIDs must stay stable; do not create
   or replace them. The release script checks that the manifest version equals `Version` in
   `Scripts/LinkMod.cs`. The `.gitignore` keeps the built `.dll` out.
5. **Build & Install**: Big Ambitions → Mod Builder → Build & Install. On a Mac the installer
   derives `ModsLocal` from Mono's `~/.local/share/Hovgaard Games/Big Ambitions/ModsLocal`, while
   the game reads `~/Library/Application Support/com.Hovgaard-Games.Big-Ambitions/ModsLocal`.
   Bridge them once:
   `ln -s "$HOME/Library/Application Support/com.Hovgaard-Games.Big-Ambitions" "$HOME/.local/share/Hovgaard Games/Big Ambitions"`
   (or set the EditorPrefs override `BAModBuilder.ModsLocalPath`). On a machine without the game,
   copy the SDK's `Output/BigCopilotLink` to the game machine's `ModsLocal`.

**Release package.** `mod/build/build-release.sh` clones the SDK into `build/sdk` (or `BA_SDK`)
at the pinned commit, links the mod, copies the game references from the Mac shim (or
`BA_GAME_DLLS`), runs `BclBatch.Run` in batch mode with Unity at `UNITY`, and writes
`build/BigCopilotLink-<version>.zip` with SHA-256 files. The package must hold exactly
`BigCopilotLink.dll`, `Locales/en.json`, this `README.md` and `thumbnail.png` (from
`mod/workshop/`). It does not install or upload anything. On a Mac the Windows build module is
absent and the bundle step is skipped; the mod has no assets.

**Synthetic SDK checks.** Each harness is copied (or linked) into an isolated SDK with the game
DLLs imported and run with
`Unity -batchmode -projectPath <SDK> -executeMethod <Class>.Run -logFile <log>`. They read no
player save, and passing them is not in-game verification.

- `mod/build/queue-tests/` → `Assets/Editor/BclQueueTests/`, `BclQueueTests.Run`: admission
  limits, overload refusals, frame budgets, cancellation, write withdrawal, unload and restart.
  Remove the link and its Unity metadata afterwards.
- `mod/build/street-food-tests/` → `Assets/Editor/BclStreetFoodTests/`,
  `BclStreetFoodTests.Run`, with `BCL_STREET_FOOD_RULES` set to the Street Food checkout's
  `data/rules.json`: snapshot isolation, save counters, crew ownership, route review and guards.
- `mod/build/rlo-tests/` → `Assets/Editor/BclRloTests/`, `BclRloTests.Run`, with the compiled
  RLO contribution in `Assets/RloCompanion/` and no real Street Food mod in that SDK.
- `mod/build/compatibility-tests/` → `Assets/Editor/BclCompatibilityTests/`,
  `BclCompatibilityTests.Run` with `-nographics` and
  `BCL_OWNERSHIP_SCHEMA=<checkout>/contracts/rlo/ownership-request.schema.json`, with no real
  RLO, HART or Street Food DLL: composition, hashes, failure isolation, ownership requests and
  responses, old-report fallbacks.

## Verify

Launch the game, enable **Big Copilot Link**, load a save, then:

```
curl http://127.0.0.1:8322/health
```

0.9.0 answers `{"ok":true,"schemaVersion":5,"modVersion":"0.9.0","source":"game",…,"build":3682,"runningBuild":3682,"writes":["uniforms","imports","schedule","hire","marketing","rent","wholesale"],"features":["hire.reschedule","hire.undo","rent.undo","wholesale.undo","wholesale.edit","building-facts.v1"],"paired":false}`.
With the Street Food route provider loaded, `writes` also lists `streetFoodRoute` and `features`
`streetFood.routes`. The player log (`%USERPROFILE%\AppData\LocalLow\Hovgaard Games\Big Ambitions\Player.log`;
on a Mac `~/Library/Logs/Hovgaard Games/Big Ambitions/Player.log`) shows
`[BigCopilotLink] serving the game to Big Copilot on http://127.0.0.1:8322/`, then
`serialized in N ms on a worker thread (first)`. Once `stamp` is not `""`:

```
curl -D - -o live.hsg http://127.0.0.1:8322/save
python ba_dashboard.py live.hsg
curl "http://127.0.0.1:8322/facts?stamp=<X-Game-Link-Stamp>"
curl -X POST -H "Content-Length: 0" http://127.0.0.1:8322/refresh
```

Mono's `HttpListener` answers a body-less POST without `Content-Length` with `411`. On Windows use
`curl.exe` in PowerShell, and put JSON bodies in a file. `/facts` answers 409 `stamp_mismatch` once
a refresh has replaced the snapshot. The served bytes are not byte-identical to the game's own
file (one Odin reference id and a block after `Minute` differ); nothing the board reads differs.

**Writes by hand.** curl sends no `Origin`, so the popup names "a program on this computer":

```
curl -X POST -H "Content-Type: application/json" -d '{"name":"curl"}' http://127.0.0.1:8322/pair/request
curl "http://127.0.0.1:8322/pair/status?id=<requestId>"
curl -X POST -H "Authorization: Bearer <token>" -H "Content-Type: application/json" \
  -d '{"dryRun":true,"sites":[{"address":{"street":"ba:street_secondavenue","number":12},"skills":null,"presetId":null}]}' \
  http://127.0.0.1:8322/write/uniforms
curl -X POST -H "Authorization: Bearer <token>" -H "Content-Type: application/json" \
  -d '{"kind":"uniforms","dryRun":false}' http://127.0.0.1:8322/write/undo
```

### In-game smoke tests

Run these with the exact release candidate, a save loaded, the board linked and the browser
approved. After each apply, check the notification, that `/health`'s stamp moved and that the
board rebuilt. SDK compilation and the synthetic checks above do not replace them.

1. **Approval.** The popup, options and notifications read as in `Locales/en.json`. Allow; the same
   browser writes after a restart. Deny, Escape and opening the phone refuse, with waits of 10, 30
   and 120 seconds. A popup left 60 seconds expires; the Confirm key within one second counts as
   Deny. Over the city map the page hears `cannot_pair` `no_ui`; in placement mode or the interior
   designer `cannot_pair` with the reason. A token copied to another origin answers 401. Forget
   approved browsers names how many.
2. **Origins.** `curl -i -H "Origin: https://example.com" http://127.0.0.1:8322/health` answers
   `403 origin_not_allowed`, and the log shows no refresh for it; with `Origin: https://bigcopilot.com`
   it answers with `Access-Control-Allow-Origin`. A second `/refresh` within 15 seconds answers
   `429 throttled`.
3. **Uniforms.** On a shop with a uniform locker and the "No staff uniforms set" warning, apply:
   the Uniforms window shows Default on every skill that had none, the warning clears at once and
   staff change into the uniform. A shop without a locker answers `no_locker`. A body whose `expect`
   names another company answers every row `changed`.
4. **Imports.** A changed amount applies on a weekday; Sunday after 20:00 or Monday before 08:00
   answers `locked` with `reopens`. Above an importer's cap answers `over_cap` with `max`. A stopped
   one-off reactivates with Repeating and the next Monday; with all amounts 0 it answers
   `no_amounts`. Reorder shows in the headquarters' purchasing-agent list.
5. **Schedule.** BizMan → Schedule matches the board's plan: people, stations, hours, cleaning type.
   Open on that shop, the write answers `screen_open`. `openAllHours` opens every day 0 to 24; a
   headquarters answers `headquarters`.
6. **Hire and move.** A hire and a move apply in one call with one notification; MyEmployees open
   refuses (`blocked: myemployees`), another phone app or the phone closed does not. A candidate
   discarded after the dry run is `skipped` with `hoursDropped`. A person in training answers
   `in_training`. A factory's and an office's weeks take; their drivers and cleaners keep their
   hours; a headquarters hire is assigned only. A body well over 256 KiB goes through (hires allow
   2 MiB). Save and reload keeps the hires.
7. **Hire undo.** The same game day: the candidate returns to the candidate list in their place
   (not fired), the moved person returns with their old hours, every week and opened day is as
   before, and no wage is paid for the un-hired candidate next morning. Refused (`changed`, nothing
   changes) after midnight, after a hand edit of a written schedule, after training or a vehicle
   assignment, for a move that took a delivery vehicle or an import contract, for the company's
   first employee (the once-only first-employee bonus), and after adding the person to an HR
   manager's plan. With MyEmployees open it answers `cannot_write`. Note whether a driver-skilled
   person moved from a shop keeps their shop hours, since the game's move clears none of a driver's.
   The undo never takes back goals, sales or work done meanwhile. Loading another save forgets it.
8. **Marketing.** With both agencies in contacts on a weekday 08:00–17:00, a shop with no campaigns
   gets a switch for each of the six types and no chat messages; BizMan's promotion and daily cost
   match the dry run's, for shops in Midtown, Hell's Kitchen and a 1.0 neighbourhood. A dropped
   campaign stays listed, switched off. An unvisited agency answers `no_contact` and the mod adds no
   contact; after 17:00 or at the weekend a missing switch answers `agency_closed` with `opens`, while
   existing switches and undo still work. A factory answers `no_promotion`. A hand flip after a write
   makes undo answer `changed`. Note whether an open BizMan Marketing page shows new switches before
   it is reopened.
9. **Rent.** The dry run's `min`, `max` and `marketRentPerSqm` match BizMan; after apply the new
   price is pending with 7 days left, current price and occupancy unchanged, and applies on
   `appliesOnDay`. A price far above market is `clamped` to `max`. The pending price again is
   `set` false and does not restart the counter. Undo works the same day and answers `changed` after
   midnight. A villa answers `villa`, a building you do not own `not_owned`.
10. **Wholesale.** A weekly order shows in BizMan with Repeating and the result's date and price,
    with no immediate cash or stock change. Undo removes a new contract or restores an updated one.
    A one-off on an active weekly pair is refused. Closed or unvisited wholesalers, missing storage,
    limits, backorder, shortage and an open Deliveries screen refuse without a partial change. Check
    Sunday 19:00, Sunday 20:00 and Monday 08:00 against the game's own Start order; a stale quote
    refuses, and replaying an apply adds no second contract. An edit that sets a product to 0
    leaves the same contract without it, a running one-off stays one-off, last and this week's
    ordered amounts are kept, and undo restores it on the same day, also after viewing it in BizMan.
    An urgent, stopped or emptied order refuses.
11. **Street Food routes.** Review leaves the fleet unchanged; apply changes only the chosen weekday,
    keeping other days and crew; an empty route clears that day. A wrong company, quote or revision,
    a crew edit after review, invalid hours, no legal placement or too little travel time refuse.
12. **Busy and persistence.** With "Refresh every game hour" on, apply as the hour turns: the write
    waits and applies, or answers `503 busy` with nothing written. Save and reload keeps every
    applied change; undo records do not survive.
13. **Building facts.** Compare area, customer capacity and campaign prediction with BizMan, on a
    renovated shop too. Change campaign prices or building area between dry run and Apply: both
    refuse a stale prediction.

## Publish to the Workshop

The Workshop item is 3806322395, owned by Peter's Steam account. Put the built
`BigCopilotLink.dll` and `Locales/` in the game's `ModsLocal/BigCopilotLink/` with
`thumbnail.png` beside them (the Mod Creator takes the thumbnail from the folder's root, 1 MB at
most). In the game's main menu open **Mods → Mod Creator**, choose **Edit mod** on the item under
**My created mods**, select the folder, write the release's notes into **Change Logs**, set
**Target Build** to the game build it was built against, and upload. The description is Steam
BBCode, `mod/workshop/description.bbcode`, pasted whole; its `Made for game build N` line moves
only after the members below are checked on that build. `mod/workshop/thumbnail.png` is the live
preview (2048 px, made by hand). `node mod/workshop/render.cjs` renders `how-it-works.png` from
`art.html` for the Workshop page's extra images, and the older orb thumbnail only with
`--thumbnail`.

## Options

In the game's mod options, under **Big Copilot Link**:

| Option | Default | What it does |
| --- | --- | --- |
| Serve the game to Big Copilot | on | Off stops the listener; the mod stays loaded and costs nothing. |
| Port | 8322 | 8322–8325. 8321 belongs to the MCP bridge and 8765 to the Companion mod. Changing it restarts the listener. |
| Refresh when a building loads | off | A backup: the hourly and game-save refreshes already keep the board fresh with no cost, so this buys at most one game hour. On, entering or leaving a building fades the screen to black while the game loads the other side and the serialize runs on the main thread under that black, about 250 ms added to the load that you do not see. |
| Refresh every game hour | on | The refresh runs on a worker thread, so it costs nothing you can see. If the mod has fallen back to the main thread (see the log), it is a short stall every game hour, a minute of play at normal speed, until the worker is tried again; switch it off here if that bothers you. The other triggers stay: a completed game save, `POST /refresh`, a five-minute floor, and a building load if that option is on. |
| Copy address | — | Puts `http://127.0.0.1:<port>/` on the clipboard. |
| Forget approved browsers | — | Withdraws every browser's approval to write (see "Approving a browser"); a notification says how many. |

Nothing refreshes unless something fetched `/health` in the last 120 seconds, so an
installed mod with the board closed does no work at all.

## The game members it uses (build 3682)

Read by reflection and from the IL, and confirmed by the SDK compile. Public unless noted. A **private** member is reached by reflection. Rows marked unverified in game are checked by the smoke tests above.

| Member | Used for |
| --- | --- |
| `SaveGameManager.Current` (static `GameInstance`), fields `Day`, `Hour`, `Minute`, `Money`, `characterId`, `SaveGameName`, `buildNumberAtLastSave` | health, the serialize; from 0.3.1 also the uniforms write's `expect` |
| `SaveGameManager.SavingGameInProgress`, `HasChangesSinceLastSave()` | the save-completed edges; the second dereferences the player and throws once on exit to desktop, which the pump swallows |
| `SaveGameManager.CanSave()` | **private static**: called by reflection, looked up once; falls back to the four public states below. Build 3682 also refuses a save while the activity panel is open inside a `ba:businesstype_school` building, a case neither that fallback nor `RefusalReason()` names |
| `OdinSerializer.SerializationUtility.SerializeValue<GameInstance>(instance, stream, DataFormat.Binary, context)` with a private `SerializationContext` (policy `Player.SaveSystem.SaveGameSerializationPolicy`, error policy `ErrorHandlingPolicy.ThrowOnErrors`) | the bytes, as `SaveGameSerializationHelper.SerializeBinaryData` makes them |
| `SaveGameSerializationHelper.CompressBytes(byte[])` | the gzip |
| `TimeHelper.CurrentDay/CurrentHour/CurrentMinute` | the clock |
| `GameVersion.GetCurrent().buildNumber` | `build`; `GetBuildVersionString()` is **private** |
| `UI.InteriorDesigner.InteriorDesignerUI.IsOpen`, `BigAmbitions.PlacementSystem.PlacementSystem.IsInPlacementMode`, `CasinoBoatManager.IsOnCasinoBoat`, `PlayerActivity.PlayerActivityUI.IsPanelOpen` | the refusal reason, and the fallback when `CanSave` is not found |
| `BAModAPI`: `RegisterModClass`, `ModEntryOnCityLoad`, `IModBigAmbitions`, `ModContext`, `IModLogger` | the entry point |
| `BigAmbitions.Mods.ModOptions`, static `OptionsService.Register/RemoveModOptions` | the options panel (compiles; the panel itself is not yet checked in-game) |
| `SaveGameManager.MarkChange()`, `UI.Notification.Notifications.Show(...)` | after every write; Forget approved browsers |
| `HudConfirm.Show(LanguageChangeEventDataHolder, LanguageChangeEventDataHolder, Action, Action, string, string, bool, bool)`, `HudConfirm.isOpen`, `onShow`, `onClose`; `Localizor.LocalizorManager.Localize(key, args)`; `HudConfirmUi._onConfirmAction`, `container` and `showInFullMenu` (**private**, reflection: our popup, and the one on screen), `UI.Smartphone.FullMenu.IsOpen`, `CityMap.IsOpen`; `UnityEngine.PlayerPrefs` (not the game's own `PlayerPrefs` class) | approving a browser. `Show` confirms unseen when no popup UI is registered (`onShow` null) and drops the call when one is already open, so the mod checks both first. No popup over the city map; `LocalizorManager.IsLocalizedKey` (a browser name must not expand to game text) |
| `GameInstance.BuildingRegistrations`, `employeePresets`, `importPartnerships`; `BuildingRegistration` fields `StreetName`, `StreetNumber`, `RentedByPlayer`, `businessTypeName`, `BusinessName`, `itemInstances`, `uniformsBySkill`, `scheduleDays`, `GetAssignableItems(list)` | finding and reading the target. A registration is found by searching the list, never with `BuildingHelper.GetBuildingRegistration`, which creates one for a building that has none |
| `BusinessTypeHelper.GetData(reg).employeePrimarySkills`, `BuildingTypeHelper.GetData(reg).requiredBuildingSkills`, `ItemsGetter.GetByName` + `TagRef.Itemtag.isuniformlocker`, `CustomerDemandHelper.ReloadCachedFulfilled(reg)`, `BuildingManager.Instance.onUniformChanged`, `GameEvent.Invoke` | uniforms, as `SetUpUniformsWindow` does it |
| `ImportPartnership` fields and `NextDeliveryTotal`, `GetDiscount`, static `GetItemAmountOrderedThisWeek`; `ImportProduct.Price`; `DeliveryHelper.CanModifyContract`, `GetNextDeliveryDay`, `IsLockPeriod`, `ShouldLimitImporterMaxAmount`, `AreWholesaleAndImportLimitsDisabled`; `ProductMarketHelper.IsProductInMarketEvent`; `EmployeeHelper.GetEmployeeById(id, false)` | imports. `ImportPartnership.GetMaxOrderAmountPerImporter` is **private static**: by reflection, with its build-3682 body (the item's `maxOrderAmountPerImporter`, ×0.66 rounded in a shortage) as the fallback |
| `PurchasingAgentPlanUI._currentImportPartnership` (**private**, reflection), reached through `UIs.Instance.fullMenu.bizMan.business.purchasingAgentsPlanList.purchasingAgentPlanUISettings` | "is the plan screen open on this contract" |
| `UIs.Instance.fullMenu.schedule` (`BizManSchedule`), `ScheduleHelper.Business`, `BizManSchedule._activeAutoFillers` (**private**, reflection), `ScheduleAutoFiller.Registration` | "is the schedule screen open on this business, or its auto-fill running" |
| `ScheduleDay`, `WorkShift`, `OpeningHourSlot` fields; `ScheduleHelper.IsCleaningStation(ItemInstance)`; `EmployeeInstance.UpdateWeeklyHoursAndDays`, `UpdateAssignedWorkStationItems`, `IsAssignedToAnyWorkShift`, `UnAssignWork`, `AddTodoTask`, `HasAnySkillWithTag`; `BusinessSecurityHelper.UpdateSecurityLevel`; `TasksUI.forceCheckForCompletedTodoTasks`; `CustomerEntriesHelper.UpdateCustomerEntriesForPlayerBusiness`, `BusinessHelper.CheckIfTheaterHasNoActors`, `IsMissingEmployeeTaskActive`, `ForceRecheckMissingEmployeeAlert`, `GlobalEvents.onBuildingRegistrationChange` | the schedule. `ScheduleHelper.UpdateEmployeeAfterWorkShiftChange` is **private**, so it is re-implemented from its IL; its `UpdateHQPlans` step never applies, because headquarters are refused |
| `GameInstance.CandidateEmployeeInstances` (`List<EmployeeInstance>`); `EmployeeInstance` fields `id`, `hourlyWage`, `assignedAddress`, `characterData` (`name`, `skills[].name`), `candidateInfo` (`CandidateInfo.hoursUntilExpiring`), properties `IsCandidate` (`candidateInfo != null`) and `IsTraining` (`trainingSession != null`), `IsAssignedToAnyBusiness()`, `AddTodoTask(TodoTaskType, bool)` with `TodoTaskType.EmployeeIdle` (5) and `EmployeeUnassigned` (13); static `EmployeeHelper.GetEmployeeById(id, false)`, `HireCandidate(EmployeeInstance)`, `UnassignEmployeeFromAllWorkshifts(EmployeeInstance)`; static `Entities.CustomerDemandHelper.ReloadCachedFulfilled(Address)`; the property `BuildingRegistration.Address` | 0.3.0, hire and move: the calls MyEmployees' mass actions make (`AssignToBusinessAndHireMassAction` and `AssignBusinessMassAction` closures). `GetEmployeeById` also finds candidates (the dictionary holds them; `DiscardCandidate` removes them), so the write treats an `IsCandidate` result as nobody's staff |
| `Helpers.BusinessTypeHelper.GetData(reg)` (`BusinessType`: `employeePrimarySkills`, `HasTag(TagRef.Businesstag.allowtheft)`), `Buildings.BuildingTypeHelper.GetData(reg)` (`BuildingTypeData`: property `NeedsCleaning`, `requiredBuildingSkills`) | 0.3.0: the skills a business takes a person for, as the mass actions' assign check builds them |
| `UIs.Instance.fullMenu.myEmployees` (`UI.Smartphone.Apps.MyEmployees.MyEmployees`, a `MonoBehaviour`) and its `isActiveAndEnabled` | 0.3.0: "is MyEmployees open". `FullMenu.SelectApp` activates only the chosen app under `appsContainer` and closing the menu deactivates it when the fade ends; the app reloads its lists in `OnEnable`, so the mod does not touch its scrollers. **Unverified in game**: smoke test 6 |
| `GameInstance.EmployeeInstances`, `CandidateEmployeeInstances` (`Remove`, `Insert`, `IndexOf`), `candidateSalaryNegotiations` (`CandidateSalaryNegotiation.employeeInstance`, `completed`, `accepted`), `TodoTasks` (`TodoTask.employeeId`), `Day`; static `EmployeeHelper.EmployeeInstancesDictionary` | 0.4.0, the hire undo: the quiet un-hire, the reverse of `HireCandidate` (its IL: list moves, dictionary `TryAdd`, `FinishPendingNegotiation` which is **private** and so re-done from its IL on the negotiation's public fields). The expiry of an application that ran out meanwhile removes the person from the list and the dictionary as `EmployeeHelper.RunHourly` does |
| `GameInstance.usedHappinessModifiers` (`List<string>`), `gameVariables.disableHappiness` | 0.4.0, the hire undo: whether the call granted the game's once-only first-employee bonus, which `EmployeeHelper.HireCandidate` gives through `HappinessHelper.AddModifier("ba:happinessmodifier_first_employee")` (its IL: a `oneTimeOnly` modifier is remembered in `usedHappinessModifiers` and never granted again). Read before and after the call; a call that added it is kept but answered `undoable` false, and its undo refuses. Public, by reflection on build 3682 |
| `EmployeeInstance.HasSkill(string)` | 0.4.0: a mover who can drive (`ba:skill_deliverydriver`) keeps their shifts where they were, since `UnassignEmployeeFromAllWorkshifts` clears none of a driver's (its IL checks `HasSkill` first); `shiftsCleared` answers 0 for them. Public |
| `EmployeeInstance` fields `dayHired`, `nextSickDay`, `workedHoursToday`, `workedHoursThisWeek`, `workedDays`, `satisfaction`, `assignedWeeklyHours`, `assignedWeeklyDays` (`List<DayOfWeekOrdered>`), `assignedWorkStationItems` (`List<string>`), `trainingSession`, `isTrainingDay`, `assignedHrManagerPlanId`, `isBeingReplaced`, `poached`, `complaintData` (`EmployeeComplaintData`: `isComplaining`, `hoursUntilNextComplaint`, `complaintDeadlineHours`, `hasRival`, `currentComplaint`); `CandidateInfo.hoursUntilExpiring`; `EmployeeInstance.lastWorkedDay` (**private**, reflection, left alone when not found) | 0.4.0: what `HireCandidate` and the hourly tick change, recorded before the hire and put back by the undo; the rest are the undo's refusals |
| `Entities.Warehouse.vehicleSlots` (`VehicleSlot.employeeDriverId`), static `Buildings.Office.Headquarters.PurchasingAgentHelper.GetAssignedPlanForPurchasingAgent(id)` | 0.4.0: who drives a delivery vehicle and who holds an import contract, before and after a move (`UnassignEmployeeFromAllWorkshifts` clears a driver's slot at a warehouse and `UnAssignWork` cuts a purchasing agent's contract), and the undo's refusals |
| `TasksUI.InstantlyCompleteListOfTasks(IEnumerable<TodoTask>)`, `UIs.Instance.smartphoneUI.UpdateBadgeCount(AppName.MyEmployees, false)`, `MyEmployees.UpdateBadge()` | 0.4.0: an un-hired person's to-dos off the screen (it removes from `TodoTasks` only those it found on screen, so the mod removes the rest), and the badges `HireCandidate` updates |
| `BuildingRegistration.marketingCampaigns` (`List<Entities.MarketingCampaign>`: `agencyAddress`, `marketingTypeName` (`Entities.MarketingTypeName`, 0 to 5), `enabled`), `promotion` (`Promotion`: `trafficIndex`, `marketing`, `total`), `GetDailyMarketingExpenses()`, `HasValidAddress`, `temporarilyClosed`, `scheduleDays` (`ScheduleDay`: `day`, `isOpen`, `openingHourSlots`); `Helpers.BusinessHelper.IsBusinessOpen(reg, -1)`; `TimeHelper.CurrentDay`, `TimeHelper.GetDayOfWeek(int)`; `Entities.MarketingTypeSettings.Get(type)` (`pricePerDay`, `sqmReach`); `Helpers.BuildingHelper.allBuildings`, `GetBuilding(Address)`; `Buildings.Building` (`SpecialService`, `StreetName`, `StreetNumber`, `BuildingType`, `BuildingSize`, `BuildingVersion`, `Neighbourhood`, `trafficIndex`); `Buildings.SpecialService` (`settings`, `businessName`); `Buildings.MarketingAgencySettings.marketingTypesAvailable`; `Buildings.BuildingTypeHelper.GetData(Building)` / `GetData(string)` (`BuildingTypeData.marketingReachMultiplier`, `HasTag(TagRef.Buildingtypetag.hasmarketingpromotion)`); `Buildings.BuildingSizeHelper.GetData` (`squareMeters`, `GetCustomerCapacity(type, version)`); `NeighborhoodHelper.GetData(name).marketingStrength`; `Helpers.BusinessHelper.UpdatePromotion(reg)`; `GameInstance.Contacts` (`Entities.Contact`: `streetName`, `streetNumber`); `GameEvent.Invoke("ba:gameevent_newmarketing")` | 0.4.0, marketing: what `BizManMarketing.UpdateCampaignEnabled` and `MarketingAgencyDialog.OnMarketingSettingsSet` do, a new entry only through an agency that is a phone contact (by address, as `Contact.Address` reads it) and open by the game's own `IsBusinessOpen` (existing entries are switched any time, as the phone does), the next opening worked out from the agency's `scheduleDays`, and the dry run's promotion worked out by `GetMarketingEfficiency`'s and `UpdatePromotion`'s own arithmetic. Read from build 3680's IL on 28 September 2026 and compiled against build 3682's DLLs with the system C# 5 compiler (`LinkMod.cs` stubbed); **unverified in game**: smoke test 8 |
| `GameInstance.realEstate` (`List<Entities.RealEstate>`: `address` (`Address`: `streetName`, `streetNumber`), `pricePerSqm`, `pendingPricePerSqm`, `daysUntilUpdatingPricePerSqm`, `totalSqm`), `RealEstate.Building` (`BuildingHelper.GetBuilding(address)`); `Buildings.Building.GetBuildingDailyMarketRentPerSqm()`, `IsHamptonsHouse()` (`BuildingSize == "ba:buildingsize_t"`); `UnityEngine.Mathf.RoundToInt`, `Clamp` | 0.6.0, rent: what `RealEstateSettings.SetRentManagementData` (the slider's ends, `RoundToInt(m·0.8·100)/100` to `RoundToInt(m·1.2·100)/100`) and `ApplyNewRent` (`pendingPricePerSqm`, `daysUntilUpdatingPricePerSqm = 7`, nothing else) do; the building found as `RealEstateSettings.OnEnable` finds it (by address); a price equal to the pending one left alone as `ChangeNewRentValue` leaves Apply off. Read from build 3682's IL on 12 October 2026 and compiled the same day against the installed game's DLLs with the system C# 5 compiler (`LinkMod.cs` stubbed); **unverified in game**: smoke test 9 |

The hire and move members were read from build 3682's IL on 25 September 2026; the 0.4.0 rows
were checked member by member by reflection and compiled against the game's DLLs on 29 September
2026 with `LinkMod.cs` stubbed. Whether the game restores persisted option values by calling the
change callbacks at registration is unverified; restarting the listener is idempotent either way.
