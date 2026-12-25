# Wiki data pipeline

`tools/build_wiki_data.py` builds `web/wiki-data.json`, the Wiki's pages, business guides
and source metadata, from the installed game's help, the building table and authored
wording. It never reads a save, and the payload never carries a per-save value.

## Sources and provenance

| Source | Path | What it provides |
| --- | --- | --- |
| Locale | `<Big Ambitions_Data>/StreamingAssets/locale/en.json` | Every help page's text and every name |
| Help structure | `<Big Ambitions_Data>/StreamingAssets/helpstructure.json` | The help menu: `pageLocalizorKeyPrefix` → page `slug` |
| Layouts | `<Big Ambitions_Data>/StreamingAssets/BusinessLayouts/GiftShop/` | Observed furniture placements and layout build numbers, scoped to the Gift Shop |
| Buildings | `ba_buildings.json` | Supplier addresses, neighbourhoods and building facts |
| Wording and topics | `tools/wiki_sample.json`, `tools/wiki_topics.json` | Guide labels, notes and hand-written articles |

The payload keeps four kinds of fact apart: the game's shipped help, observations from game
assets, Big Copilot's authored wording and articles, and (only on the board, never here)
the player's save.

- **Help is not runtime behaviour.** A recipe's rated output is the number the manual
  states, not a measured rate. Each page's `body` ships as the game wrote it.
- **Nothing numeric is invented.** A rate, capacity or requirement the text does not state
  is absent or `null`. Wording the parser cannot resolve (a requirement in prose,
  alternatives joined by "or") goes to internal `unparsed` records instead of being
  guessed. Recipe help with no rated output produces no record. Business types with no
  primary range (factory, headquarters, warehouse) are listed as `unparsed` with the
  reason.
- **Build metadata is only what was observed.** The Steam `buildid` comes from
  `appmanifest_1331550.acf` when it is readable and names Big Ambitions. The save's
  `buildNumberAtLastSave` is a different number and is `null` here with a note. Unknown
  values never fall back to `MIN_BUILD` or `VERIFIED_BUILD`, which are code, not
  observations.
- A gap is written only while its check holds: no prices for a guide whose pages carry no
  money figure, no weekly delivery limit numbers (the help never gives one), no save build.
  A patch that adds them removes the gap on the next build.
- Authored summaries and notes in `tools/wiki_sample.json` carry source conditions and are
  included only while those literal excerpts still appear in the named help pages.
- Supplier keys are the map's `ba:street_<slug>#<number>` site keys. Without
  `ba_buildings.json` the building fields are null and the miss is listed, not guessed.

`provenance` records source paths as game-relative names with SHA-256 and byte counts, the
Steam app and depot build, `sourceDate` (the newest modification time of the help and
counted layouts), duplicate slugs, dangling links and issues. The output is deterministic:
sorted iteration, no run timestamp, a null `mtime` per source, and no write when the bytes
are unchanged. A privacy check rejects a build that would leak an absolute path, a user name
or save data.

## Parsing failures

`helpstructure.json` is hand-edited and fails a strict JSON parse on trailing commas.
`wiki_data.load_help_structure` drops exactly those, with a string-aware scan, and records
in provenance that the parse was lenient and what it dropped. Anything else it cannot
parse is an error: never `eval`, never an empty success.

A bad required source (locale or help structure) exits with code 2, prints `error: …` on
stderr and leaves the previous payload standing. Optional sources (`ba_buildings.json`,
shipped layouts, the Steam manifest) are recorded as absent. A build that loses a guide the
standing payload has, or authored copy whose `when` clause no longer matches
(`provenance.issues.copy`), stops the same way; after a game patch, fix the wording in
`tools/wiki_sample.json` or accept the loss with `--allow-fewer-guides`, which this script
and `python build_web.py` both take. A wording slot the builder cannot fill is a build
failure, not a literal `{count}` in the file.

## Commands

With no `--data-dir` the builder uses `ba_save.find_game_locale()` or `BA_LOCALE`, which
must be the `en.json` inside the install, beside `helpstructure.json`.

```sh
python tools/build_wiki_data.py --out web/wiki-data.json
python tools/build_wiki_data.py --data-dir "/path/to/Big Ambitions_Data" --buildings /path/to/ba_buildings.json
```

`python build_web.py` runs the first. `web/wiki-data.json` is committed indented for a
readable diff; assembly writes the gitignored `web/wiki-data.min.json`, which the page
fetches. Tests: `python -m unittest discover -s tests -p "test_wiki*.py"`, with synthetic
fixtures only.

## Hand-written topics

A topic is an article about something the game's help never states, such as how rent is
computed: one object per article in `tools/wiki_topics.json`, carried into `topics`
exactly as written. Each has `slug`, `title`, `lede`, `sections` (a `heading`, its
`paragraphs`, at most one `table` of `columns` and `rows`) and a `provenance` line.
`validate_topics` refuses a missing provenance line, a duplicate slug, a section without
paragraphs and a table row that does not fit its columns.

- Paragraphs use the help's own `**bold**` and `[label](target)` markup and render under
  the **Big Copilot** badge.
- State the date and game build the numbers were checked against, in the text and in
  `provenance`.
- It is routed as `#wiki/topic%2F<slug>` and gets `/wiki/topic/<slug>/`. Mark a new one by
  listing its slug in `WIKI_NEW.topics` in `web/wiki.js`.
- Nothing rebuilds a topic: review each on every game update ([Supporting a new game
  build](game-update.md)). An edit to `tools/wiki_topics.json` alone needs only
  `python build_web.py --assemble`.

## Static pages for search engines

`tools/wiki_pages.py` writes the entries as plain HTML from the committed
`web/wiki-data.json`: `/wiki/`, `/wiki/c/<category id>/`, `/wiki/<page id>/`,
`/wiki/topic/<slug>/`, `/sitemap.xml` and `/robots.txt`. `python build_web.py` and
`--assemble` write them and remove pages the payload no longer has; `--check` rebuilds them
in memory and reports a missing, edited or orphaned page. `python tools/wiki_pages.py` runs
it alone, without the game.

- **Slugs are the payload's ids, unchanged**, because they are linked from outside. An id
  that cannot stand as a path segment, or would shadow `c` or `topic`, stops the build.
- English only, `lang="en"`. Furniture gets no page; links to it go to `/#wiki/<id>`.
- The markup follows `web/wiki.js` (`wikiInline`, `wikiBody`); `tests/test_wiki_pages.py`
  runs `wikiBlocks` in node over every committed body and fails when it and
  `markdown_blocks` disagree. A link to a missing page, or to the page itself, is text.
- Each page has a canonical `https://bigcopilot.com/wiki/.../` URL, Open Graph and Twitter
  tags, and JSON-LD (`<script type="application/ld+json">`, never executed, with `<`, `>`
  and `&` escaped).
- The sitemap's `<lastmod>` and `dateModified` are `provenance.sourceDate`, so rebuilds stay
  byte-identical; `/`, `/wiki/` and the topics carry no date.
- No executable script and no third-party request; the only request is `/fonts/fonts.css`.
