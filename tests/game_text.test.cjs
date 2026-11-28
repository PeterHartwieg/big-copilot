const {test} = require('node:test');
const assert = require('node:assert/strict');
const {en, enRe} = require('./_i18n.cjs');
const {loadShell} = require('./_shell.cjs');

const ENGLISH = {'ba:neighborhood_global': 'Global', menu_options_others_language: 'Language'};
const GERMAN = {'ba:neighborhood_global': 'Global', menu_options_others_language: 'Sprache'};

function setup(kept = '') {
  const storage = {ledger_locale: kept};
  const notes = [];
  const builds = [];
  const {shell, scope: context} = loadShell({globals: {localStorage: {
    getItem: (key) => (key in storage ? storage[key] : null),
    setItem(key, value) { storage[key] = value; },
    removeItem(key) { delete storage[key]; },
  }}});
  context.stored.get = (key) => storage[key] || '';
  context.stored.set = (key, value) => { storage[key] = value; return true; };
  Object.assign(context, {
    note: (...args) => notes.push(args.map((a) => (typeof a === 'function' ? a() : a))),
    localeState() { context.painted = (context.painted || 0) + 1; },
    buildFrom(f) { builds.push(f); },
  });
  const api = {gameTextLanguage: shell.gameTextLanguage, dropForeignLocale: shell.dropForeignLocale,
    takeLocale: context.takeLocale, resetLocale: context.resetLocale};
  return {api, storage, notes, builds, context};
}

const file = (name, table) => ({name, text: async () => JSON.stringify(table)});

test('English and the built-in text pass; another language is named from its file', () => {
  const {api} = setup();
  assert.equal(api.gameTextLanguage(ENGLISH, 'en.json'), null);
  assert.equal(api.gameTextLanguage({'ba:neighborhood_global': 'Global'}, 'gametext.json'), null);
  assert.equal(api.gameTextLanguage(GERMAN, 'de.json'), 'German');
  assert.equal(api.gameTextLanguage(GERMAN, 'my text.json'), '');
  assert.equal(api.gameTextLanguage(GERMAN, 'en.json'), '');
  assert.equal(api.gameTextLanguage(GERMAN, 'zh-cn.json'), 'Chinese (China)');
});

test('a German file is refused with a note and never stored', async () => {
  const {api, storage, notes} = setup();
  await api.takeLocale(file('de.json', GERMAN));
  assert.equal(storage.ledger_locale, '');
  assert.deepEqual(notes.at(-1).slice(0, 2), ['warn', en("app.locale.language", {"language":"German"})]);
  assert.match(notes.at(-1)[2], enRe("app.locale.english"));
});

test('a renamed foreign file still says it is not English', async () => {
  const {api, notes} = setup();
  await api.takeLocale(file('en (1).json', GERMAN));
  assert.equal(notes.at(-1)[1], en("app.locale.notenglish"));
});

test('the English file is stored as before', async () => {
  const {api, storage} = setup();
  await api.takeLocale(file('en.json', ENGLISH));
  assert.deepEqual(JSON.parse(storage.ledger_locale), ENGLISH);
});

test('a foreign file kept before the check is dropped; English and junk are left alone', () => {
  for (const [kept, left] of [[JSON.stringify(GERMAN), false], [JSON.stringify(ENGLISH), true], ['{not json', true]]) {
    const {api, storage} = setup(kept);
    api.dropForeignLocale();
    assert.equal('ledger_locale' in storage, left, kept);
  }
});

test('the built-in text can be put back, and the board is read without the kept file', () => {
  const {api, storage, builds, context} = setup(JSON.stringify(ENGLISH));
  const save = {name: 'x.hsg'};
  context.lastFile = save; context.lastFileGen = 0;
  api.resetLocale();
  assert.equal('ledger_locale' in storage, false);
  assert.equal(context.painted, 1, 'the chip says built in again');
  assert.deepEqual(builds, [save]);
});
