const PINNED_WORKER = /\/assets\/[a-f0-9]{64}\/worker\.js$/.test(new URL(self.location.href).pathname);
const SITE_URL = new URL(PINNED_WORKER ? "../../" : "./", self.location.href);
const CODE_FILES = ["ba_wasm.wasm"];
const DATA_FILES = ["gametext.json", "ba_buildings.json", "ba_demand_curves.json", "ba_item_prices.json", "ba_store_rules.json", "ba_street_food_rules.json", "ba_street_food_stops.json"];

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const encoder = new TextEncoder();
const decoder = new TextDecoder();

let wasm = null;
let wasmBytesCache = null;
let dataMapCache = null;
let lastSave = null;
let lastCharacter = null;
let historyText = null;
let localeText = null;
let queue = Promise.resolve();
let heldGen = null;
let boards = 0;

const say = (stage, detail) => postMessage({kind: "progress", stage, detail: detail || ""});

let initialize;
const initialized = new Promise(resolve => { initialize = resolve; });
function assetFailure(detail) {
  return new Error(`The app files are unavailable or changed. Reload the app to update. (${detail})`);
}
function pinnedAssets(manifest) {
  if (!manifest && !PINNED_WORKER) return null;
  if (!manifest || manifest.schema !== 1 || !manifest.files || !manifest.worker) throw assetFailure("invalid manifest");
  const valid = (entry, name) => entry && /^[a-f0-9]{64}$/.test(entry.sha256)
    && entry.url === `assets/${entry.sha256}/${name}`;
  if (!valid(manifest.worker, "worker.js")
      || new URL(manifest.worker.url, SITE_URL).href !== self.location.href) throw assetFailure("worker identity");
  for (const file of [...CODE_FILES, ...DATA_FILES]) {
    if (!valid(manifest.files[file], file)) throw assetFailure(file + " manifest");
  }
  return manifest.files;
}

function readWasmString(ptr, len) {
  const n = len >>> 0;
  if (!n) return "";
  return decoder.decode(new Uint8Array(wasm.memory.buffer, ptr >>> 0, n));
}

function allocBytes(bytes) {
  if (!bytes || !bytes.length) return [0, 0];
  const ptr = wasm.wasm_alloc(bytes.length) >>> 0;
  if (!ptr) throw new Error("out of WebAssembly memory");
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  return [ptr, bytes.length];
}

function allocText(text) {
  if (!text) return [0, 0];
  return allocBytes(encoder.encode(text));
}

function freeSlice(ptr, len) {
  if (len) wasm.wasm_free(ptr >>> 0, len >>> 0);
}

function withAllocs(specs, fn) {
  const slices = [];
  try {
    for (const spec of specs) {
      slices.push(spec.bytes !== undefined ? allocBytes(spec.bytes) : allocText(spec.text));
    }
    return fn(slices);
  } finally {
    for (let i = slices.length - 1; i >= 0; i--) freeSlice(slices[i][0], slices[i][1]);
  }
}

function wasmError(fallback) {
  const text = wasmResultText() || fallback;
  return new Error(/^[\w.]+(?:Error|Exception): /.test(text) ? text : `SaveShapeError: ${text}`);
}

function wasmResultText() {
  return readWasmString(wasm.wasm_result_ptr() >>> 0, wasm.wasm_result_len() >>> 0);
}

function wasmHistoryState() {
  const status = wasm.wasm_history_status();
  if (status < 0) return {setAside: true, text: ""};
  if (status > 0) return {setAside: false, text: readWasmString(wasm.wasm_history_ptr() >>> 0, wasm.wasm_history_len() >>> 0)};
  return {setAside: false, text: null};
}

function formatStamp(ms) {
  const d = new Date(ms);
  const pad = n => String(n).padStart(2, "0");
  return `${pad(d.getDate())} ${MONTHS[d.getMonth()]} ${d.getFullYear()}, ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

async function instantiateRuntime(bytes) {
  let instanceRef = null;
  const imports = {
    env: {
      report_progress(sp, sl, dp, dl) {
        if (!instanceRef) return;
        const mem = instanceRef.exports.memory.buffer;
        const stageLen = sl >>> 0;
        const detailLen = dl >>> 0;
        const stage = stageLen ? decoder.decode(new Uint8Array(mem, sp >>> 0, stageLen)) : "";
        const detail = detailLen ? decoder.decode(new Uint8Array(mem, dp >>> 0, detailLen)) : "";
        say(stage, detail);
      },
    },
  };
  const {instance} = await WebAssembly.instantiate(bytes, imports);
  instanceRef = instance;
  return instance.exports;
}

function initDataTables(dataMap) {
  withAllocs([{text: JSON.stringify(dataMap)}], ([[ptr, len]]) => {
    if (wasm.wasm_init_data(ptr, len) !== 0) throw new Error(wasmResultText() || "could not initialize data tables");
  });
}

const ready = (async () => {
  if (!PINNED_WORKER && new URL(self.location.href).searchParams.has("v")) throw assetFailure("reader protocol");
  const assets = pinnedAssets(await initialized);
  say("runtime", "Loading the save reader");
  const cache = assets ? "default" : "no-store";
  const download = async (name, binary = false, optional = false) => {
    const entry = assets && assets[name];
    const res = await fetch(new URL(entry ? entry.url : `py/${name}`, SITE_URL).href, {cache});
    if (!res.ok) {
      if (entry) throw assetFailure(`${name}: ${res.status}`);
      if (optional) return null;
      throw new Error(`could not load ${name}: ${res.status}`);
    }
    const bytes = await res.arrayBuffer();
    if (entry) {
      const digest = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
        value => value.toString(16).padStart(2, "0")).join("");
      if (digest !== entry.sha256) throw assetFailure(name + " digest");
    }
    return binary ? bytes : decoder.decode(bytes);
  };
  const [wasmBytes, dataEntries] = await Promise.all([
    download(CODE_FILES[0], true, false).then(bytes => {
      say("code", "Loading the board's code");
      return bytes;
    }),
    Promise.all(DATA_FILES.map(file => download(file, false, true).then(text => {
      say("code", "Loading the board's code");
      return [file, text];
    }))),
  ]);
  const exports = await instantiateRuntime(wasmBytes);
  wasm = exports;
  wasmBytesCache = wasmBytes;
  say("code", "Loading the board's code");
  const dataMap = {};
  for (const [file, text] of dataEntries) {
    if (text != null) dataMap[file] = text;
  }
  dataMapCache = dataMap;
  initDataTables(dataMap);
  say("ready", "");
})();
ready.catch(err => postMessage({kind: "startup-failed", error: String(err.message || err)}));

function setLocale(text) {
  withAllocs([{text: text || ""}], ([[ptr, len]]) => {
    if (wasm.wasm_set_locale(ptr, len) !== 0) throw new Error(wasmResultText() || "locale error");
  });
}

function isWasmTrap(err) {
  return typeof WebAssembly === "object" && typeof WebAssembly.RuntimeError === "function" && err instanceof WebAssembly.RuntimeError;
}

async function recoverRuntime() {
  wasm = null;
  heldGen = null;
  if (!wasmBytesCache) return;
  wasm = await instantiateRuntime(wasmBytesCache);
  if (dataMapCache) initDataTables(dataMapCache);
  if (localeText) setLocale(localeText);
  if (lastCharacter && typeof wasm.wasm_set_character === "function") {
    withAllocs([{text: lastCharacter}], ([[ptr, len]]) => {
      wasm.wasm_set_character(ptr, len);
    });
  }
}

function placeSave(name, bytes, mtime, facts) {
  lastSave = {name, bytes: new Uint8Array(bytes).slice(), mtime, facts: facts || null};
}

function readBuildNumber(bytes, facts) {
  return withAllocs([{bytes}, {text: facts || ""}], ([[sp, sl], [fp, fl]]) =>
    wasm.wasm_read_build_number(sp, sl, fp, fl));
}

function heldSave(msg) {
  const reply = {kind: "held", id: msg.id, bytes: null, build: null, name: lastSave ? lastSave.name : ""};
  if (!lastSave) return reply;
  reply.facts = lastSave.facts;
  reply.bytes = lastSave.bytes.slice().buffer;
  if (msg.build) {
    try {
      const b = readBuildNumber(lastSave.bytes, lastSave.facts);
      reply.build = Number.isInteger(b) && b >= 0 ? b : null;
    } catch (e) {
      if (isWasmTrap(e)) throw e;
    }
  }
  return reply;
}

let liveSource = false;
function build(gen) {
  heldGen = null;
  const meta = JSON.stringify({
    source: lastSave.name,
    generated: formatStamp(Date.now()),
    saved: formatStamp(lastSave.mtime || 0),
  });
  return withAllocs([
    {bytes: lastSave.bytes},
    {text: lastSave.facts || ""},
    {text: historyText || ""},
    {text: meta},
  ], ([[sp, sl], [fp, fl], [hp, hl], [mp, ml]]) => {
    const rc = wasm.wasm_browser_build(sp, sl, fp, fl, hp, hl, mp, ml, gen, liveSource ? 1 : 0);
    if (rc !== 0) throw wasmError("could not build board");
    heldGen = gen;
    if (typeof wasm.wasm_character_len === "function") {
      lastCharacter = readWasmString(wasm.wasm_character_ptr() >>> 0, wasm.wasm_character_len() >>> 0);
    }
    const data = wasmResultText();
    const hist = wasmHistoryState();
    if (hist.setAside) historyText = null;
    else if (hist.text !== null) historyText = hist.text;
    return {data, history: hist.setAside ? "" : hist.text};
  });
}

function runSection(name, gen, have) {
  return withAllocs([
    {text: name},
    {text: have ? JSON.stringify(have) : ""},
  ], ([[np, nl], [hp, hl]]) => {
    const rc = wasm.wasm_browser_section(np, nl, hp, hl, gen);
    if (rc === -2) return {stale: true};
    if (rc !== 0) throw wasmError("section failed");
    return {data: wasmResultText()};
  });
}

function applyName(rid, slug) {
  const hasSlug = slug != null;
  withAllocs([
    {text: historyText || ""},
    {text: rid},
    {text: hasSlug ? String(slug) : ""},
  ], ([[hp, hl], [rp, rl], [sp, sl]]) => {
    const rc = wasm.wasm_browser_name(hp, hl, rp, rl, sp, sl, hasSlug ? 1 : 0);
    if (rc !== 0) throw new Error(wasmResultText() || "name update failed");
    const hist = wasmHistoryState();
    if (hist.text !== null) historyText = hist.text;
  });
}

const waiting = () => new Promise(resolve => {
  const channel = new MessageChannel();
  channel.port1.onmessage = () => { channel.port1.close(); resolve(); };
  channel.port2.postMessage(0);
});

onmessage = (e) => {
  const msg = e.data;
  if (msg.kind === "init") {
    if (initialize) { initialize(msg.assets); initialize = null; }
    return;
  }
  if (msg.kind === "build" || msg.kind === "name") boards++;
  const behind = boards;
  queue = queue.then(async () => {
    try {
      await ready;
      if (!wasm && wasmBytesCache) await recoverRuntime();
      if (msg.kind === "section") {
        await waiting();
        if (behind === boards && heldGen === null) {
          postMessage({kind: "section", id: msg.id, gone: true});
          return;
        }
        if (behind !== boards || msg.gen !== heldGen) {
          postMessage({kind: "section", id: msg.id, stale: true});
          return;
        }
        const have = Array.isArray(msg.have) ? msg.have.filter(n => typeof n === "string") : null;
        const result = runSection(msg.name, msg.gen, have);
        if (result.stale) {
          postMessage({kind: "section", id: msg.id, stale: true});
          return;
        }
        postMessage({kind: "section", id: msg.id, data: result.data});
      } else if (msg.kind === "build") {
        if (msg.locale != null && msg.locale !== localeText) {
          setLocale(msg.locale);
          localeText = msg.locale;
        }
        historyText = msg.history || null;
        placeSave(msg.name, msg.bytes, msg.mtime, msg.facts);
        say("build", `Reading ${msg.name}`);
        const t = performance.now();
        liveSource = msg.live === true;
        const built = build(msg.id);
        postMessage({kind: "built", id: msg.id, gen: msg.id, data: built.data, history: built.history,
                     ms: Math.round(performance.now() - t)});
      } else if (msg.kind === "name") {
        if (!lastSave) throw new Error("no save loaded yet");
        applyName(msg.rid, msg.slug);
        const built = build(msg.id);
        postMessage({kind: "built", id: msg.id, gen: msg.id, data: built.data, history: built.history, ms: 0});
      } else if (msg.kind === "forget") {
        historyText = null;
      } else if (msg.kind === "held") {
        const reply = heldSave(msg);
        postMessage(reply, reply.bytes ? [reply.bytes] : []);
      }
    } catch (err) {
      if (isWasmTrap(err)) {
        try { await recoverRuntime(); } catch (e) {}
      }
      const whole = String(err && err.message || err).trim();
      console.error(whole);
      const lines = whole.split(String.fromCharCode(10));
      const last = lines[lines.length - 1].replace(/^[\w.]+(Error|Exception): /, "");
      const bytes = msg.kind === "build" && msg.bytes instanceof ArrayBuffer && msg.bytes.byteLength ? msg.bytes : null;
      postMessage({kind: "failed", id: msg.id, error: last, trace: whole, bytes, facts: msg.kind === "build" ? msg.facts || null : null}, bytes ? [bytes] : []);
    }
  });
};
