const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {at} = require('./_slice.cjs');

const source = fs.readFileSync(path.join(__dirname, '..', 'web', 'worker.js'), 'utf8');
const helpers = source.slice(at(source, 'function readWasmString('), at(source, 'async function instantiateRuntime('));
const handler = source.slice(at(source, 'function setLocale('));

function worker({failSection = false, omitHistory = false} = {}) {
  const posted = [];
  const localeWrites = [];
  const calls = [];
  const mem = new Uint8Array(256 * 1024);
  let bump = 16;
  let resultPtr = 0, resultLen = 0;
  let histPtr = 0, histLen = 0, histStatus = 0;
  let currentLocale = '';

  const putStr = (text) => {
    const bytes = new TextEncoder().encode(text);
    const p = bump;
    bump += bytes.length;
    mem.set(bytes, p);
    return [p, bytes.length];
  };
  const getStr = (ptr, len) => len ? new TextDecoder().decode(mem.subarray(ptr, ptr + len)) : '';

  const wasm = {
    memory: {buffer: mem.buffer},
    wasm_alloc(len) { const p = bump; bump += len; return p; },
    wasm_free() {},
    wasm_result_ptr() { return resultPtr; },
    wasm_result_len() { return resultLen; },
    wasm_history_ptr() { return histPtr; },
    wasm_history_len() { return histLen; },
    wasm_history_status() { return histStatus; },
    wasm_set_locale(ptr, len) {
      currentLocale = getStr(ptr, len);
      localeWrites.push(currentLocale);
      return 0;
    },
    wasm_read_build_number(sp, sl, fp, fl) {
      const facts = getStr(fp, fl);
      calls.push({fn: 'readBuildNumber', bytes: sl, facts});
      return 3682;
    },
    wasm_browser_build(sp, sl, fp, fl, hp, hl, mp, ml, gen, live) {
      const meta = JSON.parse(getStr(mp, ml));
      const facts = getStr(fp, fl);
      const hist = getStr(hp, hl);
      calls.push({fn: 'build', name: meta.source, facts, hist, gen, live: !!live});
      if (meta.source === 'boom.hsg') {
        [resultPtr, resultLen] = putStr('not a save');
        return -1;
      }
      if (hist.startsWith('{damaged')) {
        histStatus = -1;
        histPtr = 0;
        histLen = 0;
        [resultPtr, resultLen] = putStr(JSON.stringify({history: ''}));
        return 0;
      }
      if (omitHistory) {
        histStatus = 0;
        histPtr = 0;
        histLen = 0;
      } else {
        histStatus = 1;
        [histPtr, histLen] = putStr(hist || '');
      }
      [resultPtr, resultLen] = putStr(JSON.stringify({history: hist || ''}));
      return 0;
    },
    wasm_browser_section(np, nl, hp, hl, gen) {
      const name = getStr(np, nl);
      const haveRaw = getStr(hp, hl);
      const have = haveRaw ? JSON.parse(haveRaw) : null;
      calls.push({fn: 'section', name, gen, have});
      if (failSection) {
        [resultPtr, resultLen] = putStr('the board hit a bug');
        return -1;
      }
      [resultPtr, resultLen] = putStr(JSON.stringify({generation: gen, sections: {[name]: {[name]: []}}}));
      return 0;
    },
    wasm_browser_name(hp, hl, rp, rl, sp, sl, hasSlug) {
      const hist = getStr(hp, hl);
      const rid = getStr(rp, rl);
      const slug = hasSlug ? getStr(sp, sl) : null;
      calls.push({fn: 'name', rid, slug});
      const book = JSON.parse(hist || '{"names":[]}');
      book.names.push(rid);
      histStatus = 1;
      [histPtr, histLen] = putStr(JSON.stringify(book));
      return 0;
    },
  };

  const context = vm.createContext({
    wasm, postMessage: (m) => posted.push(m), performance: {now: () => 0},
    String, JSON, Uint8Array, ArrayBuffer, Math, Error, Date, MessageChannel,
    TextEncoder, TextDecoder, console: {error() {}},
  });
  vm.runInContext(`const MONTHS = ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"];
const encoder = new TextEncoder();
const decoder = new TextDecoder();
let lastSave = null;
let historyText = null;
let localeText = null;
let queue = Promise.resolve();
let heldGen = null;
let boards = 0;
const ready = Promise.resolve();
const say = () => {};
${helpers}
${handler}
this.send = (data) => { onmessage({data}); return queue; };
this.state = () => ({historyText, localeText, lastSave});`, context);
  return {
    send: context.send,
    state: context.state,
    posted,
    localeWrites,
    calls,
    get currentLocale() { return currentLocale; },
  };
}

const build = (id, history, locale = '') => ({kind: 'build', id, name: 'a.hsg', bytes: new ArrayBuffer(4), mtime: 1, locale, history});

test('live provenance survives a name rebuild and resets for a file', async () => {
  const w = worker();
  await w.send({...build(1, '{}'), live: true});
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  let builds = w.calls.filter(c => c.fn === 'build');
  assert.ok(builds.every(c => c.live === true));
  await w.send(build(3, '{}'));
  builds = w.calls.filter(c => c.fn === 'build');
  assert.equal(builds.at(-1).live, false);
});

test('names asked for together each keep theirs', async () => {
  const w = worker();
  const before = JSON.stringify({names: []});
  await w.send(build(1, before));
  await Promise.all([
    w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer', history: before}),
    w.send({kind: 'name', id: 3, rid: 'b', slug: 'wine', history: before}),
  ]);
  assert.deepEqual(JSON.parse(w.state().historyText).names, ['a', 'b']);
  assert.deepEqual(JSON.parse(w.posted.at(-1).history).names, ['a', 'b'], 'the page is handed both');
});

test('a build takes the history the page sends', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['old']})));
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  await w.send(build(3, JSON.stringify({names: ['page']})));
  assert.deepEqual(JSON.parse(w.state().historyText).names, ['page']);
});

test('forgetting the history drops the copy the worker holds', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['old']})));
  await w.send({kind: 'forget'});
  assert.equal(w.state().historyText, null);
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  assert.deepEqual(JSON.parse(w.state().historyText).names, ['a'], 'a name after it starts a fresh record');
  assert.deepEqual(w.posted.filter((m) => m.kind === 'failed'), []);
});

test('a new en.json of the same length replaces the old one; the same text is not rewritten', async () => {
  const w = worker();
  await w.send(build(1, '', '{"a":"x"}'));
  await w.send(build(2, '', '{"a":"y"}'));
  assert.equal(w.currentLocale, '{"a":"y"}');
  await w.send(build(3, '', '{"a":"y"}'));
  assert.equal(w.localeWrites.length, 2);
  await w.send(build(4, '', ''));
  assert.equal(w.currentLocale, '', 'the built-in text again: the overlay is cleared');
});

test('a damaged history set aside is dropped by the page, and the next build starts fresh', async () => {
  const w = worker();
  await w.send(build(1, '{damaged'));
  assert.equal(w.posted.at(-1).kind, 'built');
  assert.strictEqual(w.posted.at(-1).history, '', 'the page drops its damaged copy');
  assert.equal(w.state().historyText, null);
  await w.send(build(2, '{damaged'));
  assert.strictEqual(w.posted.at(-1).history, '');
  await w.send(build(3, ''));
  await w.send({kind: 'name', id: 4, rid: 'a', slug: 'beer'});
  assert.deepEqual(JSON.parse(w.posted.at(-1).history).names, ['a'], 'a fresh record');
});

test('a build that leaves no history hands back null', async () => {
  const w = worker({omitHistory: true});
  await w.send(build(1, ''));
  assert.strictEqual(w.posted.at(-1).history, null, 'null: the page keeps what it has stored');
});

test('a section is computed for the build the worker holds, and writes no history', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['page']})));
  assert.equal(w.posted.at(-1).gen, 1, 'a build names its generation');
  const before = w.localeWrites.length;
  await w.send({kind: 'section', id: 2, name: 'hiring', gen: 1});
  const reply = w.posted.at(-1);
  assert.equal(reply.kind, 'section');
  assert.equal(reply.id, 2);
  assert.equal(JSON.stringify(JSON.parse(reply.data).sections), JSON.stringify({hiring: {hiring: []}}));
  assert.equal('history' in reply, false, 'a section carries no history');
  assert.equal(w.localeWrites.length, before);
  assert.deepEqual(w.calls.at(-1), {fn: 'section', name: 'hiring', gen: 1, have: null});
});

test('a section passes on what the board holds as a string list', async () => {
  const w = worker();
  await w.send(build(1, ''));
  await w.send({kind: 'section', id: 2, name: 'hiring', gen: 1, have: ['staffing', 'officeStaffing', 7]});
  assert.deepEqual(w.calls.at(-1), {fn: 'section', name: 'hiring', gen: 1, have: ['staffing', 'officeStaffing']});
  await w.send({kind: 'section', id: 3, name: 'premises', gen: 1, have: []});
  assert.deepEqual(w.calls.at(-1), {fn: 'section', name: 'premises', gen: 1, have: []});
});

test('a section of a build the worker no longer holds is answered stale, unrun', async () => {
  const w = worker();
  await w.send(build(1, ''));
  await w.send(build(3, ''));
  const ran = w.calls.length;
  await w.send({kind: 'section', id: 4, name: 'hiring', gen: 1});
  assert.equal(JSON.stringify(w.posted.at(-1)), JSON.stringify({kind: 'section', id: 4, stale: true}));
  assert.equal(w.calls.length, ran, 'WASM is not asked');
});

test('a section still waiting when a newer build is asked for is dropped', async () => {
  const w = worker();
  await w.send(build(1, ''));
  const section = w.send({kind: 'section', id: 2, name: 'factoryStaffing', gen: 1});
  const rebuild = w.send(build(3, ''));
  await Promise.all([section, rebuild]);
  const answer = w.posted.find(m => m.id === 2);
  assert.equal(JSON.stringify(answer), JSON.stringify({kind: 'section', id: 2, stale: true}));
  assert.equal(w.calls.filter(c => c.fn === 'section').length, 0);
  assert.equal(w.posted.at(-1).gen, 3);
});

test('a build delivered after a section has reached the front of the queue still goes first', async () => {
  const w = worker();
  await w.send(build(1, ''));
  const section = w.send({kind: 'section', id: 2, name: 'hiring', gen: 1});
  for (let i = 0; i < 5; i++) await Promise.resolve();
  const rebuild = w.send(build(3, ''));
  await Promise.all([section, rebuild]);
  assert.equal(JSON.stringify(w.posted.find(m => m.id === 2)), JSON.stringify({kind: 'section', id: 2, stale: true}));
  assert.equal(w.calls.filter(c => c.fn === 'section').length, 0, 'the old section never ran');
});

test('a build that fails leaves no build to ask sections of', async () => {
  const w = worker();
  await w.send(build(1, ''));
  await w.send({kind: 'build', id: 2, name: 'boom.hsg', bytes: new ArrayBuffer(4), mtime: 1, locale: '', history: ''});
  assert.equal(w.posted.at(-1).kind, 'failed');
  await w.send({kind: 'section', id: 3, name: 'hiring', gen: 1});
  assert.equal(w.posted.at(-1).gone, true, 'the older board is not served, and no newer one is coming');
  await w.send({kind: 'section', id: 4, name: 'hiring', gen: 2});
  assert.equal(w.posted.at(-1).gone, true, 'nor the failed one');
});

test('a section the reader cannot work out fails like a build, with its last line', async () => {
  const w = worker({failSection: true});
  await w.send(build(1, ''));
  await w.send({kind: 'section', id: 2, name: 'hiring', gen: 1});
  const reply = w.posted.at(-1);
  assert.equal(reply.kind, 'failed');
  assert.equal(reply.id, 2);
  assert.equal(reply.error, 'the board hit a bug');
  assert.match(reply.trace, /SaveShapeError: the board hit a bug/);
  assert.equal(reply.bytes, null);
});

test('separate facts survive name rebuilds, held saves and failures, then clear on a file', async () => {
  const w = worker(), facts = JSON.stringify({stamp: 'one'});
  await w.send({...build(1, '{"names":[]}'), name: 'live.bcsave', facts});
  assert.equal(w.state().lastSave.facts, facts);
  assert.equal(w.calls.at(-1).facts, facts);
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  assert.equal(w.calls.at(-1).facts, facts);
  await w.send({kind: 'held', id: 3, build: true});
  assert.equal(w.posted.at(-1).facts, facts);
  assert.equal(w.posted.at(-1).bytes.byteLength, 4);
  assert.equal(w.posted.at(-1).build, 3682);
  assert.equal(w.calls.at(-1).fn, 'readBuildNumber');
  assert.equal(w.calls.at(-1).facts, facts);
  await w.send({...build(4, '{}'), name: 'boom.hsg', facts});
  assert.equal(w.posted.at(-1).kind, 'failed');
  assert.equal(w.posted.at(-1).facts, facts);
  assert.equal(w.posted.at(-1).bytes.byteLength, 4);
  await w.send(build(5, '{}'));
  assert.equal(w.state().lastSave.facts, null);
  assert.equal(w.calls.at(-1).facts, '');
  await w.send({kind: 'held', id: 6});
  assert.equal(w.posted.at(-1).facts, null);
  assert.equal(w.state().lastSave.name, 'a.hsg');
});
