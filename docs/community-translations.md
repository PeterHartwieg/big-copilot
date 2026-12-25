# Community translations

The hosted page at [bigcopilot.com/translate/](https://bigcopilot.com/translate/) lets
players find wording, suggest a correction and vote without an account, Python, GitHub or a
save file. It uses the community Worker and D1 database; its tables are
`migrations/0002_translations.sql`. How keys and plurals work is in
[UI text](architecture.md#ui-text).

## Contributing

1. Choose the language and search for the wording you saw, in English or your language.
   Search ignores case and accents and matches displayed numbers against placeholders.
   `/translate/?lang=it&key=<key>` opens one phrase; `q` supplies a search.
2. **View alternatives (N)** compares the other versions without voting. Each version has
   **Vote for this**; **Your vote** marks the connection's choice.
3. **Suggest a change** edits the current wording; **Translate** fills an untranslated
   phrase. A suggestion includes its contributor's vote.
4. Keep placeholders such as `{n}`, `{w:$}` and `{item}` exactly as they are. Put no article
   or case ending before an inserted game name such as `{item}` or `{site}`, since the name
   is inserted as it is. The form checks placeholders before accepting wording.

Players who would rather not edit can name the page and the right wording in the
[Discord support channel](https://discord.gg/EdjRzkxQTu) or a GitHub issue.

## Votes and selection

- One active choice is recorded per connection, language, phrase and English source
  version. Choosing another candidate moves the vote; a retry or identical wording adds
  none.
- The highest count selects the wording; a tie keeps the current choice. Bundled wording
  stays a choice, and the first contribution can replace a bundled draft, which starts at
  zero votes.
- Moderation can hide a candidate or pin a choice; a pin wins until removed.
- Changing the English or its placeholder contract starts a new source version; votes and
  suggestions for an older version cannot change the current page.
- Suggestions are limited to ten a minute per IPv4 address or IPv6 /64 per location
  (`TRANSLATION_SUGGEST_LIMITER`, 429 with `Retry-After: 60`); votes share the general
  120-a-minute budget.

Connection identity is the feature votes' HMAC with a separate translation scope, not a
verified person. A candidate stores no submitter identity; only active vote records hold
scoped connection hashes. Daily cleanup removes votes for retired source versions after it
reads the current catalogue, and keeps them if it cannot. Feature-poll cleanup never touches
translation tables.

## Catalogue and validation

English stays in its `tt()` and `msg()` call sites. Assembly extracts a catalogue per target
language (`tools/translation_catalogue.py`) with the runtime's placeholder and plural rules,
and stops when a contract would reject its own English or bundled wording. A plural form's
contract requires the placeholders of its own English form. The API validates contributions
against its own generated catalogue, never against metadata from the browser.

Community wording is plain text, except on a phrase whose English has tags (`<b>`,
`<span class="ok">`), which the board draws as HTML. Its contract lists those tags as
`markup`, copied from the English, and the wording must carry exactly them: as many of each,
properly nested, in any order, with no other `<`, attribute or entity. A bare `>` is text.
The same rule runs at four boundaries: `keeps_markup()` in
`tools/translation_catalogue.py`, `keepsMarkup()` in `server/translations.mjs`,
`ttKeepsMarkup()` in `web/i18n.js` at rendering, and the contribution page. Invalid
placeholders, stale submissions and other markup are rejected before a candidate can become
an overlay.

## Publication and privacy

For any language other than English the hosted loader asks
`GET /api/translations/overlay?lang=<lang>` on every page load, carrying only the language
code, and fetches `/translations/<lang>.manifest.json` only when the overlay has a row. The
privacy notice, section 5, says so. The overlay applies only when it matches the source
version shipped with the page, and each page pins its catalogue revisions, so an older open
page rejects a newer deployment's manifest. Missing or mismatched community data leaves the
bundled translation or English in place. Selections appear on a later language load;
contributing never reloads an open save. The local CLI stays offline.

Every vote, suggestion, moderation action and cleanup moves the translation revision, and a
deployment that replaces a catalogue moves the build stamp, so a cached overlay never
outlives either; a browser may reuse its copy for a minute. A Worker change that makes the
overlay answer differently for the same revision and catalogue bumps `OVERLAY_FORMAT` in
`server/translations.mjs`.

## Bringing community wording into the files

Download `/api/translations/overlay?lang=it` as `overlay.json`, then:

```sh
python tools/translation_catalogue.py export it overlay.json --out selected.json
python tools/translation_catalogue.py import it selected.json
```

Export keeps only validated selected wording. Import checks the current catalogue and the
English source version again, records the English in `i18n/base.json`, and clears draft
marks only for accepted human contributions.

Editing the files directly, with Python 3 and a clone:

1. `python tools/i18n.py draft-sheet fr --review --no-terms > review.json` lists unreviewed
   strings with the key, English, draft, where it appears and a length budget;
   `python tools/i18n.py status fr` counts what is left.
2. Fix wording in `i18n/fr.json`, with the placeholder rules above. Plural keys end in the
   language's forms (`_one`, `_many`, `_other`; Russian also `_few`; Korean only `_other`).
3. Mark what you checked: `python tools/i18n.py reviewed fr f.stock.low nav.today`.
4. `python tools/i18n.py status fr --strict` fails on a broken placeholder. Then
   `python build_web.py --assemble` and serve `web/` to see the change.

## Moderation

The operator tool uses the Wrangler login, defaults to local D1 and needs `--remote` for
production. There is no public admin endpoint.

```sh
node tools/translation_moderate.mjs list --lang it
node tools/translation_moderate.mjs hide <candidate-id>
node tools/translation_moderate.mjs restore-pin <candidate-id>
node tools/translation_moderate.mjs unpin <candidate-id>
```

`list` shows wording, votes and moderation state without contributor identifiers.
`restore-pin` also restores hidden wording; `unpin` returns to selection by votes.

## Checks

Apply the migration before deploying the Worker that uses it. Tests use synthetic catalogues
and identities and local D1 with the values in `.dev.vars.example`, never production
bindings or a real save. After a change, run `python build_web.py --assemble`, then
`python -m unittest tests.test_translation_catalogue tests.test_catalogue_scan`,
`node --test tests/translation_ui.test.cjs` and `npm run test:community`.
