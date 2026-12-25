# HART Mod Pack companion reporting

The JSON schema and the producer-generated fixtures and vectors are in
[`contracts/hart/`](../contracts/hart/): `schema.json`, `ready.json`, `partial.json`,
`inactive.json`, `blocked.json`, `refused.json`, `missing-building.json` and
`running-costs-vectors.json`.

## Provider and publisher

The current pack exports the pure public API
`HARTModPack.Companion.CaptureV1(GameInstance)`. It runs on the main thread and returns
JSON, or null without a current matching save. It never changes money, `modData`,
lists, catalogues, game settings, cache stamps or contents, or any warning, failure or
gate latch, and it does not log. Link never invokes gameplay readiness, billing,
manager or save handlers to obtain a report.

`CompanionSave` publishes the same report to `modData["hartmodpack:companion"]` on
ordinary game saves, through `GlobalEvents.onSaveGame` before serialization. It writes
or removes only that key, publishes inactive and blocked states too, and removes its
own stale output when capture fails. It subscribes outside `GameplayFeatures`, so it
stays attached when legacy Hard Mode Patch makes gameplay stand down, and it reattaches
after `GlobalEvents.Init` clears the event. Two mod instances from one assembly share
one owner and one subscription. Legacy Hard Mode Patch has no publisher and gets the
conservative fallback.

A capture never calls `RunningCostsPatch.Refresh`, `RunningCostsPatch.LoadOf`,
`RunningCostsPatch.Forget`, `RealLifeOverhaulPatch.WarnOnce`,
`RealLifeOverhaulPatch.Fail` or `RloGate.Accepts`.

## Envelope and modules

The envelope is `{schemaVersion:1,provider:"hart-mod-pack",modVersion,captured,modules}`.
`captured` is character/day/hour/whole minute and must match the copied save. It is not
`buildNumberAtLastSave`, which the game updates after the save callback. Each module is
`{version:1,status:ready|disabled|unavailable|failed,data}` with a nullable semantic
reason. Non-ready data is null. A ready empty array means known empty; missing data
never means zero. Nested Cafe and held-record modules use the same shape. A ready model
may declare an inactive feature: ready means its reported facts are known, not that the
rule is on. Unknown owner, model or malformed data disables only the surfaces that
depend on it.

- `runtime` reports actual owner activity (`gameplayActive`), legacy blocking
  (`blockedByLegacy`), the RLO decision already made (`rloReview`:
  `accepted|refused|undecided|absent`), target hook states, and every rule in
  `Rules.All` with `requested`, `effective` (`true|false|null`), `state` and `reason`.
  A failed read has `effective: null`. A selected rule with a known missing hook or a
  fail-open gate has `effective: false`. `RloGate.Refused == false` alone is not
  accepted, and an undecided gate is not accepted. Multiple distinct provider
  assemblies return no capture. A blocked pack does not prove which rules a loaded
  legacy mod applies; the legacy fallback observes only selected options and public
  flags.
- `rent` publishes `hart-rent-v1`: a residential type id and the residential and other
  new-lease multipliers in thousandths. Multipliers apply to new market rent, rounded
  up to whole money. Signed leases stay unchanged. Prefer the native live rent and
  deposit quotes. Offline use needs a known native baseline quote and no other
  unmodelled rent provider; otherwise rent is unknown.
- `runningCosts` publishes `hart-running-costs-v1`: independent equipment and office IT
  states, the constants `referenceHours=12`, `closedShareThousandths=250`,
  `seatMonthCentsAtBasePrice=15000` and `officeTypeIds`, every registered item
  classification (`itemId`, `openWatts`, `alwaysWatts`, `litresPerOpenHour`,
  `officeSeat`), and `currentSites`. A missing classification is unknown, not zero.
  Site addresses are `{street,number}`. `inputBasis` is `current-items` or
  `billing-cache`, the next bill's cached load; a read never populates or clears a
  billing cache. `itSeatDayCents` is a conditional component of the daily IT cost, not
  a historical debit. `itBasis: included-in-rlo-internet-accrual` means the seat charge
  is already inside RLO's Internet `accrued` value and is never added to it. Unknown
  Internet owner state is null with `itStatus: unavailable`; disabled, offline or
  outage is a known zero. The day an outage starts is free, matching billing. RLO owns
  tariffs, season, base floor use and money conversion.
- `currentSites[].equipmentApplies` is `true`, `false` or `null`. `false` proves the
  equipment rule does not apply, including on a known residential building. `null`
  means the building could not be resolved and home classification is unknown; it
  withholds only that site's dependent estimate, and a cached equipment total does not
  turn it into a disabled rule. A failed utilities phone install does not stop RLO
  billing and does not make the IT observation unavailable; only a billing failure
  does.
- `factoryPurchases` publishes `hart-factory-purchase-gate-v1` with
  `restriction: purchase-only`, the effective gate, the course/item definitions and
  typed held records. The gate is enforced only when the patch is active with no
  failure, the catalogue is intact, RLO careers and study are present, the director is
  healthy and the study record is readable. A disabled or fail-open gate imposes no
  purchase requirement but says why. A definition's `baseFeeCents` is not an enrollment
  quote: RLO `education` version 1 owns eligibility, qualifications, paid and loan
  enrollment, grants, retakes and duration. Actual qualification is never inferred
  from `CoursesRegistered` or a zero count. Charge once per missing course, not per
  machine; an owned machine has no retroactive requirement. An unknown held format is
  unavailable, not empty. The catalogue can stay injected after stand-down while the
  gate is inactive.
- `retailDemand.cafe` publishes `hart-cafe-stations-v1`: two sessions per usable station
  per hour and the current paired station counts. Pairing walks common furniture roots,
  excludes missing requirements and refuses unaudited requirement predicates without
  invoking them. A hypothetical plan needs proven pairs, not a raw PC count. Ambience
  (`hart-ambience-demand-v1`) is published only when the owner score, preset and
  eligibility are available; otherwise the affected retail forecast carries
  `ambience-owner-inputs-unavailable`. Offices are unchanged. Native registered Bakery
  and vehicle prices are observations and are not multiplied again.

## Running-cost arithmetic

For each power and water day, clamp hours to 0..24. If hours are zero, reconstruct full
use as `rloUse * 1000 / 250`; otherwise use `rloUse`. Integer divisions truncate, in this
order. Standby is `full * 250 / 1000`; open floor use is
`full * 750 * hours / (1000 * 12)`.

- Power is `max(standby, alwaysWatts * 24) + open + openWatts * hours`.
- Water is `standby + max(open, litresPerOpenHour * hours)`.
- A negative base use is returned unchanged.

Office IT for a site's seats is worked out on the total, rounded once:
`month = seats × 15000 × clamp(level, 500, 4000) / 1000` (integer division), then
`day = min((month + monthDays / 2) / monthDays, 536870911)` with `monthDays` at least 1. Never
round per seat and multiply: 1,000 seats at level 1000 in a 31-day month is 483,871 cents a day,
not 484,000. There is no charge without an active Internet account or on its outage-start
day. `running-costs-vectors.json` holds the reference cases.

## Limits

Money is integer cents; ratios are thousandths. Output is deterministic UTF-8 of at most
4 MiB, at most 10000 array or object rows, depth 16, text of 1..1024 UTF-16 units and
integers within JavaScript's exact range.

## Freshness

Ordinary reports are clock-validated captured facts. Removing the provider and saving
at the same clock can leave an indistinguishable retained report, so an ordinary report
does not prove the pack is still installed. A bound Link capture adds live freshness;
clock equality alone does not.

Link discovers the API separately from RLO. Its single private snapshot copy receives
the raw report and `bigcopilot:hart-snapshot.v1`, binding the exact UTF-8 report hash.
A missing, throwing, invalid or ambiguous live provider removes the copied retained
report and marks it unavailable, without touching live state or other providers. A
captured clock mismatch is unavailable. The wire details are in
[Companion save metadata](game-link-api.md#companion-save-metadata).

## How Big Copilot uses the report

Live new-lease rent and deposit, signed rent and deposit, registered item prices and
native bank terms are separate native facts described in
[Native economy and new leases](game-link-api.md#native-economy-and-new-leases). Never
apply HART's rent multiplier to a native quote that already includes it, and never add
Office IT to an RLO Internet accrual that already contains the seat charge. Future plan
costs combine a base RLO Internet model with HART seat costs exactly once.
Producer-owned models and their generated vectors define what can be calculated.

Factory planning applies the captured operating model to the new factory and its
supporting depot. At an existing site it subtracts the captured baseline from the same
site with the added equipment, so unchanged rent, equipment and licences are not charged
again. HQ furniture purchases and added operating costs count only workstations needed
beyond verified, unassigned complete furniture groups. Unknown support placement or
spare capacity makes the dependent estimate incomplete. A depot plan assumes an
additional van; it does not infer that an assigned vehicle can serve another route.

Course tuition is an investment once per required course; initial cash is shown
separately. Existing enrollment does not trigger a second fee, and an unknown remaining
payment schedule blocks a complete investment estimate. Required unknown lease deposits,
setup charges or tuition leave the investment and upfront totals null: the board shows
them as unavailable and does not save a partial amount as the plan's investment. A
separately known enrollment payment can still be shown without claiming all tuition is
included. Financing uses known initial cash; an incomplete investment suppresses loan
recommendations. Buying another copy of an owned machine still checks the current
purchase gate.

## Producer checks and the reviewed RLO hash

The pack's `tools/CompanionCheck` generates the fixtures and parity vectors against the
built pack and the reviewed game reference DLLs. These are synthetic offline checks,
not native gameplay acceptance. Copy regenerated files into `contracts/hart/` unchanged.

The pack patches RLO only after reviewing its exact binary. A changed RLO binary,
including one rebuilt to add a companion producer, needs its exact patched target bodies
and hash reviewed before that hash is added to HART's reviewed targets. A new companion
contract never bypasses `RloGate`. Merged code is not proof that an upstream release
shipped or that in-game acceptance happened.

The SDK-only synthetic harness in `mod/build/compatibility-tests` tests report
composition, exact hashes, clock and module freshness, failure isolation, duplicate
assemblies and ownership refusal and fallback. Build and run it inside the dedicated SDK
as the [Link README](../mod/BigCopilotLink/README.md) describes. SDK validation is not
in-game verification: ordinary save and reload, option changes, manager ownership changes
and refused undo are checked in the game with the exact release candidates before
distribution.
