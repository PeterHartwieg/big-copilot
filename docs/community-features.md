# Community features

The hosted dashboard shows an approximate online count, lets visitors vote on curated ideas
in `server/features.json` and on visitor requests stored in D1, and accepts bug reports.
Translation suggestions and votes use the same Worker and D1 binding with their own tables
and routes ([Community translations](community-translations.md)). The server entry point is
`server/worker.mjs`, outside the publicly served `web/`; it handles only API requests.

## Presence and votes

The count means dashboard tabs seen in the last ten minutes, not verified people or players
in the game. Votes help prioritise work; they are not release promises.

Each tab sends a heartbeat about every five minutes once the board or wiki is up. Its random
ID, next due time and latest count live only in that tab's memory; nothing is written to
browser storage, because the privacy notice promises that and a stored counter ID would need
consent under § 25 TDDDG. Tabs count separately, and a reload starts a new ID while the old
one ages out. The page removes the old `ba_community_state` key when it loads.

Each feature takes one vote per connection IP. Shared networks may share a vote, and a
changed IP can vote again. Curated votes hold feature-specific HMACs of connection IPs.
Visitor request votes use one `request-vote` HMAC scope shared among visitor requests, so
support can be unioned exactly when two requests merge; a merge between a curated option
and a visitor request is unsupported. No raw IP is stored. The hashes are pseudonymous,
not anonymous. The voting dialog reads no save bytes, company names, character IDs or
calculations.

Presence rows hold only the tab's ID and last-seen time. Daily cleanup deletes rows not
seen for 24 hours, so a stale row can remain for about 48 hours, and deletes the votes of
every feature no longer in `server/features.json` within a day; the privacy notice promises
both. Worker invocation logs are off in `wrangler.jsonc`, so no request URL or country is
kept.

To change the ballot, edit `server/features.json` and deploy. Keep an ID stable while its
feature is on the ballot: a new ID is a new voting identity, and the old ID's votes go at
the next cleanup (which is also how a count is reset). Titles and descriptions can change
without resetting votes.

## Visitor feature requests

The dialog's **Suggest a feature** form takes a title (1–100 characters) and a description
(1–1,000), plain text, and says both are public at once along with the contributor's vote.
Apply `migrations/0003_feature_requests.sql` before deploying the routes.
`POST /api/community/suggest` accepts only `title` and `description` in an 8 KiB envelope.
The API derives a stable ID from normalized text, so an identical retry creates nothing new.
Markup, direction controls, control characters, empty or overlong text are rejected; the
browser renders public text with `textContent`. Publishing is limited to three a minute per
IPv4 address or IPv6 /64 per Cloudflare location (`SUGGEST_LIMITER`), and to 1,000 active
requests in total (503 `Request list full`); limits answer 429 with `Retry-After: 60`.

There is no public moderation route. The operator tool uses the Wrangler login, defaults to
local D1 and needs `--remote` for production:

```sh
node tools/feature_moderate.mjs list --limit 50
node tools/feature_moderate.mjs list --limit 50 --before <last-row-list_cursor>
node tools/feature_moderate.mjs hide request-<64-hex-id>
node tools/feature_moderate.mjs hide request-<first-id> request-<second-id>
node tools/feature_moderate.mjs restore request-<64-hex-id>
node tools/feature_moderate.mjs retire request-<64-hex-id>
node tools/feature_moderate.mjs merge request-<source-id> request-<target-id>
node tools/feature_moderate.mjs purge request-<64-hex-id>
```

`list` returns at most 100 records, newest first; continue with the last row's
`list_cursor` as `--before`. Every mutation takes exact listed IDs, and an unmatched ID exits
non-zero. Use a merged idea's surviving ID, not an alias. Hide removes inappropriate text;
retire closes a shipped or declined idea; both delete its vote hashes at once. Restore
republishes hidden text with no votes, checks the active cap, and cannot revive a retired
idea. Merge unions two active requests' votes atomically. Daily cleanup removes hidden,
retired and merged records within 30 days. `purge` deletes the record, its aliases and votes
at once, for example when text contains private data.

## Bug reports

The footer's Report a bug control, its copy in Help & feedback, and the button in the source
strip after a failed read open `web/report.js`. Only the site carries it; the CLI's
`dashboard.html` keeps the plain Discord link. The form posts `multipart/form-data` to
`POST /api/report`:

- `report`, always: the player's text (at most 5,000 characters), the site build, the save's
  build (`gameBuild`), the running game's build (`runningBuild` from the link's `/health`, or
  null), the browser family, the source kind and, only with technical details ticked, the
  error's class and where it was raised (`KeyError in _staffing (ba_dashboard.py line 4120)`,
  built by `brErrorLine()` from the part of a Python traceback before any message text; for
  a script error, its name alone). Never the error message, which can carry anything the
  save holds. The Worker rejects any field or value outside its allowlist.
- `details`, only when "Attach technical details" is ticked: the whole traceback and the
  language, theme and platform. Nothing else is read from browser storage.
- `save`, only when "Attach my save" is ticked: the bytes the page read, stored as they came
  and never decompressed.

"Attach my save" starts ticked each time the form opens and can be unticked before sending;
without a save it is unticked and disabled. Technical details start unticked. Opening the
form sends nothing.

The Worker refuses a body over 8 MB or without `Content-Length`. It writes `report.json`,
`details.json` and `save.hsg` to the `REPORTS` bucket under `<date>-<uuid>`, opens an issue
labelled `bug-report` in `PeterHartwieg/big-copilot` with the player's text and error line in
fenced code blocks, then writes `issue.json` into the folder. If GitHub fails it deletes the
folder and answers 503, and the form points to the Discord support channel. The report cron
(`sweepReports()`) runs every minute and deletes folders older than an hour without
`issue.json`; issue markers are never deleted. The privacy notice promises that a report whose
issue could not be opened loses its attachments at once, or within two days at the latest: the
hour is when the sweep may start, the two days the deadline it must meet. The bucket's 30-day lifecycle rule is the
final net. With nothing attached, a report writes nothing to R2.

`REPORT_LIMITER` allows three reports a minute per IPv4 address or IPv6 /64 per location. A
global budget of 50 reports a UTC day (`REPORT_DAILY_CAP`) is a D1 counter in `report_budget`
(`migrations/0005_report_budget.sql`), claimed once a report is valid and before any write.
Over budget, a report answers 503 with `Retry-After` until UTC midnight and stores nothing.
Apply the migration (`npx wrangler d1 migrations apply big-copilot-community --remote`) before
deploying a Worker that reads the table, or every report answers 503.

The bucket `big-copilot-reports` is in the EU jurisdiction (its binding carries
`"jurisdiction": "eu"`), with the lifecycle rule `delete-after-30-days`, set once with
`npx wrangler r2 bucket lifecycle add`. The issue token is the secret `GITHUB_REPORT_TOKEN`:
a fine-grained token with Issues read and write on this repository only, expiring on
1 October 2027. Renew it before then, or every report answers 503.

To read a report's save, download it into the gitignored `reports/` folder:

```sh
npx wrangler r2 object get big-copilot-reports/<folder>/save.hsg --jurisdiction eu --remote --file reports/<folder>/save.hsg
```

Saves stay out of the repository. When a player withdraws consent, delete each object in the
folder (`npx wrangler r2 object delete big-copilot-reports/<folder>/<file> --jurisdiction eu --remote`)
and the issue.

Locally, `npm run dev` simulates the bucket. The sample token in `.dev.vars.example` is not a
token, so a local report fails at GitHub and shows the Discord fallback; never put a real
token in `.dev.vars`.

## Discord announcements

The Worker posts each new `web/changelog.json` entry to the BigCopilot Discord channel through
a webhook (`server/discord_announcer.mjs`), on the minute cron at :07, :22, :37 and :52, at most
five entries a run, oldest first, with mentions suppressed. An entry's identity is the SHA-256
of `<pr>:<title>`: a reworded summary is not announced again, a retitled entry is. An empty or
invalid changelog, or a repeated identity, stops the run before anything is sent.

The webhook is the secret `BIGCOPILOT_DISCORD_WEBHOOK`
(`npx wrangler secret put BIGCOPILOT_DISCORD_WEBHOOK`), a
`https://discord.com/api/webhooks/<id>/<token>` URL. It is not in `secrets.required`. Apply
`migrations/0004_discord_announcements.sql` with
`npx wrangler d1 migrations apply big-copilot-community --remote` before setting the secret.
To pause the announcer, delete the secret (`npx wrangler secret delete BIGCOPILOT_DISCORD_WEBHOOK`);
each due run then logs `unconfigured`.

`discord_announced` holds every announced identity; the single `discord_announcer_state` row
holds the lease, the baseline time, the pending entry and the last message id. The first run
records every current entry as announced and sends nothing. Each send writes the entry as
pending first; only a 2xx answer with a message id records it and clears pending. Anything
else leaves it pending, and while an entry is pending every run logs `pending` and sends
nothing, so an uncertain delivery is never posted twice.

To resolve a pending entry, look at the channel and the pending payload:

```sh
npx wrangler d1 execute big-copilot-community --remote --command "SELECT pending_key, pending_payload FROM discord_announcer_state"
```

If the message is in the channel, record it as announced and clear pending:

```sh
npx wrangler d1 execute big-copilot-community --remote --command "INSERT OR IGNORE INTO discord_announced(key, announced_at) SELECT pending_key, unixepoch() FROM discord_announcer_state WHERE id = 1 AND pending_key IS NOT NULL; UPDATE discord_announcer_state SET pending_key = NULL, pending_payload = NULL WHERE id = 1"
```

If it is not, clear pending only, and the next due run sends it:

```sh
npx wrangler d1 execute big-copilot-community --remote --command "UPDATE discord_announcer_state SET pending_key = NULL, pending_payload = NULL WHERE id = 1"
```

The announcer logs one line, `{event: "discord_announcer", outcome}`, with outcome
`unconfigured`, `invalid_webhook`, `configuration`, `changelog_unavailable`,
`invalid_changelog`, `leased`, `pending`, `pending_write_failed`, `discord_failed`,
`record_failed` or `unexpected`, and never the webhook, a response body or an exception.

## Configuration and release

Rate-limit bindings count per IPv4 address or IPv6 /64 at each edge location: heartbeats 20 a
minute (`PRESENCE_LIMITER`), listing and votes 120 (`COMMUNITY_LIMITER`), suggestions three
(`SUGGEST_LIMITER`), translation suggestions ten (`TRANSLATION_SUGGEST_LIMITER`). None is a
global identity or fraud guarantee.

For local development:

1. Copy `.dev.vars.example` to `.dev.vars` (ignored by Git) and replace its example value
   with a local development secret.
2. Run `npx wrangler d1 migrations apply big-copilot-community --local`.
3. Run `python build_web.py --assemble`, then `npm run dev`, and open
   `http://127.0.0.1:8789`. If you change the dev port, change `dev.port` and `dev.host`
   together.

The production database ID is in `wrangler.jsonc`. For a fresh deployment to another account:

1. `npx wrangler d1 create big-copilot-community`, and put the returned ID in
   `database_id` in `wrangler.jsonc`.
2. `npx wrangler d1 migrations apply big-copilot-community --remote`. Migrations always go
   before the Worker that reads them.
3. `npx wrangler secret put COMMUNITY_IP_SECRET` with a random secret of at least 32 bytes.
   Keep it stable: replacing it changes voting identities and lets previous IPs vote again.
4. Follow the [Deployment baseline](contributing.md#deployment-baseline), validate with
   `npm run deploy -- --dry-run`, and deploy with `npm run deploy`.

Never publish the sample secret. An unconfigured community API answers unavailable while the
static site keeps working. After a release, watch Worker requests and D1 rows read and
written.

## Failure diagnostics

A handled request failure logs one console error with three fields:
`event: "community_api_failure"`, `operation` (`presence`, `vote`, `features`, `report`, or
`request` before a route is selected) and `category`:

- `configuration`: a required D1 binding, rate limiter, IP secret, or the report bucket or
  token is absent.
- `limiter`: the rate-limit binding call failed. A normal denied request is quiet.
- `database`: D1 statement preparation, binding or batch execution failed.
- `storage`: a report's R2 write failed, its folder could not be deleted after GitHub failed
  (the sweep then deletes it), or `issue.json` could not be written.
- `github`: GitHub did not open the issue; the folder was deleted.
- `unexpected`: anything else, including response processing.

The event never contains an exception message or stack, SQL, URL, query, IP, browser ID,
voter hash, request body, headers or secret; clients get the same generic 503. Successful
requests, validation and rate-limit answers log nothing. At release, inspect a stored
failure event's platform metadata too, and confirm the deployed logging configuration still
keeps no request access logs: the tests cover the event body and configuration, not
Cloudflare's stored metadata.
