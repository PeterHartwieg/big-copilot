# Real Life Overhaul companion reporting

Big Copilot detects RLO records and shows report availability under Mods, with validated
business, employee and account counts and reported credit account balances. The
masthead explains the current limits. Detection is evidence in the save, not proof that
RLO is installed or running.

RLO exports the meaning of its own data. `ba_rlo.py` reads the versioned companion
report without decoding RLO's private save formats. `ba_mods.detect()` puts the compact
result in `mods.rlo`; the full validated report comes from `ba_rlo.read(save)`.
Validation is cached on each Save and shared by the CLI and Pyodide. The planning modules
are validated by `ba_rlo_planning.py`. Additional debt and ordinary pay observations are
never added to recorded profit, and their availability does not make a broader forecast
complete.

## Contract files

[`contracts/rlo/`](../contracts/rlo/) holds `schema.json`, `ready.json`, `partial.json`,
`planning.schema.json`, `planning-vectors.json`, `utilities-vectors.json`,
`education-sample.json`, `ownership-request.schema.json` and
`ownership-response.schema.json`. They are byte-for-byte copies of RLO's
`contracts/companion/v1/`. The fixtures are synthetic and produced by RLO's EconomyCheck
with its production serializer and owner helpers, which also asserts their committed
bytes. Never edit a copy to make a consumer test pass: change the producer, regenerate,
review the diff and copy the files here.

## Transport and freshness

Ordinary saves carry a JSON string at `modData["reallife:companion"]`, written by RLO
after its normal save handlers. The optional main-thread API
`RealLifeOverhaul.Companion.CaptureV1(GameInstance)` returns the same contract.

Big Copilot Link discovers the API by reflection. Before background serialization,
`CompanionSnapshots` copies the root and `modData` once. Each mod adapter reads the
original live instance and writes only its own keys into the copy. RLO adds
`bigcopilot:rlo-snapshot.v1` with `status: fresh` and the SHA-256 of the exact UTF-8
report string. It never fires save events or edits the running instance. HART and Street
Food are composed into the same private copy. A canonical identity/version/modules
comparison before and after asynchronous serialization detects changed provider state;
only captured timestamps are excluded. A missing, throwing or invalid provider produces
`status: unavailable`, and its retained report is removed from the private copy even if
the game clock has not moved.

`ba_rlo` requires the capture's character and clock to match the accompanying save,
truncating the game's fractional minute to a whole minute. Save names and build numbers
are excluded because the game finalises them after its save event. Live sources and
portable `.bcsave` files also require the fresh marker and a matching digest, so an old
ordinary-save report cannot pass as a fresh live report, including after exporting and
reopening it. The digest is an association check, not a security signature: it does not
prove that a third-party producer told the truth. An ordinary report is a captured fact
at its clock, not proof that RLO is still installed.

The Link wire schema is unchanged by this report: it is optional additive data inside
the save payload, with its own envelope and capability versions. An older Link still
loads saves, but its unrefreshed RLO report is unavailable for live use.

## Validation

The authoritative source is RLO's `contracts/companion/v1/`. Releases without the
exporter cannot provide the report, and a mod release does not change the contract
version on its own.

The envelope is `{schemaVersion,provider:"rlo",modVersion,captured,modules}` with
`captured = {character,day,hour,minute}`. Every module is
`{version:1,status:ready|disabled|unavailable|failed,data}`, with an optional semantic
reason on a non-ready status. Non-ready data is null; ready empty is known zero; absent,
failed or unknown never means zero.

Unknown envelope versions are unavailable. Unknown or malformed modules are isolated,
and the other validated modules stay usable. Unknown additive fields are ignored. Input
is bounded at 4 MiB, 10,000 rows per array and integers within JavaScript's exact range.
Duplicate fields or identities, invalid units, inconsistent hourly wage components and
ambiguous debt provenance are rejected. A missing report never produces zero balances. A
save holding only older RLO private keys is marked as missing a companion report.

Money fields are signed integer cents with an explicit basis and period. Ratios are
integer thousandths, and percentages or rates name their units. Native per-unit float
catalogue prices travel as invariant round-trip decimal strings, not rounded to cents.
Addresses are `{street,number}`, the same vocabulary HART uses; a consumer never guesses
RLO's internal place keys.

## The original modules

They cover selected feature settings, business identity, ordinary hourly pay,
additional credit and statement provenance. Business types stay opaque. Addresses
identify businesses only within the capture; account ids are scoped to the company.
Ordinary pay excludes overtime, sick pay and other charges. Credit excludes ordinary game
loan principal, private-lender debt and debts recorded by other RLO features. A zero
balance covers only the reported credit accounts. Recorded statements stay authoritative
for the activity they cover, without claiming complete RLO cash-flow coverage. These
modules grant no permission to modify manager-owned state.

## The planning modules

- `prices` (`rlo-prices-v1`): the effective level, quiet band
  (`adjustmentQuiet`), cost and takings factors, Living category applicability and
  rounding, each item's wholesale amount with its provenance and factor, and changed
  default catalogue prices. `depositAdjustment` is `none` or `rentCostFactor`, taken
  from the native deposit transaction categories. Until it is known, the affected
  investment is incomplete. A deposit charge and its refund are handled separately: RLO
  adjusts negative rent-category transactions even when they are not Living.
- `utilities` (`rlo-utilities-v1`): tariffs, use and rounding, the type-to-kind map
  owned by `UtilitiesGame.KindOf`, month length and season for each forecast day,
  standing and per-unit rates, the temporary supply surcharge, rented and bought supply
  startup, refundable deposits, connection delay, and the account rows
  (`accruedCents`, `owedCents`, `lastBillCents`, `depositCents` and the Internet plan
  and outage window). An accrual and the bill that pays it are never both subtracted
  from one total.
- `company` (`rlo-company-v1`): per site the current raises, overtime agreement,
  sick-pay policy, manager allowance, cover tier and quote, campaigns, discounts,
  hidden-cash share and licences; globally the accountant tier and fee. New-site defaults
  are distinct from current commitments. New-hire wages use the producer's factors;
  current employees use `ordinaryHourlyCents`. Staffing, hiring and idle-hour costs use
  the same wage source.
- `requirements` (`rlo-opening-requirements-v1`): per business type the licences, fees,
  terms, Internet needs and late opening hours. New-site plans include them as
  prerequisites and costs. A staffing proposal never recommends unpermitted hours, and
  the native write guard rechecks independently.
- `footfall` (`rlo-footfall-v1`) and `interiors` (`rlo-interiors-v1`): per site
  `ownPromotion`, `writtenPromotion` and `registrationPromotionAtCapture`, with the city,
  company, issue and interior components, price-tolerance terms and each district's
  required interior score. `registrationPromotionAtCapture` must equal the
  registration's promotion in the paired save bytes; a mismatch makes that site's model
  unavailable. `writtenPromotion` is the value applied during play, even after a normal
  save puts the own value back. Own and written promotion are each used exactly once.
- `closures`: rows with address, source, start and an end day and hour, or an explicit
  indefinite or unknown end. Future random events stay risks.
- `education` (`rlo-education-v1`): per course the offer, qualification, enrollment,
  payments and a `quoteStatus` of `ok`, `ineligible` or `unknown` with fees, grants,
  retakes and owed amounts. Quotes are RLO's current observations, conditional on
  captured settings and cash; Big Copilot does not replay them and promises no pass date.
- `bankTerms` (`rlo-native-bank-terms-v1`): native bank identities, effective cap, rate,
  term and the debt and wealth basis, including whether secured-account rules apply.
  Additional credit stays out of native loans, and principal is never an expense.
- `outsideStatements`: rows of `{scope,address,category,basis,fromDay,toDay,cents}` with
  `basis` `paid`, `accrued` or `owed`, a `coverage` value and the known omitted
  categories. Its categories are disjoint from the native statement categories, so a row never
  repeats a cost recorded profit already includes. These rows are observations; a modelled
  daily run rate for a new plan is a separate output, never an outside-statement row. Rows of
  different bases are never summed together. Current recorded profit
  and its series stay unchanged. Results and payback show their statement coverage and
  the known outside costs separately; incomplete coverage prevents an unqualified total
  profit or payback claim.
- `recurringDeductionLabels` classify RLO tax rows as `recurring` or `once` in the current
  language. Native labels keep the native classifier. An unknown RLO or localized row is
  never classified by an English guess: an unclassified row that affects a projection
  makes it incomplete, with the known amount shown. Recorded native tax balances stay
  unchanged, and `taxEffectsOutsideNativeForecast` lists what the native yearly forecast
  leaves out.
- `ownership`: per-target operation decisions for display. The live permission check is
  `OwnershipV1`, below.

Licence, connection and education startup charges and their later renewals are counted
once, either in the investment or in the break-even cash flow, with their payment timing
or the modelled accrual basis stated.

## Forecast limits

Factory costs keep the native purchase boundaries: furniture delivery orders are
`ba:transaction_deliverycontract`, while the installation firm's whole fee plus furniture
is one `ba:transaction_interiorinstallation` bill. The latter gets the captured Living
adjustment when listed; delivery contracts do not inherit an item-purchase adjustment.
Carried in-store purchases are outside this self-installation estimate. Default catalogue
prices exclude the market and import multipliers; wholesale costs apply those multipliers
once. Daily wages are adjusted as an aggregate estimate from captured settings, not a
prediction of every future employee transaction.

`livingExcludesWholesalePurchases` controls the later City settlement adjustment, which
is separate from the registered catalogue and the market and import multipliers. The
store model applies it once to its daily goods category when wholesale purchases are
included. Factory recipes give weekly consumption, not dated purchase bills: when
wholesale purchases are included and the City cost factor differs from 1000 by at least
`adjustmentQuiet`, factory raw-material costs, savings and complete running totals are
unavailable. Both values must be safe integers; malformed values make these estimates
unavailable too. Inside the quiet band the City adjustment is zero, so catalogue costs
stay known. Ingredient quantities and observed catalogue quotes stay usable.

A report requesting carried company debt in site forecasts makes the complete site
forecast unavailable, because the company balance cannot be allocated to a site. Loan
estimates are unavailable when bank terms require additional credit eligibility or treat
principal as an expense. Recorded debt and statement observations stay separate.

Retail basket estimates need proof that native capacity limits cannot bind; otherwise
they are unavailable. Shop expansion estimates need a verified changed-site demand
context. Office staffing uses measured hours as recorded, but cannot fall back to the
native default demand for unread hours while an interior client boost may apply.
Persistent City, new custom businesses and personal-life apps are outside the contract.

## Manager ownership

Schedule, hire, wholesale and rent writes ask
`RealLifeOverhaul.Companion.OwnershipV1(GameInstance, string requestJson)` freshly at
review, apply and undo, for every touched source and destination. Only `allowed`
permits a change; `conditional` is a refusal that lists the manager's concrete effect,
not an offer to take over. For stock, a line the player already holds may be allowed; a
managed or unheld line is refused. An active manager task on a staffing site is
conditional unless the owner query proves the request has no competing effect. Refused
undo stays available. Older RLO without `OwnershipV1` is checked with a fresh
`CaptureV1`: managers disabled permits schedule, hire and wholesale; scheduling and hiring
also need the company feature disabled or a complete seven-day week open only within
05:00–22:00; rent needs estate explicitly disabled. The request and response shapes are in
[Fresh mod ownership](game-link-api.md#fresh-mod-ownership).

A capture or ownership query never calls a mutating routine to get its answer:
no `GameBooks.Refresh`, CompanyGame staff mutation or drop helpers, `CompanyGame.Offers`,
`NoteHours`, `UtilitiesRules.AddDay`, `RloGate.Accepts`, `OnGameLoaded`,
`ReportAvailability`, `Ready`, `Denied`, `DiplomaHold.Keep` or `Restore`, manager rounds
or `ManagerLook`, or an Estate refresh.

## Maintaining both sides

`tests/test_rlo.py` reads the copied fixtures and covers ordinary saves, live captures,
portable exports, malformed records, version changes, unavailable modules and unchanged
base financial totals. The UI tests cover the limits and missing data.

After intentionally changing the contract, regenerate the RLO fixtures, review their
diff, copy them here, then run:

```sh
python tools/check_rlo_contract.py <RLO-checkout>
npm run test:python -- tests.test_rlo tests.test_mods tests.test_payload_snapshot
npm test -- tests/mods.test.cjs tests/mods_flag.test.cjs tests/game_link.test.cjs tests/worker_startup.test.cjs
```

Run the SDK checks in the [Link README](../mod/BigCopilotLink/README.md) and RLO's full
contribution gate before opening its PR. That gate requires Windows for its path
assumptions and credential-storage checks; the portable companion tests do not replace
it. Follow with the in-game checks in RLO's contract README before release. A rebuilt RLO
binary also needs the HART hash review in [HART reporting](hart-companion.md). Do not
release this as full RLO compatibility.
