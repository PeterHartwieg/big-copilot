# Game link API

The wire contract between the Big Copilot Link mod (`mod/BigCopilotLink/`) and its
two clients: the web app at bigcopilot.com (`web/app.js`) and the local watcher
(`ba_dashboard.py --watch --game`). `tools/game_link_mock.py` serves the same contract
from a save file on disk, so the clients can be developed and tested without the game.

Schema version **5**. Current clients also accept versions 1, 2, 3 and 4.
Version 5 (mod 0.8.1) adds independent marketing capability validation, registered
vehicle prices and conservative HMP/RLO economy observations in paired facts.
Mod 0.8.2 adds optional `runningBuild` on `/health` without a new schema version.
Mod 0.9.0 adds `mode: "edit"` to `POST /write/wholesale` and the feature `wholesale.edit`,
without a new schema version: a client sends the mode only when the feature is listed.
Mod 0.8.3 adds a host allowlist as defence in depth, without a new schema version.
On Windows/Mono, foreign host names already get the runtime's 400 before the mod;
the mod's 403 covers a wrong port and other disallowed Host values that reach it.
Clients that already call `http://127.0.0.1:<port>` are unchanged.
Version 4 (mod 0.8.0) adds reviewed Street Food route writes (`streetFoodRoute`, capability `streetFood.routes`).
Version 3 adds wholesale orders (`wholesale`, mod 0.7.0) and guarded same-day undo.
Version 2 adds the paired building-facts snapshot and marketing prediction guard below.
Bump it when a client must refuse a mod that does not speak the new contract,
and update the mod, the mock, the two clients and this file in the same commit.
An optional field an older client ignores does not bump it. A client refuses a
mod whose `schemaVersion` it does not know and says which version it needs.

## Reviewed Street Food route writes

`POST /write/streetFoodRoute` requires pairing, the ordinary main-thread write gate,
and `expect: {character, company}`. It is advertised in `/health.writes` with
`streetFood.routes` in `/health.features` only when the Street Food provider exposes
`RouteV1(GameInstance, string, bool)`. Presence of old save records alone does not
make writing available.

The body contains `vehicleId`, `weekday` (Monday 0 through Sunday 6), `revision`
(from that vehicle's snapshot `routeRevisions`) and `stops: [{x,z,open,close}]` in
player-chosen order. Times are minutes after midnight, up to 03:00 the next day.
At most six stops replace only the chosen weekday; an empty list clears its stops.
Other weekdays, closed-day marks and every crew member's hours stay unchanged.

First send `dryRun: true`. The mod resolves new places with its own legal parking /
pavement picker and validates the complete week's hours and travel. Existing exact
places retain their saved height and heading. A refusal changes nothing. The response
is `{ok, kind: "streetFoodRoute", dryRun, quote, rows, warnings}`. Its single row has
`vehicleId`, `weekday`, `before`, `after`, and `changed`; each stop has
`x,z,y,heading,open,close`. Warnings include `crew_gap` and `day_closed`. These are
visible in review; neither staffing nor closed-day marks are changed implicitly.

Apply the identical body with `dryRun: false` and the reviewed `quote`. The mod
checks company identity, route and crew revision, live crew, rules, speed, home,
and resolved places again. A changed quote or revision returns `409 changed`.
A busy vehicle, unavailable provider, invalid route, insufficient travel time or
unavailable legal place returns `409 refused` with `reason` respectively
`vehicle_busy`, `unavailable`, `invalid_route`, `travel_gap`, or `no_position`.
Successful apply has the usual `stamp` and refreshes the board. No route undo is
advertised. It never adjusts times, changes crew, opens a closed day, books an event,
buys a permit or executes a route itself.

The companion provider's `CaptureFactsV1(GameInstance)` extends the fresh marker with
`gameSpeed` and `routeRevisions` (opaque SHA-256 values over each vehicle's identity,
kind, whole schedule and crew). File saves without these fields can be planned;
reviewed writing requires a fresh live snapshot with a revision. Travel without a
live speed uses normal-speed estimates and is labelled accordingly.

The mock supports this route contract for synthetic saves already carrying a fresh
Street Food marker. It preserves the source file and overlays changes only in served
bytes. It validates times/travel but has no game geometry: only the real provider can
resolve legal placement. SDK compilation and synthetic checks do not establish an
in-game smoke test.

## Street Food save metadata

Street Food metadata travels in the existing `/save` bytes. On the main thread the link optionally calls
`FoodTrucks.BigCopilotSnapshot.CaptureV1(GameInstance)`. A compatible session returns
the current schema-1 or schema-2 `foodtrucks:state` JSON without saving the game, settling
takings or incrementing its save counter. The link copies the root and `modData`
and writes the returned string into that copy.

The copy also carries `bigcopilot:street-food-snapshot.v1`, a JSON string containing
`{"status":"fresh"}` or `{"status":"unavailable"}`. It travels in the same bytes
as the game state, including the existing facts hash and portable snapshot.
Clients explicitly mark live inputs: missing metadata on an older link is stale,
whereas a normal saved file needs no live provider. A failed or incompatible provider
preserves the old mod block but cannot claim freshness.

Before moving an unassigned employee, hire preflight calls the optional
`IsCrewV1(GameInstance, string employeeId)`. Reserved crew or unavailable ownership
is refused using the existing `changed` result. There is no writable fleet endpoint.

## Companion save metadata

RLO and current HART Mod Pack reports travel inside the existing `/save` bytes.
The main-thread capture calls the optional pure APIs on the original live instance:

| Provider API | Report key in `modData` | Link marker key |
| --- | --- | --- |
| `RealLifeOverhaul.Companion.CaptureV1(GameInstance)` | `reallife:companion` | `bigcopilot:rlo-snapshot.v1` |
| `HARTModPack.Companion.CaptureV1(GameInstance)` | `hartmodpack:companion` | `bigcopilot:hart-snapshot.v1` |

`CompanionSnapshots` creates one private root and one private `modData` dictionary,
then composes both providers and Street Food into that copy. Each marker is either
`{"status":"fresh","sha256":"<digest>"}` over the exact UTF-8 report string, or
`{"status":"unavailable"}`. Missing, throwing, ambiguous, malformed or clock-mismatched
providers remove their copied retained report. They never alter live `modData` or
trigger save events, and one provider's failure leaves the others usable.

Multiple instances from one assembly are not ambiguous; multiple distinct assembly
objects exposing a provider are. Before publication Link captures again on the main
thread and compares canonical provider identity, version and module data with the
initial capture, excluding only `captured` timestamps. Changed modules or assemblies
retry publication. The report's initial character/day/hour/whole minute must match
the privately copied save clock, alongside the existing session and facts checks.

Clients require matching character/clock identity and, for live or portable
snapshots, a fresh marker and matching digest. Ordinary reports are captured facts,
not proof that the provider remains installed: a same-clock report retained after
removal may be indistinguishable. See [RLO reporting](rlo-companion.md) and
[HART reporting](hart-companion.md). Capture grants no write permission; writes use
the independent fresh ownership query below.

## Building facts (schema 2)

`health.features` advertises `building-facts.v1`. Read `/save`, retain its
`X-Game-Link-Stamp` and `X-Game-Link-Character`, then GET `/facts?stamp=<stamp>`.
The endpoint uses the same origin policy as `/save`; it is read-only and needs no
pairing. It returns 503 before the first snapshot, 409 `stamp_mismatch` if a newer
refresh has replaced it, or this JSON shape:

```json
{
  "schemaVersion": 1,
  "model": "building-values-v1",
  "character": "example-character",
  "build": 3682,
  "stamp": "opaque-refresh-stamp",
  "saveSha256": "64 lowercase hexadecimal characters",
  "buildings": [{
    "street": "ba:street_example", "number": 1,
    "type": "ba:buildingtype_retail", "size": "ba:buildingsize_c", "version": 0,
    "neighbourhood": "ba:neighborhood_industrycity",
    "area": 225, "propertyArea": 75, "capacity": 90, "traffic": 50,
    "marketing": {"reachMultiplier": 1, "strength": 1}
  }],
  "marketingTypes": [{"id": 0, "name": "SmallInternet", "price": 100, "reach": 20}],
  "agencies": [{"street": "ba:street_example", "number": 2, "types": ["SmallInternet"]}]
}
```

The example abbreviates the city and campaign list. `marketingTypes` includes every
registered campaign (excluding the `None` sentinel), with unique nonnegative ids
and names. The supported optimizer uses exactly six enum values, in id order 0–5.
The optional `marketingModel` is `marketing-six-v1`; older snapshots omit it and
use that same model. `area` is the simulation area from
BuildingSizeData; `propertyArea` is the building's `totalSqm`, which renovations
can preserve. `capacity` is the building maximum, distinct from the registration's
equipment-limited `customerCapacity`. Zero is a real maximum; null or -1 is unknown.
`version` preserves the game's integer layout version, including the valid `-1`
sentinel used by residential buildings without a numbered layout.
Building registrations also contribute `effectiveCapacity`, `rent`, `marketingNow`
and `promotionNow` when available to the capture's consistency comparison.

The mod reads runtime definitions and getters on the main thread before serializing,
then repeats that capture before publishing. A changed capture is discarded and
retried. Facts, compressed save bytes, character, stamp and SHA-256 are published
as one immutable Snapshot. HTTP workers only read that snapshot. Clients verify
stamp, character and hash before accepting it, then validate build and character
against the parsed save. An unsuccessful refresh leaves the last good board intact.
The mock serves facts when its input is a portable snapshot; otherwise it retains
the ordinary save-only behavior.

Portable `.bcsave` files contain UTF-8 JSON:
`{"format":"big-copilot-save","version":1,"save":"<base64 gzip hsg>","facts":{...}}`.
This is a dashboard export, not a file to load in the game. The browser's Download
snapshot button, report attachment and local watcher preserve the whole package.
During live processing the browser transfers compressed bytes and facts separately;
it creates this Base64 wrapper only when exporting or attaching a report. Reconnecting
fetches a fresh pair rather than restoring an unpaired cached save.
There is no inferred pairing by filename or address. Ordinary `.hsg` remains supported.
The facts document is bounded to 8 MiB and 10,000 buildings/agencies; malformed,
duplicate, nonfinite or unsupported envelope metadata is rejected rather than silently dropped.
A structurally valid optional calculation catalogue can be unsupported without
rejecting the save. Hash, stamp, character and build checks remain mandatory.

Each `/write/marketing` site can add
`"prediction":{"dailyCost":600,"marketing":53,"total":100}`.
Schema 2 validates the expected daily cost (within half a cent) and exact marketing
and promotion scores against the live plan on **both** dry run and apply. A mismatch
returns the existing `changed` refusal before any site is mutated. Old callers may
omit it. Current clients also compare dry-run answers, so a schema 1 mod can refuse
a visibly different prediction before Apply; only schema 2 enforces the second check.

This model supports changed building values, the existing six campaigns' prices and
reach, multipliers, and agency availability. It does not claim compatibility with an
arbitrary replacement simulation algorithm or a new campaign enum. An unknown
`marketingModel` or a valid changed campaign catalogue makes marketing calculations
unavailable; unrelated building facts and recorded accounting remain usable.
Campaigns still require valid unique identities, finite nonnegative prices/reach,
and agency references to names in the catalogue. The dashboard also withholds
campaign planning if its current calculation disagrees with the promotion in the
save. The native write and mock refuse preview, apply and undo with `changed` when
the live catalogue is unsupported, before indexing or changing campaigns. Unknown
layout geometry has no floor plan.

From mod 0.7.0 the facts also carry an optional `wholesalers` array:
`[{"street":"ba:street_thirdavenue","number":4,"fee":100,"products":["ba:itemname_sodacan"]}]`.
Products come from the live registration's `GetListOfItemsForSale()` (including
layout and seasonal rules), and the fee from `WholesaleStoreSettings`. The snapshot
consistency fingerprint includes them. Older facts may omit the array; the board
then keeps manual planning available but has no supplier product list for orders.

From mod 0.8.1 two optional, independently versioned facts blocks are included.
They are additive to `building-facts.v1`; its facts schema and the portable envelope
version remain 1, while the HTTP contract is schema 5. Older snapshots omit these
blocks. Clients predating schema 5 need an update before connecting to Link 0.8.1. Both
blocks participate in the same before/after capture and save-hash binding.
Each block must be an object with a positive integer `schemaVersion` and a nonempty
string `model`. A supported schema/model must satisfy the fields below. For an
unsupported schema or model, the remaining content is preserved without imposing
the version-1 shape, and consumers withhold the affected calculations. The full
document's size limit, rejection of nonfinite numbers and save-pairing checks still
apply, including to opaque future content.

`vehiclePrices` has shape
`{"schemaVersion":1,"model":"registered-vehicle-wealth-v1","prices":{"roadster:vehicletype_roadster":250000}}`.
The catalogue is read from `VehicleTypeHelper.GetVehicleTypeNames()` and each
registered `VehicleType.price` when `IsMotorVehicle` is true, otherwise zero,
matching the game's bank-wealth calculation. It includes vanilla and mod entries;
handtrucks, flatbeds and scooters remain known even when excluded from wealth.
Values are finite, nonnegative and at most 10¹². Missing types
are unknown, not worth zero. Consumers use this block only for its supported
schema/model and must report incomplete valuation where an owned vehicle has no
known price. An unsupported valid block cannot silently authorize vanilla price
fallback for its unknown economics. A missing block preserves older offline
sources where their prices are known.
An unregistered/null type, failed lookup or invalid wealth value is omitted from
`prices`; it does not prevent the rest of the snapshot from loading. If the type
registry cannot be enumerated, `prices` is empty. The collector always emits the
block, so these failures cannot authorize offline fallback. Entries are sorted
for the before/after consistency comparison; a changed set of available prices
causes the same retry as any other changed fact.

`economy` has shape:

```json
{
  "schemaVersion": 1,
  "model": "economy-capabilities-v1",
  "providers": [{
    "id": "hard-mode-patch", "version": "0.5.0.0", "status": "observed",
    "runningCostsAvailable": true,
    "rules": {"equipmentUtilities": true, "officeIt": false, "factoryDiplomas": true}
  }, {
    "id": "real-life-overhaul", "version": "0.49.0.0", "status": "unavailable",
    "rules": {"operatingCosts": null}
  }]
}
```

Provider versions identify the loaded assemblies; they do not promise supported
arithmetic. Multiple loaded assemblies with the same provider name produce one
provider row with `status:"unavailable"` and null observations; neither assembly's
flags are treated as effective. Its `version` contains the distinct assembly
versions in sorted, comma-separated order. HMP rule booleans are its current **selected options**, read from
`HardModePatch.Core.Rules`, and `runningCostsAvailable` is its public
`RunningCostsPatch.Available` flag. They do not prove an account is connected,
that RLO bills that site, or that factory diploma readiness is satisfied. Unknown
members produce null and `unavailable`; false means the option was observed off.
This legacy capability block leaves RLO `operatingCosts:null`; effective models
come from its independently validated companion modules. Current `HARTModPack`
assemblies have id `hart-mod-pack`, source `hartmodpack:companion`, and null rule
observations in this block. Their requested/effective states belong to the runtime
companion module. A blocked pack never establishes legacy behaviour.
The private HMP diploma readiness method is not called because it can change state.

An empty provider list establishes that none of the three assemblies was loaded at capture.
A missing economy block says nothing about installed or active providers. Retained
save markers, including `hardmodepatch:factory_diplomas_held` and `reallife:careers`,
are historical evidence only. Consumers must withhold affected forecasts or
opening advice when costs or prerequisites are selected or unknown and their
model is unsupported, while keeping observed accounting available. Effective utility
tariffs, IT bills and purchase requirements belong to their respective companion
modules. Provider ids must be unique, rule
values boolean/null, and unknown schema/model versions must not enable forecasts.

### Native economy and new leases

The optional `nativeEconomy` facts block has `version:1`, `model:"native-economy-v1"`,
and independent `itemPrices` and `banks` blocks with `status:ready|unavailable`
and `data` (an array when ready, null otherwise). A ready empty registry is known
empty; unavailable must not fall back to vanilla values.

`itemPrices` rows contain `itemId`, `wholesaleAmount` and `defaultMarketAmount`.
Amounts are invariant round-trip decimal strings from the current registered
`Item.wholesalePrice` field and `Item.DefaultMarketPrice` getter. They include
catalogue edits already made by mods, but exclude later transaction multipliers.
The block declares `basis:"registered-catalogue-before-transaction-multipliers"`,
`gameMarketMultiplierIncluded:false` and `importMultiplierIncluded:false`.
Consumers must apply the relevant game's import, market or contract factors once.

`banks` rows contain `address:{street,number}`, `name`, `capAmount` (decimal string),
`annualRatePercent` (native integer percent), `yearsToPayLoan`, `paybackDays`, and
`interestMultiplier` (decimal string). These are the actual current BankSettings
and game variables. `eligibilityBasis:"native-statements-and-wealth"` describes the
native borrowing calculation; `securedAccountRules:"provider-owned"` when RLO is
loaded means its separate eligibility proof is required. Missing proof is unknown;
it never grants the native baseline. Without RLO this field is `"none"`.

Every building additionally carries `newLease:{version:1,status,data}`. Ready data
contains `rentCents`, `depositCents`, `basis:"native-live-quote"` and
`depositBasis:"native-rent-times-deposit-days"`. Rent calls the actual native market
quote (including installed postfixes); deposit follows the verified native
`CalculateDeposit` body: `CeilToInt((float)dailyRent * daysToCalculateDeposit)`.
Owned properties report zero for both amounts with both `basis` and
`depositBasis` set to `"owned-no-lease"`; this is an ownership observation, not a
market quote. This avoids cache-populating registration getters.
Any later RLO rent/deposit settlement is separate and must come from its owner
module. Existing `rent` remains the signed lease and `signedDepositCents` the
registration's recorded deposit; neither is replaced by the new quote. All these
facts participate in the existing before/after consistency fingerprint.

## Where the mod listens

`http://127.0.0.1:<port>/`, loopback only, never a public interface. The default port
is **8322**; the mod's options panel offers 8322 to 8325. 8321 belongs to Peter's MCP
bridge and 8765 to the Companion mod, so neither is used.

From mod 0.8.3 a defence-in-depth check compares the `Host` header, as does the mock.
The allowlist contains `127.0.0.1:<port>` and `localhost:<port>`: either spelling, any
case, surrounding whitespace ignored, and the port required and equal to the
port this listener bound. On Windows/Mono, `HttpListener` rejects foreign host
names with its own 400 before the mod sees them. A wrong port or any other
disallowed Host that reaches the mod (for example on another runtime) gets
`403 {"error":"host_not_allowed"}` with no `Access-Control-*` headers, before
CORS, `OPTIONS` or any route. A `HEAD` is 403 with no body.
Windows/Mono also rejects `localhost:<port>` with 400 on main (0.8.2) and 0.8.3
alike: a known, pre-existing limitation outside this change's scope. Use
`http://127.0.0.1:<port>`, as the site and watcher already do. They normalize
`localhost` and `[::1]` in a client URL to `127.0.0.1` before the call.

The listener runs only while a city is loaded (`[ModEntryOnCityLoad]`): it starts in
`OnLoadAsync` and stops in `OnUnloadAsync`. A client that gets a connection error
treats it as "the game is not running or no save is loaded".

## What the mod serves

The mod does not model the game. It serializes `SaveGameManager.Current` the way the
game's own save does — `SaveGameSerializationHelper.SerializeBinaryData` is the
template, not a call the mod makes — and serves the resulting bytes: a `.hsg` as the
game would write it, except that a walk on the worker thread can mix two moments a
few hundred milliseconds apart (the game keeps running under it). Clients feed those
bytes to `ba_save.py` unchanged.

The mod serializes on a worker thread of its own, with a private
`SerializationContext` configured like the game's helper — the same policy
(`Player.SaveSystem.SaveGameSerializationPolicy`), the same error policy
(`ErrorHandlingPolicy.ThrowOnErrors`) and `DataFormat.Binary` — so the bytes are
what `SerializeBinaryData` would write. The game keeps running meanwhile. The same
thread gzips the result with `SaveGameSerializationHelper.CompressBytes`. A walk
that throws because the game changed state keeps the previous bytes and retries; two
failed walks with nothing served between them fall back to serializing on the main
thread for this city session, with one more try for the worker after ten refreshes
the fallback ran (one more throw sends it back). A building load, when its option is
on, serializes on the main thread, under the black screen; one that finds a refresh
already in flight is run once the fifteen-second window lifts instead, on whichever
path is on.

A serialization is called a **refresh**. Each successful refresh gets a new **stamp**,
an opaque string; clients compare stamps for equality and never parse them. The mock
and the mod both use `"<day>-<hour>-<unix seconds>"` but nothing may depend on it.
The mod never issues a stamp twice within a city session; across loads that rests on the
clock, so clients must not rely on it.

### When the mod refreshes

- once, a few seconds after the city loads;
- on the frame the player enters or leaves a building (option "Refresh when a
  building loads", **off** by default, a backup: the hourly and game-save refreshes
  make it redundant): the screen is black between the fade-out and the
  fade-in, so the serialize is not seen, and this trigger, like a write's refresh,
  may pass either window below (a refresh already in flight still blocks it; the
  refresh then runs once the fifteen-second window lifts);
- after any game save completes, so the served bytes are never older than the
  player's own save;
- on `POST /refresh`, with a window of its own (below);
- as a floor, every 5 real minutes while attached;
- on every change of the in-game hour, with the option "Refresh every game hour",
  which is **on** by default: while the worker path holds, it costs nothing visible.

A serialize takes a few hundred milliseconds of a worker thread on a 5 MB save, plus
the gzip on the same thread (`busy` covers both), and is not a stall; the mod logs
`serialized in N ms on a worker thread (<trigger>)` on each one,
or `… on the main thread …` for a building load (with that option on) and after it
has fallen back.

**Attached** means a client fetched `/health` in the last 120 seconds. When nothing is
attached the mod refreshes only on the first trigger after a client returns, so an
installed mod costs a player nothing while the board is closed.

A refresh is skipped, and the previous bytes kept, while `SaveGameManager.SavingGameInProgress`
is true or `SaveGameManager.CanSave()` is false (interior designer, placement mode, the
casino boat). Refreshes never overlap: one in flight at a time. The automatic triggers
above run at most one every 15 seconds; a `POST /refresh` needs only 3 seconds since the
last refresh started, whatever started it, while the mod is on its worker-thread path.
After a fallback to the main thread, where every walk is a stall, `POST /refresh` keeps
the 15 seconds until the worker path is tried again. A building load and a write's
refresh may pass either window (never an in-flight one). Mods before 0.4.0 applied the
15 seconds to `POST /refresh` always; clients honour `retryAfter` either way, so
`schemaVersion` stays 1.

## Endpoints

### `GET /health`

Cheap. Reads only fields the main-thread pump caches once a second; never touches game
state from the listener's threads.

```json
{
  "ok": true,
  "schemaVersion": 1,
  "modVersion": "0.1.0",
  "source": "game",
  "build": 3680,
  "runningBuild": 3682,
  "character": "example-character",
  "company": "Example Co",
  "day": 34,
  "hour": 14,
  "minute": 12,
  "cash": 148230.5,
  "stamp": "34-14-1758550000",
  "busy": false,
  "size": 5123456,
  "refreshedAt": "2026-09-22T14:33:20Z",
  "writes": ["uniforms", "imports", "schedule", "hire", "marketing"],
  "features": ["hire.reschedule", "hire.undo"],
  "paired": false
}
```

- `source` is `"game"` from the mod and `"mock"` from the mock.
- `build` is the best-known build number: the running game once `GameVersion`
  answers, otherwise the loaded save's `buildNumberAtLastSave`. A mod before
  0.8.2 can keep the save stamp for the whole session if that stamp was read
  before `GameVersion` answered. Clients from before 0.8.2 still read this field.
  `character` is the loaded character's id (the save folder's name); `company`
  is `GameInstance.SaveGameName`.
- `runningBuild` (mod 0.8.2) is `GameVersion.buildNumber` only. It is `0` until
  that answers, and it is never the save stamp. A mod before 0.8.2 omits the
  key. A client treats a missing or non-positive value as an unknown running
  build and does not promote `build` into it. It does not treat `build` as the
  save's stamp either: that number is whichever one the mod learned first, and
  the save's stamp is the one read from the save. Additive: `schemaVersion` stays 5,
  so a page opened before this field still talks to the new mod.
- `stamp` is `""`, `size` is `0` and `refreshedAt` is `null` until the first refresh
  has finished.
- `busy` is true while a refresh is in flight.
- `cash`, `day`, `hour`, `minute` are the live values for a ticker; they can be newer
  than the served bytes.
- `writes` lists the write kinds this mod accepts (see "Writes" below); a mod before 0.2.0
  sends no `writes`, which a client reads as `[]`. Mod 0.2.0 lists `uniforms`, `imports`,
  `schedule`; 0.3.0 adds `hire`; 0.4.0 adds `marketing`; 0.6.0 adds `rent`; 0.7.0 adds `wholesale`. A client offers a kind only when it
  is listed, and tells the player to update the mod when the kind is missing. `paired` is true only when this request
  carried a token the game approved for its origin, so a poll without one always says
  false. Both are
  additive: `schemaVersion` stays 1.
- `features` (mod 0.4.0 and later) lists what a write kind can do beyond what its version
  of the contract first said; a mod before 0.4.0 sends none, which a client reads as `[]`.
  0.4.0 lists `hire.reschedule` (a `hire` call may carry weeks no hire or move reaches) and
  `hire.undo` (`POST /write/undo {"kind": "hire"}` undoes a hire call). A client asks for
  a feature only when it is listed, and says nothing about a token it does not know.
  0.6.0 adds `rent.undo` (`POST /write/undo {"kind": "rent"}`);
  0.7.0 adds `wholesale.undo`;
  0.9.0 adds `wholesale.edit` (see `POST /write/wholesale`).
  Additive: `schemaVersion` stays 1. A capability is named rather than read off
  `modVersion`, whose numbers may be renamed before a release.

### `GET /save`

The bytes of the latest refresh.

- `200`, `Content-Type: application/octet-stream`, `Content-Length` set,
  `Cache-Control: no-store`, `ETag: "<stamp>"`, `X-Game-Link-Stamp: <stamp>`,
  `X-Game-Link-Day: <day of the bytes>`, `X-Game-Link-Character: <character>`.
- `304` with no body when the request carries `If-None-Match` equal to the current
  `ETag`.
- `503 {"error": "no_save_yet"}` before the first refresh has finished.

Clients name the bytes `<character>-live.hsg` and use `refreshedAt` (or the time of
the fetch) as the file time.

### `POST /refresh`

Asks for a refresh now. No body, but a `Content-Length: 0` header: Mono's
`HttpListener` answers a body-less POST without one with `411 Length Required` before
the mod sees it. Browsers' `fetch` and Python's `urllib` send it; curl does not, so
`curl -X POST -H "Content-Length: 0" …`.

- `202 {"accepted": true, "stamp": "<stamp before this refresh>"}`. The client polls
  `/health` until `stamp` changes and `busy` is false, then fetches `/save`. The mod
  answers within about three seconds: when the game's main thread has not taken the
  request by then (mid-load, a long frame) it is still accepted and runs when the
  thread is free, so a 202 can precede the refresh by a moment. A walk that fails
  after the 202 (the game changed state under it) keeps the previous stamp; the mod
  retries once the fifteen-second window lifts, so the stamp can move only fifteen to
  about thirty seconds later (one window per failed walk; after the second failure
  the main thread takes it). The clients' wait allows that. Clients time out a call
  after five seconds; the mod never holds one longer than that.
- `429 {"error": "throttled", "retryAfter": <seconds>}` within 3 seconds of the last
  refresh starting (15 seconds after a fallback to the main thread, and always before
  mod 0.4.0), or while one is in flight;
  `retryAfter` is what is left of that window, at least 1. The client reads `/health` to
  tell the two apart: in the quiet window (`busy` false) it may build a newer stamp the
  mod already holds; either way it waits out `retryAfter`, asks again, and polls
  `/health` as above.
- `409 {"error": "cannot_save", "reason": "saving" | "placement" | "interior" | "casino" | "other"}`
  when the game refuses; the client shows the reason and keeps the last bytes.
  `"other"` is `CanSave()` false for a reason the mod cannot name, no loaded game
  instance, or the mod itself failing to start the refresh (a thread that would not
  start, a main-thread walk that threw); the failed starts are in the log.
- `503 {"error": "main_thread_unavailable"}` when the mod could not hand the request to
  the game at all (no city is loaded any more). No refresh started. The client says the
  mod did not take the request and keeps the last bytes; it is not "the game is not running".

Every JSON answer, `/health` included, carries `Cache-Control: no-store`: a cached
`/health` would hide a moved stamp.

### Writes

Mod 0.2.0 and later. Three kinds change the game — `uniforms`, `imports`, `schedule` —
and a fourth undoes the last write of a kind. Mod 0.3.0 adds `hire`, which hires candidates,
moves staff between sites and writes their weeks in one call. Mod 0.4.0 lets that call carry
the weeks of sites no hire or move reaches, and undoes it in one step (`features`
`hire.reschedule` and `hire.undo`); before 0.4.0 a hire has no undo. Mod 0.4.0 also adds `marketing`, which sets the marketing
campaigns each site runs, and mod 0.6.0 `rent`, which sets the rent price of buildings the
player owns. The game members each write calls are in
`mod/BigCopilotLink/README.md` ("The game members it uses"), and what the board proposes is in
`docs/dashboard-reference.md`. This section is only the wire.

**Every write** is `POST /write/<kind>` with a JSON body (`Content-Type: application/json`,
at most 256 KiB, a `hire` body at most 2 MiB, else `413 {"error":"too_large"}`) and the header
`Authorization: Bearer <token>`, the token the game issued this browser when the player
approved it (see "Approving a browser" below).

- A request that names the same site, contract or product twice is `400 bad_request`.
- **Approval.** A missing, unknown, expired or forgotten token, or one used from another
  allowed origin than the one it was issued to, answers `401 {"error":"not_paired"}` before
  the body is read (a `Host` off the allowlist is `403 {"error":"host_not_allowed"}`
  before that, and an origin off the allowlist is `403` before the body; see "Where
  the mod listens" and "CORS and the browser"); the page drops its token and asks the game again. Reads (`/health`, `/save`,
  `/refresh`) never need one.
- **Dry run.** `"dryRun": true` in the body runs every check and answers the verdict and
  the values the game would hold, applying nothing. A well-formed, paired dry run normally
  answers `200`, with `"ok": false` and the per-row `error`s when the real write would be
  refused. Ownership refusals below instead answer `409` in every phase. The page runs one when its confirm dialog opens.
- **Apply** (`"dryRun": false` or absent) is all or nothing: every row passes or nothing
  is written.
- **Compare-and-set.** Rows carry `expect`, the value the page read from the bytes. A
  mismatch refuses an apply with `409 {"error":"changed", ...}` (a dry run answers `200`,
  `ok` false, the row's error `changed`); the page refreshes and re-plans. `changed` is
  checked before any rule, after `not_found` (there is nothing to compare without the target).
- **Threading.** The mod runs the whole check-and-apply on the game's main thread. While a
  refresh walk is in flight on the worker thread the main thread holds the write until the
  walk has published; if the write has not started within three seconds it is withdrawn
  and the answer is `503 {"error":"busy"}`: nothing was written. A write that has started
  is always waited for and answered with its result. The page retries after a second, up to
  three times.
- **An apply that changes nothing** still answers `200` with a `stamp` and a refresh, so
  the page's wait ends; it replaces the kind's undo with nothing.
- **After an apply** the mod calls `SaveGameManager.MarkChange()`, shows an in-game
  notification ("Big Copilot updated <what> at <business>"), and starts a refresh that may
  pass either window (never an in-flight one). The answer carries `stamp`,
  the stamp before that refresh; the page polls `/health` until it moves, as after
  `POST /refresh`, and rebuilds from the new bytes. No game save.

**Answers common to every kind**

| Status | Body | Meaning |
| --- | --- | --- |
| `200` | `{"ok": true, "kind", "dryRun", ...}` | Applied, or a dry run's verdict (`ok` false when an apply would be refused) |
| `400` | `{"error":"bad_request","detail":"<what>"}` | Not JSON, a missing or mistyped field |
| `401` | `{"error":"not_paired"}` | No valid token for this origin: ask the game to approve this browser |
| `403` | `{"error":"host_not_allowed"}` | `Host` is not `127.0.0.1:<port>` or `localhost:<port>` (mod 0.8.3). Before the origin check and before any route, including `OPTIONS`. A `HEAD` has no body |
| `403` | `{"error":"origin_not_allowed"}` | An `Origin` off the allowlist (mod 0.3.1 and later; a write got `401` before) |
| `409` | `{"error":"changed","rows":[...]}` | An `expect` no longer holds; nothing written |
| `409` | `{"error":"refused","rows":[...]}` | A rule refused a row (`rows[i].error`); nothing written |
| `409` | `{"error":"mod_owned","owner","task","reasons":[],"effects":[]}` | A competing mod owns or may rewrite the change; nothing written |
| `409` | `{"error":"ownership_unknown","owner","task","reasons":[],"effects":[]}` | Fresh ownership could not be established; nothing written |
| `409` | `{"error":"cannot_write","reason":"saving"}` | An apply while the game is saving or `CanSave()` is false (a dry run skips this check); `reason` as for `/refresh` (`saving`, `placement`, `interior`, `casino`, `other`), and for `hire` also `myemployees` |
| `413` | `{"error":"too_large"}` | Body over 256 KiB (a `hire` body: over 2 MiB) |
| `503` | `{"error":"busy"}` or `{"error":"main_thread_unavailable"}` | Walk in flight past three seconds, or no city loaded |

`rows` in a `409` has the same shape as in the dry run's `200`, so the page renders both
the same way. An address on the wire is `{"street": "<StreetName>", "number": <StreetNumber>}`,
the two fields of the building registration as the save holds them.

#### Fresh mod ownership

Schedule, hire/move/reschedule, wholesale and rent run the optional pure
`RealLifeOverhaul.Companion.OwnershipV1(GameInstance, string requestJson)` on the
main thread during each review, apply and undo, after native validation and before
any mutation. Only a valid `decision:"allowed"` permits the operation. Conditional,
refused and unknown responses refuse without a control-transfer prompt. Refusing
an undo leaves its saved undo record available.

The query is `{schemaVersion:1,operation,phase,targets}`. Each target has `street`
and `number`; phases are `review`, `apply`, `undo`. Schedule targets contain the
full proposed/restored `week` of seven `{day,isOpen,hours,shifts}` records.
`hours` are `{from,to}` intervals and `shifts` have `from`, `to`, `employeeId`,
`itemInstanceId` (nullable). Hire targets also declare `hiring`, `moving`,
`scheduling`; every actual source, destination and independently scheduled site is
checked, including source hours cleared by a move. Wholesale targets have
`contractId`, `action:set|remove`, and the union of before/after `itemIds`, so a
removed managed line cannot disappear from the check. Rent targets contain only the
address, as required by `contracts/rlo/ownership-request.schema.json`. All targets pass before the
first mutation; one refusal rejects the atomic request.

A valid response is `{schemaVersion:1,decision,owner,task,reasons:[],effects:[]}`;
reasons and effects are bounded strings. Null, duplicate keys, malformed fields,
unknown versions, provider exceptions or ambiguous assemblies mean unknown.

For older RLO with no ownership API, Link calls **fresh** `CaptureV1` in that same
phase. Only a ready v1 `features` row with `id:"managers",enabled:false` permits
schedule/hire/wholesale. Scheduling also requires a fresh disabled `company` row
or a complete proposed week containing no open interval before 05:00 or after
22:00; legacy captures cannot establish current permit validity. Incomplete
weeks refuse before invoking either owner API. `enabled:true,running:false` is not permission: managers
may start or recover. Rent requires a corresponding explicit disabled `estate`
observation; an older report missing it refuses. No retained saved report grants
permission. Imports, uniforms, marketing and Street Food routes retain their
existing guards because this ownership contract declares no overlap.

#### Approving a browser

The first write from a browser asks the player in the game, once; the answer is remembered
for that browser across game launches.

1. `POST /pair/request {"name": "Chrome on Windows"}`, no token, from an allowed origin
   (a request with no `Origin`, such as the CLI watcher, is its own origin, shown as "a
   program on this computer"). `name` is the page's own short label for the browser: the
   mod keeps only ASCII letters, digits, spaces and `. , - ( ) / +`, collapses runs of spaces,
   cuts it at 39 characters (and appends `_` if that is one of the game's text keys), and
   uses "a browser" when nothing is left. The mod shows the game's own confirm
   popup (`HudConfirm`), "Allow Big Copilot to change your game?", naming the origin and the
   name, with Allow and Deny, and answers `202 {"requestId": "...", "expiresIn": 60}`.
2. `GET /pair/status?id=<requestId>` answers `{"state": "pending"}`, `{"state": "denied"}`
   (Deny, or the popup dismissed: Escape, opening the phone or the city map), `{"state": "expired"}` (60 s
   without an answer; the mod closes its own popup), or `{"state": "approved", "token":
   "..."}`. The token is 32 random bytes, base64url, and is answered exactly once; later
   polls of an approved request answer `{"state": "approved"}` without it. The page polls
   every second. An unknown id answers `404 {"error": "not_found"}`.
3. The page keeps the token in `localStorage` for its origin and sends it as
   `Authorization: Bearer <token>` on every write.

Refusals of `POST /pair/request`:

| Status | Body | Meaning |
| --- | --- | --- |
| `409` | `{"error":"cannot_pair","reason":"popup_open"}` | The game's confirm popup is already open |
| `409` | `{"error":"cannot_pair","reason":"no_ui"}` | The game has no popup to show right now |
| `409` | `{"error":"cannot_pair","reason":"saving"}` | As `cannot_write`: `saving`, `placement`, `interior`, `casino`, `other` |
| `429` | `{"error":"throttled","retryAfter":<s>}` | A request is already pending, or this origin was just denied or let one expire (10 s, then 30 s, then 120 s on repeats) |
| `403` | `{"error":"host_not_allowed"}` | `Host` is not `127.0.0.1:<port>` or `localhost:<port>`: no popup is shown |
| `403` | `{"error":"origin_not_allowed"}` | An `Origin` off the allowlist: no popup is shown |
| `400` / `413` | `bad_request` / `too_large` | Not JSON, or a body over 4 KiB |
| `503` | `{"error":"busy"}` / `{"error":"main_thread_unavailable"}` | The game's main thread did not take the request within three seconds; no popup was shown |

Rules the mod keeps:

- The popup is never skippable (`allowConfirmationSkip` false), and the mod refuses to call
  it when no popup UI is registered, since the game would then confirm unseen.
- A confirm that lands within one second of the popup opening is taken as a dismissal, not
  an approval: the game also confirms on its Confirm key, which the player may have been
  pressing for something else.
- Approved browsers are stored in `PlayerPrefs` (`BigCopilotLink.approved`) as the SHA-256
  of each token with its origin, name, and when it was made and last used; never the token
  itself. At most 10 are kept (a never-used one goes first, else the one used longest ago); one unused for 90 days expires. The mod's
  options panel has "Forget approved browsers".

#### `POST /write/uniforms`

```json
{"dryRun": true,
 "expect": {"character": "example-character", "company": "Example Co"},
 "sites": [{"address": {"street": "ba:street_secondavenue", "number": 12},
            "skills": ["ba:skill_customerservice", "ba:skill_cleaning"],
            "presetId": null}]}
```

`skills` null (the page's default) means every skill the site's Uniforms window offers, so
the warning cannot come back when the roster changes; a list limits the write to those
skills. `presetId` null means the preset
named "Default", else the first of `GameInstance.employeePresets`; a string names one.

```json
{"ok": true, "kind": "uniforms", "dryRun": true,
 "presets": [{"id": "…", "name": "Default"}],
 "rows": [{"address": {}, "business": "Example Co 2", "presetId": "…", "presetName": "Default",
           "set": ["ba:skill_customerservice"],
           "skipped": [{"skill": "ba:skill_cleaning", "reason": "already_set"}],
           "error": null}]}
```

- `set` is what the write fills (a dry run: would fill): every requested (or, for `skills`
  null, offered) skill that has no uniform yet. A skill with a uniform is skipped as
  `already_set` and never overwritten; a skill the window does not offer is skipped as
  `not_offered`. Neither is a refusal.
- Row `error`: `not_found` (no registration at that address), `not_rented`, `no_business`
  (an empty building), `no_locker` (no item tagged `isuniformlocker`), `no_preset`.
- "Has no uniform yet" is the compare-and-set for each skill. An address alone names a
  building in whichever save is loaded, and the map is the same in every save, so the body
  may also carry `expect`, optional, with `character` and `company` as `/health` named them
  when the page read the bytes it planned from. Mod 0.3.1 and later compare each field
  sent with the loaded game (`characterId`, `SaveGameName`); when one differs, every row
  answers `changed` (before `not_found`) and nothing is written: an apply `409
  {"error":"changed", ...}`, a dry run `200` with `ok` false. A field left out, or
  `expect` absent, is not checked. Additive: `schemaVersion` stays 1, and a mod before
  0.3.1 ignores the field (its parse reads only the keys it knows), so the page sends it
  to every mod.

#### `POST /write/imports`

```json
{"dryRun": true,
 "contracts": [{"id": "<ImportPartnership id>", "activate": true,
                "products": [{"itemName": "ba:item_…", "warehouse": {"street": "…", "number": 3},
                              "amount": 4200, "expect": 3800}]}],
 "order": ["<id>", "<id>"]}
```

- `contracts[].id` is the payload's `contracts[].id`; a product is found by `itemName` and
  `warehouse` among that contract's existing products (a write never adds or removes a
  product). `expect` is the product's `amount` as the bytes had it.
- `activate: true` switches a stopped contract on the way the game's Start does, and turns
  Repeating on with it; on a running contract it changes nothing. `false` leaves the
  running state alone. A write never stops a contract. An amount change keeps Repeating, so a
  running one-off stays one-off; the board offers that edit only beside `wholesale.edit`.
- An amount change on a running contract needs `DeliveryHelper.CanModifyContract` for its
  next delivery, as the game's Cancel does; inside the lock window (Sunday 20:00 to Monday
  08:00) that contract is refused `locked`.
- `order`, optional (null or absent keeps the order): contract ids in the new relative order.
  The mod takes the slots those contracts occupy in `GameInstance.importPartnerships` and
  refills the same slots in the given order; every other contract keeps its place. An id
  that is not a contract is `not_found`.

```json
{"ok": true, "kind": "imports", "dryRun": true, "cash": 148230.5,
 "rows": [{"id": "…", "importer": "…", "active": true, "repeating": true, "reactivated": true,
           "nextDeliveryDay": 36, "nextDeliveryTotal": 23100.0, "error": null,
           "reopens": null,
           "products": [{"itemName": "…", "warehouse": {}, "before": 3800, "amount": 4200,
                         "smart": true, "unitPrice": 5.5, "cap": 5000, "orderedThisWeek": 0,
                         "error": null, "max": null}]}]}
```

- Values are what the contract holds after the write (a dry run: would hold).
  `nextDeliveryTotal` is the game's `NextDeliveryTotal` for the contract as written.
  `unitPrice` is per unit after the importer's discount. `cap` is the importer's weekly cap
  for the item (null when none applies), `orderedThisWeek` what the player's contracts with
  that importer already ordered of it this week.
- Contract `error`: `not_found`, `no_agent` (no purchasing agent, or one who left),
  `locked` (with `reopens: {"day": <game day>, "hour": 8}`), `screen_open` (the BizMan
  plan screen is open on this contract, or the headquarters' purchasing-agent list while
  `order` would reorder it), `no_amounts` (activating a contract whose amounts are all 0,
  or setting every amount of a running one to 0: the game's Start refuses both), `changed`. A contract row's `error` repeats its first
  product error, so a row can be judged without reading its products.
- Product `error`: `not_found`, `no_warehouse`, `backorder` (the item is in a backorder
  market event), `over_cap` (a plain contract's amount above what the importer allows,
  with `max`), `changed`, `bad_amount` (negative or not a whole number). A Smart Delivery
  amount is a stock level, never `over_cap`. `max` is what the importer still allows,
  `max(0, cap - orderedThisWeek)`: urgent orders during the week count against the next
  Monday's delivery, which is the one the amount is for. Inside the lock window the amount can only
  be delivered on the Monday after, when the week's count has reset, so `max` is the full cap
  (a restart, an activation or an edit to a stopped contract alike). `max` ignores the player's other contracts with the same importer and item; the game
  trims those at delivery in plan order.
- Activation lists, as extra product rows, products the request did not name that the
  game's Start would refuse (`no_warehouse`). Rows also carry `reordered` (true when `order`
  moved this contract).

#### `POST /write/schedule`

One business per call: its seven days of shifts are replaced.

```json
{"dryRun": true,
 "address": {"street": "…", "number": 12},
 "expect": "9f86d081",
 "openAllHours": false,
 "days": [{"d": 1, "shifts": [{"f": 8, "t": 20, "employeeId": "…", "itemInstanceId": "…"}]}]}
```

- `d` is the payload's weekday, `scheduleDays[i].day % 7` (1 is Monday, 0 Sunday). A day
  not listed is written empty; all seven are replaced.
- Every scheduled entry needs a workstation `itemInstanceId`, including at a theatre:
  actors use the Dressing Room. The theatre's stationless row holds the stage licensing
  fee and cannot be scheduled; a missing or empty station answers `no_station`.
- A shift's type is the mod's to choose, as the game's schedule screen does
  (`GetWorkShiftType`: cleaning stations get the cleaning type).
- `openAllHours: true` also sets every day open 0 to 24 (`isOpen`, one slot `{0, 24}`), the
  full-cover plan's opening hours.
- A headquarters is refused (`headquarters`): the game ties its shifts to the day's opening
  slot on every open day, and unassigning people there clears their plans and import
  contracts. The board plans no headquarters.
- `expect` is the **shift print** of the business's current shifts (below).

```json
{"ok": true, "kind": "schedule", "dryRun": true, "address": {}, "business": "…",
 "before": {"shifts": 84, "print": "9f86d081"}, "after": {"shifts": 90, "print": "1b4f0e98"},
 "removed": 84, "added": 90, "openedHours": false,
 "leftWithout": [{"employeeId": "…", "name": "Ana Silva"}],
 "warnings": [{"type": "overworked", "employeeId": "…", "name": "…", "d": 3, "hours": 14}],
 "siteError": null, "rows": []}
```

- `leftWithout`: people with a shift here before and none after; the game unassigns their
  work and adds a to-do, as its own screen does.
- `siteError`, the business's own refusal: `not_found`, `not_rented`, `screen_open` (the
  BizMan schedule is open on this business, or an auto-fill is running on it),
  `headquarters`, `changed`. In a `409 refused` the rows lead with `{"error": <siteError>}` (no `d`, `i`); a
  `409 changed` has empty rows.
- Shift `error`s in `rows`, each `{"d", "i" (index in that day's list), "error"}`:
  `not_assigned` (the employee is not assigned to this business), `no_station` (no such item
  here, or not a workstation), `no_skill` (`HasSkillForWorkstation` false), `bad_hours`
  (whole hours, `0 <= f < t <= 24`, `t - f <= 12`), `overlap_person`, `overlap_station`.

**Shift print.** Both sides compute it the same way: the page's payload (`ba_dashboard.py`,
from the bytes) and the mod (from live state). For each entry of the business's
`scheduleDays`, for each of its `workShifts`, one line
`<day % 7>|<startingHour>|<endingHour>|<employeeId>|<itemInstanceId>|<type>`: integers in
invariant decimal, a missing id as the empty string, a missing field at its default (0).
Sort the lines by ordinal string order, join them with `\n`, and take FNV-1a 32-bit
(offset basis `0x811c9dc5`, prime `0x01000193`) over the UTF-8 bytes; the print is eight
lowercase hex digits. No shifts at all is the print of the empty string, `811c9dc5`.
A test vector both sides pin: the two lines
`0|0|12|AAAAemployeeAAAAAAAAAAAA|CCCCcleanCCCCCCCCCCCCCCC|0` and
`1|8|20|AAAAemployeeAAAAAAAAAAAA|BBBBstationBBBBBBBBBBBBB|1` print as `ee01ac86`.

#### `POST /write/hire`

Mod 0.3.0 and later. Hires headhunter candidates and assigns them to a site, moves employees
between sites, and writes the weeks of the sites involved, in one call. From 0.4.0 the same
call may also write the weeks of sites nobody is hired into or moved to or from
(`hire.reschedule`), so the board's whole staffing action is one call, and it has an undo
(`hire.undo`, under "Undoing a hire" below). Everything in "Every
write" above holds, except that a mod before 0.4.0 has no undo for it and a candidate who has left the game's list
is skipped rather than refused (below). The game paths it follows are under "What the mod
does" below, and the members it calls are in `mod/BigCopilotLink/README.md`.

The candidate list is `GameInstance.CandidateEmployeeInstances`. `RecruitmentHelper.GenerateCandidate`
starts a candidate's `hoursUntilExpiring` at 168, and `EmployeeHelper.RunHourly` takes one off every
game hour and removes the candidate at 0; `EmployeeHelper.DiscardCandidate` removes one the same way.
So the bytes' countdown is stale by the save's age: the candidate's presence in the list is the
check (`gone`) and its wage the compare-and-set (`changed`). The call never opens a salary
negotiation (the candidate is hired at their `hourlyWage`), does not read a candidate's `hired` or
`declined` flags, and never lets anyone go; firing stays in MyEmployees.

Why the one action extends this call rather than adding a `/write/staff`: the body, the
checks, the answer and the apply order are this call's already; the change is one parse rule
relaxed (a `sites[]` entry no hire or move touches) and an undo recorded on apply. A client
that does not see the features never sends such a site, so older mods and older pages keep
working as they are.

```json
{"dryRun": true,
 "sites": [{"address": {"street": "ba:street_secondavenue", "number": 12},
            "expect": "9f86d081",
            "openAllHours": false,
            "days": [{"d": 1, "shifts": [{"f": 8, "t": 20, "employeeId": "…", "itemInstanceId": "…"}]}]},
           {"address": {"street": "ba:street_bleecker", "number": 40}, "expect": null, "days": null}],
 "hires": [{"candidateId": "…", "address": {"street": "ba:street_secondavenue", "number": 12},
            "expect": {"wage": 26.5}, "seenHoursLeft": 71}],
 "moves": [{"employeeId": "…", "from": {"street": "…", "number": 7},
            "to": {"street": "ba:street_secondavenue", "number": 12}}]}
```

- `sites`, `hires` and `moves` are all required; any of them may be empty.
- `hires[]`: a candidate (`EmployeeInstance.id` in `GameInstance.CandidateEmployeeInstances`)
  hired and assigned to `address`. `expect.wage` is the candidate's `hourlyWage` as the bytes
  had it; the mod compares it to the cent. `seenHoursLeft` (a number or null, optional) is
  what the page showed; the mod does not check it, since `hoursUntilExpiring` falls every game
  hour, and answers the live value.
- `moves[]`: an employee assigned to `to`. `from` is where the bytes had them, `null` for an
  unassigned employee; it is the move's compare-and-set. `from` equal to `to` is `400`.
- `sites[]`: every address a hire or a move targets, plus any move source whose week the
  page rewrites; before 0.4.0 nothing else (`400`). A target with no `sites[]` entry is `400`.
  From 0.4.0 (`hire.reschedule`) an entry may name any other site with a week (`days` not
  null): a **reschedule-only** site, checked and written like the others. A reschedule-only
  entry with `days: null` would do nothing and is still `400`. A call may hold only
  reschedule-only sites, with `hires` and `moves` empty.
  - `days` has `/write/schedule`'s shape and rules and replaces the site's seven days;
    `expect` is then the site's shift print (a string) and `openAllHours` works as there.
  - `days: null` assigns only and leaves the week as it is; `expect` must then be `null`
    (`400` otherwise). Headquarters and warehouses are always written this way.
  - A shift may name someone this call hires or moves in: they count as assigned to the site
    their hire or move names, and as gone from the site a move takes them from.
- The same candidate or employee twice (across `hires` and `moves`) or one site twice is `400`.
- **Size.** A hire body may be up to 2 MiB, since it carries every touched site's full week;
  every other write 256 KiB. Over that, `413 too_large`. The page measures the body before it
  sends it and refuses one over 2 MiB with its own message.

**What the page sends** (the board's side of the contract, which the mod does not check):

- `days` replaces all seven days, so for a factory or an office the page keeps, in `days`,
  the site's live shifts on stations its plan does not own (drivers, cleaners).
- A move source whose week the page does not rewrite loses the mover's shifts there (the
  game's move clears them, except a delivery driver's; `moved[].shiftsCleared` says how many). The page names that in its
  review before the confirm. It rewrites a source only where its week changes by more than
  the mover's shifts.
- Where the player put a shop on full cover (24/7), its week is cut against 0 to 24 and its
  entry sends `openAllHours: true`; every other entry sends `false`.
- With a mod before 0.4.0 the page sends the weeks no hire or move reaches as
  `/write/schedule` calls, one site after another, after the hire call; none of them can be
  undone with the hire.
- People in training (`EmployeeInstance.trainingSession` set, the game's `IsTraining`) are
  never proposed for a move; the mod would refuse them `in_training`.

**What the mod does, in this order, on one main-thread walk**

1. Every check below, for every row. A dry run stops here.
2. Moves, as the game's MyEmployees "Assign business" mass action does: the person's shifts
   and delivery-driver slot are cleared (`EmployeeHelper.UnassignEmployeeFromAllWorkshifts`,
   which also adds the game's to-do), `CustomerDemandHelper.ReloadCachedFulfilled` at the
   new and the old business, then `assignedAddress` is set.
3. Hires, as the game's "Assign business and hire" mass action does: `assignedAddress` is
   set, then `EmployeeHelper.HireCandidate`. The candidate keeps the same id, leaves
   `CandidateEmployeeInstances`, gets `dayHired`, and a pending salary negotiation with them
   ends accepted.
4. Each `sites[]` entry with `days`: the schedule write's apply, unchanged.
5. `MarkChange()`, one notification ("Big Copilot hired 34 and moved 3"), a refresh. The
   `schedule` kind's undo is cleared if it belongs to a site this call wrote (a move that
   cleared someone's shifts counts as writing the site they left). From 0.4.0 the call's own
   undo replaces the `hire` kind's (below); an apply that changed nothing replaces it with
   nothing, as for every kind.

From 0.4.0 the mod records, before step 2, what the undo will need: the game's day and hour;
the days (shifts and opening hours) of every site with `days` and of every move source where
the mover holds shifts; each mover's business, and whether the move takes a delivery
vehicle or an import contract off them; each candidate's place in `CandidateEmployeeInstances`,
their `candidateInfo`, `assignedAddress`, `dayHired`, `nextSickDay`, complaint state and any
pending salary negotiation's flags.

**Gone.** A candidate the game's list no longer holds (expired, hired or discarded in the
phone since the bytes, or an id that never was one: the mod cannot tell these apart) is
`gone`. Gone never refuses: the hire is skipped, every shift that names them is dropped from
its site's `days` (those hours stay empty) and the rest is checked and applied. A dry run
reports it the same way.

**MyEmployees open.** While the phone's MyEmployees app is open (its candidate list and mass
actions would go stale), an apply answers `409 {"error":"cannot_write","reason":"myemployees"}`
and writes nothing. Unlike `saving`, a dry run checks it too: `200`, `ok` false,
`"blocked": "myemployees"`, so the page can say "Close MyEmployees in the game" before the
confirm.

```json
{"ok": true, "kind": "hire", "dryRun": true,
 "hired": [{"candidateId": "…", "name": "Ada Brandt", "business": "Example Co 2", "wage": 26.5, "hoursLeft": 70}],
 "moved": [{"employeeId": "…", "name": "…", "from": "Example Co 5", "to": "Example Co 2", "shiftsCleared": 4}],
 "skipped": [{"candidateId": "…", "name": "…", "reason": "gone", "hoursDropped": 44}],
 "sites": [{"address": {}, "business": "Example Co 2", "before": {"shifts": 84, "print": "…"},
            "after": {"shifts": 90, "print": "…"}, "removed": 84, "added": 90, "openedHours": false,
            "leftWithout": [], "warnings": [], "siteError": null}],
 "wageAdded": 48.5,
 "rows": []}
```

- `hired` and `moved` are what the call did (a dry run: would do), in request order: every
  hire and move with no row error of its own. `hired[].wage` is the live `hourlyWage`, `hoursLeft` the live
  `hoursUntilExpiring`. `moved[].from` is the business the person leaves (`null` from the
  bench); `shiftsCleared` how many shifts the move clears there. From 0.4.0 that is 0 for
  someone who can drive a delivery vehicle: the game's move (`UnassignEmployeeFromAllWorkshifts`)
  clears no shift of theirs, which stay at the business they leave (a known game behaviour;
  mods before 0.4.0 counted them anyway).
- `skipped[]`: each gone candidate; `name` is null when the mod no longer knows them, and
  `hoursDropped` sums the hours of the shifts dropped for them.
- `wageAdded` is the sum of `hourlyWage` over `hired`, per hour (the page turns it into a day).
- `undoable` (an apply from mod 0.4.0, `hire.undo`): whether the mod kept this call's undo.
  False when the call changed nothing, when the mod could not record what the undo needs
  before it applied (the call still applies; the page then offers no Undo), or when the call
  hired the company's first employee (its undo would refuse: `hire` row below). Absent from a
  dry run and from older mods. A page offers Undo for a 0.4.0 apply only where it is `true`.
- `sites[]`, one per request entry, in request order, with the schedule write's answer fields.
  An assign-only site answers `before` and `after` null and `removed`/`added` 0.
  `leftWithout` does not list people this call moves away. `siteError` repeats the site's
  row error, if any.
- `blocked` is present only as above.
- `rows`: every refusal, each `{"scope", "id" | "address", "d"?, "i"?, "error"}`, moves first,
  then hires, then sites with their shifts, each in request order:

| Scope | Key | Errors, in the order they are checked |
| --- | --- | --- |
| `move` | `id` (employee) | `not_found` (no employee by that id), `changed` (not at `from` any more), `in_training` (the game's move turns a person in training away), `no_skill` (none of the skills the target takes) |
| `hire` | `id` (candidate) | `changed` (wage differs), `no_skill` (none of the skills the target takes) |
| `site` | `address` | `not_found`, `changed` (print, sites with `days` only), `not_rented`, `no_business` (no business name, or `ba:businesstype_empty`: the game's assign filter leaves it out), `headquarters` (`days` not null at a headquarters), `screen_open` (the BizMan schedule is open on it, or an auto-fill is running; assign-only sites too) |
| `shift` | `address`, `d`, `i` | the schedule write's: `not_assigned`, `no_station`, `no_skill`, `bad_hours`, `overlap_person`, `overlap_station`, judged as if the call's moves and hires had happened |

The skills a site takes a person for are the game's assign check: the business type's
`employeePrimarySkills`, plus cleaning where the building `NeedsCleaning`, security guard
where the business type has the `allowtheft` tag, and delivery driver where the building
type's `requiredBuildingSkills` names it. The payload's `hiring.sites[].accepts` is the same
list. The game places any item in any business, so a site can hold a station whose skill it
does not take (a security guard locker in a theatre, a leftover fitness planning board in a
liquor store); the plans leave such a station out and the Staffing block names it
(`unstaffable`), so every hire week is in a role in `accepts`, and the board moves people and
hires candidates only into those. A `no_skill` row then means the board's figures are out of
date.

An apply with any row answers `409` with the rows: `changed` when any row's error is
`changed` (the page refreshes and re-plans), else `refused`. Nothing is written.

Before 0.4.0 a hire has no undo: `POST /write/undo {"kind": "hire"}` answers
`409 {"error":"no_undo"}`, and to let someone go the player uses MyEmployees in the game.
The game's approval popup names hiring among what the board may change.

##### Undoing a hire (mod 0.4.0, `hire.undo`)

`POST /write/undo {"kind": "hire", "dryRun": false}` takes back the last applied hire call of
this city session, **all or nothing**, and only on the game day it was made:

- every week it changed is put back: each site's shifts, and the opening hours of the days
  it opened, where the site still holds exactly what the call left (its print);
- every move is reversed as the game's own move is made: the person's shifts at the site
  they were moved to are cleared, and they go back to the site they came from (or to no
  site, for someone the call took from the bench); the source's week, restored above, gives
  them their shifts there back;
- every hire is reversed quietly, not fired: the person leaves the company and goes back
  into `CandidateEmployeeInstances` at the place they held, with their `candidateInfo`
  (headhunter, agency or job board) and the hours their application had left less the game
  hours since the hire (an application that would have run out meanwhile is gone, as the
  game's hourly expiry would have taken it), their `assignedAddress`, `dayHired`,
  `nextSickDay` and complaint state as before, and a salary negotiation the hire ended open
  again. Their to-dos go; the game rebuilds the idle and unassigned ones for everyone else.

**What it cannot restore**, and never refuses for: a personal goal or achievement the head
count completed, sales made and work done in the minutes they were employed, and those hours
(the game pays wages per hour worked at the day's end, so a hire undone the same day costs
nothing and is never paid). The game's once-only first-employee happiness bonus it cannot take
back either, so a call that granted it is refused (`hire` row below).

**It refuses up front** rather than half-undo, `409 {"error": "changed", "rows": [...]}` with
nothing changed, each row `{"scope", "id" | "address", "error": "changed"}`, when:

| Scope | When |
| --- | --- |
| `day` | the game's day has moved on since the call (the day's wages and the daily run have happened) |
| `site` | its shift print is not what the call left, a day it opened is no longer open 0 to 24, it is no longer rented, or a shift it would put back no longer passes the schedule write's checks (a person moved away, a station sold) |
| `move` | the person is no longer employed, not at the site the call moved them to, in training, driving a vehicle or on an import contract now, or on another HR manager's plan than at the call (`assignedHrManagerPlanId`); the call's move took a delivery vehicle or an import contract off them (the undo cannot give those back); the site they came from is no longer rented or no longer a business; they hold hours at a site whose week the undo does not restore |
| `hire` | the person is no longer employed, back among the candidates, assigned elsewhere, in training or on a training day, on an HR manager's plan, being replaced, poached or complaining, driving a vehicle, a purchasing agent on a contract, or on another wage; they hold hours at a site whose week the undo does not restore; the call hired the company's first employee, and the game's once-only first-employee bonus (`usedHappinessModifiers`) came with it (every hire of that call answers the row) |

A site with BizMan's schedule screen open answers `409 {"error": "refused", "rows":
[{"scope": "site", "address", "error": "screen_open"}]}`, and an apply while MyEmployees
is open `409 {"error": "cannot_write", "reason": "myemployees"}`, as the hire write does.
`409 {"error": "nothing_to_undo"}` when there is none (none applied this city session, or
already undone). A dry run answers the verdict with `200`, `ok` false and the rows.

```json
{"ok": true, "kind": "hire", "dryRun": false, "undo": true, "stamp": "…",
 "hired": [{"candidateId": "…", "name": "Ada Brandt", "business": "Example Co 2", "wage": 26.5, "hoursLeft": 69}],
 "moved": [{"employeeId": "…", "name": "…", "from": "Example Co 2", "to": "Example Co 5", "shiftsCleared": 3}],
 "skipped": [],
 "sites": [{"address": {}, "business": "Example Co 2", "before": {"shifts": 90, "print": "…"},
            "after": {"shifts": 84, "print": "…"}, "removed": 90, "added": 84, "openedHours": false,
            "leftWithout": [], "warnings": [], "siteError": null}],
 "wageAdded": -26.5,
 "rows": []}
```

- `hired`: the people it un-hired, with the business they leave and `hoursLeft` their
  application now has (null when it ran out and they are gone).
- `moved`: each move reversed, `from` the business they leave now and `to` the one they are
  back at (`null`: the bench); `shiftsCleared` the shifts they held where they leave.
- `sites`: one per site whose week it restores, `before` as the undo found it, `after`
  restored; `openedHours` true where it closes hours the call had opened.
- `wageAdded` is minus the wages per hour of those it un-hired.
- Then `MarkChange()`, one notification ("Big Copilot undid the staffing change"), a refresh,
  and the `hire` kind's undo is gone: an undo is not itself undoable.

#### `POST /write/marketing`

Mod 0.4.0 and later. Sets which marketing campaigns each site runs, and sets the site up so
BizMan's Marketing page shows every switch for it. The board's plan, and the game's campaign
rules it follows, are in [Promotion](dashboard-reference.md#promotion).

```json
{"dryRun": true,
 "expect": {"character": "example-character", "company": "Example Co"},
 "sites": [{"address": {"street": "ba:street_secondavenue", "number": 12},
            "on": ["SmallInternet", "SmallBillboard"],
            "was": ["SmallBillboard", "LargeInternet"]}]}
```

- Types are named as the game's enum `Entities.MarketingTypeName` names them: `SmallInternet`,
  `MediumInternet`, `LargeInternet`, `SmallBillboard`, `MediumBillboard`, `LargeBillboard`. Any
  other name is `400`; a name listed twice counts once.
- `on` is the full set of types the site runs after the write. Every other campaign of the
  site is **disabled, never removed**, as the phone's switches do it.
- `was` is the set of types the page read as running (a type runs when at least one of the
  site's campaigns of that type is enabled). It is the compare-and-set: when the game's set
  differs, the row answers `changed`.
- `expect` is the uniforms write's same-save guard, unchanged: a `character` or `company` that
  differs from the loaded game answers every row `changed`, before `not_found`.
- `on` and `was` are both required; one site twice is `400`.

**Which agency.** For each type, the agency the site already has a campaign of that type with
(the enabled one when there are two). Otherwise the first agency, walking the city's buildings
(`BuildingHelper.allBuildings`), whose `MarketingAgencySettings.marketingTypesAvailable` offers
the type. The map is the same in every save: Third Ave 17 sells the three internet types and
Second Ave 5 the three billboards.

**Existing switches any time; new ones only through known, open agencies.** A campaign entry
the site already has (a switch in BizMan) is turned on or off at any time, as the phone does,
whatever its agency. Only a **new** entry needs its agency to be **usable**: a phone contact (an
entry of `GameInstance.Contacts` whose address is the agency's: the player has visited it
once) and open now, by the game's own `BusinessHelper.IsBusinessOpen(reg, -1)`: not
`temporarilyClosed`, today's `ScheduleDay` open, and the current hour inside one of its
opening slots. The mod never adds a contact. A type in `on` that the site has no entry for,
and that no usable agency sells, refuses the row `no_contact` or `agency_closed`, naming the
first agency that sells it, and nothing is written.

**Set-up, on every apply.** It replaces the call and the chat, not the first visit: the site
gets a campaign entry for every type each **usable** agency offers, the ones not in `on`
disabled. An agency that is not usable gets no new entries, and that alone refuses nothing:
the row lists those switches in `waiting`. A
disabled entry costs nothing: billing, reach and the billboards in the world count enabled
campaigns only. After one write BizMan shows the full set of switches for that site's known
agencies, and the player can change them by hand from then on. The write adds no chat
messages.

**Then**, on an apply: `BusinessHelper.UpdatePromotion` for each site, and the game event
`ba:gameevent_newmarketing` once when the write turned any campaign on. The notification
reads "Big Copilot updated marketing at <business>".

```json
{"ok": true, "kind": "marketing", "dryRun": true,
 "rows": [{"address": {}, "business": "Example Co 2",
           "before": {"on": ["LargeInternet", "SmallBillboard"], "dailyCost": 1000.0,
                      "promotion": {"trafficIndex": 40, "marketing": 53, "total": 77}},
           "on": ["SmallInternet", "SmallBillboard"], "dailyCost": 600.0,
           "promotion": {"trafficIndex": 40, "marketing": 50, "total": 75},
           "turnedOn": ["SmallInternet"], "turnedOff": ["LargeInternet"],
           "entriesAdded": ["SmallInternet", "MediumInternet", "MediumBillboard", "LargeBillboard"],
           "campaigns": [{"type": "SmallInternet", "agency": {"street": "ba:street_thirdavenue", "number": 17},
                          "enabled": true}],
           "waiting": [{"type": "MediumBillboard",
                        "agency": {"name": "CityAds", "address": {"street": "ba:street_secondavenue", "number": 5}},
                        "opens": {"day": 36, "hour": 8}}],
           "error": null, "agency": null, "opens": null}]}
```

- `before` is the site as the game holds it: the running types, `dailyCost` (the game's
  `GetDailyMarketingExpenses`, $ a day) and `promotion` as the registration stores it.
- `on`, `dailyCost` and `promotion` are the site after the write. After an apply `promotion` is
  what `UpdatePromotion` wrote; a dry run answers the mod's reckoning of the same formula
  (`GetMarketingEfficiency` over the planned set, then `UpdatePromotion`'s total), so the page
  can hold it against its own plan.
- `turnedOn` and `turnedOff` are the types whose running state the write changes.
- `entriesAdded` lists the types the set-up adds as entries (disabled unless in `on`).
  `campaigns` is every entry of the site after the write, in enum order, with its agency and
  `enabled`.
- `waiting` lists, in enum order, the switch entries the set-up would add but skipped because
  no agency that sells the type is usable now: a type the site has no entry for and that is
  not in `on`. Each names the first agency that sells it and `opens` as for `agency_closed`
  (null when that agency is not a contact, or is temporarily closed). It is the game's own
  answer to "why is this switch missing", so the page need not guess from its clock. Empty
  when nothing was skipped, on every refused row, and on every undo row (an undo adds no
  entries). Additive: `schemaVersion` stays 1.
- Row `error`, in the order checked: `changed` (another save, as above), `not_found` (no
  registration at that address), `changed` (`was` differs from the game), `not_rented`,
  `no_business` (no business, or `ba:businesstype_empty`), `no_promotion` (the building type
  has no `hasmarketingpromotion` tag, so the game never scores its campaigns: a warehouse or a
  factory), `no_agency` (no agency in the city offers a type in `on`), then, for the first
  type in `on` (in type order) that needs a new entry and that no usable agency sells,
  `no_contact` (its first seller is not a phone contact) or `agency_closed` (a contact,
  closed now). Switching an existing entry never answers either. A type outside `on` that no agency offers gets no
  entry and is no error. A refused row answers `before`, and `on`, `dailyCost` and
  `promotion` as they are now, with every list empty.
- `agency` and `opens` are on every row, null except for those two errors:

  ```json
  {"error": "no_contact",
   "agency": {"name": "CityAds", "address": {"street": "ba:street_secondavenue", "number": 5}},
   "opens": null}
  {"error": "agency_closed",
   "agency": {"name": "CityAds", "address": {"street": "ba:street_secondavenue", "number": 5}},
   "opens": {"day": 36, "hour": 8}}
  ```

  `opens` is the next whole hour, after the current one, at which the agency is open by its
  registration's `scheduleDays` (the weekday of a game day is `(day - 1) % 7 + 1`, Monday 1 to
  Sunday 7), looking eight days ahead; null while it is `temporarilyClosed` (nothing says until
  when) or with no opening in that time.
- An apply with any row error answers `409` with the rows, `changed` when any row's error is
  `changed`, else `refused`. Nothing is written.
- **An apply that switches nothing** (every site already runs its `on`) still does the set-up,
  answers `200` with a stamp, and leaves nothing to undo.
- **Undo.** `POST /write/undo {"kind": "marketing"}` puts back the enabled flag of each campaign
  the last marketing write switched, where it still holds what the write left; a campaign the
  write added and turned on is disabled again. The entries the set-up added stay, since they
  cost nothing. An undo only switches existing entries, so it never looks at the agency: it
  goes through whether the agency is a contact or open. A campaign switched by hand since (or
  gone) answers `changed` for its site, and nothing is undone (a dry run `200` with `ok`
  false, an apply `409 changed`); the undo stays available. The answer is the write's, with `"undo": true`, `before` the state the undo
  found, and `entriesAdded` empty.

#### `POST /write/rent`

Mod 0.6.0 and later (`writes` lists `rent`, `features` lists `rent.undo`). Sets the rent price
a m² of buildings the player owns, exactly as BizMan's Real estate page does it
(`RealEstateSettings.ApplyNewRent`): the new price waits in `pendingPricePerSqm` and the game
copies it into `pricePerSqm` seven daily ticks later. The rules are in
[Real estate](dashboard-reference.md#real-estate).

```json
{"dryRun": true,
 "expect": {"character": "example-character", "company": "Example Co"},
 "items": [{"address": {"street": "ba:street_twelfthstreet", "number": 24},
            "pricePerSqm": 3.73,
            "expect": {"pricePerSqm": 3.74, "pendingPricePerSqm": 0}}]}
```

- `items` lists one entry of the game's `realEstate` (a building the player owns) per row;
  one building twice, or no item at all, is `400`. `pricePerSqm` is the asked price, $ a m² a day, a finite number
  above 0 (else `400`).
- `expect` on an item is the compare-and-set: the building's `pricePerSqm` and
  `pendingPricePerSqm` as the page read them from the bytes (`0` for a building whose price was
  never changed). Both are required and compared to the cent (within half a cent): the game
  holds them as floats.
- `expect` on the body is the uniforms write's same-save guard, unchanged: a `character` or
  `company` that differs from the loaded game answers every row `changed`, before `not_owned`.

**What the game holds after it.** With `m` the building's daily market rent a m²
(`Building.GetBuildingDailyMarketRentPerSqm()`), the price is clamped to BizMan's slider,
`min = round(0.8·m, 2)` to `max = round(1.2·m, 2)`, and rounded to the cent. An item whose
result equals the building's current `pendingPricePerSqm` changes nothing, as BizMan's Apply
button stays off then: its row says `"set": false` and the seven days are not restarted. Any
other item sets `pendingPricePerSqm` to the result and `daysUntilUpdatingPricePerSqm` to 7,
also when the result equals the current `pricePerSqm` (which cancels a pending change, as the
slider does). `pricePerSqm` itself is never written, occupancy is not touched, no money moves,
and the game raises no event. An open BizMan Real estate page shows the old value until it is
opened again.

```json
{"ok": true, "kind": "rent", "dryRun": true, "day": 329,
 "rows": [{"address": {"street": "ba:street_twelfthstreet", "number": 24},
           "before": {"pricePerSqm": 3.74, "pendingPricePerSqm": 0, "daysUntilUpdatingPricePerSqm": 0},
           "pricePerSqm": 3.74, "pendingPricePerSqm": 3.73, "daysUntilUpdatingPricePerSqm": 7,
           "asked": 3.73, "clamped": false, "set": true, "appliesOnDay": 336,
           "marketRentPerSqm": 3.7352, "min": 2.99, "max": 4.48, "totalSqm": 1820,
           "error": null}]}
```

- `day` is the game day the answer was made on (`TimeHelper.CurrentDay`).
- `before` is the building as the game holds it. `pricePerSqm`, `pendingPricePerSqm` and
  `daysUntilUpdatingPricePerSqm` are the building after the write (a dry run: after an apply
  made now).
- `asked` echoes the item's price; `clamped` is true when the slider's range moved it.
- `set` is true when the apply writes this building (false: unchanged, as above).
- `appliesOnDay` is the day the pending price takes over, `day + daysUntilUpdatingPricePerSqm`
  after the write; null when no price is pending (`daysUntilUpdatingPricePerSqm` 0).
- `marketRentPerSqm`, `min`, `max` are the game's own figures for the building, so the page
  can hold them against its model; `totalSqm` is the entry's.
- Row `error`, in the order checked: `changed` (another save, as above), `not_owned` (no
  `realEstate` entry at that address: a building the player does not own), `changed` (an
  `expect` price differs from the game's by half a cent or more), `villa` (a Hamptons villa,
  `Building.IsHamptonsHouse()`, BuildingSize `ba:buildingsize_t`: the game hides its rent and
  pays none). A refused row answers `before` and the after-fields as they are now, `set` false,
  `appliesOnDay` as now. On `not_owned` and on a row of another save there is no building to
  read: `before`, the after-fields, `appliesOnDay`, `totalSqm`, `marketRentPerSqm`, `min` and
  `max` are null.
- An apply with any row error answers `409` with the write's whole answer (`ok` false, `kind`
  `rent`, `dryRun` false, `day`, the rows as refused rows) plus `error`: `changed` when any row's error is
  `changed`, else `refused`. Nothing is written.
- **An apply that sets nothing** (every item already pending at its price) answers `200` with a
  stamp, shows no notification, and leaves nothing to undo (an earlier rent write's undo is
  gone). An apply that sets any reads "Big Copilot set new rent at <n> building(s)" in the game.
- **Undo** (`rent.undo`). `POST /write/undo {"kind": "rent"}` puts back `pendingPricePerSqm`
  and `daysUntilUpdatingPricePerSqm` of every building the last applied rent write set. It holds
  only while each of them still holds exactly what the write left: the pending price it wrote, 7
  days (no daily tick since), and the same `pricePerSqm`. A building changed since in BizMan, sold,
  or a game day later answers that row `changed`, and nothing is undone (a dry run `200` with `ok`
  false, an apply `409 changed`); the undo stays available until the next rent write replaces
  it, so in practice an undo lasts until midnight in the game. The answer is the write's with
  `"undo": true`, `before` the state the undo found and the after-fields what it restored;
  `asked` is the price restored and `clamped` false.

#### `POST /write/wholesale`

Mod 0.7.0, schema 3, `writes` includes `wholesale`. Places a regular delivery
for one shop and one wholesaler, either repeating weekly or once. The dashboard
checks the order and applies it from one click; an unsuccessful check or a retry
requires another explicit placement. Normal browser pairing is still required.

```json
{"dryRun":true,
 "expect":{"character":"abc","company":"Example Co"},
 "snapshot":"34-14-1234567890",
 "address":{"street":"ba:street_secondavenue","number":10},
 "supplier":{"street":"ba:street_thirdavenue","number":4},
 "mode":"weekly",
 "items":[{"item":"ba:itemname_sodacan","amount":810}]}
```

- `mode` is `weekly`, `once` or, with `wholesale.edit`, `edit`; `items` has 1–200 unique
  product names and whole unit amounts from 1 to 1,000,000, or from 0 in `edit`. `expect` requires both identity fields.
- `snapshot` is the stamp of the bytes used to build the board, not a later health
  stamp. It must still equal the mod's current snapshot stamp.
- A successful dry run returns an opaque `quote`. Apply repeats the request with
  `dryRun:false` and that `quote`. The mod recomputes it from the snapshot, day,
  live contract before/after, price and the destination's other wholesale contracts.
  Missing or changed quotes refuse the entire apply. A replay after success fails
  its snapshot check; the client does not resend an uncertain apply.
- Both phases require a rented business that accepts wholesale deliveries, business
  storage, a wholesaler in the phone's contacts, and that wholesaler open **now**.
  A visible BizMan Deliveries screen blocks changes. Live product eligibility,
  remaining weekly limits, backorders and shortages are checked without reducing
  quantities silently. The mod does not add contacts.
- The game has one contract per destination/wholesaler pair. `weekly` can create or
  update it. An active one-off or urgent order blocks replacement; products already
  on another active weekly contract also block it. A weekly contract with positive
  amounts for products outside the request is refused, so restarting it cannot
  silently order unlisted products. `once` requires a new or inactive contract and
  clears its old amounts, retaining delivery counters.
- `edit` (mod 0.9.0, `wholesale.edit`) changes the running contract of that pair in place,
  weekly or one-off, and keeps its Repeating setting and delivery counters. `items` names every
  product the contract orders: 0 removes that product, a new name adds one, and a positive
  product left out is refused `other_products` rather than dropped. All zeros is `no_amounts`:
  a whole order is cancelled in BizMan. No contract is `no_contract`, a stopped one `stopped`
  (it is never started again) and an urgent one `urgent`. Removed and unchanged products skip
  the eligibility, limit, backorder and shortage checks, as they do in BizMan. An older mod
  answers `edit` with `400`.
- Changed orders start at `DeliveryHelper.GetNextDeliveryDay()`: Monday 08:00,
  with the game's Sunday 20:00–Monday 08:00 cut-off. The game may therefore schedule
  the following week. This endpoint never rushes a delivery. An unchanged weekly
  order keeps its existing date. A locked imminent contract cannot be edited.
- Creating an order charges nothing immediately. `cost` is the live expected price
  including delivery; the game handles payment and stock when delivery runs.

Success (`dryRun` matches the request):

```json
{"ok":true,"kind":"wholesale","dryRun":true,"quote":"opaque",
 "rows":[{"address":{"street":"ba:street_secondavenue","number":10},
          "supplier":{"street":"ba:street_thirdavenue","number":4},
          "supplierName":"Wholesaler","error":null,"set":true,
          "nextDeliveryDay":36,"hour":8,"repeating":true,"cost":1720,
          "items":[{"item":"ba:itemname_sodacan","amount":810}]}]}
```

`set:false` means the order already matches. A refused dry run is HTTP 200,
`ok:false`, with one row error. A refused apply is HTTP 409 with root `error` equal
to `changed` for a stale identity, snapshot or quote, otherwise `refused`.
Other row codes are `not_rented`, `not_supported`, `supplier_missing`, `no_contact`,
`supplier_closed`, `screen_open`, `no_storage`, `duplicate_contracts`, `active_order`,
`locked`, `other_products`, `product_unavailable`, `other_contract`, `over_cap`,
`backorder` and `shortage`, and for `edit` also `no_contract`, `stopped`, `urgent` and
`no_amounts`. No partial write occurs.

`features` includes `wholesale.undo`. `POST /write/undo {"kind":"wholesale"}`
removes a newly created contract or restores the prior contract, including product
amounts, delivery counters, flags and date. It requires the same game day, the
contract state left by apply (from mod 0.9.0 the empty product rows BizMan adds when it shows
a contract do not count), an unlocked contract and a closed Deliveries screen.
It may undo after the wholesaler closes. The usual `nothing_to_undo` applies after
undo or city reload; an edited or delivered contract returns `changed`. The response
has `undo:true` and one row; undo does not quote a purchase cost, and a removed
contract has no delivery fields.

The mock keeps wholesale contracts in memory, like imports; it does not patch
`/save` bytes. `POST /debug/config` accepts `wholesaleTerms`, keyed by supplier
`street#number`, with `fee`, optional `storage`/`limitsDisabled`, and `products`
keyed by item name (`price`, `cap`, `backorder`, `shortage`). Defaults use catalogue
prices, zero delivery fee, and a simulated limit of 1,000,000 units. These replace
runtime facts unavailable in save files; they are not the game's real limits.

#### `POST /write/undo`

```json
{"kind": "imports", "dryRun": false}
```

Restores what the last applied write of that kind changed, in this city session, where
the target still holds what that write left there: uniforms only on the skills it set and
still holding its preset; imports the amounts, running state, Repeating, urgent flag, next
delivery day and plan order; the schedule the shifts and, when it opened them, the
opening hours, after checking the restored shifts as a write would (a person moved away
or a station sold since answers `changed`); marketing the enabled flags its write switched;
rent the pending price and its seven-day counter (on the same game day only; see "POST
/write/rent").
Answers like the write it undoes, with `"undo": true`: uniforms list the
skills it cleared in `set`; imports and schedule answer `before` as the state the undo
found and the values as they now stand;
`409 {"error":"nothing_to_undo"}` when there is none; `409 {"error":"changed"}` when the
game has moved on; `409 {"error":"no_undo"}` for `"kind": "hire"` from a mod before 0.4.0,
which never undoes a hire (from 0.4.0: "Undoing a hire" above). An undo is not itself undoable; a new write of the kind replaces what
undo would restore. One board per game: with two boards writing the same kind, an undo
restores whichever write came last.

### Anything else

`404 {"error": "not_found", "endpoints": [...]}`. The current mod lists `/health`, `/save`,
`/refresh`, `/pair/request`, `/pair/status`, `/write/uniforms`, `/write/imports`,
`/write/schedule`, `/write/hire`, `/write/marketing`, `/write/rent`, `/write/wholesale`,
`/write/streetFoodRoute` and `/write/undo` (`EndpointsJson` in `LinkHttpServer.cs`). It also
serves `GET /facts` (above), which that list omits: the list is a discovery aid, not the set of
accepted routes. Earlier mods listed fewer: 0.1.0 `/health`, `/save`, `/refresh`; 0.2.0 added
`/write/uniforms`, `/write/imports`, `/write/schedule`, `/write/undo`, `/pair/request`,
`/pair/status`; 0.3.0 `/write/hire`; 0.4.0 `/write/marketing`; 0.6.0 `/write/rent`.
Methods other than the ones above answer `405`.

## Overload and pending work

The mod admits at most eight outstanding work requests and four read requests.
Two dedicated readers serve `/health`, `/save` and the other reads independently
of work requests waiting for the game's main thread. When admission or the
32-item external main-thread queue is full, an allowed origin receives
`503 {"error":"busy"}` with `Retry-After: 1` and readable CORS headers. An
unapproved origin still receives 403 on actual requests (its preflight receives
204 without CORS permission). A `Host` off the allowlist is refused with
`403 {"error":"host_not_allowed"}` before admission, so it never receives `busy`
or a preflight. HEAD refusals have no body; OPTIONS
preflights for an allowed Host remain available even when both admission pools are full.

The dispatcher runs at most eight queued actions per frame, checking a two
millisecond budget between actions. An individual game operation cannot be
interrupted midway. Frame and interval callbacks still run, and save completion,
post-write refresh and listener restart each have a reserved, coalesced internal
slot that external requests cannot consume.

Stopping the listener or unloading the city cancels pending work. A withdrawn
write or approval request cannot execute later or in a different city. An already
started write returns its actual result, preserving the existing withdrawal
contract; overload does not turn a completed write into a false refusal.

## CORS and the browser

The web app runs on `https://bigcopilot.com` and fetches `http://127.0.0.1:<port>`.
Two things make that work.

**The mod answers CORS for an allowlist of origins.** When the request carries an
`Origin` header the mod compares it with the allowlist; on a match every response
carries:

```
Access-Control-Allow-Origin: <that origin>
Vary: Origin
Access-Control-Expose-Headers: ETag, X-Game-Link-Stamp, X-Game-Link-Day, X-Game-Link-Character, Retry-After
```

A preflight `OPTIONS` answers `204` with those headers plus:

```
Access-Control-Allow-Methods: GET, POST, OPTIONS
Access-Control-Allow-Headers: Authorization, Content-Type, If-None-Match
Access-Control-Max-Age: 600
Access-Control-Allow-Private-Network: true     (only when the request carried
                                                Access-Control-Request-Private-Network: true)
```

Before that allowlist, mod 0.8.3 compares `Host` (see "Where the mod listens").
A `Host` that is not `127.0.0.1:<port>` or `localhost:<port>` is
`403 {"error":"host_not_allowed"}` for every method, including `OPTIONS` and
`HEAD` (`HEAD` has no body), with no `Access-Control-*` headers. The origin
allowlist is not consulted for that request.

An `Origin` that is not on the list is turned away before the mod does any work: every
method but `OPTIONS` answers `403 {"error":"origin_not_allowed"}` (a `HEAD`, `403` with
no body), without any `Access-Control-*` headers, so the browser blocks even that. A
preflight from it answers `204` without the headers above, which the browser refuses.
Mods before 0.3.1 did the work (a `/refresh` serialized, a `/save` sent the bytes) and
only withheld the headers; `/pair/request` alone already answered `403`. A request with no `Origin` (curl, the CLI watcher) and an allowed `Host` is served
as is.

The allowlist: `https://bigcopilot.com`, `https://www.bigcopilot.com`, and any
`http://127.0.0.1:<port>` or `http://localhost:<port>` (the local watcher and a local
`build_web.py` preview). Nothing else, ever: the bytes are the player's whole company.

**The browser asks the player once.** Chrome and Edge from version 142 gate a fetch
from a public HTTPS page to loopback behind a site permission prompt. The page must be
HTTPS (it is) and should annotate the call:

```js
fetch(url, {targetAddressSpace: "loopback"})
```

Chrome 145 introduced `"loopback"`; earlier versions know `"local"`; browsers that
know neither throw a `TypeError` on an unknown value. The client therefore tries
`"loopback"`, then `"local"`, then no annotation, remembering which one worked for the
session. Once granted, the permission also lifts mixed-content blocking for the
loopback request. Firefox treats loopback as secure and does not prompt. Safari is
unverified.

## The clients' loop

1. `GET /health`. A connection error means the game is not there: say so, keep the
   last board, retry on the next poll or on Update. The page instead switches to the
   save folder it remembers, when it has one (step 6).
2. Only a `200` with a JSON object is judged: any other status, or a `200` whose body
   is no JSON object, means the mod is there and not ready (or something else held the
   port for a moment) and is waited out like `busy`, for a bounded time (the page
   thirty seconds, the CLI ten answers), after which the client says the address
   answers but not as the mod; a wait in which any answer was health blames the save
   the mod has not produced, never the port. On a health object with no
   `schemaVersion`, say the same about the port; with one this client does not know,
   stop and say which version it needs.
3. If `stamp` differs from the stamp of the board on screen and `busy` is false,
   `GET /save` with `If-None-Match` and build from the bytes. While watching, after a
   build the page takes step 1 once more at once, so a refresh that landed while it
   built is read now, not on the next watch. Once only: a build that look starts leaves
   the rest to the watch.
4. Update means `POST /refresh`, then step 1 until the stamp moves (the page asks every
   250 ms, which the mod answers from its cache). A `429` is handled as that answer
   says above: the page builds a newer stamp the mod already holds, then still asks
   again once the window lifts, so Update ends on a refresh taken after the click.
5. Watching means step 1 every 30 seconds while the page is visible, which also keeps
   the mod attached. A watcher that meets ten answers in a row that were never health,
   or a health object that is not this client's version, says so once under the board
   it keeps, and withdraws that the moment a health answer of its version arrives.
6. The page only, with a save folder remembered in the browser: when the game cannot be
   reached, a read finds no save or never meets health, or the mod speaks another
   version, the page reads that folder instead and stops the link's reads and writes.
   This applies to the first read, Update and the watcher alike. Its note says the board
   is the local save and keeps any reason the player can act on (the version, the port,
   a browser blocking loopback). The link is not tried again on its own: the player
   chooses Link running game, and the next visit starts from the link as before. Without
   a remembered folder, or in a browser without folder handles, steps 1 and 5 stand.
   Nothing on the wire changes.

## The mock

For ownership regression tests, `POST /debug/config` accepts `modOwnership`.
Null is the default (no simulated competing provider); this never reads installed
mods or treats a retained report in the save as authority. A current synthetic API
policy is:

```json
{
  "modOwnership": {
    "providerPresent": true,
    "api": "v1",
    "response": {"schemaVersion": 1, "decision": "allowed", "owner": "rlo", "task": "rota", "reasons": [], "effects": []},
    "rules": [{"operation": "hire", "phase": "apply", "address": {"street": "ba:street_test", "number": 1},
      "response": {"schemaVersion": 1, "decision": "conditional", "owner": "rlo", "task": "rota", "reasons": ["manager-task"], "effects": ["manager-rewrite"]}}]
  }
}
```

Every applicable rule must allow every touched target. Change the policy between
review, apply and undo to exercise fresh decisions. An invalid response means
`ownership_unknown`; a refusal occurs before the first mutation and retains undo.
The bounded `Link.ownership_queries` trace is available to synthetic tests.
The optional Python test callback `ownership_provider(query)` returns a current
policy each time; no installed RLO entrypoint is invoked.

`api:"legacy"` instead uses `captureStatus:"fresh"` plus `report` containing the
complete synthetic RLO envelope. Its character/day/hour/whole minute must match
the mock's current state and the ready v1 features data must prove
`managers.enabled:false` (or `estate.enabled:false` for rent). Missing proof,
stale clock, unavailable capture or `enabled:true,running:false` refuse. Scheduling
also requires fresh `company.enabled:false` or a complete proposed week with no
open interval before 05:00 or after 22:00; legacy reports cannot prove a current
late-opening permit. The same rule applies to scheduling embedded in hiring and
to undo. This
explicit configured result simulates a fresh native capture; merely supplying an
old report in `/save` never enables the policy. Reset clears the policy and trace.


```
python tools/game_link_mock.py <save.hsg> [--port 8322] [--character ID] [--company NAME]
```

Serves the file with this contract, `source: "mock"`. `POST /refresh` and a change of
the file's modification time both re-read it and issue a new stamp, so pointing the
mock at the game's own autosave folder gives a live-looking link without the mod.
`POST /refresh` is throttled as the mod's is on its worker path, 3 seconds since the
last refresh (the mock has no main-thread fallback).
`--throttle`, `--refuse <reason>` and `--schema <n>` exercise the clients' error paths.
For the writes, `--refuse-write <error>[:<detail>]`, `--busy-writes <n>` and `--writes <kinds>`
do the same; `--features <list>` names what `/health` lists as `features` (by default
`hire.reschedule,hire.undo,rent.undo`, as mod 0.6.0; `""` for an older mod, whose hire call then refuses
a reschedule-only site with `400`, whose hire undo answers `no_undo` and whose default `writes`
leave out `marketing`), and for `hire`, `--hire-gone <candidateId>` (repeatable) makes a candidate gone
and `--myemployees` opens the phone's MyEmployees app. For `schedule` and `hire`,
`--screen-open <street>:<number>` (repeatable) opens BizMan's schedule screen on a site: a
write touching it answers the site error `screen_open`, in the mod's order, for assign-only
hire sites too and in dry runs. `POST /debug/config` changes all of
these while the mock runs (`refuseWrite`, `busyWrites`, `writes`, `features`, `hireGone`, `myEmployees`,
`screenOpen` as a list of `{street, number}`, `character` and `company` for another save
loaded under the same bytes, `reset`), and `GET /debug/writes` lists the applies. The mock never rewrites the file: an
apply is kept in memory over the bytes, so a later write sees it, but `/save` still serves the
file as it is. For `hire` it reads the candidates from the save's
`CandidateEmployeeInstances`, and what a site takes a person for from the business type,
through the payload's own table (`ASSIGN_SKILLS` in `ba_dashboard.py`, read from the game's
type data), so a warehouse takes drivers only. For a type that table does not know, the
site's stations stand in. The mock takes a hire body up to 2 MiB and every other write up to
256 KiB, as the mod does. Its hire undo keeps what the mod keeps and refuses as the mod does
where the bytes can tell (`day` from `/debug/config` `day`, a site's print, a person
moved or hired since by another apply, `screen_open`, `myemployees`); a hire it undoes goes
back among the candidates it serves, and the moves and weeks come back as they were.
For `marketing` it holds the city's two agencies as a table (Third
Ave 17: the internet types; Second Ave 5: the billboards), reads each site's campaigns, the
phone's contacts (`Contacts`, by `streetName` and `streetNumber`) and each agency's
`scheduleDays` and `temporarilyClosed` from the save, and judges opening hours at its own
clock (`day` and `hour` as `/health` reports them, set by `--day`, `--hour` or
`/debug/config`). It works out the promotion with the board's own model (`marketing_score` in
`ba_dashboard.py`, over `ba_buildings.json`): a site the building table does not know answers
`promotion` null, and `no_promotion` is a building type the model has no reach multiplier for
(a warehouse, a home). `--agency-closed`, `--agency-open` and `--no-contact
<street>:<number>` (repeatable), or `/debug/config` `agencyClosed`, `agencyOpen` and
`noContact` as lists of `{street, number}`, force an agency closed (it then opens the next day
at 8), open, or out of the phone's contacts; as in the game, only new entries look at them. `--refuse-write refused` answers a marketing
apply `agency_closed` at CityAds by default.
For `rent` it reads the save's `realEstate` entries and works out each building's market rent a
m² from `ba_buildings.json` (type, neighbourhood, traffic) and the game's constants (build 3682),
so `min` and `max` can differ from the game's by a cent at an exact half; a building the table
does not know answers `not_owned`, and a villa is size `T`. An apply's pending prices and
counters are kept in memory and written into the save `/save` serves (the realEstate entries'
`pendingPricePerSqm` and `daysUntilUpdatingPricePerSqm`, patched in place; an undo puts them back,
a `/debug/config` reset reads the file afresh, and a newer save file on disk drops them with
their undo), so the board sees them as it would the game's next
save; the other writes stay in memory only. The mock never counts them down, and its undo holds only while its
`day` is the day of the write (standing in for the daily tick). With `features` lacking
`rent.undo` the undo answers `409 no_undo`, and `--features ""` leaves `rent` out of the
default writes. `--refuse-write refused` answers a rent apply `villa`.
