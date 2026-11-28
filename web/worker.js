const PYODIDE_VERSION = "314.0.6";
const PINNED_WORKER = /\/assets\/[a-f0-9]{64}\/worker\.js$/.test(new URL(self.location.href).pathname);
const SITE_URL = new URL(PINNED_WORKER ? "../../" : "./", self.location.href);
const PYODIDE_URL = new URL(`pyodide/v${PYODIDE_VERSION}/`, SITE_URL).href;
const CODE_FILES = ["ba_save.py", "ba_dashboard.py", "ba_msg.py", "ba_alerts.py", "ba_facts.py", "ba_mods.py", "ba_street_food.py", "ba_rlo.py", "ba_companion.py", "ba_hart.py", "ba_economy.py", "ba_rlo_planning.py"];
const DATA_FILES = ["gametext.json", "ba_buildings.json", "ba_demand_curves.json", "ba_item_prices.json", "ba_store_rules.json", "ba_street_food_rules.json", "ba_street_food_stops.json"];

const SAVE_DIR = "/save";
const DATA_DIR = "/data";
const HISTORY = `${DATA_DIR}/market_history.json`;
const LOCALE = `${DATA_DIR}/en.json`;
const NAMES = `${DATA_DIR}/gametext.json`;

let py = null;
let lastSave = null;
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

const ready = (async () => {
  if (!PINNED_WORKER && new URL(self.location.href).searchParams.has("v")) throw assetFailure("reader protocol");
  const assets = pinnedAssets(await initialized);
  say("runtime", "Loading the Python runtime (about 6 MB the first time)");
  const cache = assets ? "default" : "no-store";
  const download = async (name, path, optional = false) => {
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
    return [path, new TextDecoder().decode(bytes)];
  };
  const [runtime, files] = await Promise.all([
    (async () => {
      const {loadPyodide} = await import(PYODIDE_URL + "pyodide.mjs");
      const runtime = await loadPyodide({indexURL: PYODIDE_URL});
      say("code", "Loading the board's code");
      return runtime;
    })(),
    (async () => {
      return Promise.all([
        ...CODE_FILES.map(file => download(file, `/${file}`)),
        ...DATA_FILES.map(file => download(file, `${DATA_DIR}/${file}`, true)),
      ].map(async task => {
        const file = await task;
        say("code", "Loading the board's code");
        return file;
      }));
    })(),
  ]);
  py = runtime;
  say("code", "Loading the board's code");
  py.FS.mkdir(SAVE_DIR);
  py.FS.mkdir(DATA_DIR);
  for (const file of files) {
    if (file) py.FS.writeFile(file[0], file[1]);
  }
  py.registerJsModule("big_copilot_worker", {say});
  await py.runPythonAsync(`
import sys
sys.path.insert(0, "/")
import ba_save, ba_dashboard, big_copilot_worker
ba_dashboard.set_progress(big_copilot_worker.say)
`);
  say("ready", "");
})();
ready.catch(err => postMessage({kind: "startup-failed", error: String(err.message || err)}));

function writeText(path, text) {
  if (text) py.FS.writeFile(path, text);
  else { try { py.FS.unlink(path); } catch (e) {} }
}

function heldHistory() {
  try { return py.FS.readFile(HISTORY, {encoding: "utf8"}); } catch (e) { return null; }
}

function placeSave(name, bytes, mtime, facts) {
  if (lastSave) { try { py.FS.unlink(`${SAVE_DIR}/${lastSave.name}`); } catch (e) {} }
  const path = `${SAVE_DIR}/${name}`;
  py.FS.writeFile(path, new Uint8Array(bytes));
  py.FS.utime(path, mtime, mtime);
  writeText(`${SAVE_DIR}/building-facts.json`, facts);
  lastSave = {name, mtime, facts: facts || null};
  return path;
}

function heldSave(msg) {
  const reply = {kind: "held", id: msg.id, bytes: null, build: null, name: lastSave ? lastSave.name : ""};
  if (!lastSave) return reply;
  reply.facts = lastSave.facts;
  const path = `${SAVE_DIR}/${lastSave.name}`;
  try { reply.bytes = py.FS.readFile(path).buffer; } catch (e) {}
  if (msg.build) {
    try {
      const build = py.runPython(`ba_save.load_save(${JSON.stringify(path)}${lastSave.facts ? ', facts_path="/save/building-facts.json"' : ""}).root.get("buildNumberAtLastSave")`);
      reply.build = Number.isInteger(build) ? build : null;
    } catch (e) {}
  }
  return reply;
}

let liveSource = false;
function build(path, gen) {
  heldGen = null;
  const data = py.runPython(`ba_dashboard.browser_build(${JSON.stringify(path)}, ${JSON.stringify(LOCALE)}, ${JSON.stringify(HISTORY)}, ${JSON.stringify(NAMES)}, ${JSON.stringify(gen)}, ${liveSource ? "True" : "False"}${lastSave?.facts ? ", facts_path=\"/save/building-facts.json\"" : ""})`);
  heldGen = gen;
  return data;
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
        const data = py.runPython(`ba_dashboard.browser_section(${JSON.stringify(msg.name)}, ${JSON.stringify(msg.gen)}, ${have ? JSON.stringify(have) : "None"})`);
        postMessage({kind: "section", id: msg.id, data});
      } else if (msg.kind === "build") {
        if (msg.locale != null && msg.locale !== localeText) {
          writeText(LOCALE, msg.locale);
          localeText = msg.locale;
        }
        writeText(HISTORY, msg.history);
        const path = placeSave(msg.name, msg.bytes, msg.mtime, msg.facts);
        say("build", `Reading ${msg.name}`);
        const t = performance.now();
        liveSource = msg.live === true;
        const data = build(path, msg.id);
        const history = heldHistory();
        const setAside = history === null && py.FS.analyzePath(HISTORY + ".bad").exists;
        if (setAside) py.FS.unlink(HISTORY + ".bad");
        postMessage({kind: "built", id: msg.id, gen: msg.id, data, history: setAside ? "" : history,
                     ms: Math.round(performance.now() - t)});
      } else if (msg.kind === "name") {
        if (!lastSave) throw new Error("no save loaded yet");
        const pySlug = msg.slug == null ? "None" : JSON.stringify(msg.slug);
        py.runPython(`ba_dashboard.browser_name(${JSON.stringify(HISTORY)}, ${JSON.stringify(msg.rid)}, ${pySlug})`);
        const data = build(`${SAVE_DIR}/${lastSave.name}`, msg.id);
        postMessage({kind: "built", id: msg.id, gen: msg.id, data, history: heldHistory(), ms: 0});
      } else if (msg.kind === "forget") {
        writeText(HISTORY, "");
      } else if (msg.kind === "held") {
        const reply = heldSave(msg);
        postMessage(reply, reply.bytes ? [reply.bytes] : []);
      }
    } catch (err) {
      const whole = String(err && err.message || err).trim();
      console.error(whole);
      const lines = whole.split(String.fromCharCode(10));
      const last = lines[lines.length - 1].replace(/^[\w.]+(Error|Exception): /, "");
      const bytes = msg.kind === "build" && msg.bytes instanceof ArrayBuffer && msg.bytes.byteLength ? msg.bytes : null;
      postMessage({kind: "failed", id: msg.id, error: last, trace: whole, bytes, facts: msg.kind === "build" ? msg.facts || null : null}, bytes ? [bytes] : []);
    }
  });
};
