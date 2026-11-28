const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {at} = require('./_slice.cjs');

const source = fs.readFileSync(path.join(__dirname, '..', 'web', 'worker.js'), 'utf8');
const handler = source.slice(at(source, 'function writeText('));
const names = ['SAVE_DIR', 'DATA_DIR', 'HISTORY', 'LOCALE', 'NAMES'].map((name) => {
  const line = source.split(/\r?\n/).find((l) => l.startsWith(`const ${name} =`));
  assert.ok(line, name);
  return line;
}).join('\n');

function worker({failSection = false} = {}) {
  const files = new Map();
  const posted = [];
  const writes = [];
  const calls = [];
  const py = {
    FS: {
      writeFile(p, data) { writes.push(p); files.set(p, typeof data === 'string' ? data : new Uint8Array(data)); },
      readFile(p) { if (!files.has(p)) throw new Error('ENOENT'); return files.get(p); },
      unlink(p) { if (!files.delete(p)) throw new Error('ENOENT'); },
      analyzePath(p) { return {exists: files.has(p)}; },
      utime() {},
    },
    runPython(code) {
      const hist = '/data/market_history.json';
      calls.push(code);
      if (code.includes('browser_section(')) {
        if (failSection) throw new Error('Traceback...\nSaveShapeError: the board hit a bug');
        const [, name, gen] = /browser_section\("(\w+)", (\d+), /.exec(code);
        return JSON.stringify({generation: Number(gen), sections: {[name]: {[name]: []}}});
      }
      if (code.includes('browser_build(') && files.has('/save/boom.hsg')) throw new Error('Traceback...\nSaveShapeError: not a save');
      if (code.includes('browser_name(')) {
        const [, rid] = /browser_name\("[^"]+", "([^"]+)"/.exec(code);
        const book = JSON.parse(files.get(hist) || '{"names":[]}');
        book.names.push(rid);
        files.set(hist, JSON.stringify(book));
        return undefined;
      }
      if ((files.get(hist) || '').startsWith('{damaged')) {
        files.set(hist + '.bad', files.get(hist));
        files.delete(hist);
      }
      return JSON.stringify({history: files.get(hist) || ''});
    },
  };
  const context = vm.createContext({
    py, postMessage: (m) => posted.push(m), performance: {now: () => 0},
    String, JSON, Uint8Array, ArrayBuffer, Math, Error, MessageChannel,
  });
  vm.runInContext(`${names}
let lastSave = null;
let localeText = null;
let queue = Promise.resolve();
let heldGen = null;
let boards = 0;
const ready = Promise.resolve();
const say = () => {};
${handler}
this.send = (data) => { onmessage({data}); return queue; };`, context);
  return {send: context.send, files, posted, writes, calls};
}

const HIST = '/data/market_history.json';
const LOCALE = '/data/en.json';
const build = (id, history, locale = '') => ({kind: 'build', id, name: 'a.hsg', bytes: new ArrayBuffer(4), mtime: 1, locale, history});

test('live provenance survives a name rebuild and resets for a file', async () => {
  const w = worker();
  await w.send({...build(1, '{}'), live: true});
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  let calls = w.calls.filter(c => c.includes('browser_build('));
  assert.ok(calls.every(c => c.endsWith(', True)')));
  await w.send(build(3, '{}'));
  calls = w.calls.filter(c => c.includes('browser_build('));
  assert.ok(calls.at(-1).endsWith(', False)'));
});

test('names asked for together each keep theirs', async () => {
  const w = worker();
  const before = JSON.stringify({names: []});
  await w.send(build(1, before));
  await Promise.all([
    w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer', history: before}),
    w.send({kind: 'name', id: 3, rid: 'b', slug: 'wine', history: before}),
  ]);
  assert.deepEqual(JSON.parse(w.files.get(HIST)).names, ['a', 'b']);
  assert.deepEqual(JSON.parse(w.posted.at(-1).history).names, ['a', 'b'], 'the page is handed both');
});

test('a build takes the history the page sends', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['old']})));
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  await w.send(build(3, JSON.stringify({names: ['page']})));
  assert.deepEqual(JSON.parse(w.files.get(HIST)).names, ['page']);
});

test('forgetting the history drops the copy the worker holds', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['old']})));
  await w.send({kind: 'forget'});
  assert.equal(w.files.has(HIST), false);
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  assert.deepEqual(JSON.parse(w.files.get(HIST)).names, ['a'], 'a name after it starts a fresh record');
  assert.deepEqual(w.posted.filter((m) => m.kind === "failed"), []);
});

test('a new en.json of the same length replaces the old one; the same text is not rewritten', async () => {
  const w = worker();
  await w.send(build(1, '', '{"a":"x"}'));
  await w.send(build(2, '', '{"a":"y"}'));
  assert.equal(w.files.get(LOCALE), '{"a":"y"}');
  await w.send(build(3, '', '{"a":"y"}'));
  assert.equal(w.writes.filter((p) => p === LOCALE).length, 2);
  await w.send(build(4, '', ''));
  assert.equal(w.files.has(LOCALE), false, 'the built-in text again: the file is gone');
});

test('a damaged history set aside is dropped by the page, and the next build starts fresh', async () => {
  const w = worker();
  await w.send(build(1, '{damaged'));
  assert.equal(w.posted.at(-1).kind, 'built');
  assert.strictEqual(w.posted.at(-1).history, '', 'the page drops its damaged copy');
  assert.equal(w.files.has(HIST + '.bad'), false, 'said once: the set-aside copy is gone');
  await w.send(build(2, '{damaged'));
  assert.strictEqual(w.posted.at(-1).history, '');
  await w.send(build(3, ''));
  await w.send({kind: 'name', id: 4, rid: 'a', slug: 'beer'});
  assert.deepEqual(JSON.parse(w.posted.at(-1).history).names, ['a'], 'a fresh record');
});

test('a build that leaves no history file for another reason hands back none', async () => {
  const w = worker();
  await w.send(build(1, ''));
  assert.strictEqual(w.posted.at(-1).history, null, 'null: the page keeps what it has stored');
});

test('a section is computed for the build the worker holds, and writes no history', async () => {
  const w = worker();
  await w.send(build(1, JSON.stringify({names: ['page']})));
  assert.equal(w.posted.at(-1).gen, 1, 'a build names its generation');
  const before = w.writes.length;
  await w.send({kind: 'section', id: 2, name: 'hiring', gen: 1});
  const reply = w.posted.at(-1);
  assert.equal(reply.kind, 'section');
  assert.equal(reply.id, 2);
  assert.equal(JSON.stringify(JSON.parse(reply.data).sections), JSON.stringify({hiring: {hiring: []}}));
  assert.equal('history' in reply, false, 'a section carries no history');
  assert.equal(w.writes.length, before, 'and writes nothing to the filesystem');
  assert.match(w.calls.at(-1), /browser_section\("hiring", 1, None\)/, 'a page that lists nothing held gets the whole chain');
});

test('a section passes on what the board holds, as a Python list (#327)', async () => {
  const w = worker();
  await w.send(build(1, ''));
  await w.send({kind: 'section', id: 2, name: 'hiring', gen: 1, have: ['staffing', 'officeStaffing', 7]});
  assert.match(w.calls.at(-1), /browser_section\("hiring", 1, \["staffing","officeStaffing"\]\)$/);
  await w.send({kind: 'section', id: 3, name: 'premises', gen: 1, have: []});
  assert.match(w.calls.at(-1), /browser_section\("premises", 1, \[\]\)$/);
});

test('a section of a build the worker no longer holds is answered stale, unrun', async () => {
  const w = worker();
  await w.send(build(1, ''));
  await w.send(build(3, ''));
  const ran = w.calls.length;
  await w.send({kind: 'section', id: 4, name: 'hiring', gen: 1});
  assert.equal(JSON.stringify(w.posted.at(-1)), JSON.stringify({kind: 'section', id: 4, stale: true}));
  assert.equal(w.calls.length, ran, 'Python is not asked');
});

test('a section still waiting when a newer build is asked for is dropped', async () => {
  const w = worker();
  await w.send(build(1, ''));
  const section = w.send({kind: 'section', id: 2, name: 'factoryStaffing', gen: 1});
  const rebuild = w.send(build(3, ''));
  await Promise.all([section, rebuild]);
  const answer = w.posted.find(m => m.id === 2);
  assert.equal(JSON.stringify(answer), JSON.stringify({kind: 'section', id: 2, stale: true}));
  assert.equal(w.calls.filter(c => c.includes('browser_section(')).length, 0);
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
  assert.equal(w.calls.filter(c => c.includes('browser_section(')).length, 0, 'the old section never ran');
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

test('a section Python cannot work out fails like a build, with its last line', async () => {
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
  assert.equal(w.files.get('/save/building-facts.json'), facts);
  assert.match(w.calls.at(-1), /facts_path="\/save\/building-facts.json"/);
  await w.send({kind: 'name', id: 2, rid: 'a', slug: 'beer'});
  assert.match(w.calls.at(-1), /facts_path="\/save\/building-facts.json"/);
  await w.send({kind: 'held', id: 3, build: true});
  assert.equal(w.posted.at(-1).facts, facts);
  assert.equal(w.posted.at(-1).bytes.byteLength, 4);
  assert.match(w.calls.at(-1), /load_save\(.*facts_path=/);
  await w.send({...build(4, '{}'), name: 'boom.hsg', facts});
  assert.equal(w.posted.at(-1).kind, 'failed');
  assert.equal(w.posted.at(-1).facts, facts);
  assert.equal(w.posted.at(-1).bytes.byteLength, 4);
  await w.send(build(5, '{}'));
  assert.equal(w.files.has('/save/building-facts.json'), false);
  assert.doesNotMatch(w.calls.at(-1), /facts_path=/);
  await w.send({kind: 'held', id: 6});
  assert.equal(w.posted.at(-1).facts, null);
  assert.deepEqual([...w.files.keys()].filter(p => p.startsWith('/save/')), ['/save/a.hsg']);
});
