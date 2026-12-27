const {test} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {createHash} = require('node:crypto');
const hash = text => createHash('sha256').update(text).digest('hex');
const buffer = text => new TextEncoder().encode(text).buffer;

const source = fs.readFileSync(path.join(__dirname, '..', 'web/worker.js'), 'utf8');
const buildWeb = fs.readFileSync(path.join(__dirname, '..', 'build_web.py'), 'utf8');
const pyTuple = name => {
  const match = buildWeb.match(new RegExp(`^${name} = \\(([^)]*)\\)`, 'm'));
  if (!match) throw new Error(`${name} not found in build_web.py`);
  return [...match[1].matchAll(/"([^"]+)"/g)].map(m => m[1]);
};
const files = [...pyTuple('WASM_CODE'), ...pyTuple('PY_DATA')];
const deferred = () => {
  let resolve, reject;
  const promise = new Promise((a, b) => { resolve = a; reject = b; });
  return {promise, resolve, reject};
};
const flush = () => new Promise(resolve => setImmediate(resolve));

test('legacy stamped callers without init fail immediately and every queued caller receives the startup error', async () => {
  const messages = [];
  const context = vm.createContext({URL, performance, ArrayBuffer, TextEncoder, TextDecoder,
    console: {error() {}}, self: {location: {href: 'https://worker.test/worker.js?v=previous-release'}},
    postMessage: message => messages.push(message),
    fetch() {assert.fail('legacy protocol must not download mutable files');},
    WebAssembly: {instantiate() {assert.fail('legacy protocol must not start the runtime');}}});
  vm.runInContext(source, context);
  for (const [id, kind] of [[7, 'build'], [8, 'section'], [9, 'held']])
    context.onmessage({data: {id, kind, name: 'synthetic.hsg', bytes: new ArrayBuffer(8)}});
  await flush();
  assert.equal(messages.filter(m => m.kind === 'startup-failed').length, 1);
  for (const id of [7, 8, 9]) assert.ok(messages.some(m => m.id === id && m.kind === 'failed' && m.error.includes('Reload')));
  assert.ok(messages.every(m => m.error.includes('reader protocol')));
});

async function startup(stamp = 'audit', configure = manifest => manifest) {
  const manifest = stamp ? {schema: 1, worker: {url: `assets/${'a'.repeat(64)}/worker.js`, sha256: 'a'.repeat(64)},
    files: Object.fromEntries(files.map(name => [name, {url: `assets/${hash(name)}/${name}`, sha256: hash(name)}]))} : null;
  const runtime = deferred(), requests = new Map(), messages = [];
  let initedData = null, instantiatedBytes = null, progressCb = null;
  const mem = new Uint8Array(65536);
  let bump = 16;
  const mockExports = {
    memory: {buffer: mem.buffer},
    wasm_alloc(len) { const p = bump; bump += len; return p; },
    wasm_free() {},
    wasm_result_ptr() { return 0; },
    wasm_result_len() { return 0; },
    wasm_init_data(ptr, len) {
      initedData = JSON.parse(new TextDecoder().decode(mem.subarray(ptr, ptr + len)));
      return 0;
    },
  };
  const context = vm.createContext({
    URL, Uint8Array, TextEncoder, TextDecoder, performance, console,
    crypto: {subtle: {digest: async (_algorithm, bytes) => new Uint8Array(createHash('sha256').update(Buffer.from(bytes)).digest()).buffer}},
    self: {location: {href: 'https://worker.test/' + (manifest ? manifest.worker.url : 'worker.js')}},
    postMessage: message => messages.push(message),
    WebAssembly: {
      instantiate(bytes, imports) {
        instantiatedBytes = bytes;
        progressCb = imports?.env?.report_progress || null;
        return runtime.promise.then(exports => ({instance: {exports}}));
      },
    },
    fetch(url, options) {
      const name = new URL(url).pathname.split('/').at(-1);
      const task = deferred();
      requests.set(name, {...task, url, options});
      return task.promise;
    },
  });
  vm.runInContext(source, context);
  await flush();
  assert.equal(requests.size, 0, 'no boot before the page pins its manifest');
  context.onmessage({data: {kind: 'init', assets: configure(manifest)}});
  await flush();
  return {
    runtime, requests, messages, mockExports, manifest, context,
    get initedData() { return initedData; },
    get instantiatedBytes() { return instantiatedBytes; },
    get progressCb() { return progressCb; },
  };
}

function respond(request, name, status = 200) {
  request.resolve({ok: status === 200, status, arrayBuffer: async () => buffer(name)});
}

test('partial downloads report progress only after consuming a body or taking an HTTP fallback', async () => {
  const s = await startup();
  const body = deferred();
  const initial = s.messages.length;
  s.requests.get('ba_wasm.wasm').resolve({ok: true, arrayBuffer: () => body.promise});
  await flush();
  assert.equal(s.messages.length, initial, 'headers alone do not complete the download');
  body.resolve(buffer('ba_wasm.wasm'));
  await flush();
  assert.equal(s.messages.length, initial + 1, 'one consumed body restarts inactivity timing');
  respond(s.requests.get('gametext.json'), 'gametext.json');
  await flush();
  assert.equal(s.messages.length, initial + 2, 'optional fallback also completes work');
  assert.equal(s.initedData, null);
  for (const [name, req] of s.requests) respond(req, name);
  s.runtime.resolve(s.mockExports);
  await flush();
  assert.ok(s.initedData);
  assert.equal(typeof s.progressCb, 'function');
});

test('all downloads finish before instantiation and data initialization', async () => {
  const s = await startup();
  assert.deepEqual([...s.requests.keys()], files);
  assert.equal(s.instantiatedBytes, null);
  for (const [name, req] of s.requests) {
    assert.equal(req.url, `https://worker.test/${s.manifest.files[name].url}`);
    assert.equal(req.options.cache, 'default');
  }
  const body = deferred();
  s.requests.get('ba_store_rules.json').resolve({ok: true, arrayBuffer: () => body.promise});
  for (const name of files.filter(n => n !== 'ba_store_rules.json').reverse()) respond(s.requests.get(name), name);
  await flush();
  assert.equal(s.instantiatedBytes, null);
  body.resolve(buffer('ba_store_rules.json'));
  await flush();
  assert.ok(s.instantiatedBytes);
  assert.equal(s.initedData, null);
  s.runtime.resolve(s.mockExports);
  await flush();
  assert.equal(Object.keys(s.initedData).length, pyTuple('PY_DATA').length);
  assert.equal(s.initedData['ba_store_rules.json'], 'ba_store_rules.json');
  assert.ok(s.messages.some(m => m.stage === 'ready'));
});

test('unstamped builds bypass cache and optional HTTP failures still boot', async () => {
  const s = await startup('');
  assert.equal(s.requests.size, files.length);
  for (const [name, req] of s.requests) {
    assert.equal(req.url, `https://worker.test/py/${name}`);
    assert.equal(req.options.cache, 'no-store');
    respond(req, name, name.endsWith('.json') ? 404 : 200);
  }
  s.runtime.resolve(s.mockExports);
  await flush();
  assert.deepEqual(s.initedData, {});
  assert.ok(s.messages.some(m => m.stage === 'ready'));
});

test('a failed required ba_wasm.wasm reports startup failure immediately', async () => {
  const s = await startup();
  assert.ok(s.requests.has('ba_wasm.wasm'));
  respond(s.requests.get('ba_wasm.wasm'), 'ba_wasm.wasm', 503);
  await flush();
  assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error.includes('ba_wasm.wasm: 503') && m.error.includes('Reload')));
  assert.ok(!s.messages.some(m => m.stage === 'ready'));
});

test('a rejected optional fetch reports startup failure without an unhandled rejection', async () => {
  const s = await startup();
  assert.ok(s.requests.has('gametext.json'));
  s.requests.get('gametext.json').reject(new Error('network offline'));
  await flush();
  assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error === 'network offline'));
  assert.ok(!s.messages.some(m => m.stage === 'ready'));
});

test('runtime instantiation rejection is reported cleanly', async () => {
  const s = await startup();
  for (const [name, req] of s.requests) respond(req, name);
  s.runtime.reject(new Error('wasm unavailable'));
  await flush();
  assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error === 'wasm unavailable'));
  assert.ok(!s.messages.some(m => m.stage === 'ready'));
});

for (const name of files) {
  test(`a digest mismatch in ${name} never instantiates the runtime`, async () => {
    const s = await startup();
    for (const [file, req] of s.requests) respond(req, file === name ? 'wrong release' : file);
    s.runtime.resolve(s.mockExports);
    await flush();
    assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error.includes(name + ' digest')));
    assert.equal(s.instantiatedBytes, null);
    assert.equal(s.initedData, null);
  });
}

test('a missing pinned optional table is a release failure, never a development fallback', async () => {
  const s = await startup();
  respond(s.requests.get('ba_store_rules.json'), 'ba_store_rules.json', 404);
  s.runtime.resolve(s.mockExports);
  await flush();
  assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error.includes('Reload')));
  assert.equal(s.initedData, null);
});

test('an initialized worker keeps its complete installed release when a newer manifest is offered', async () => {
  const s = await startup();
  for (const [name, req] of s.requests) respond(req, name);
  s.runtime.resolve(s.mockExports);
  await flush();
  assert.ok(s.initedData);
  s.context.onmessage({data: {kind: 'init', assets: {schema: 2}}});
  await flush();
  assert.equal(s.requests.size, files.length);
  assert.equal(s.initedData['gametext.json'], 'gametext.json');
  assert.ok(!s.messages.some(m => m.kind === 'startup-failed'));
});

for (const [name, configure] of [
  ['missing manifest', () => null],
  ['wrong schema', manifest => ({...manifest, schema: 2})],
  ['missing descriptor', manifest => {delete manifest.files['ba_wasm.wasm']; return manifest;}],
  ['mutable descriptor', manifest => {manifest.files['gametext.json'].url = 'py/gametext.json'; return manifest;}],
  ['different worker identity', manifest => {manifest.worker.sha256 = 'b'.repeat(64); manifest.worker.url = `assets/${manifest.worker.sha256}/worker.js`; return manifest;}],
]) {
  test(`${name} fails before runtime or file downloads begin`, async () => {
    const s = await startup('audit', configure);
    assert.equal(s.requests.size, 0);
    assert.ok(s.messages.some(m => m.kind === 'startup-failed' && m.error.includes('Reload')));
    assert.equal(s.initedData, null);
  });
}
