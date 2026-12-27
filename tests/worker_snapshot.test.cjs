const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {spawnSync} = require('node:child_process');
const {suiteBrowser, openPage, serveWeb} = require('./_page.cjs');
const {loadShell} = require('./_shell.cjs');
const root = path.join(__dirname, '..');
const browser = suiteBrowser();
const opaqueMiB = Number(process.env.SAVE_PROBE_MIB || 16);

const instrumented = fs.readFileSync(path.join(root, 'web/worker.js'), 'utf8') + `
const originalMessage = onmessage;
onmessage = event => {
  if (event.data.kind === 'force-section-trap') {
    const target = wasm;
    wasm = new Proxy(target, {
      get(obj, prop) {
        if (prop === 'wasm_browser_section') {
          return () => { throw new WebAssembly.RuntimeError('unreachable'); };
        }
        return obj[prop];
      },
    });
    postMessage({kind: 'force-section-trap', id: event.data.id});
    return;
  }
  if (event.data.kind !== 'memory-probe') return originalMessage(event);
  queue = queue.then(async () => {
    await ready;
    if (event.data.limit) wasm.wasm_set_max_decompressed(event.data.limit);
    const files = [];
    if (lastSave) {
      files.push(lastSave.name);
      if (lastSave.facts) files.push('building-facts.json');
    }
    postMessage({kind: 'memory-probe', id: event.data.id, files: files.sort(),
      heap: wasm.memory.buffer.byteLength, hasBuild: wasm.wasm_has_build()});
  });
};
`;

test('real worker keeps raw snapshots and facts paired through repeated refreshes and failures', async t => {
  const made = spawnSync(process.env.PYTHON || 'python3', ['-c', `
import base64, json
from tests.es3_fixture import encode, link_company
from tests.test_building_facts import facts_for
root = link_company()
root['characterId'] = 'synthetic-memory'
root['buildNumberAtLastSave'] = 3682
root['modData'] = [{'$k': 'opaque.synthetic', '$v': 'x' * (${opaqueMiB} * 1024 * 1024)}]
raw = encode(root)
print(json.dumps({'raw': base64.b64encode(raw).decode(), 'facts': facts_for(raw, root)}))
`], {cwd: root, encoding: 'utf8', maxBuffer: 2 * 1024 * 1024});
  assert.equal(made.status, 0, made.stderr);
  const fixture = JSON.parse(made.stdout), raw = Buffer.from(fixture.raw, 'base64');
  const {page, context} = await openPage(t, await browser());
  await serveWeb(context, {host: 'snapshot.test', files: {
    '/index.html': '<!doctype html><html><body>Synthetic worker probe</body></html>',
    '/worker.js': instrumented,
    '/synthetic.hsg': raw,
  }});
  await page.goto('https://snapshot.test/');
  const result = await page.evaluate(async ({facts, length}) => {
    const worker = new Worker('/worker.js', {type: 'module'});
    let next = 1;
    const pending = new Map();
    worker.onmessage = ({data}) => {
      if (pending.has(data.id)) { pending.get(data.id)(data); pending.delete(data.id); }
    };
    worker.postMessage({kind: 'init', assets: null});
    function ask(msg, transfer = []) {
      return new Promise(resolve => {
        const id = next++;
        pending.set(id, resolve);
        worker.postMessage({...msg, id}, transfer);
      });
    }
    async function build(factsText = JSON.stringify(facts), name = 'live.bcsave') {
      const bytes = await (await fetch('/synthetic.hsg')).arrayBuffer();
      const reply = ask({kind: 'build', name, bytes, facts: factsText, mtime: 1, live: true}, [bytes]);
      if (bytes.byteLength !== 0) throw new Error('save bytes were copied instead of transferred');
      return reply;
    }
    const results = [], heaps = [];
    for (let i = 0; i < 5; i++) {
      results.push((await build()).kind);
      const probe = await ask({kind: 'memory-probe'});
      if (probe.hasBuild !== 1) throw new Error('build not held');
      heaps.push(probe.heap);
    }
    const held = await ask({kind: 'held'});
    const heldLength = held.bytes.byteLength;
    const paired = held.facts === JSON.stringify(facts);
    const beforeFiles = (await ask({kind: 'memory-probe'})).files;
    const badFacts = await build(JSON.stringify({...facts, saveSha256: '0'.repeat(64)}));
    const invalidHeld = await ask({kind: 'held'});
    await ask({kind: 'memory-probe', limit: 1024});
    const exceeded = await build();
    await ask({kind: 'memory-probe', limit: 512 * 1024 * 1024});
    const recovered = await build();
    const plain = await build(null, 'plain.hsg');
    const plainHeld = await ask({kind: 'held'});
    const afterFiles = (await ask({kind: 'memory-probe'})).files;
    worker.terminate();
    return {results, heaps, heldLength, paired, beforeFiles,
      invalid: badFacts.kind, invalidFacts: invalidHeld.facts, invalidBytes: invalidHeld.bytes.byteLength,
      exceeded: exceeded.kind, exceededError: exceeded.error, failureFacts: exceeded.facts,
      failureBytes: exceeded.bytes.byteLength, recovered: recovered.kind, plain: plain.kind,
      plainFacts: plainHeld.facts, afterFiles, expected: length};
  }, {facts: fixture.facts, length: raw.length});
  assert.deepEqual(result.results, Array(5).fill('built'));
  assert.equal(result.heldLength, raw.length);
  assert.equal(result.paired, true);
  assert.deepEqual(result.beforeFiles, ['building-facts.json', 'live.bcsave']);
  assert.equal(result.invalid, 'failed');
  assert.equal(JSON.parse(result.invalidFacts).saveSha256, '0'.repeat(64));
  assert.equal(result.invalidBytes, raw.length);
  assert.equal(result.exceeded, 'failed');
  assert.match(result.exceededError, /decompressed safety limit/);
  assert.deepEqual(JSON.parse(result.failureFacts), fixture.facts);
  assert.equal(result.failureBytes, raw.length);
  assert.equal(result.recovered, 'built');
  assert.equal(result.plain, 'built');
  assert.equal(result.plainFacts, null);
  assert.deepEqual(result.afterFiles, ['plain.hsg']);
  t.diagnostic(`WASM heap MiB after five ${opaqueMiB * 2} MiB ES3 refreshes: ` + result.heaps.map(n => (n / 2 ** 20).toFixed(1)).join(', '));

  const {shell} = loadShell({globals: {TextEncoder, Uint8Array,
    btoa: value => Buffer.from(value, 'binary').toString('base64')}});
  const packed = shell.portableSaveBytes(raw, JSON.stringify(fixture.facts));
  const portable = JSON.parse(new TextDecoder().decode(packed));
  assert.deepEqual(Buffer.from(portable.save, 'base64'), raw);
  assert.deepEqual(portable.facts, fixture.facts);
});

test('real WASM worker handles history, naming, custom locale, sections, malformed saves, memory bombs, and trap recovery', async t => {
  const made = spawnSync(process.env.PYTHON || 'python3', ['-c', `
import base64, gzip, json, struct
from tests.es3_fixture import encode, link_company
from tests.save_fixtures import data_company, data_names
good = encode(data_company())
bad_reg = link_company(); bad_reg['BuildingRegistrations'] = [None]
bad_fin = link_company(); bad_fin['financialSummaries'] = [{}]
bad_min = link_company(); bad_min['Minute'] = float('nan')
bad_hr = link_company(); bad_hr['Hour'] = 'invalid'
bad_loan = link_company(); bad_loan['Loans'] = [None]
inactive_ev = link_company(); inactive_ev['marketEvents'] = [{'stopped': True, 'startDay': 1, 'durationInDays': 5}]
packed_hdr = bytes([2, 0x2e, 3, 1, 1, 0, 0, 0, 65, 0, 0x2e, 8]) + struct.pack('<ii', 600000, 1)
packed_bomb = gzip.compress(packed_hdr + (b'\\x00' * 600000) + bytes([5, 5]), compresslevel=1)
custom_locale = dict(data_names())
custom_locale['menu_options_others_language'] = 'Language'
custom_locale['ba:itemname_cheapfood'] = 'Custom Test Burger'
prior_history = {
  'version': 1,
  'characters': {
    **{f'old_char_{i}': {'ledger': {'1': {'cash': i}}, 'lineNames': {f'r{i}': f's{i}'}} for i in range(1, 8)},
    'PAYLOADco': {'ledger': {str(d): {'cash': d * 100} for d in range(1, 61)}},
  },
}
print(json.dumps({
  'good': base64.b64encode(good).decode(),
  'badReg': base64.b64encode(encode(bad_reg)).decode(),
  'badFin': base64.b64encode(encode(bad_fin)).decode(),
  'badMin': base64.b64encode(encode(bad_min)).decode(),
  'badHr': base64.b64encode(encode(bad_hr)).decode(),
  'badLoan': base64.b64encode(encode(bad_loan)).decode(),
  'inactiveEv': base64.b64encode(encode(inactive_ev)).decode(),
  'packedBomb': base64.b64encode(packed_bomb).decode(),
  'customLocale': json.dumps(custom_locale),
  'priorHistory': json.dumps(prior_history),
}))
`], {cwd: root, encoding: 'utf8', maxBuffer: 4 * 1024 * 1024});
  assert.equal(made.status, 0, made.stderr);
  const f = JSON.parse(made.stdout);
  const {page, context} = await openPage(t, await browser());
  await serveWeb(context, {host: 'wasm-edge.test', files: {
    '/index.html': '<!doctype html><html><body>Real WASM edge probe</body></html>',
    '/worker.js': instrumented,
    '/good.hsg': Buffer.from(f.good, 'base64'),
    '/bad-reg.hsg': Buffer.from(f.badReg, 'base64'),
    '/bad-fin.hsg': Buffer.from(f.badFin, 'base64'),
    '/bad-min.hsg': Buffer.from(f.badMin, 'base64'),
    '/bad-hr.hsg': Buffer.from(f.badHr, 'base64'),
    '/bad-loan.hsg': Buffer.from(f.badLoan, 'base64'),
    '/inactive-ev.hsg': Buffer.from(f.inactiveEv, 'base64'),
    '/packed-bomb.hsg': Buffer.from(f.packedBomb, 'base64'),
  }});
  await page.goto('https://wasm-edge.test/');
  const out = await page.evaluate(async ({customLocale, priorHistory}) => {
    const worker = new Worker('/worker.js', {type: 'module'});
    let next = 1;
    const pending = new Map();
    worker.onmessage = ({data}) => {
      if (pending.has(data.id)) { pending.get(data.id)(data); pending.delete(data.id); }
    };
    worker.postMessage({kind: 'init', assets: null});
    const ask = (msg, transfer = []) => new Promise(resolve => {
      const id = next++;
      pending.set(id, resolve);
      worker.postMessage({...msg, id}, transfer);
    });
    const fetchBuild = async (url, extra = {}) => {
      const bytes = await (await fetch(url)).arrayBuffer();
      return ask({kind: 'build', name: url.slice(1), bytes, mtime: 1, ...extra}, [bytes]);
    };

    const damaged = await fetchBuild('/good.hsg', {history: '{corrupt'});
    const fresh = await fetchBuild('/good.hsg', {history: ''});
    const named = await ask({kind: 'name', rid: 'recipe_test_1', slug: 'custom_slug'});
    const sec1 = await ask({kind: 'section', name: 'products', gen: named.gen, have: []});
    const stale = await ask({kind: 'section', name: 'products', gen: fresh.gen, have: []});

    const withLocale = await fetchBuild('/good.hsg', {locale: customLocale, history: named.history});
    const hasCustom = withLocale.data.includes('Custom Test Burger');
    const resetLocale = await fetchBuild('/good.hsg', {locale: '', history: withLocale.history});
    const hasCustomAfterReset = resetLocale.data.includes('Custom Test Burger');

    const migrated = await fetchBuild('/good.hsg', {history: priorHistory});
    const migratedBook = JSON.parse(migrated.history);
    const badReg = await fetchBuild('/bad-reg.hsg');
    const badFin = await fetchBuild('/bad-fin.hsg');
    const badMin = await fetchBuild('/bad-min.hsg');
    const badHr = await fetchBuild('/bad-hr.hsg');
    const badLoan = await fetchBuild('/bad-loan.hsg');
    const inactiveEv = await fetchBuild('/inactive-ev.hsg');
    const heapBeforeBomb = (await ask({kind: 'memory-probe'})).heap;
    const bomb = await fetchBuild('/packed-bomb.hsg');
    const heapAfterBomb = (await ask({kind: 'memory-probe'})).heap;

    const beforeTrap = await fetchBuild('/good.hsg', {locale: customLocale, history: ''});
    await ask({kind: 'force-section-trap'});
    const trapped = await ask({kind: 'section', name: 'products', gen: beforeTrap.gen, have: []});
    const namedAfterTrap = await ask({kind: 'name', rid: 'post_trap_recipe', slug: 'beer'});
    const postTrapBook = JSON.parse(namedAfterTrap.history || '{}');
    const hasCustomAfterTrap = namedAfterTrap.data.includes('Custom Test Burger');

    worker.terminate();
    return {
      damagedKind: damaged.kind, damagedHistory: damaged.history,
      freshKind: fresh.kind, namedKind: named.kind, namedHasRid: (named.history || '').includes('recipe_test_1'),
      sec1Kind: sec1.kind, staleFlag: stale.stale,
      hasCustom, hasCustomAfterReset,
      migratedKind: migrated.kind,
      migratedChars: Object.keys(migratedBook.characters || {}).length,
      migratedLedgerDays: Object.keys(migratedBook.characters?.PAYLOADco?.ledger || {}).length,
      badKinds: [badReg.kind, badFin.kind, badMin.kind, badHr.kind, badLoan.kind],
      badTraces: [badReg.trace, badFin.trace, badMin.trace, badHr.trace, badLoan.trace],
      inactiveEvKind: inactiveEv.kind,
      bombKind: bomb.kind, bombTrace: bomb.trace, heapBeforeBomb, heapAfterBomb,
      trappedKind: trapped.kind, afterTrapKind: namedAfterTrap.kind,
      postTrapUnderPayloadCo: postTrapBook.characters?.PAYLOADco?.lineNames?.post_trap_recipe || null,
      postTrapDefaultKeys: Object.keys(postTrapBook.characters?.default || {}),
      hasCustomAfterTrap,
    };
  }, {customLocale: f.customLocale, priorHistory: f.priorHistory});

  assert.equal(out.damagedKind, 'built');
  assert.strictEqual(out.damagedHistory, '');
  assert.equal(out.freshKind, 'built');
  assert.equal(out.namedKind, 'built');
  assert.equal(out.namedHasRid, true);
  assert.equal(out.sec1Kind, 'section');
  assert.equal(out.staleFlag, true);
  assert.equal(out.hasCustom, true);
  assert.equal(out.hasCustomAfterReset, false);
  assert.equal(out.migratedKind, 'built');
  assert.equal(out.migratedChars, 8, 'all 8 existing browser characters must be retained');
  assert.equal(out.migratedLedgerDays, 60, '60 ledger days must be retained');
  assert.deepEqual(out.badKinds, ['failed', 'failed', 'failed', 'failed', 'failed']);
  for (const trace of out.badTraces) assert.match(trace, /^SaveShapeError:/);
  assert.equal(out.inactiveEvKind, 'built');
  assert.equal(out.bombKind, 'failed');
  assert.match(out.bombTrace, /SaveFormatError:.*decoded memory budget/);
  assert.ok(out.heapAfterBomb - out.heapBeforeBomb < 8 * 1024 * 1024, 'packed bomb did not grow heap');
  assert.equal(out.trappedKind, 'failed');
  assert.equal(out.afterTrapKind, 'built');
  assert.equal(out.postTrapUnderPayloadCo, 'beer', 'active character survived trap recovery for immediate name');
  assert.deepEqual(out.postTrapDefaultKeys, []);
  assert.equal(out.hasCustomAfterTrap, true, 'locale overlay survived WASM trap recovery');
});
