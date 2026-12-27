(function () {
  const LOCALE_KEY = "ledger_locale";
  const LANGUAGE_KEY = "menu_options_others_language";
  const ENGLISH_WORD = "Language";
  const HISTORY_KEY = "ledger_history";
  const DB = "ledger";
  const STORE = "handles";
  const $ = (id) => document.getElementById(id);
  const PICK_KEY = "ledger_pick";
  const isSave = (f) => f && /\.(hsg|bcsave)$/i.test(f.name);
  const isMeta = (f) => f && /\.hsg\.meta$/i.test(f.name);
  const isLocale = (f) => f && /\.json$/i.test(f.name);
  const canHandle = typeof window.showDirectoryPicker === "function";
  const macPicker = canHandle && savePlatform(navigator) === "mac";
  const onBoard = () => document.body.classList.contains("has-board");
  const REDUCED = !!(window.matchMedia && matchMedia("(prefers-reduced-motion: reduce)").matches);
  const ICON_FOLDER = '<svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"></path></svg>';

  const say = (v) => {
    for (let i = 0; i < 4 && typeof v === "function"; i++) v = v();
    return typeof v === "string" ? v : v == null ? "" : String(v);
  };
  const failure = (words) => Object.assign(new Error(words()), {say: words});
  const errWords = (err) => (err && typeof err.say === "function" ? err.say : err ? err.message : "");
  const BUILD_GEN = Symbol.for("bigcopilot.build");
  const staleSection = () => Object.assign(failure(() => tt("app.reader.section.stale", "The save on screen has been read again since")), {stale: true});

  const escHtml = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  const richParams = (params) => Object.fromEntries(Object.keys(params).map((k, i) => [k, `\uE000${i}\uE001`]));
  function richHtml(text, params) {
    const mod = $("modLink") ? $("modLink").getAttribute("href") : "";
    const values = Object.values(params || {});
    return String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
      .replace(/&lt;(\/?)(b|code)&gt;/g, "<$1$2>")
      .replace(/&lt;a&gt;/g, `<a href="${escHtml(mod)}" target="_blank" rel="noopener">`).replace(/&lt;\/a&gt;/g, "</a>")
      .replace(/\uE000(\d+)\uE001/g, (m, i) => escHtml(values[i] ?? ""));
  }
  function landingRich() {
    const fill = (id, text, params) => { const el = $(id); if (el) el.innerHTML = richHtml(text, params); };
    if (macPicker) fill("lgHelpFolder", tt("land.help.folder.mac", "On a Mac, this browser cannot open the game's save folder. Choose the newest <b>.hsg</b> file from a company folder inside <b>Big Ambitions</b>, or link to the game to follow it live."));
    else fill("lgHelpFolder", tt("land.help.folder", "Choose the <b>Big Ambitions</b> folder inside <b>SaveGames</b>; the page finds the newest save across the company folders inside it."));
    if ($("lgPickHint")) $("lgPickHint").textContent = macPicker
      ? tt("land.pick.hint.mac", "A file opens exactly that save. Link the running game to follow it live.")
      : tt("land.pick.hint", "A folder opens its newest save. A file opens exactly that save.");
    fill("lgHelpFind", tt("land.help.find", "If you cannot find it, the game shows you: on its <b>Load Game</b> screen, click <b>Browse savegame folder…</b> and the folder opens in a file window."));
    const build = $("lgHelpAutosave") && $("lgHelpAutosave").dataset.build;
    const about = {build, mb: "6"};
    if (build) fill("lgHelpAutosave", tt("land.help.autosave", "The game autosaves every five minutes. Your browser may call folder access an \"upload\" or ask to \"let this site view files\"; the save stays on your computer. Checked on game build {build}; the Python runtime the page needs is about {mb} MB, fetched once and cached.", richParams(about)), about);
    fill("lgHelpLinked", tt("land.help.linked2", "<b>Linked to the game.</b> With the <a>Big Copilot Link mod</a> from the Steam Workshop enabled, click <b>Link running game</b> and the board reads the running game itself. Chrome and Edge ask once to allow the site to reach your computer; the game is still read in this tab."));
    const linked = $("lgHelpLinked"), mod = $("modLink");
    if (linked && mod && !linked.querySelector("a")) {
      const link = document.createElement("a");
      link.setAttribute("href", mod.getAttribute("href"));
      link.target = "_blank";
      link.rel = "noopener";
      link.textContent = mod.textContent;
      linked.append(document.createTextNode(" "), link);
    }
    fill("localeOther", tt("land.gametext.find", "To find your game's <code>en.json</code>, open Steam → Manage → Browse local files. On macOS, search that folder for <code>en.json</code>; use Show Package Contents if the game files are inside an app bundle."));
  }

  function savePlatform(nav) {
    const platform = nav.userAgentData?.platform || nav.platform || "";
    const ua = nav.userAgent || "";
    if (/Android|iPhone|iPad|iPod/i.test(platform + " " + ua) ||
        (/Mac/i.test(platform) && nav.maxTouchPoints > 1)) return "other";
    if (/Win/i.test(platform)) return "windows";
    if (/Mac/i.test(platform)) return "mac";
    if (!platform && /Windows/i.test(ua)) return "windows";
    if (!platform && /Macintosh|Mac OS X/i.test(ua)) return "mac";
    return "other";
  }

  function showSaveLocation(platform) {
    const paths = {
      windows: String.raw`%USERPROFILE%\AppData\LocalLow\Hovgaard Games\Big Ambitions\SaveGames\Big Ambitions`,
      mac: "~/Library/Application Support/com.Hovgaard-Games.Big-Ambitions/SaveGames/Big Ambitions/",
    };
    $("savePath").textContent = paths[platform] || "";
    $("savePathRow").hidden = !paths[platform];
    $("savePathCopy").textContent = tt("land.copy", "Copy");
    $("saveLocationHint").textContent = platform === "windows"
      ? tt("land.where.windows", "Paste this into the folder picker’s File name box and press Enter.")
      : platform === "mac" && macPicker
        ? tt("land.where.mac.file", "In the file window, press Cmd+Shift+G and paste this path (Steam native), then open a company folder and choose its newest .hsg file.")
      : platform === "mac"
        ? tt("land.where.mac", "In the folder picker, press Cmd+Shift+G and paste this path (Steam native).")
        : tt("land.where.other.hint", "Select Windows or macOS to find a save on your game computer, or choose a .hsg file you already have. Other installations may store saves elsewhere.");
    $("localeWindows").hidden = platform !== "windows";
    $("localeOther").hidden = platform === "windows";
  }

  function wireSaveLocation() {
    const select = $("savePlatform");
    if (!select) return;
    const remembered = stored.get("ledger_save_platform");
    select.value = ["windows", "mac", "other"].includes(remembered) ? remembered : savePlatform(navigator);
    showSaveLocation(select.value);
    $("saveLocationHint").setAttribute("aria-live", "polite");
    select.addEventListener("change", () => {
      showSaveLocation(select.value);
      try { localStorage.setItem("ledger_save_platform", select.value); } catch (e) {}
    });
    const more = $("saveMoreHelp"), help = $("help");
    if (more && help) {
      more.addEventListener("click", (e) => {
        e.preventDefault();
        help.open = !help.open;
        more.setAttribute("aria-expanded", String(help.open));
        if (help.open) help.scrollIntoView({block: "nearest"});
      });
      help.addEventListener("toggle", () => more.setAttribute("aria-expanded", String(help.open)));
    }
  }

  const stored = {
    get(key) {
      if (key === HISTORY_KEY && historyHeld !== null) return historyHeld;
      try { return localStorage.getItem(key) || ""; } catch (e) { return ""; }
    },
    set(key, value) {
      try {
        localStorage.setItem(key, value);
        if (key === HISTORY_KEY) historyHeld = null;
        if (storeTrouble && storeTrouble.key === key) storeTrouble = null;
        return true;
      } catch (e) {
        if (key === HISTORY_KEY) historyHeld = value;
        storeTrouble = {key, text: () => storeWords(key), sub: () => tt("app.store.full", "Browser storage is full or blocked.")};
        sayStoreTrouble();
        return false;
      }
    },
  };
  let storeTrouble = null;
  let historyHeld = null;
  const storeWords = (key) => key === HISTORY_KEY ? tt("app.store.history", "Could not remember history.")
    : key === LOCALE_KEY ? tt("app.store.gametext", "Could not remember the game text.")
    : tt("app.store.other", "Could not remember this choice in the browser.");
  function sayStoreTrouble() {
    if (storeTrouble) note("warn", storeTrouble.text, storeTrouble.sub);
    return !!storeTrouble;
  }

  const handles = {
    open() {
      return new Promise((resolve, reject) => {
        const req = indexedDB.open(DB, 1);
        req.onupgradeneeded = () => req.result.createObjectStore(STORE);
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => reject(req.error);
      });
    },
    async get(key) {
      try {
        const db = await this.open();
        return await new Promise((resolve, reject) => {
          const req = db.transaction(STORE).objectStore(STORE).get(key);
          req.onsuccess = () => resolve(req.result || null);
          req.onerror = () => reject(req.error);
        });
      } catch (e) { return null; }
    },
    async set(key, value) {
      try {
        const db = await this.open();
        await new Promise((resolve, reject) => {
          const tx = db.transaction(STORE, "readwrite");
          tx.objectStore(STORE).put(value, key);
          tx.oncomplete = resolve;
          tx.onerror = () => reject(tx.error);
        });
      } catch (e) {}
    },
  };

  let handlers = null;
  let lastFile = null;
  let lastFileGen = -1;
  let lastGood = null;
  let lastGoodDir = "";
  let sourceGen = 0;
  let lastGoodSource = 0;
  let dirHandle = null;
  let snapshot = "";
  let reopen = null;
  const REOPEN_KEY = "ledger_reopen";
  const fileAgain = () => !linkUrl && !dirHandle && (macPicker ? !!(snapshot || reopen) : (snapshot || (reopen && reopen.kind)) === "file");
  const choosesFile = () => fileAgain() || (macPicker && !dirHandle);
  let lastEntries = null;
  let heldFailure = null;
  let sectionFailure = null;
  let builtGen = null;
  let boardBuild = null;
  let runtimeReady = false;
  let watching = stored.get("ledger_watch") !== "off";
  let watchTimer = null;
  let watchChecking = false;
  let lastCheck = null;
  const WATCH_MS = 30000;
  const pending = new Map();
  let nextId = 1;
  let attempt = null;
  let sourceActivity = 0;
  let directoryPickPending = 0;
  let readerError = null;
  let worker = null;
  const LOAD_TIMEOUT_MS = 120000;
  let readerTimer = null;
  function timeReader() {
    clearTimeout(readerTimer);
    readerTimer = null;
    if (!pending.size || readerError) return;
    const timer = setTimeout(() => {
      if (timer !== readerTimer || !pending.size) return;
      failReader(failure(() => tt("app.reader.timeout", "Loading timed out. Reload the app to try again.")));
    }, LOAD_TIMEOUT_MS);
    readerTimer = timer;
  }

  function finishAttempt(gen) {
    if (attempt && attempt.gen === gen && !attempt.building) attempt = null;
  }
  function startAttempt(gen, restoring = false) {
    if (gen !== sourceGen || readerError) return false;
    if (!attempt) { attempt = {gen, restoring, building: false}; sourceActivity++; }
    if (restoring) attempt.restoring = true;
    return true;
  }
  function supersede() {
    attempt = null;
    sourceGen++;
    reopen = null;
    heldFailure = null;
    sectionFailure = null;
    queued = null;
    for (const p of pending.values()) p.reject(new Error(tt("app.reader.superseded", "Save selection changed")));
    pending.clear();
    timeReader();
    stopWatch();
    linkMoved();
    return sourceGen;
  }
  function linkMoved() {
    if (handlers && handlers.linkChanged) {
      try { handlers.linkChanged(); } catch (e) {}
    }
  }
  function failReader(err) {
    const linked = lastFileGen === sourceGen && lastFile?.linkFacts ? lastFile : null;
    readerError = err;
    supersede();
    if (linked) heldFailure = {name: linked.name, file: linked, facts: linked.linkFacts,
      error: String(err.message || ""), trace: String(err.stack || ""), kind: String(err.name || ""),
      bytes: null, held: false,
      // The reader died before it parsed a stamp, so the save is unknown.
      // health.build is not a substitute: on an older mod it may be the
      // running game.
      build: null};
    if (worker) worker.terminate();
    note("");
    state("bad", () => tt("app.reader.failed", "The reader could not finish loading"), errWords(err));
    if (handlers) handlers.stale(err.message);
  }
  function readerAssetsFailure() {
    return failure(() => tt("app.reader.assets", "The reader files could not be loaded. Reload the app to update."));
  }
  window.addEventListener("ledger-asset-failure", () => {
    if (!readerError) failReader(readerAssetsFailure());
  });
  window.addEventListener("error", (event) => {
    if (!readerError && (event.target?.tagName === "SCRIPT" || event.target?.tagName === "LINK") && event.target.hasAttribute("data-board-asset")) failReader(readerAssetsFailure());
  }, true);
  function boardReady() {
    if (window.LEDGER_ASSET_FAILURE) {
      if (!readerError) failReader(readerAssetsFailure());
      return false;
    }
    if (handlers && typeof handlers.changed === "function") return true;
    if (!readerError) failReader(readerAssetsFailure());
    return false;
  }

  function startWorker() {
    if (readerError) return;
    const assets = window.LEDGER_ASSETS || null;
    if (!assets && window.LEDGER_BUILD && window.LEDGER_BUILD !== "dev") {
      failReader(readerAssetsFailure());
      return;
    }
    try { worker = new Worker(assets ? assets.worker.url : "worker.js", {type: "module"}); }
    catch (err) { failReader(err); return; }
    worker.onmessage = (e) => {
      const msg = e.data;
      if (readerError) return;
      if (!msg || typeof msg.kind !== "string") { failReader(failure(() => tt("app.reader.invalid", "Invalid reader response."))); return; }
      if (msg.kind === "startup-failed") { failReader(new Error(msg.error)); return; }
      if (msg.kind === "progress") {
        timeReader();
        if (msg.stage === "ready") {
          runtimeReady = true;
          if (!attempt && strip.tone === "ready") idleState();
        }
        return;
      }
      const p = pending.get(msg.id);
      if (!p) return;
      pending.delete(msg.id);
      timeReader();
      try {
        if (p.gen !== sourceGen) throw new Error(tt("app.reader.superseded", "Save selection changed"));
        if (msg.kind === "held") { p.resolve(msg); return; }
        if (msg.kind === "section") {
          const coming = [...pending.values()].some((q) => (q.kind === "build" || q.kind === "name") && q.gen === sourceGen);
          if (msg.stale && coming) throw staleSection();
          if (msg.stale || msg.gone) throw failure(() => tt("app.reader.section.gone", "The reader could not read the save again: Update to try once more"));
          const got = JSON.parse(msg.data);
          if (!got || typeof got.sections !== "object" || !got.sections) throw failure(() => tt("app.reader.invalid.bare", "Invalid reader response"));
          if (sectionFailure && sectionFailure.gen === p.boardGen && sectionFailure.name in got.sections) sectionFailure = null;
          p.resolve(got);
          return;
        }
        if (msg.kind !== "built") throw msg.error ? Object.assign(new Error(msg.error), {
          trace: typeof msg.trace === "string" ? msg.trace : "",
          bytes: msg.bytes instanceof ArrayBuffer ? msg.bytes : null,
          facts: typeof msg.facts === "string" ? msg.facts : null,
        }) : failure(() => tt("app.reader.invalid.bare", "Invalid reader response"));
        const data = JSON.parse(msg.data);
        if (!data || typeof data !== "object") throw failure(() => tt("app.reader.invalid.bare", "Invalid reader response"));
        if (typeof msg.history === "string") stored.set(HISTORY_KEY, msg.history);
        Object.defineProperty(data, BUILD_GEN, {value: msg.gen});
        builtGen = msg.gen;
        p.resolve(data);
      } catch (err) {
        if (msg.kind === "built" && err && typeof err === "object") err.held = true;
        if (p.kind === "section" && msg.kind === "failed" && p.gen === sourceGen && err && err.trace)
          sectionFailure = {gen: p.boardGen, name: p.name, error: String(err.message || ""), trace: err.trace};
        p.reject(err);
      }
    };
    worker.onerror = (e) => {
      e.preventDefault();
      failReader(assets ? readerAssetsFailure()
        : e.message ? new Error(e.message) : failure(() => tt("app.reader.stopped", "The reader stopped unexpectedly.")));
    };
    worker.onmessageerror = () => failReader(failure(() => tt("app.reader.unreadable", "The reader returned an unreadable response.")));
    try { worker.postMessage({kind: "init", assets}); }
    catch (err) { failReader(err); }
  }

  function ask(msg, transfer, gen = sourceGen) {
    return new Promise((resolve, reject) => {
      if (readerError || gen !== sourceGen) { reject(readerError || new Error(tt("app.reader.superseded", "Save selection changed"))); return; }
      const id = nextId++;
      pending.set(id, {resolve, reject, gen, kind: msg.kind, boardGen: msg.gen, name: msg.name});
      try { worker.postMessage(Object.assign({id}, msg), transfer || []); }
      catch (err) { pending.delete(id); reject(err); }
      timeReader();
    });
  }

  const fmtTime = (ms) => new Date(ms).toLocaleString(undefined, {
    day: "numeric", month: "short", hour: "2-digit", minute: "2-digit",
  });
  let company = "";
  const isAutosave = (file) => /^recover/i.test(file.name);
  const fileWords = (file) => {
    const when = fmtTime(file.lastModified);
    const base = file.name.replace(/\.(hsg|bcsave)$/i, "");
    return isAutosave(file)
      ? tt("app.file.autosave", "autosave from {when}", {when})
      : base.toLowerCase() === company.toLowerCase()
      ? tt("app.file.saved", "saved {when}", {when})
      : tt("app.file.named", "{name} saved {when}", {name: base, when});
  };
  const fileLine = (file, extra) => {
    $("srcStrip").title = file.name;
    return `${company ? company + " · " : ""}${fileWords(file)}${extra ? ` · ${extra}` : ""}`;
  };
  function sourceWords() {
    if (linkUrl) return tt("app.menu.src.link", "Game link");
    const file = lastGood || lastFile;
    if (!file) return "";
    return dirHandle ? tt("app.menu.src.folder", "Folder {folder} · {file}", {folder: dirHandle.name, file: fileWords(file)})
      : tt("app.menu.src.file", "One save file · {file}", {file: fileWords(file)});
  }

  const strip = {tone: "ready", head: "", meta: ""};
  const noted = {tone: "", text: "", sub: "", recover: false};

  function paintStrip() {
    const board = onBoard();
    const bad = strip.tone === "bad";
    const srcStrip = $("srcStrip");
    srcStrip.classList.toggle("calm", board && strip.tone === "ok");
    srcStrip.classList.toggle("reading", board && strip.tone === "busy");
    const menuLine = $("menuSrcLine");
    if (menuLine) menuLine.textContent = board ? sourceWords() : "";
    const restoring = !board && attempt && attempt.restoring && strip.tone === "busy";
    const landing = $("landing");
    if (landing) landing.classList.toggle("lg-resume", !!(dirHandle || linkUrl));
    const led = $("srcLed");
    led.className = "led" + (strip.tone === "busy" ? " busy" : bad ? " err" : strip.tone === "ok" ? "" : " lg-dim");
    const st = $("srcStatus");
    st.className = bad ? "err" : "";
    st.textContent = restoring ? tt("app.strip.restoring", "Loading your previous save…")
      : bad && noted.text ? `${strip.head}: ${noted.text.replace(/\.$/, "")}` : strip.head;
    $("srcProg").hidden = strip.tone !== "busy";
    if (macPicker && $("folderBtn")) $("folderBtn").hidden = !dirHandle;
    const upd = $("updateBtn");
    upd.classList.toggle("busy", board && strip.tone === "busy");
    if (board && strip.tone === "busy") upd.setAttribute("aria-busy", "true"); else upd.removeAttribute("aria-busy");
    let meta = bad && noted.sub ? noted.sub
      : strip.tone === "busy" && lastGood ? tt("app.strip.kept", "last good board stays on screen")
      : strip.meta;
    $("srcMeta").textContent = restoring ? "" : meta;
    const btn = $("updateBtn");
    btn.disabled = !!readerError || !!attempt || !(dirHandle || lastFile || linkUrl);
    const opens = !board && dirHandle && !lastFile;
    btn.textContent = opens ? (pick.dir || pick.name ? tt("app.update.chosen", "Open chosen save") : tt("app.update.newest", "Open newest save"))
      : fileAgain() ? tt("app.update.file", "Choose newer file") : tt("app.update", "Update");
    btn.classList.toggle("primary", opens);
    btn.title = linkUrl ? tt("app.update.link.title", "Ask the game for its current state")
      : fileAgain() ? tt("app.update.file.title", "One save file is read as it was when you chose it. If the game has saved since, choose the file again.")
      : tt("app.update.title", "Read the newest save from the chosen folder again");
    const askAgain = !board && !!reopen && strip.tone === "remembered";
    $("recoverBtn").hidden = !((bad && noted.recover) || askAgain);
    const modLink = $("modLink");
    if (modLink) modLink.hidden = !(bad && linkUrl);
    $("recoverBtn").innerHTML = ICON_FOLDER;
    $("recoverBtn").append(linkUrl && choosesFile() ? tt("app.recover.link.file", "Choose a save file instead")
      : linkUrl ? tt("app.recover.link", "Choose a folder instead")
      : fileAgain() ? tt("app.recover.file", "Choose the file again")
      : choosesFile() ? tt("app.recover.onefile", "Choose a save file") : tt("app.recover", "Choose the folder again"));
    $("reloadBtn").hidden = !readerError;
    const reportBtn = $("reportBtn");
    if (reportBtn) reportBtn.hidden = !bad;
    const quietLoad = strip.tone === "busy" && !lastFile && !dirHandle && !attempt;
    $("srcStrip").hidden = board ? !bad : (strip.tone === "ready" || quietLoad);
    const n = $("srcNote");
    const showNote = !!noted.text && !bad;
    n.hidden = !showNote;
    n.className = "quiet lg-note" + (noted.tone === "warn" ? " warn" : "");
    n.textContent = showNote ? [noted.text, noted.sub].filter(Boolean).join(" ") : "";
  }
  function state(tone, headline, meta) {
    strip.tone = tone; strip.words = [headline, meta]; strip.head = say(headline); strip.meta = say(meta);
    paintStrip();
  }
  function idleState() {
    if (readerError || attempt) return;
    if (lastGood) state("ok", () => tt("app.state.current", "Up to date"), () => fileLine(lastGood));
    else if (dirHandle) state("remembered", () => tt("app.state.remembered", "Folder remembered"), dirHandle.name);
    else state("ready", () => tt("app.state.none", "No save loaded"), () => runtimeReady ? tt("app.state.ready", "ready to read") : "");
  }
  function note(tone, text, sub, recover) {
    noted.tone = tone || ""; noted.words = [text, sub]; noted.text = say(text); noted.sub = say(sub); noted.recover = !!recover;
    paintStrip();
  }

  function linkLabel(lb) {
    lb.textContent = tt("land.link.mod", "Link running game · mod required");
    const badge = document.createElement("span");
    badge.className = "feature-new";
    badge.dataset.newFeature = "game-link";
    badge.hidden = true;
    badge.textContent = tt("land.new", "New");
    lb.append(badge);
    if (typeof featureDiscovery !== "undefined") featureDiscovery.refresh();
  }
  let controlsHome = "";
  function labelControls() {
    const fb = $("folderBtn"), lb = $("linkBtn"), text = $("savePickText");
    if (!fb || !controlsHome) return;
    if (controlsHome === "board") {
      fb.textContent = tt("app.menu.folder", "Choose save folder");
      text.textContent = tt("land.file", "Choose .hsg file");
    } else if (controlsHome === "remembered") {
      fb.textContent = tt("land.folder.change", "Change folder");
      text.textContent = tt("land.file", "Choose .hsg file");
    } else {
      fb.innerHTML = ICON_FOLDER;
      fb.append(tt("land.folder.pick", "Choose folder"));
      text.textContent = tt("land.file", "Choose .hsg file");
    }
    if (!lb) return;
    if (controlsHome !== "fresh") { linkLabel(lb); return; }
    const words = [...lb.childNodes].find((n) => n.nodeType === 3 && n.textContent.trim());
    if (words) words.textContent = tt("land.link.mod", "Link running game · mod required");
    const badge = lb.querySelector(".feature-new");
    if (badge) badge.textContent = tt("land.new", "New");
  }
  function place() {
    const fb = $("folderBtn"), sp = $("savePickLabel");
    if (onBoard()) {
      const row = $("sourceRow");
      if (row.contains($("srcStrip"))) return;
      row.appendChild($("srcStrip"));
      $("sourceNote").appendChild($("srcNote"));
      $("srcActions").appendChild($("boardControls").content.cloneNode(true));
      const foot = $("sdRow");
      if (foot) {
        const slot = document.createElement("div");
        slot.className = "nx-src"; slot.id = "mastSrc";
        foot.insertBefore(slot, foot.firstChild);
        slot.append($("updateBtn"), $("srcMenu"));
        if (typeof nxMenuInto === "function") nxMenuInto($("menuUtilSlot"));
        if (typeof nxFitMast === "function") nxFitMast();
      }
      const lb = $("linkBtn");
      fb.className = "lg-btn";
      if (lb) lb.className = "lg-btn";
      sp.className = "lg-btn lg-pick";
      $("snapshotExport").className = "lg-btn";
      controlsHome = "board";
      labelControls();
      $("menuSourceSlot").append(savePicker, fb, ...(lb ? [lb] : []), sp, $("snapshotExport"));
      $("watchBtn").addEventListener("click", toggleWatch);
      syncWatchBtn();
      $("menuChipSlot").append($("localeChip"), $("localeReset"));
      if (typeof tApply === "function") tApply($("srcMenu"));
      if ($("saveLocation")) $("help").querySelector(".help-content").prepend($("saveLocation"));
      if ($("saveLocation")) $("saveLocation").open = true;
      $("help").open = false;
      $("menuHelpSlot").appendChild($("help"));
      $("forgetHistory").className = "lg-text";
      $("menuFootSlot").append($("forgetHistory"));
      document.body.append($("folderPick"), $("localePick"));
      wireMenu();
      stopLanding();
      $("landing").remove();
    } else {
      const ret = !!dirHandle;
      const lb = $("linkBtn");
      if (ret) {
        fb.className = "btn2";
        sp.className = "btn2 lg-pick";
        if (lb) lb.className = "btn2";
        controlsHome = "remembered";
        labelControls();
        $("srcActions").append(savePicker, fb, sp);
        if (lb) $("srcActions").append(lb);
        $("entryRow").hidden = true;
        if ($("saveLocation")) $("srcSlot").after($("saveLocation"));
      } else {
        fb.className = "btn";
        sp.className = macPicker ? "btn lg-pick" : "btn alt lg-pick";
        controlsHome = "fresh";
        labelControls();
        $("entryRow").prepend(...[fb, sp, lb].filter(Boolean));
        $("srcActions").prepend(savePicker);
        $("entryRow").hidden = false;
      }
    }
  }
  function wireMenu() {
    $("menuBtn").addEventListener("click", (e) => {
      e.stopPropagation();
      const open = !$("srcMenu").classList.contains("open");
      const panel = $("srcMenu").querySelector(".menu-panel"), mast = $("mast");
      if (panel && open && mast && $("srcMenu").closest("#mast")) {
        const r = $("menuBtn").getBoundingClientRect(), vh = window.innerHeight || 800;
        const phone = window.matchMedia && matchMedia("(max-width:560px)").matches;
        panel.style.left = phone ? "12px" : `${Math.round(mast.getBoundingClientRect().right + 8)}px`;
        panel.style.right = phone ? "12px" : "auto";
        panel.style.top = "auto";
        panel.style.bottom = `${Math.max(8, Math.round(vh - (phone ? r.top - 8 : r.bottom)))}px`;
      }
      $("srcMenu").classList.toggle("open", open);
      $("menuBtn").setAttribute("aria-expanded", String(open));
      if (!open) closeSavePicker();
      if (typeof window.hideTip === "function") window.hideTip();
    });
    $("srcMenu").addEventListener("click", (e) => e.stopPropagation());
    const util = $("menuUtilSlot");
    if (util) util.addEventListener("click", (e) => {
      const b = e.target.closest("[data-nx-item]");
      if (!b || typeof nxMenuDo !== "function") return;
      closeMenu();
      nxMenuDo(b.dataset.nxItem, $("menuBtn"));
    });
  }
  function closeMenu() {
    const m = $("srcMenu");
    if (!m) return;
    closeSavePicker();
    m.classList.remove("open");
    $("menuBtn").setAttribute("aria-expanded", "false");
  }
  function enterBoard() {
    if (!boardReady()) return;
    if (onBoard()) return;
    const focusLeaves = $("landing").contains(document.activeElement);
    document.body.classList.add("has-board");
    place();
    window.BigCopilotCommunity?.start();
    window.scrollTo(0, 0);
    if (focusLeaves && document.activeElement === document.body) {
      const lit = $("nav").querySelector("a.on") || document.querySelector("#navRefs a.on");
      if (lit) lit.focus();
    }
  }

  const LINK_KEY = "ledger_link";
  const LINK_POLL_MS = 250;
  let linkUrl = null;
  let lastLinkStamp = "";
  let linkHealth = null;
  let linkRunning = null;
  let linkNow = null;
  const linkTime = () => (linkNow || linkHealth);
  const LINK_SCHEMA = 5;
  let linkSchema = LINK_SCHEMA;
  const linkVersionKnown = v => v === 1 || v === 2 || v === 3 || v === 4 || v === LINK_SCHEMA;
  const linkBuildNumber = (v) => (Number.isInteger(v) && v > 0 && v < 1000000 ? v : null);
  let healthReads = 0;
  let healthPublished = 0;
  // The running game, from a health object that carries the field. An older
  // mod leaves it out; that is unknown, not health.build.
  function noteRunningBuild(health) {
    const next = health && Object.prototype.hasOwnProperty.call(health, "runningBuild")
      ? linkBuildNumber(health.runningBuild) : null;
    if (next === linkRunning) return;
    linkRunning = next;
    if (handlers && handlers.runningBuild) {
      try { handlers.runningBuild(); } catch (e) {}
    }
  }
  const linkSpeaks = () => linkVersionKnown(linkSchema);
  let linkGone = false;
  let linkNotReady = 0;
  let portNote = "";
  const portNoteUp = () => !!portNote && noted.text === portNote;
  const portGone = () => tt("app.link.port.gone", "That address no longer answers as the Big Copilot Link mod.");
  const notModNever = () => tt("app.link.notmod.never", "It answers, but never with the mod's health. Is another program on that port?");
  let linkSpace = null;
  let linkWait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  const LINK_DEFAULT = "http://127.0.0.1:8322";
  function linkBase() {
    const given = /[#&]link=([^&]+)/.exec(location.hash || "");
    if (!given) return LINK_DEFAULT;
    let text = "";
    try { text = decodeURIComponent(given[1]); } catch (e) {}
    return loopbackOrigin(text) || LINK_DEFAULT;
  }
  function loopbackOrigin(text) {
    try {
      const url = new URL(text);
      const host = url.hostname;
      if (url.protocol === "http:" && (host === "127.0.0.1" || host === "localhost" || host === "[::1]")) {
        return "http://127.0.0.1" + (url.port ? ":" + url.port : "");
      }
    } catch (e) {}
    return null;
  }

  // Chrome and Edge hold a public page's first fetch to loopback while they
  // ask the player whether the site may reach this computer, for as long as
  // the player takes. Five seconds cut that question off under a new player,
  // so a fetch made while it is open gets PROMPT_WAIT_MS, and the strip says
  // what the browser is waiting for. The permission's name moved with the
  // address spaces: "loopback-network" from Chrome 145, "local-network-access"
  // before; a browser that knows neither asks nothing and reads as granted.
  // A grant is remembered only for the reads that poll (/health four times
  // a second while a refresh lands), and only until the browser says it
  // changed: a write, an approval and a fetch that failed (linkFailure())
  // ask the browser `again`, so a grant the player withdrew mid-session is
  // still told from a closed port, and a reset to Ask still waits for them.
  const PROMPT_WAIT_MS = 90000;
  const SAVE_WAIT_MS = 30000;
  let loopbackGranted = false;
  let loopbackChanges = 0;
  let loopbackGrants = 0;
  const loopbackWatched = {};
  async function loopbackPermission(again = false) {
    if (loopbackGranted && !again) return "granted";
    const before = loopbackChanges;
    const answer = await askLoopback();
    loopbackGranted = answer === "granted" && loopbackChanges === before;
    return answer;
  }
  async function askLoopback() {
    if (typeof navigator === "undefined" || !navigator.permissions) return "granted";
    if (/^(localhost|127\.0\.0\.1|\[::1\])$/.test(location.hostname || "")) return "granted";
    const states = [];
    for (const name of ["loopback-network", "local-network-access"]) {
      try {
        const status = await navigator.permissions.query({name});
        if (!loopbackWatched[name]) {
          loopbackWatched[name] = status;
          status.onchange = () => {
            loopbackChanges++;
            loopbackGranted = false;
            if (status.state === "granted") loopbackGrants++;
          };
        }
        states.push(status.state);
      } catch (e) {}
    }
    if (!states.length || states.includes("granted")) return "granted";
    return states.includes("denied") ? "denied" : "prompt";
  }
  function linkBlocked() {
    const err = failure(() => tt("app.link.blocked", "Your browser is blocking this site from reaching the game."));
    err.sub = () => tt("app.link.blocked.fix", "Allow local network access for this site in its site settings (the icon left of the address), then click Update.");
    err.blocked = true;
    err.fallbackSub = () => tt("app.link.blocked.fallback2", "Allow local network access for this site in its site settings (the icon left of the address), then choose Link running game.");
    return err;
  }

  async function linkFetch(path, init) {
    // A public page's fetch to loopback is a site permission in Chrome and
    // Edge, and the call has to name the address space: "loopback" from
    // Chrome 145, "local" in the builds before that know it, and a browser
    // that knows neither throws the unknown value back as a TypeError. The
    // spelling that works is remembered, so the player answers the prompt
    // once, not once per call. No credentials, ever.
    // `init.wait` is the caller's own limit in milliseconds; five seconds
    // otherwise; `init.link` the mod address a write or an ask is bound to,
    // else the current one; `init.bound` the write's binding (bindSource()),
    // checked again right before each request goes out. Only ever an address
    // on this computer: a token must never go to "null/write/..." on the
    // site's own server. A failure thrown before any request left carries
    // `unsent`, and `moved` where the binding no longer held. `init.read`
    // reads a 2xx answer's bytes into `res.bytes` under the same timer: a
    // game that quits mid-download, or stalls, fails the call like one that
    // never answered.
    const {wait, link, bound, read, ...rest} = init || {};
    const base = link || linkUrl;
    const moved = () => Object.assign(failure(() => tt("app.link.moved", "The board is no longer linked to the same game.")), {unsent: true, moved: true});
    if (!loopbackOrigin(base || "")) throw Object.assign(failure(() => tt("app.link.local", "Not linked to the game on this computer.")), {unsent: true});
    const permission = await loopbackPermission(!!bound || (rest.method || "GET").toUpperCase() !== "GET");
    if (permission === "denied") throw Object.assign(linkBlocked(), {unsent: true});
    const asking = permission === "prompt";
    const grants = loopbackGrants;
    if (asking && attempt) state("busy", () => tt("app.link.allow", "Allow Big Copilot to reach the game"),
      () => tt("app.link.allow.where", "your browser is asking, at the top of the window"));
    const spaces = linkSpace === null ? ["loopback", "local", ""] : [linkSpace];
    for (const space of spaces) {
      const controller = new AbortController();
      const timer = setTimeout(() => controller.abort(), asking ? Math.max(PROMPT_WAIT_MS, wait || 0) : wait || 5000);
      const options = Object.assign({credentials: "omit"}, rest, {signal: controller.signal});
      if (space) options.targetAddressSpace = space;
      if (bound && !bound.holds()) { clearTimeout(timer); throw moved(); }
      let res;
      try {
        res = await fetch(base + path, options);
      } catch (err) {
        clearTimeout(timer);
        // Only an unknown annotation is worth spelling another way; a
        // refused connection, or our own timeout, is an answer about the
        // game and not about this call's options. The name, not instanceof:
        // the error can come from another realm than this script's.
        if (err.name === "TypeError" && space && linkSpace === null) continue;
        throw await linkFailure(!asking || loopbackGrants !== grants);
      }
      if (read && res.ok) {
        try { res.bytes = await res.arrayBuffer(); }
        catch (err) { clearTimeout(timer); throw await linkFailure(true); }
      }
      clearTimeout(timer);
      linkSpace = space;
      linkGone = false;
      return res;
    }
    throw await linkFailure(!asking || loopbackGrants !== grants);
  }
  async function linkFailure(mayHaveLeft) {
    if (await loopbackPermission(true) === "denied") return Object.assign(linkBlocked(), {unsent: !mayHaveLeft});
    return failure(() => tt("app.link.down", "The game is not running, or the Big Copilot Link mod is not installed."));
  }

  function linkLine(health, extra) {
    const h = health || {};
    const at = `${String(h.hour ?? 0).padStart(2, "0")}:${String(Math.floor(h.minute ?? 0)).padStart(2, "0")}`;
    $("srcStrip").title = linkUrl || "";
    const when = tt("app.link.when", "day {day}, {at}", {day: h.day ?? "?", at});
    return `${h.company || company} · ${when} · ${tt("app.link.source", "game link")}${extra ? ` · ${extra}` : ""}`;
  }

  async function linkDown(gen, err, fallback = true) {
    if (gen !== sourceGen) return;
    if (fallback && await fallbackFromLink(gen, undefined, linkWhy(err))) return;
    if (gen !== sourceGen) return;
    finishAttempt(gen);
    state("bad", () => tt("app.link.unreached", "Could not reach the game"), linkUrl);
    note("bad", errWords(err), err.sub || (() => tt("app.link.start", "Start the game with the mod enabled and load a save, then click Update.")), true);
  }

  const linkWhy = (err) => (err && err.blocked ? Object.assign(() => say(errWords(err)), {next: err.fallbackSub}) : null);

  let linkFolderHandle = null;
  async function fallbackFromLink(gen, eligible = () => true, why = null) {
    const owner = attempt, activity = sourceActivity;
    const current = () => gen === sourceGen && !!linkUrl && !readerError &&
      (owner ? attempt === owner : sourceActivity === activity) && eligible();
    if (!current()) return true;
    if (directoryPickPending || !canHandle) return false;
    const handle = linkFolderHandle || await handles.get("saves");
    if (!current()) return true;
    if (!handle || directoryPickPending) return false;
    let permission;
    try { permission = await handle.queryPermission({mode: "read"}); }
    catch (e) { return !current(); }
    if (!current()) return true;
    if (directoryPickPending || attempt?.building) return false;
    const restoring = !!(attempt && attempt.restoring);
    const next = becomeSource("folder", {handle, keepLink: true});
    $("srcStrip").title = "";
    const reconnect = (why && why.next) || (() => tt("app.link.fallback.reconnect2", "Choose Link running game to reconnect when the game is ready."));
    const after = why ? () => `${say(why)} ${say(reconnect)}` : reconnect;
    if (permission !== "granted") {
      state("remembered", () => tt("app.link.fallback.allow", "Game link unavailable · allow folder access"), handle.name);
      note("info", () => tt("app.link.fallback.permission", "Allow access to your remembered folder to open the local save."), why ? after : "", true);
      return true;
    }
    startAttempt(next, restoring);
    await loadFromHandle(handle, () => tt("app.link.fallback.open", "Game link unavailable · opening the local save"));
    if (next === sourceGen && strip.tone === "ok") {
      const used = () => tt("app.link.fallback.used", "Game link unavailable; showing the saved file from {folder}.", {folder: handle.name});
      if (!noted.text) note("info", used, after);
      else {
        const [text, sub] = noted.words;
        note(noted.tone, text, () => [say(sub), say(used), say(after)].filter(Boolean).join(" "), noted.recover);
      }
    }
    return true;
  }

  function dropLink(forget = true) {
    const linked = !!linkUrl;
    linkUrl = null;
    lastLinkStamp = "";
    linkHealth = null;
    linkRunning = null;
    linkNow = null;
    linkSchema = LINK_SCHEMA;
    linkGone = false;
    linkNotReady = 0;
    if (forget) {
      linkFolderHandle = null;
      try { localStorage.removeItem(LINK_KEY); } catch (e) {}
    }
    if (linked && handlers && handlers.runningBuild) {
      try { handlers.runningBuild(); } catch (e) {}
    }
    linkMoved();
  }
  function dropFolder() {
    dirHandle = null;
    savePicker.hidden = true;
    closeSavePicker();
    lastEntries = null;
  }

  function becomeSource(kind, {handle = null, url = null, name = "", gen, keepLink = false} = {}) {
    if (gen === undefined) gen = supersede();
    else if (gen !== sourceGen) return null;
    dropLink(kind !== "link" && !keepLink);
    if (kind === "link") {
      linkUrl = url;
      if (!stored.set(LINK_KEY, url)) { try { localStorage.removeItem(LINK_KEY); } catch (e) {} }
    }
    if (kind === "folder") {
      dirHandle = handle;
      handles.set("saves", handle);
    } else if (kind === "snapshot") {
      dirHandle = null;
    } else {
      dropFolder();
    }
    pickedOnce(kind === "snapshot" ? "folder" : kind === "file" ? "file" : "", name);
    if (!onBoard()) place();
    return gen;
  }

  async function linkToGame() {
    linkFolderHandle = dirHandle || linkFolderHandle;
    const gen = becomeSource("link", {url: linkBase()});
    await loadFromLink(() => tt("app.link.linking", "Linking to the game"), gen);
  }

  const NOT_READY = Object.freeze({stamp: "", busy: true});
  async function readHealth() {
    const gen = sourceGen;
    const url = linkUrl;
    const seq = ++healthReads;
    const res = await linkFetch("/health", {link: url});
    if (gen !== sourceGen || url !== linkUrl) return NOT_READY;
    if (res.status !== 200) return NOT_READY;
    let body = null;
    try { body = await res.json(); } catch (e) {}
    if (gen !== sourceGen || url !== linkUrl) return NOT_READY;
    if (!(body && typeof body === "object" && !Array.isArray(body))) return NOT_READY;
    if (seq < healthPublished) return body;
    healthPublished = seq;
    linkNotReady = 0;
    const spoke = linkSpeaks();
    linkSchema = body.schemaVersion;
    if (spoke !== linkSpeaks()) linkMoved();
    tickClock(body);
    if (linkVersionKnown(body.schemaVersion)) noteRunningBuild(body);
    return body;
  }
  function tickClock(body) {
    if (!linkHealth || !linkVersionKnown(body.schemaVersion)) return;
    if ((body.character || "") !== (linkHealth.character || "") || (body.company || "") !== (linkHealth.company || "")) return;
    const day = Number(body.day), hour = Number(body.hour);
    if (!Number.isFinite(day) || !Number.isFinite(hour)) return;
    const was = linkTime();
    linkNow = {day: body.day, hour: body.hour, minute: body.minute};
    if (day === Number(was.day) && Math.floor(hour) === Math.floor(Number(was.hour))) return;
    if (body.stamp && !body.busy && body.stamp !== lastLinkStamp) return;
    if (handlers && handlers.linkClock) {
      try { handlers.linkClock(); } catch (e) {}
    }
  }
  function wrongVersion(health, gen) {
    if (health === NOT_READY || linkVersionKnown(health.schemaVersion)) return false;
    finishAttempt(gen);
    let why;
    if (health.schemaVersion == null) {
      why = () => tt("app.link.notmod.why", "It answers, but not with the mod's health. Is another program on that port?");
      state("bad", () => tt("app.link.notmod", "That address does not answer as the Big Copilot Link mod"), linkUrl);
      note("bad", why, () => tt("app.link.port.check", "Check the port in the mod's options, then click Update."), true);
    } else {
      const v = health.schemaVersion;
      why = () => tt("app.link.mismatch.why", "The mod speaks version {v}; this page needs version {need}. Update the mod (or the page) and try again.",
        {v, need: LINK_SCHEMA});
      state("bad", () => tt("app.link.mismatch", "The Big Copilot Link mod and this page do not match"), linkUrl);
      note("bad", why, "", true);
    }
    return why;
  }

  function notTheMod(gen) {
    finishAttempt(gen);
    state("bad", () => tt("app.link.notmod", "That address does not answer as the Big Copilot Link mod"), linkUrl);
    note("bad", notModNever, () => tt("app.link.port.check", "Check the port in the mod's options, then click Update."), true);
  }
  function linkSettled(gen, words) {
    finishAttempt(gen);
    if (lastLinkStamp) state("ok", () => tt("app.state.current", "Up to date"), () => linkLine(linkHealth));
    else idleState();
    note("warn", words);
  }

  async function loadFromLink(why, gen, look = true) {
    if (gen === undefined) gen = sourceGen;
    if (!startAttempt(gen)) return;
    note("");
    state("busy", why, linkUrl);
    let health;
    try { health = await readHealth(); }
    catch (err) { await linkDown(gen, err); return; }
    if (gen !== sourceGen) return;
    let wrong = wrongVersion(health, gen);
    if (wrong) { await fallbackFromLink(gen, undefined, wrong); return; }
    if (health.stamp === "" || health.busy) {
      const deadline = Date.now() + 30000;
      let sawHealth = health !== NOT_READY;
      while (health.stamp === "" || health.busy) {
        state("busy", () => tt("app.link.serializing", "Waiting for the game to serialize its state"), linkUrl);
        if (Date.now() >= deadline) {
          if (await fallbackFromLink(gen, undefined, sawHealth ? null : notModNever)) return;
          if (gen !== sourceGen) return;
          if (!sawHealth) notTheMod(gen);
          else {
            finishAttempt(gen);
            state("bad", () => tt("app.link.nosave", "The game has not produced a save yet"), linkUrl);
            note("bad", () => tt("app.link.nosave.why", "The mod has had nothing to serve for {s} seconds. Load a save in the game, then click Update.", {s: 30}), "", true);
          }
          return;
        }
        await linkWait(LINK_POLL_MS);
        if (gen !== sourceGen) return;
        try { health = await readHealth(); }
        catch (err) { await linkDown(gen, err); return; }
        if (gen !== sourceGen) return;
        if (health !== NOT_READY) sawHealth = true;
        wrong = wrongVersion(health, gen);
        if (wrong) { await fallbackFromLink(gen, undefined, wrong); return; }
      }
    }
    let built = false;
    if (health.stamp === lastLinkStamp && onBoard()) {
      finishAttempt(gen);
      state("ok", () => tt("app.link.same", "No newer state from the game"), () => linkLine(health));
    } else {
      let res;
      try { res = await linkFetch("/save", {headers: lastLinkStamp ? {"If-None-Match": `"${lastLinkStamp}"`} : {}, wait: SAVE_WAIT_MS, read: true}); }
      catch (err) { await linkDown(gen, err); return; }
      if (gen !== sourceGen) return;
      if (res.status === 304) {
        finishAttempt(gen);
        state("ok", () => tt("app.link.same", "No newer state from the game"), () => linkLine(health));
      } else if (!res.ok) {
        const status = res.status;
        let why = () => tt("app.link.save.status", "The mod answered {status} for the save.", {status});
        try {
          const body = await res.json();
          const error = body && body.error;
          if (error) why = () => tt("app.link.save.error", "The mod answered {status} ({error}) for the save.", {status, error});
        } catch (e) {}
        if (gen !== sourceGen) return;
        if (await fallbackFromLink(gen)) return;
        if (gen !== sourceGen) return;
        finishAttempt(gen);
        state("bad", () => tt("app.link.unread", "Could not read the game"), linkUrl);
        note("bad", why, () => tt("app.link.loadsave", "Load a save in the game, then click Update."), true);
        return;
      } else {
        const bytes = res.bytes;
        let factsText = null;
        let extension = "hsg";
        const snapshotStamp = res.headers.get("X-Game-Link-Stamp") || health.stamp;
        const snapshotCharacter = res.headers.get("X-Game-Link-Character") || health.character;
        if ((health.features || []).includes("building-facts.v1")) {
          let reply;
          try { reply = await linkFetch(`/facts?stamp=${encodeURIComponent(snapshotStamp)}`, {read: true}); }
          catch (err) { await linkDown(gen, err); return; }
          try {
            if (gen !== sourceGen) return;
            if (!reply.ok) throw new Error(tt("app.facts.retry", "The game changed while reading its building values. Click Update to try again."));
            if (reply.bytes.byteLength > 8 * 1024 * 1024) throw new Error(tt("app.facts.mismatch", "The building values do not match this save. Update the game link and try again."));
            factsText = new TextDecoder().decode(reply.bytes);
            const facts = JSON.parse(factsText);
            const hash = [...new Uint8Array(await crypto.subtle.digest("SHA-256", bytes))].map(n => n.toString(16).padStart(2, "0")).join("");
            if (facts.schemaVersion !== 1 || facts.model !== "building-values-v1" ||
                facts.stamp !== snapshotStamp || facts.character !== snapshotCharacter || facts.saveSha256 !== hash)
              throw new Error(tt("app.facts.mismatch", "The building values do not match this save. Update the game link and try again."));
            extension = "bcsave";
          } catch (err) { await linkDown(gen, err, false); return; }
          if (gen !== sourceGen) return;
        }
        linkHealth = health;
        linkNow = null;
        const file = new File([bytes], `${snapshotCharacter}-live.${extension}`,
          {lastModified: Date.parse(health.refreshedAt) || Date.now()});
        file.linkStamp = snapshotStamp;
        file.linkFacts = factsText;
        await buildFrom(file, "", gen);
        if (gen !== sourceGen) return;
        built = lastLinkStamp === file.linkStamp;
      }
    }
    lastCheck = Date.now();
    armWatch();
    if (built && look && watchTimer) lookAgain();
  }

  let lookRun = null;
  function lookAgain() {
    lookRun = (async () => {
      try { await checkLink(false); } catch (e) { console.error(e); }
    })();
  }

  function linkRefused(reason) {
    switch (reason) {
      case "saving": return tt("app.link.refuse.saving", "The game is saving right now. Try Update again in a moment.");
      case "placement": return tt("app.link.refuse.placement", "The game cannot save while you are placing items. Try Update again in a moment.");
      case "interior": return tt("app.link.refuse.interior", "The game cannot save while the interior designer is open. Try Update again in a moment.");
      case "casino": return tt("app.link.refuse.casino", "The game cannot save on the casino boat. Try Update again in a moment.");
      default: return tt("app.link.refuse.other", "The game cannot save right now. Try Update again in a moment.");
    }
  }

  async function refreshFromGame() {
    const gen = sourceGen;
    if (!startAttempt(gen)) return;
    state("busy", () => tt("app.link.asking", "Asking the game for its current state"), linkUrl);
    let before = lastLinkStamp;
    for (let round = 0; round < 2; round++) {
      let res;
      try { res = await linkFetch("/refresh", {method: "POST"}); }
      catch (err) { await linkDown(gen, err); return; }
      if (gen !== sourceGen) return;
      if (res.status === 202) {
        try { before = (await res.json()).stamp || lastLinkStamp; } catch (e) {}
        break;
      }
      if (res.status === 409) {
        let reason = "other";
        try { reason = (await res.json()).reason || "other"; } catch (e) {}
        linkSettled(gen, () => linkRefused(reason));
        return;
      }
      if (res.status === 429) {
        if (round === 1) break;
        let retryAfter = 5;
        try { retryAfter = (await res.json()).retryAfter || 5; } catch (e) {}
        const wait = Math.min(20, Math.max(1, retryAfter));
        const askAt = Date.now() + wait * 1000;
        let health = NOT_READY;
        try { health = await readHealth(); } catch (e) {}
        if (gen !== sourceGen) return;
        const wrong = wrongVersion(health, gen);
        if (wrong) { await fallbackFromLink(gen, undefined, wrong); return; }
        const inFlight = health !== NOT_READY && health.busy === true;
        if (health !== NOT_READY && !health.busy && health.stamp && health.stamp !== lastLinkStamp) {
          await loadFromLink(() => tt("app.link.reading", "Reading the game"), gen, false);
          if (gen !== sourceGen || strip.tone === "bad" || !startAttempt(gen)) return;
          before = lastLinkStamp;
        }
        const left = Math.max(0, askAt - Date.now());
        if (!left) continue;
        const s = Math.ceil(left / 1000);
        if (inFlight) {
          state("busy", () => tt("app.link.already", "The game is already serializing"),
            () => `${linkUrl} · ${tt("app.link.waiting", "waiting {s} s", {s})}`);
        } else {
          state("busy", () => tt("app.link.recent", "The game refreshed moments ago"),
            () => `${linkUrl} · ${tt("app.link.askagain", "asking again in {s} s", {s})}`);
        }
        await linkWait(left);
        if (gen !== sourceGen) return;
        continue;
      }
      linkSettled(gen, () => tt("app.link.refresh.refused", "The mod did not take the refresh (answered {status}). Try Update again in a moment.", {status: res.status}));
      return;
    }
    await awaitNewStamp(before, gen);
  }

  async function awaitNewStamp(before, gen) {
    const started = Date.now();
    const deadline = started + 45000;
    let health = null;
    let sawHealth = false;
    while (Date.now() < (sawHealth ? deadline : started + 30000)) {
      try { health = await readHealth(); }
      catch (err) { await linkDown(gen, err); return; }
      if (gen !== sourceGen) return;
      if (health !== NOT_READY) sawHealth = true;
      const wrong = wrongVersion(health, gen);
      if (wrong) { await fallbackFromLink(gen, undefined, wrong); return; }
      if (health.stamp && health.stamp !== before && !health.busy) break;
      health = null;
      state("busy", () => tt("app.link.serializing", "Waiting for the game to serialize its state"), linkUrl);
      await linkWait(LINK_POLL_MS);
      if (gen !== sourceGen) return;
    }
    if (!health) {
      if (!sawHealth && await fallbackFromLink(gen, undefined, notModNever)) return;
      if (gen !== sourceGen) return;
      if (!sawHealth) notTheMod(gen);
      else {
        finishAttempt(gen);
        state("bad", () => tt("app.link.unfinished", "The game did not finish serializing"), linkUrl);
        note("bad", () => tt("app.link.unfinished.why", "No new state from the mod in {s} seconds. Try Update again.", {s: 45}), "", true);
      }
      return;
    }
    await loadFromLink(() => tt("app.link.reading", "Reading the game"), gen);
  }

  const APPROVAL_KEY = "ledger_link_approval";
  const APPROVAL_POLL_MS = 1000;
  const APPROVAL_GRACE_S = 5;
  const APPROVAL_AUTO_WAIT_S = 10;
  const WRITE_BUSY_RETRIES = 3;
  const SAME_SAVE_KINDS = new Set(["uniforms", "marketing", "rent", "wholesale", "streetFoodRoute"]);
  const WRITE_WAIT_MS = 30000;
  const approvalMemo = {};
  let approving = null;
  const approvalViews = new Set();
  let approvalShown = null;
  let approvalOpen = null;
  let approvalLast = "";
  function approvals() {
    try {
      const kept = JSON.parse(localStorage.getItem(APPROVAL_KEY) || "null");
      if (kept && typeof kept === "object" && !Array.isArray(kept)) return kept;
    } catch (e) {}
    return {};
  }
  function approvalToken(link) {
    if (approvalMemo[link]) return approvalMemo[link];
    const kept = approvals()[link];
    return typeof kept === "string" && kept ? kept : "";
  }
  function keepApproval(link, token) {
    approvalMemo[link] = token;
    try { localStorage.setItem(APPROVAL_KEY, JSON.stringify(Object.assign(approvals(), {[link]: token}))); } catch (e) {}
  }
  function dropApproval(link, token) {
    if (approvalMemo[link] === token) delete approvalMemo[link];
    try {
      const kept = approvals();
      if (kept[link] === token) {
        delete kept[link];
        if (Object.keys(kept).length) localStorage.setItem(APPROVAL_KEY, JSON.stringify(kept));
        else localStorage.removeItem(APPROVAL_KEY);
      }
    } catch (e) {}
  }
  // The kinds the linked mod takes; a mod before 0.2.0 lists none, and one
  // that has since answered in another schema version takes none from here.
  const linkWrites = () => (linkUrl && linkHealth && linkSpeaks() && Array.isArray(linkHealth.writes)
    ? linkHealth.writes.slice() : []);
  // What those kinds can do beyond their first contract (mod 0.5.0: the hire
  // call's reschedule-only weeks and its undo; 0.6.0: rent.undo); a mod before
  // it lists none.
  // Only strings: a token this page does not know is passed on and ignored.
  const linkFeatures = () => (linkUrl && linkHealth && linkSpeaks() && Array.isArray(linkHealth.features)
    ? linkHealth.features.filter((f) => typeof f === "string") : []);

  function bindSource() {
    const bound = {link: linkUrl, gen: sourceGen, character: linkHealth ? linkHealth.character || "" : "",
                   company: linkHealth ? linkHealth.company || "" : ""};
    bound.holds = () => linkUrl === bound.link && sourceGen === bound.gen && !!loopbackOrigin(bound.link || "") && linkSpeaks()
      && (!linkHealth || ((linkHealth.character || "") === bound.character && (linkHealth.company || "") === bound.company));
    return bound;
  }

  function browserLabel() {
    const ua = (typeof navigator !== "undefined" && navigator.userAgent) || "";
    const browser = /Edg\//.test(ua) ? "Edge" : /OPR\//.test(ua) ? "Opera" : /Firefox\//.test(ua) ? "Firefox"
      : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "A browser";
    const system = /Windows/.test(ua) ? "Windows" : /Android/.test(ua) ? "Android" : /iPhone|iPad/.test(ua) ? "iOS"
      : /Mac OS X/.test(ua) ? "macOS" : /Linux/.test(ua) ? "Linux" : "";
    return (system ? `${browser} on ${system}` : browser).replace(/[^A-Za-z0-9 .,\-()/+]/g, "").slice(0, 39);
  }

  function askApproval(bound, view) {
    if (typeof view === "function") {
      approvalViews.add(view);
      if (approving && approvalShown) view(approvalShown[0], approvalShown[1]);
    }
    if (!approving) {
      approving = approvalRequest(bound).then((got) => {
        approvalLast = got.error || "";
        return got;
      }).finally(() => { approving = null; });
    }
    return approving;
  }
  function approvalRequest(bound) {
    return new Promise((resolve) => {
      let done = false;
      const say = (state, info) => {
        approvalShown = [state, Object.assign({cancel: () => finish({error: "cancelled"})}, info || {})];
        approvalViews.forEach((view) => { try { view(...approvalShown); } catch (e) {} });
      };
      const finish = (outcome) => {
        if (done) return;
        done = true;
        approvalShown = null;
        const views = [...approvalViews];
        approvalViews.clear();
        views.forEach((view) => { try { view(outcome.token ? "approved" : "end", {}); } catch (e) {} });
        resolve(outcome);
      };
      const gone = () => done || !bound.holds();
      const left = () => finish({error: done ? "cancelled" : "not_linked"});
      const failed = (err) => finish(err && err.moved ? {error: "not_linked"} : {error: "unreachable", message: err && err.message});
      const stillOpen = () => (approvalOpen && approvalOpen.link === bound.link && Date.now() < approvalOpen.until ? approvalOpen : null);
      let noWait = ["denied", "expired", "throttled"].includes(approvalLast);

      async function request() {
        let waited = false;
        for (;;) {
          if (gone()) return null;
          say("request");
          let res, answer = null;
          try {
            res = await linkFetch("/pair/request", {method: "POST", link: bound.link, bound,
              body: JSON.stringify({name: browserLabel()}), headers: {"Content-Type": "application/json"}});
            answer = await res.json();
          } catch (err) {
            if (!res) { failed(err); return null; }
          }
          if (res.status === 202 && answer && answer.requestId) {
            const life = Math.max(1, Number(answer.expiresIn) || 60) + APPROVAL_GRACE_S;
            return (approvalOpen = {link: bound.link, id: answer.requestId, until: Date.now() + life * 1000, since: Date.now()});
          }
          if (gone()) return null;
          if (res.status === 409) { finish({error: "cannot_pair", reason: (answer && answer.reason) || "other"}); return null; }
          if (res.status === 429) {
            const open = stillOpen();
            if (open) return open;
            const wait = Math.max(1, Math.ceil(Number(answer && answer.retryAfter) || 5));
            if (waited || noWait || wait > APPROVAL_AUTO_WAIT_S) {
              finish({error: "throttled", retryAfter: wait});
              return null;
            }
            waited = true;
            say("retry", {wait});
            await linkWait(wait * 1000);
            continue;
          }
          if (res.status === 403) finish({error: "origin_not_allowed"});
          else if (res.status === 503) finish({error: "not_taken"});
          else finish({error: "unreachable", message: tt("app.link.pair.refused", "The game did not take the request (answered {status}).", {status: res.status})});
          return null;
        }
      }

      (async () => {
        let open = stillOpen();
        let resumed = !!open;
        if (resumed) say("waiting", {since: open.since || Date.now(), resumed: true});
        for (;;) {
          if (!open) {
            open = await request();
            if (!open) return gone() ? left() : undefined;
            if (gone()) return left();
            say("waiting", {since: open.since || Date.now(), resumed});
          }
          await linkWait(APPROVAL_POLL_MS);
          if (gone()) return left();
          if (Date.now() >= open.until) {
            if (approvalOpen === open) approvalOpen = null;
            return finish({error: "expired"});
          }
          let res, answer = null;
          try {
            res = await linkFetch(`/pair/status?id=${encodeURIComponent(open.id)}`, {link: bound.link, bound});
            answer = await res.json();
          } catch (err) {
            if (!res) return failed(err);
          }
          const state = res.status === 404 ? "expired" : answer && answer.state;
          if (state === "pending") continue;
          if (approvalOpen === open) approvalOpen = null;
          if (state === "approved" && typeof answer.token === "string" && answer.token) {
            keepApproval(bound.link, answer.token);
            return gone() ? left() : finish({token: answer.token});
          }
          if (gone()) return left();
          if (resumed && state === "expired") {
            open = null;
            resumed = false;
            noWait = true;
            continue;
          }
          if (state === "approved") {
            const kept = approvalToken(bound.link);
            return finish(kept ? {token: kept} : {error: "lost"});
          }
          if (state === "denied" || state === "expired") return finish({error: state});
          return finish({error: "unreachable", message: tt("app.link.pair.status", "The game answered {status}.", {status: res.status})});
        }
      })();
    });
  }

  async function gameWrite(kind, body, opts) {
    const dryRun = !!(opts && opts.dryRun);
    if (!linkUrl || !loopbackOrigin(linkUrl)) return {status: 0, error: "not_linked", body: null};
    const bound = bindSource();
    const notLinked = {status: 0, error: "not_linked", body: null};
    if (!linkSpeaks()) {
      return linkSchema == null ? notLinked
        : {status: 0, error: "mismatch", version: linkSchema, need: LINK_SCHEMA, body: null};
    }
    const path = kind === "undo" ? "/write/undo" : `/write/${kind}`;
    const sameSave = SAME_SAVE_KINDS.has(kind) && bound.character ? {expect: {character: bound.character, company: bound.company}} : {};
    const payload = JSON.stringify(Object.assign({}, body, sameSave, {dryRun}));
    let asked = (opts && typeof opts.asked === "string" && opts.asked) || "";
    const approve = async () => {
      const got = await askApproval(bound, opts && opts.approval);
      if (got.token) asked = got.token;
      return got.token ? {token: got.token}
        : {status: 0, error: got.error, reason: got.reason, retryAfter: got.retryAfter, message: got.message, body: null};
    };
    let token = approvalToken(bound.link);
    if (!token) {
      const got = await approve();
      if (!got.token) return got;
      if (!dryRun) return {status: 0, error: "reapproved", body: null, asked: got.token};
      token = got.token;
    }
    let busyLeft = WRITE_BUSY_RETRIES;
    for (;;) {
      if (!bound.holds()) return notLinked;
      let res;
      const sentAt = Date.now();
      try {
        res = await linkFetch(path, {method: "POST", body: payload, wait: WRITE_WAIT_MS, link: bound.link, bound,
          headers: {"Content-Type": "application/json", Authorization: `Bearer ${token}`}});
      } catch (err) {
        if (err.moved) return notLinked;
        if (dryRun || err.unsent) return {status: 0, error: "unreachable", message: err.message, body: null};
        return {status: 0, error: "uncertain", message: err.message, body: null, reread: rereadGame()};
      }
      const answer = await readAnswer(res, WRITE_WAIT_MS - (Date.now() - sentAt));
      if (!wellFormed(answer, res.status, dryRun, kind === "undo" ? body.kind : kind) && res.status !== 401) {
        const message = tt("app.link.write.unread", "The game's answer could not be read.");
        if (dryRun) return {status: res.status, error: "unreachable", message, body: null};
        return {status: res.status, error: "uncertain", message, body: null, reread: rereadGame()};
      }
      const error = res.status === 200 ? null : (answer && answer.error) || `http_${res.status}`;
      if (res.status === 401) {
        dropApproval(bound.link, token);
        if (token === asked) return {status: 401, error: "not_paired", body: answer};
        const other = approvalToken(bound.link);
        if (other && other !== token) {
          if (!dryRun) return {status: 0, error: "reapproved", body: null, asked: ""};
          token = other;
          continue;
        }
        const got = await approve();
        if (!got.token) return got;
        token = got.token;
        if (!dryRun) return {status: 0, error: "reapproved", body: null, asked: got.token};
        continue;
      }
      if (res.status === 503 && error === "busy" && busyLeft > 0) {
        busyLeft--;
        await linkWait(1000);
        continue;
      }
      if (res.status === 200 && !dryRun && answer) followWrite(answer.stamp);
      return {status: res.status, error, body: answer};
    }
  }

  function readAnswer(res, ms) {
    return new Promise((resolve) => {
      const timer = setTimeout(() => resolve(null), Math.max(0, ms));
      res.json().then((v) => (v && typeof v === "object" && !Array.isArray(v) ? v : null), () => null)
        .then((v) => { clearTimeout(timer); resolve(v); });
    });
  }

  function wellFormed(answer, status, dryRun, kind) {
    if (!answer) return false;
    if (status !== 200) return typeof answer.error === "string";
    if (answer.kind !== kind) return false;
    return dryRun ? typeof answer.ok === "boolean" : answer.ok === true && typeof answer.stamp === "string";
  }

  async function whenIdle(gen) {
    while (attempt && gen === sourceGen && linkUrl) await new Promise((resolve) => setTimeout(resolve, 250));
  }

  let followBefore = null;
  async function followWrite(before) {
    const gen = sourceGen;
    const waiting = followBefore !== null;
    followBefore = before || lastLinkStamp;
    if (waiting) return;
    await whenIdle(gen);
    const stamp = followBefore;
    followBefore = null;
    if (gen !== sourceGen || !linkUrl) return;
    if (!startAttempt(gen)) { if (handlers && handlers.followFailed) handlers.followFailed(); return; }
    state("busy", () => tt("app.link.follow", "Reading the game after the change"), linkUrl);
    await awaitNewStamp(stamp, gen);
    if (gen !== sourceGen || !handlers) return;
    if (strip.tone === "bad") { if (handlers.followFailed) handlers.followFailed(); }
    else if (handlers.followDone) handlers.followDone();
  }

  async function rereadGame() {
    const gen = sourceGen;
    await whenIdle(gen);
    if (gen === sourceGen && linkUrl) await refreshFromGame();
  }

  async function checkLink(look = true) {
    const gen = sourceGen, activity = sourceActivity;
    const fallbackCurrent = () => sourceActivity === activity && !document.hidden && !attempt && !directoryPickPending && !!watchTimer;
    const wasGone = linkGone;
    let health;
    try { health = await readHealth(); }
    catch (err) {
      if (gen !== sourceGen) return;
      if (await fallbackFromLink(gen, fallbackCurrent, linkWhy(err))) return;
      if (gen !== sourceGen) return;
      if (linkGone || strip.tone !== "ok") return;
      linkGone = true;
      note("warn", () => tt("app.link.gone", "The game is not reachable; the board shows its last state."),
        () => tt("app.link.gone.back", "It reconnects on its own when the game is back."));
      return;
    }
    if (gen !== sourceGen) return;
    if (wasGone && strip.tone === "ok") note("");
    lastCheck = Date.now();
    if (health === NOT_READY) {
      linkNotReady++;
      if (linkNotReady >= 10 && await fallbackFromLink(gen, fallbackCurrent, portGone)) return;
      if (gen !== sourceGen) return;
      if (linkNotReady >= 10 && !portNoteUp() && strip.tone === "ok") {
        note("warn", portGone,
          () => tt("app.link.port.other", "Is another program on that port? Check the port in the mod's options, then click Update."));
        portNote = noted.text;
      }
      return;
    }
    if (!linkVersionKnown(health.schemaVersion)) {
      const v = health.schemaVersion;
      const words = v == null ? portGone
        : () => tt("app.link.port.version", "The mod now speaks version {v}; this page needs version {need}.", {v, need: LINK_SCHEMA});
      if (await fallbackFromLink(gen, fallbackCurrent, words)) return;
      if (gen !== sourceGen) return;
      if (noted.text !== words() && strip.tone === "ok") {
        note("warn", words, () => tt("app.link.port.details", "Click Update for the details."));
        portNote = noted.text;
      }
      return;
    }
    if (portNoteUp() && strip.tone === "ok") note("");
    if (document.hidden || attempt) return;
    if (!look && !watchTimer) return;
    if (!health.stamp || health.busy) return;
    if (health.stamp !== lastLinkStamp) await loadFromLink(() => tt("app.link.reading", "Reading the game"), gen, look);
  }

  async function buildFrom(file, dir, gen) {
    if (readerError || !boardReady()) return;
    if (gen === undefined) gen = sourceGen;
    if (!startAttempt(gen)) return;
    const run = attempt;
    if (run.building) { queued = () => buildFrom(file, dir, gen); return; }
    run.building = true;
    lastFile = file;
    lastFileGen = gen;
    heldFailure = null;
    sectionFailure = null;
    const line = (extra) => (file.linkStamp ? linkLine(linkHealth, extra) : fileLine(file, extra));
    note("");
    state("busy", () => tt("app.build.reading", "Reading {name}", {name: file.name}), () => line());
    const t = performance.now();
    let built = null;
    try {
      const bytes = await file.arrayBuffer();
      if (gen !== sourceGen) return;
      const data = await ask({
        kind: "build", name: file.name, bytes, facts: file.linkFacts || null, mtime: file.lastModified, live: !!file.linkStamp,
        locale: stored.get(LOCALE_KEY), history: stored.get(HISTORY_KEY),
      }, [bytes], gen);
      built = data;
      if (gen !== sourceGen) return;
      run.building = false;
      finishAttempt(gen);
      lastGood = file;
      lastGoodDir = dir || "";
      lastGoodSource = gen;
      company = (data.meta && data.meta.save) || company;
      boardBuild = data.meta && Number.isInteger(data.meta.build) ? data.meta.build : null;
      const was = lastLinkStamp;
      if (file.linkStamp) lastLinkStamp = file.linkStamp;
      if (!sayStoreTrouble()) note("");
      try { if (handlers) { handlers.stale(""); handlers.changed(data); } }
      catch (err) { lastLinkStamp = was; throw err; }
      enterBoard();
      const took = (performance.now() - t) / 1000;
      state("ok", () => tt("app.state.current", "Up to date"), () => line(tt("app.build.took", "built in {s:.1f} s", {s: took})));
    } catch (err) {
      if (gen !== sourceGen) return;
      run.building = false;
      finishAttempt(gen);
      const at = Date.now(), kept = lastGood, paused = !!(dirHandle && watching && !watchTimer);
      const builtOn = built && built.meta && Number.isInteger(built.meta.build) ? built.meta.build : null;
      heldFailure = {name: file.name, error: String(err.message || ""), trace: err.trace || String(err.stack || ""),
        kind: err.trace ? "" : String(err.name || ""),
        bytes: err.bytes || null, facts: err.facts || null, held: !!built || err.held === true,
        // Only a stamp the reader parsed. health.build is not the save's:
        // on an older mod it is whichever number the mod learned first. When
        // this is null and the bytes are still in hand, the report asks the
        // reader for the save's own stamp.
        build: builtOn};
      state("bad", () => tt("app.build.failed", "Could not read the save"),
        () => tt("app.build.attempted", "{name} · attempted {when}", {name: file.name, when: fmtTime(at)}));
      const rewritten = err.name === "NotReadableError";
      note("bad",
        rewritten ? () => tt("app.build.rewritten", "the game has rewritten this file since it was chosen") : errWords(err),
        () => [kept ? tt("app.build.kept", "Last good board kept · saved {when}", {when: fmtTime(kept.lastModified)}) : "",
          paused ? tt("app.build.paused", "Automatic updates are paused. Click Update to retry.") : ""].filter(Boolean).join(" · "),
        true);
      if (handlers) handlers.stale(err.message);
    }
    if (gen !== sourceGen) return;
    const next = queued;
    queued = null;
    if (next) next();
  }
  const onScreen = (file, dir) => !!lastGood && lastFile === lastGood && lastGoodSource === sourceGen
    && file.name === lastGood.name && file.lastModified === lastGood.lastModified && (dir || "") === lastGoodDir;

  function newestOf(files) {
    const saves = files.filter(isSave);
    if (!saves.length) return null;
    return saves.reduce((a, b) => (b.lastModified > a.lastModified ? b : a));
  }
  function entriesOf(files) {
    return files.filter((f) => isSave(f) || isMeta(f) || isLocale(f)).map((f) => {
      const parts = (f.webkitRelativePath || "").split("/");
      return {file: f, dir: parts.length > 2 ? parts.slice(1, -1).join("/") : "."};
    });
  }

  async function scanHandle(handle) {
    const entries = [];
    async function walk(dir, depth, rel) {
      for await (const entry of dir.values()) {
        if (entry.kind === "directory") { if (depth < 3) await walk(entry, depth + 1, rel ? `${rel}/${entry.name}` : entry.name); }
        else if (isSave(entry) || isMeta(entry)) entries.push({file: await entry.getFile(), dir: rel || "."});
      }
    }
    await walk(handle, 0, "");
    return entries;
  }

  let pick = {dir: "", name: ""};
  try { pick = Object.assign(pick, JSON.parse(stored.get(PICK_KEY) || "{}")); } catch (e) {}
  const pickKey = (dir, name) => `${dir}|${name}`;
  function setPick(dir, name) {
    pick = {dir: dir || "", name: name || ""};
    try { localStorage.setItem(PICK_KEY, JSON.stringify(pick)); } catch (e) {}
    paintStrip();
  }

  function chooseFrom(entries) {
    let saves = entries.filter((e) => isSave(e.file));
    if (!saves.length) return {file: null, dir: "", fellBack: ""};
    let fellBack = "";
    if (pick.dir) {
      const inDir = saves.filter((e) => e.dir === pick.dir);
      if (inDir.length) saves = inDir;
      else fellBack = () => tt("app.pick.gone.folder", "Could not find the chosen character's folder; showing the newest save instead.");
    }
    if (pick.name && !fellBack) {
      const named = saves.find((e) => e.file.name === pick.name);
      if (named) return {file: named.file, dir: named.dir, fellBack: ""};
      const name = pick.name.replace(/\.(hsg|bcsave)$/i, "");
      fellBack = () => tt("app.pick.gone.save", "Could not find the save named {name}; showing the newest save instead.", {name});
    }
    const best = saves.reduce((a, b) => (b.file.lastModified > a.file.lastModified ? b : a));
    return {file: best.file, dir: best.dir, fellBack};
  }

  const saveSel = document.createElement("select");
  saveSel.id = "saveSel";
  saveSel.hidden = true;
  const savePicker = document.createElement("div");
  savePicker.className = "save-picker";
  savePicker.hidden = true;
  savePicker.innerHTML = `<button type="button" class="save-trigger" aria-haspopup="listbox" aria-expanded="false" aria-controls="saveOptions">
    ${ICON_FOLDER}<span class="save-current"></span><svg class="save-chevron" viewBox="0 0 16 16" aria-hidden="true"><path d="m4 6 4 4 4-4"/></svg>
    </button><div id="saveOptions" class="save-options" role="listbox" hidden></div>`;
  savePicker.prepend(saveSel);
  const saveTrigger = savePicker.querySelector("button");
  const saveOptions = savePicker.querySelector(".save-options");
  function labelSavePicker() {
    saveTrigger.setAttribute("aria-label", tt("app.pick.label", "Which save to read"));
    saveTrigger.querySelector(".save-current").textContent = tt("app.pick.any", "Newest save anywhere");
    saveOptions.setAttribute("aria-label", tt("app.pick.list", "Saves"));
  }
  labelSavePicker();
  saveTrigger.querySelector("svg").setAttribute("aria-hidden", "true");
  const optionRows = () => [...saveOptions.querySelectorAll('[role="option"]')];
  function closeSavePicker(focus = false) {
    saveOptions.hidden = true;
    saveTrigger.setAttribute("aria-expanded", "false");
    if (focus) saveTrigger.focus();
  }
  function focusSaveOption(row) {
    if (!row) return;
    row.focus({preventScroll: true});
    row.scrollIntoView({block: "nearest"});
  }
  function openSavePicker() {
    saveOptions.hidden = false;
    saveTrigger.setAttribute("aria-expanded", "true");
    focusSaveOption(saveOptions.querySelector('[aria-selected="true"]') || optionRows()[0]);
  }
  function paintSavePicker() {
    const focusedValue = saveOptions.contains(document.activeElement) ? document.activeElement.dataset.value : null;
    const selected = saveSel.selectedOptions[0];
    const label = selected?.dataset.current || selected?.textContent || tt("app.pick.any", "Newest save anywhere");
    saveTrigger.querySelector(".save-current").textContent = label;
    saveTrigger.setAttribute("aria-label", tt("app.pick.label.current", "Which save to read: {save}", {save: label}));
    saveTrigger.title = label;
    saveOptions.replaceChildren();
    function addOption(option, host) {
      const row = document.createElement("div");
      row.className = "save-option";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(option.selected));
      row.tabIndex = -1;
      row.dataset.value = option.value;
      const title = document.createElement("span");
      title.className = "save-option-title";
      title.textContent = option.dataset.title;
      const detail = document.createElement("span");
      detail.className = "save-option-meta";
      detail.textContent = option.dataset.detail;
      row.append(title, detail);
      host.appendChild(row);
    }
    [...saveSel.children].forEach((child, index) => {
      if (child.tagName === "OPTION") { addOption(child, saveOptions); return; }
      const group = document.createElement("div");
      group.className = "save-group";
      group.setAttribute("role", "group");
      const heading = document.createElement("div");
      heading.className = "save-group-label";
      heading.id = `saveGroup${index}`;
      heading.textContent = child.label;
      group.setAttribute("aria-labelledby", heading.id);
      group.appendChild(heading);
      [...child.children].forEach(option => addOption(option, group));
      saveOptions.appendChild(group);
    });
    if (focusedValue !== null) focusSaveOption(optionRows().find(row => row.dataset.value === focusedValue) || saveOptions.querySelector('[aria-selected="true"]'));
  }
  function chooseSaveOption(row) {
    if (!row) return;
    saveSel.value = row.dataset.value;
    closeSavePicker(true);
    saveSel.dispatchEvent(new Event("change"));
  }
  saveTrigger.addEventListener("click", () => saveOptions.hidden ? openSavePicker() : closeSavePicker(true));
  saveTrigger.addEventListener("keydown", e => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); openSavePicker(); }
  });
  saveOptions.addEventListener("click", e => chooseSaveOption(e.target.closest('[role="option"]')));
  let saveSearch = "", saveSearchAt = 0;
  saveOptions.addEventListener("keydown", e => {
    const rows = optionRows(), index = rows.indexOf(document.activeElement);
    let next;
    if (e.key === "ArrowDown") next = rows[Math.min(index + 1, rows.length - 1)];
    else if (e.key === "ArrowUp") next = rows[Math.max(index - 1, 0)];
    else if (e.key === "Home") next = rows[0];
    else if (e.key === "End") next = rows[rows.length - 1];
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); chooseSaveOption(rows[index]); return; }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeSavePicker(true); return; }
    else if (e.key === "Tab") {
      closeSavePicker(true); return;
    } else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const now = Date.now();
      saveSearch = (now - saveSearchAt < 700 ? saveSearch : "") + e.key.toLowerCase();
      saveSearchAt = now;
      next = rows.find(row => row.querySelector(".save-option-title").textContent.toLowerCase().startsWith(saveSearch));
    }
    if (next) { e.preventDefault(); focusSaveOption(next); }
  });
  document.addEventListener("click", e => { if (!savePicker.contains(e.target)) closeSavePicker(); });
  savePicker.addEventListener("focusout", e => {
    if (e.relatedTarget) {
      if (!savePicker.contains(e.relatedTarget)) closeSavePicker();
      return;
    }
    queueMicrotask(() => { if (!savePicker.contains(document.activeElement)) closeSavePicker(); });
  });
  const metaCache = new Map();
  async function readMeta(e) {
    const key = `${e.dir}/${e.file.name}@${e.file.lastModified}`;
    if (metaCache.has(key)) return metaCache.get(key);
    if (metaCache.size > 500) metaCache.clear();
    let info = null;
    try {
      const m = JSON.parse(await e.file.text());
      const who = m.characterData || m.playerCustomizationData || {};
      info = {character: (who.name || "").trim(), day: m.day, autosave: !!m.isRecoverSave};
    } catch (err) {}
    metaCache.set(key, info);
    return info;
  }
  const saveLabel = (name, info) => {
    const base = name.replace(/\.(hsg|bcsave)$/i, "");
    const auto = info ? info.autosave : /^recover/i.test(base);
    const what = auto ? tt("app.pick.autosave", "Autosave {n}", {n: base.replace(/^recover\s*#?/i, "")}) : base;
    return info && info.day != null ? tt("app.pick.day", "{save} · day {day}", {save: what, day: info.day}) : what;
  };
  const characterOf = (g) => g.character || tt("app.pick.thisfolder", "this folder");
  async function catalogueOf(entries) {
    const groups = new Map();
    for (const e of entries) {
      if (!groups.has(e.dir)) groups.set(e.dir, {dir: e.dir, character: "", saves: [], newest: 0});
      const g = groups.get(e.dir);
      if (isSave(e.file)) { g.saves.push(e); g.newest = Math.max(g.newest, e.file.lastModified); }
    }
    for (const g of groups.values()) {
      if (!g.saves.length) { groups.delete(g.dir); continue; }
      g.saves.sort((a, b) => b.file.lastModified - a.file.lastModified);
      for (const s of g.saves) {
        const meta = entries.find((e) => e.dir === g.dir && e.file.name === s.file.name + ".meta");
        s.info = meta ? await readMeta(meta) : null;
        if (!g.character && s.info && s.info.character) g.character = s.info.character;
      }
      if (!g.character) {
        const m = g.saves.map((s) => /^New (.+?) Save Game/i.exec(s.file.name)).find(Boolean);
        g.character = m ? m[1].trim() : g.dir;
      }
    }
    return [...groups.values()].sort((a, b) => b.newest - a.newest);
  }
  async function refreshSaveMenu(entries, gen) {
    const groups = await catalogueOf(entries);
    if (gen !== undefined && gen !== sourceGen) return "";
    lastEntries = entries;
    let moved = "";
    const home = groups.find((g) => g.dir === pick.dir);
    const pool = home ? home.saves : groups.flatMap((g) => g.saves);
    if (pick.dir && !home) {
      moved = () => tt("app.pick.moved.folder", "Could not find the chosen character's folder; following the newest save anywhere instead.");
      setPick("", "");
    } else if (pick.name && !pool.some((s) => s.file.name === pick.name)) {
      const name = pick.name.replace(/\.(hsg|bcsave)$/i, "");
      if (home) {
        moved = () => tt("app.pick.moved.character", "Could not find the save named {name}; following {character}'s newest save instead.", {name, character: characterOf(home)});
        setPick(pick.dir, "");
      } else {
        moved = () => tt("app.pick.moved.any", "Could not find the save named {name}; following the newest save anywhere instead.", {name});
        setPick("", "");
      }
    }
    const total = groups.reduce((n, g) => n + g.saves.length, 0);
    savePicker.hidden = total < 2;
    saveGroups = savePicker.hidden ? null : groups;
    if (savePicker.hidden) { closeSavePicker(); return moved; }
    fillSaveMenu(groups);
    return moved;
  }
  let saveGroups = null;
  function fillSaveMenu(groups) {
    const home = groups.find((g) => g.dir === pick.dir);
    saveSel.textContent = "";
    const opt = (parent, value, title, detail, current = title) => {
      const o = document.createElement("option");
      o.value = value; o.textContent = `${title} · ${detail}`;
      Object.assign(o.dataset, {title, detail, current});
      parent.appendChild(o);
    };
    opt(saveSel, pickKey("", ""), tt("app.pick.any", "Newest save anywhere"), tt("app.pick.any.detail", "Follow the latest across all characters"));
    for (const g of groups) {
      const og = document.createElement("optgroup");
      og.label = characterOf(g);
      if (g.saves.length > 1) opt(og, pickKey(g.dir, ""), tt("app.pick.character", "Newest for this character"),
        tt("app.pick.character.detail", "Follow new saves in this folder"), tt("app.pick.character.current", "{character} · newest", {character: characterOf(g)}));
      for (const s of g.saves) {
        const title = saveLabel(s.file.name, s.info && {...s.info, day: null});
        const detail = [s.info?.day != null ? tt("app.pick.day.head", "Day {day}", {day: s.info.day}) : "", fmtTime(s.file.lastModified)].filter(Boolean).join(" · ");
        opt(og, pickKey(g.dir, s.file.name), title, detail, `${characterOf(g)} · ${title}`);
      }
      saveSel.appendChild(og);
    }
    saveSel.value = pickKey(pick.dir, pick.name);
    if (saveSel.selectedIndex < 0 && home && !pick.name) saveSel.value = pickKey(home.dir, home.saves[0].file.name);
    if (saveSel.selectedIndex < 0) { setPick("", ""); saveSel.value = pickKey("", ""); }
    paintSavePicker();
  }
  let queued = null;
  async function applyPick() {
    if (attempt && attempt.building) { queued = applyPick; return; }
    if (dirHandle) await loadFromHandle(dirHandle, () => tt("app.open.chosen", "Opening the chosen save"));
    else if (lastEntries) await loadFromEntries(lastEntries);
  }
  saveSel.addEventListener("change", () => {
    const [dir, name] = saveSel.value.split("|");
    supersede();
    setPick(dir, name);
    paintSavePicker();
    applyPick();
  });

  async function loadFromEntries(entries, label, moved, gen = sourceGen) {
    if (gen !== sourceGen || readerError) return false;
    const {file, dir, fellBack} = chooseFrom(entries);
    if (!file) {
      finishAttempt(gen);
      state("bad", () => tt("app.nosave", "No save found"), label || "");
      note("bad", () => tt("app.nosave.why", "no .hsg save in that folder"), () => tt("app.nosave.fix", "Choose the folder named Big Ambitions inside SaveGames"), true);
      return false;
    }
    if (onScreen(file, dir)) {
      finishAttempt(gen);
      state("ok", () => tt("app.nonewer", "No newer save found"), () => fileLine(file));
    } else {
      await buildFrom(file, dir, gen);
    }
    if (gen !== sourceGen) return false;
    if (strip.tone !== "bad") {
      if (fellBack) note("warn", fellBack);
      else if (moved) note("warn", moved);
      else if (!sayStoreTrouble()) note("");
    }
    return strip.tone !== "bad";
  }

  async function loadFromHandle(handle, why) {
    const gen = sourceGen;
    if (!startAttempt(gen)) return;
    note("");
    state("busy", why || (() => tt("app.open.looking", "Looking for the save to read")), handle.name);
    let entries;
    try { entries = await scanHandle(handle); }
    catch (err) {
      if (gen !== sourceGen) return;
      finishAttempt(gen);
      state("bad", () => tt("app.folder.unread", "Could not read the folder"), handle.name);
      note("bad", errWords(err), "", true);
      return;
    }
    if (gen !== sourceGen) return;
    const moved = await refreshSaveMenu(entries, gen);
    if (gen !== sourceGen) return;
    if (!(await loadFromEntries(entries, handle.name, moved, gen))) return;
    if (gen !== sourceGen) return;
    lastCheck = Date.now();
    armWatch();
  }

  async function takeHandle(handle, why, gen) {
    if (becomeSource("folder", {handle, gen}) === null) return;
    await loadFromHandle(handle, why);
  }

  function explainMacPicker() {
    const words = () => tt("app.folder.mac", "On a Mac, this browser cannot open the game's save folder. Choose one .hsg file, drop it on the page, or link to the game.");
    if (strip.tone === "bad") note("bad", noted.words ? noted.words[0] : "", words, noted.recover);
    else note("info", words, "", noted.recover);
  }

  async function pickFolder() {
    if (canHandle) {
      const gen = sourceGen;
      let handle;
      directoryPickPending++;
      sourceActivity++;
      try {
        handle = await window.showDirectoryPicker({id: "ba-saves", mode: "read"});
      } catch (e) {
        if (macPicker && gen === sourceGen) explainMacPicker();
        return;
      }
      finally { directoryPickPending--; }
      if (gen !== sourceGen) return;
      await takeHandle(handle, () => tt("app.open.walking", "Looking through the folder"));
    } else {
      $("folderPick").click();
    }
  }

  function pickedOnce(kind, name) {
    snapshot = kind;
    try {
      if (kind) sessionStorage.setItem(REOPEN_KEY, JSON.stringify({kind, name: name || ""}));
      else sessionStorage.removeItem(REOPEN_KEY);
    } catch (e) {}
  }
  function offerReopen() {
    let was = null;
    try { was = JSON.parse(sessionStorage.getItem(REOPEN_KEY) || "null"); } catch (e) {}
    if (!was || (was.kind !== "file" && was.kind !== "folder")) return;
    reopen = {kind: was.kind, name: String(was.name || "")};
    const deep = location.hash.length > 1 && !/^#(wiki(\/|$)|link=)/.test(location.hash);
    state("remembered", () => fileAgain() ? tt("app.reopen.file", "Choose the save file again")
      : tt("app.reopen.folder", "Choose the save folder again"), reopen.name);
    note("info", () => tt("app.reopen.why", "A browser does not reopen a chosen file after a reload."),
      () => deep ? tt("app.reopen.where", "The board then opens where you left it.") : "");
  }

  async function update() {
    if (attempt || readerError) return;
    if (linkUrl) {
      await refreshFromGame();
      return;
    }
    if (dirHandle) {
      const handle = dirHandle, gen = sourceGen;
      try {
        const asked = await handle.requestPermission({mode: "read"});
        if (gen !== sourceGen || handle !== dirHandle) return;
        if (asked !== "granted") { state("bad", () => tt("app.folder.denied", "Folder access was not granted"), handle.name); note("bad", "", "", true); return; }
      } catch (err) {
        if (gen !== sourceGen) return;
        state("bad", () => tt("app.folder.noaccess", "Could not access the folder"), handle.name);
        note("bad", errWords(err), () => tt("app.folder.noaccess.fix", "Choose the folder again to restore access."), true);
        return;
      }
      if (!onBoard()) startAttempt(gen, true);
      await loadFromHandle(handle, () => tt("app.open.newer", "Checking for a newer save"));
    } else if (fileAgain()) {
      note("info", () => tt("app.update.file.note", "One save file is read as it was when you chose it. To read a newer save, choose the file again."));
      $("savePick").click();
    } else if (choosesFile()) {
      $("savePick").click();
    } else if (canHandle) {
      await pickFolder();
    } else {
      $("folderPick").click();
    }
  }

  async function checkFolder() {
    if (document.hidden || watchChecking || attempt || readerError) return;
    if (linkUrl) {
      watchChecking = true;
      try { await checkLink(); } finally { watchChecking = false; }
      syncWatchBtn();
      return;
    }
    if (!dirHandle) return;
    watchChecking = true;
    const gen = sourceGen, handle = dirHandle;
    try {
      const permission = await handle.queryPermission({mode: "read"});
      if (gen !== sourceGen) return;
      if (permission !== "granted") { stopWatch(); return; }
      const entries = await scanHandle(handle);
      if (gen !== sourceGen || document.hidden) return;
      const moved = await refreshSaveMenu(entries, gen);
      if (gen !== sourceGen || document.hidden) return;
      const {file, dir, fellBack} = chooseFrom(entries);
      lastCheck = Date.now();
      if (file && !onScreen(file, dir)) await buildFrom(file, dir, gen);
      if (gen !== sourceGen) return;
      const msg = fellBack || moved;
      if (msg && strip.tone !== "bad") note("warn", msg);
    } catch (e) {
      // A folder that vanished or a file mid-write; the next check, or Update, says so.
    } finally {
      watchChecking = false;
    }
    syncWatchBtn();
  }
  function armWatch() {
    if (watching && (dirHandle || linkUrl) && !watchTimer) watchTimer = setInterval(checkFolder, WATCH_MS);
    syncWatchBtn();
  }
  function stopWatch() {
    clearInterval(watchTimer);
    watchTimer = null;
    syncWatchBtn();
  }
  function syncWatchBtn() {
    paintStrip();
    const exportButton = $("snapshotExport");
    if (exportButton) exportButton.hidden = !(lastGood && lastGood === lastFile && /\.bcsave$/i.test(lastGood.name));
    const b = $("watchBtn");
    if (!b) return;
    b.hidden = !((canHandle && dirHandle) || linkUrl);
    const on = !!watchTimer;
    b.dataset.on = String(on);
    const at = lastCheck ? new Date(lastCheck).toLocaleTimeString(undefined, {hour: "2-digit", minute: "2-digit"}) : "";
    b.textContent = linkUrl
      ? (on ? (at ? tt("app.watch.game.at", "Watching the game · checked {at}", {at}) : tt("app.watch.game.on", "Watching the game"))
        : tt("app.watch.game", "Watch the game"))
      : (on ? (at ? tt("app.watch.folder.at", "Watching the folder · checked {at}", {at}) : tt("app.watch.folder.on", "Watching the folder"))
        : tt("app.watch.folder", "Watch the folder"));
    b.title = linkUrl
      ? (on
        ? tt("app.watch.game.on.title", "Asking the game every {s} seconds whether it has a newer state; the board rebuilds when it has. Click to pause.", {s: 30})
        : tt("app.watch.game.title", "Ask the game every {s} seconds for a newer state and rebuild when it has one.", {s: 30}))
      : (on
        ? tt("app.watch.folder.on.title", "Checking the folder every {s} seconds; the board rebuilds when the game writes a newer save. Click to pause.", {s: 30})
        : tt("app.watch.folder.title", "Check the folder every {s} seconds and rebuild on every autosave.", {s: 30}));
  }
  async function toggleWatch() {
    sourceActivity++;
    if (watchTimer) {
      watching = false;
      try { localStorage.setItem("ledger_watch", "off"); } catch (e) {}
      stopWatch();
      return;
    }
    watching = true;
    try { localStorage.setItem("ledger_watch", "on"); } catch (e) {}
    await update();
  }

  function localeState() {
    const has = !!stored.get(LOCALE_KEY);
    const chip = $("localeChip");
    chip.dataset.state = "ok";
    chip.querySelector("span").textContent = has ? tt("land.gametext.chip.own", "Game text: your en.json") : tt("land.gametext.chip", "Game text built in");
    chip.title = has
      ? tt("land.gametext.chip.own.title", "Your own en.json is remembered in this browser and wins over the built-in text. Click to replace it.")
      : tt("land.gametext.chip.title", "Names, recipes and station capacities come with the page. If your game is newer, click to choose its en.json.");
    $("asideEyebrow").textContent = has ? tt("land.gametext.head.own", "Game text · remembered on this device") : tt("land.gametext.head", "Game text");
    $("asideText").innerHTML = richHtml(has
      ? tt("land.gametext.own", "Your own <code>en.json</code> is in use, ahead of the text built into the page.")
      : tt("land.gametext.builtin", "Names, recipes and station capacities come with the page."));
    $("asideQuiet").textContent = has
      ? tt("land.gametext.own.hint", "Click the chip to replace it.")
      : tt("land.gametext.hint", "If your game is newer, click the chip and choose its en.json; it is remembered in this browser and wins over the built-in text.");
    const reset = $("localeReset");
    if (reset) reset.hidden = !has;
    const hint = $("menuChipHint");
    if (hint) hint.textContent = has ? tt("app.menu.gametext.own", "your en.json is remembered · click to replace")
      : tt("app.menu.gametext", "built in · choose en.json only if your game is newer");
  }

  function gameTextLanguage(parsed, fileName) {
    const word = parsed && parsed[LANGUAGE_KEY];
    if (typeof word !== "string" || word.trim().toLowerCase() === ENGLISH_WORD.toLowerCase()) return null;
    const code = String(fileName || "").replace(/\.json$/i, "");
    try {
      const name = new Intl.DisplayNames(["en"], {type: "language"}).of(code);
      return name && !/^english\b/i.test(name) && name.toLowerCase() !== code.toLowerCase() ? name : "";
    } catch (e) { return ""; }
  }

  function dropForeignLocale() {
    const text = stored.get(LOCALE_KEY);
    if (!text) return;
    let parsed;
    try { parsed = JSON.parse(text); } catch (e) { return; }
    if (gameTextLanguage(parsed, "") === null) return;
    try { localStorage.removeItem(LOCALE_KEY); } catch (e) {}
  }

  async function takeLocale(file, rebuild = true) {
    const gen = sourceGen;
    let text;
    try {
      text = await file.text();
      if (gen !== sourceGen) return;
      const parsed = JSON.parse(text);
      if (!parsed || typeof parsed !== "object" || !("ba:neighborhood_global" in parsed)) {
        note("warn", () => tt("app.locale.wrong", "That file is not the game's en.json."), () => tt("app.locale.wrong.why", "No ba: keys inside."));
        return;
      }
      const language = gameTextLanguage(parsed, file.name);
      if (language !== null) {
        note("warn", () => language ? tt("app.locale.language", "That is the game's {language} text.", {language})
          : tt("app.locale.notenglish", "That is not the game's English text."),
          () => tt("app.locale.english", "Choose en.json — the board reads the English file."));
        return;
      }
    } catch (e) {
      if (gen !== sourceGen) return;
      note("warn", () => tt("app.locale.notjson", "That file is not JSON."));
      return;
    }
    if (stored.set(LOCALE_KEY, text)) note("");
    localeState();
    if (rebuild && lastFile && lastFileGen === gen) buildFrom(lastFile);
  }

  function resetLocale() {
    try { localStorage.removeItem(LOCALE_KEY); } catch (e) {}
    note("");
    localeState();
    if (lastFile && lastFileGen === sourceGen) buildFrom(lastFile);
  }

  let reportLoad = null;
  function loadReport() {
    if (window.BigCopilotReport) return Promise.resolve(window.BigCopilotReport);
    if (!reportLoad) {
      reportLoad = new Promise((resolve, reject) => {
        const stamp = encodeURIComponent(window.LEDGER_BUILD || "dev");
        const css = document.createElement("link");
        css.rel = "stylesheet";
        css.href = `report.css?v=${stamp}`;
        document.head.append(css);
        const script = document.createElement("script");
        script.src = `report.js?v=${stamp}`;
        script.onload = () => (window.BigCopilotReport ? resolve(window.BigCopilotReport) : reject(new Error("report form missing")));
        script.onerror = () => { reportLoad = null; script.remove(); reject(new Error("report form unavailable")); };
        document.head.append(script);
      });
    }
    return reportLoad;
  }
  const reportSource = () => (linkUrl ? "link" : dirHandle || snapshot === "folder" ? "folder" : lastFile ? "file" : "none");
  async function readerHeld(build) {
    if (!worker || readerError || !runtimeReady || !lastFile) return null;
    try {
      const held = await ask({kind: "held", build});
      if (held?.bytes && held.facts && !build) held.bytes = portableSaveBytes(held.bytes, held.facts);
      return held;
    } catch (e) { return null; }
  }
  function portableSaveBytes(bytes, factsText) {
    const raw = new Uint8Array(bytes), chunks = [];
    for (let i = 0; i < raw.length; i += 24576)
      chunks.push(btoa(String.fromCharCode(...raw.subarray(i, i + 24576))));
    return new TextEncoder().encode(JSON.stringify({format: "big-copilot-save", version: 1,
      save: chunks.join(""), facts: JSON.parse(factsText)})).buffer;
  }
  async function exportSnapshot(file, readHeld, current) {
    if (!file || !current(file) || !/\.bcsave$/i.test(file.name)) return;
    const held = await readHeld(false);
    if (!held?.bytes || !current(file) || held.name !== file.name) return;
    const url = URL.createObjectURL(new Blob([held.bytes], {type: "application/octet-stream"}));
    const a = document.createElement("a");
    a.href = url; a.download = file.name; a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
  function reportContext() {
    const failed = heldFailure;
    const section = !failed && !readerError && sectionFailure && sectionFailure.gen === builtGen ? sectionFailure : null;
    const error = failed ? failed.error : section ? section.error : readerError ? String(readerError.message || "") : "";
    const boardSave = !failed && onBoard() && lastGood && lastFile === lastGood;
    return {
      siteBuild: window.LEDGER_BUILD || "dev",
      source: reportSource(),
      saveName: failed ? failed.name : boardSave ? lastGood.name : "",
      error,
      trace: failed ? failed.trace : section ? section.trace : readerError
        ? String((/^Traceback /.test(readerError.message || "") ? readerError.message : readerError.stack) || "") : "",
      errorName: failed ? failed.kind : readerError && !/^Traceback /.test(readerError.message || "") ? String(readerError.name || "") : "",
      bytes: async () => {
        if (failed && failed.file) return portableSaveBytes(await failed.file.arrayBuffer(), failed.facts);
        if (failed && failed.bytes) return failed.facts ? portableSaveBytes(failed.bytes, failed.facts) : failed.bytes;
        const name = failed ? (failed.held ? failed.name : "") : boardSave ? lastGood.name : "";
        if (!name) return null;
        const h = await readerHeld(false);
        return h && h.name === name ? h.bytes : null;
      },
      gameBuild: async () => {
        if (!failed) return boardSave ? boardBuild : null;
        if (failed.build !== null) return failed.build;
        if (!failed.bytes && !failed.held) return null;
        const h = await readerHeld(true);
        return h && h.name === failed.name ? h.build : null;
      },
      runningBuild: () => (linkUrl ? linkRunning : null),
    };
  }
  async function openReport(from) {
    try {
      (await loadReport()).open(reportContext(), from);
    } catch (e) {
      const feedback = document.querySelector("a[data-sf-feedback]");
      if (feedback) window.open(feedback.href, "_blank", "noopener");
    }
  }

  window.LEDGER_SOURCE = {
    identity: () => sourceGen,
    get label() { return tt("app.source.label", "In browser"); },
    data: async () => {
      const file = lastFile, gen = sourceGen;
      if (!file) throw new Error(tt("app.reader.nosave", "no save yet"));
      const bytes = await file.arrayBuffer();
      return ask({kind: "build", name: file.name, bytes, facts: file.linkFacts || null, mtime: file.lastModified, live: !!file.linkStamp,
                  locale: stored.get(LOCALE_KEY), history: stored.get(HISTORY_KEY)}, [bytes], gen);
    },
    name: (rid, slug) => ask({kind: "name", rid, slug: slug || null}),
    section: (name, gen, have) => ask({kind: "section", name, gen, have: Array.isArray(have) ? have.slice() : null}),
    watch: (h) => { handlers = h; },
    link: () => (linkUrl && linkHealth ? {writes: linkWrites(), features: linkFeatures(), character: linkHealth.character || "",
      company: linkHealth.company || "", day: linkTime().day, hour: linkTime().hour, minute: linkTime().minute,
      mod: typeof linkHealth.modVersion === "string" ? linkHealth.modVersion : "",
      approved: !!approvalToken(linkUrl), stamp: lastLinkStamp, source: sourceGen,
      runningBuild: linkRunning} : null),
    write: (kind, body, opts) => gameWrite(kind, body, opts),
    refresh: () => update(),
  };

  window.BigCopilotDialog = {
    modal(dialog, {held = () => false, onClose = null} = {}) {
      let opener = null;
      dialog.addEventListener("click", (event) => {
        const r = dialog.getBoundingClientRect();
        if (!held() && event.target === dialog && (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom)) dialog.close();
      });
      dialog.addEventListener("close", () => {
        if (opener && document.contains(opener)) opener.focus();
        opener = null;
        if (onClose) onClose();
      });
      return {show(from) { opener = from || null; dialog.showModal(); }};
    },
    status(className) {
      const p = document.createElement("p");
      p.className = className;
      p.setAttribute("role", "status");
      p.setAttribute("aria-live", "polite");
      return p;
    },
    relabel(fn) { if (typeof ttOnChange === "function") ttOnChange(() => queueMicrotask(fn)); },
    json(res) { return res.json().catch(() => null); },
  };

  window.BigCopilotShell = Object.freeze({
    say, failure, errWords, savePlatform, wireSaveLocation, gameTextLanguage, dropForeignLocale,
    loopbackOrigin, newestOf, entriesOf, chooseFrom, browserLabel, readAnswer, wellFormed, exportSnapshot, portableSaveBytes,
    scope: Object.freeze({
      get LINK_SCHEMA() { return LINK_SCHEMA; },
      get NOT_READY() { return NOT_READY; },
      get approvalMemo() { return approvalMemo; },
      get armWatch() { return armWatch; }, set armWatch(v) { armWatch = v; },
      get attempt() { return attempt; }, set attempt(v) { attempt = v; },
      get becomeSource() { return becomeSource; }, set becomeSource(v) { becomeSource = v; },
      get bindSource() { return bindSource; }, set bindSource(v) { bindSource = v; },
      get buildFrom() { return buildFrom; }, set buildFrom(v) { buildFrom = v; },
      get checkFolder() { return checkFolder; }, set checkFolder(v) { checkFolder = v; },
      get checkLink() { return checkLink; }, set checkLink(v) { checkLink = v; },
      get chooseFrom() { return chooseFrom; }, set chooseFrom(v) { chooseFrom = v; },
      get closeSavePicker() { return closeSavePicker; }, set closeSavePicker(v) { closeSavePicker = v; },
      get company() { return company; }, set company(v) { company = v; },
      get dirHandle() { return dirHandle; }, set dirHandle(v) { dirHandle = v; },
      get directoryPickPending() { return directoryPickPending; }, set directoryPickPending(v) { directoryPickPending = v; },
      get dropLink() { return dropLink; }, set dropLink(v) { dropLink = v; },
      get failure() { return failure; },
      get finishAttempt() { return finishAttempt; }, set finishAttempt(v) { finishAttempt = v; },
      get followWrite() { return followWrite; }, set followWrite(v) { followWrite = v; },
      get gameWrite() { return gameWrite; }, set gameWrite(v) { gameWrite = v; },
      get handlers() { return handlers; }, set handlers(v) { handlers = v; },
      get handles() { return handles; },
      get idleState() { return idleState; }, set idleState(v) { idleState = v; },
      get keepApproval() { return keepApproval; }, set keepApproval(v) { keepApproval = v; },
      get lastFile() { return lastFile; }, set lastFile(v) { lastFile = v; },
      get lastFileGen() { return lastFileGen; }, set lastFileGen(v) { lastFileGen = v; },
      get lastGood() { return lastGood; }, set lastGood(v) { lastGood = v; },
      get lastLinkStamp() { return lastLinkStamp; }, set lastLinkStamp(v) { lastLinkStamp = v; },
      get linkBase() { return linkBase; }, set linkBase(v) { linkBase = v; },
      get linkDown() { return linkDown; }, set linkDown(v) { linkDown = v; },
      get linkFeatures() { return linkFeatures; },
      get linkFetch() { return linkFetch; }, set linkFetch(v) { linkFetch = v; },
      get linkFolderHandle() { return linkFolderHandle; }, set linkFolderHandle(v) { linkFolderHandle = v; },
      get linkGone() { return linkGone; }, set linkGone(v) { linkGone = v; },
      get linkHealth() { return linkHealth; }, set linkHealth(v) { linkHealth = v; },
      get linkMoved() { return linkMoved; }, set linkMoved(v) { linkMoved = v; },
      get linkNotReady() { return linkNotReady; }, set linkNotReady(v) { linkNotReady = v; },
      get linkRunning() { return linkRunning; }, set linkRunning(v) { linkRunning = v; },
      get linkSchema() { return linkSchema; }, set linkSchema(v) { linkSchema = v; },
      get linkSpace() { return linkSpace; }, set linkSpace(v) { linkSpace = v; },
      get linkTime() { return linkTime; },
      get linkToGame() { return linkToGame; }, set linkToGame(v) { linkToGame = v; },
      get linkUrl() { return linkUrl; }, set linkUrl(v) { linkUrl = v; },
      get linkWait() { return linkWait; }, set linkWait(v) { linkWait = v; },
      get linkWrites() { return linkWrites; },
      get loadFromHandle() { return loadFromHandle; }, set loadFromHandle(v) { loadFromHandle = v; },
      get loadFromLink() { return loadFromLink; }, set loadFromLink(v) { loadFromLink = v; },
      get localeState() { return localeState; }, set localeState(v) { localeState = v; },
      get lookRun() { return lookRun; }, set lookRun(v) { lookRun = v; },
      get loopbackPermission() { return loopbackPermission; }, set loopbackPermission(v) { loopbackPermission = v; },
      get note() { return note; }, set note(v) { note = v; },
      get noted() { return noted; },
      get offerReopen() { return offerReopen; }, set offerReopen(v) { offerReopen = v; },
      get paintStrip() { return paintStrip; }, set paintStrip(v) { paintStrip = v; },
      get pick() { return pick; }, set pick(v) { pick = v; },
      get pickFolder() { return pickFolder; }, set pickFolder(v) { pickFolder = v; },
      get pickedOnce() { return pickedOnce; }, set pickedOnce(v) { pickedOnce = v; },
      get place() { return place; }, set place(v) { place = v; },
      get readHealth() { return readHealth; }, set readHealth(v) { readHealth = v; },
      get refreshFromGame() { return refreshFromGame; }, set refreshFromGame(v) { refreshFromGame = v; },
      get refreshSaveMenu() { return refreshSaveMenu; }, set refreshSaveMenu(v) { refreshSaveMenu = v; },
      get reportContext() { return reportContext; }, set reportContext(v) { reportContext = v; },
      get resetLocale() { return resetLocale; }, set resetLocale(v) { resetLocale = v; },
      get resumeSource() { return resumeSource; }, set resumeSource(v) { resumeSource = v; },
      get runtimeReady() { return runtimeReady; }, set runtimeReady(v) { runtimeReady = v; },
      get savePicker() { return savePicker; },
      get sayStoreTrouble() { return sayStoreTrouble; }, set sayStoreTrouble(v) { sayStoreTrouble = v; },
      get scanHandle() { return scanHandle; }, set scanHandle(v) { scanHandle = v; },
      get snapshot() { return snapshot; }, set snapshot(v) { snapshot = v; },
      get sourceGen() { return sourceGen; }, set sourceGen(v) { sourceGen = v; },
      get startAttempt() { return startAttempt; }, set startAttempt(v) { startAttempt = v; },
      get state() { return state; }, set state(v) { state = v; },
      get stopWatch() { return stopWatch; }, set stopWatch(v) { stopWatch = v; },
      get stored() { return stored; },
      get strip() { return strip; },
      get supersede() { return supersede; }, set supersede(v) { supersede = v; },
      get syncWatchBtn() { return syncWatchBtn; }, set syncWatchBtn(v) { syncWatchBtn = v; },
      get takeLocale() { return takeLocale; }, set takeLocale(v) { takeLocale = v; },
      get toggleWatch() { return toggleWatch; }, set toggleWatch(v) { toggleWatch = v; },
      get update() { return update; }, set update(v) { update = v; },
      get watchChecking() { return watchChecking; }, set watchChecking(v) { watchChecking = v; },
      get watchTimer() { return watchTimer; }, set watchTimer(v) { watchTimer = v; },
      get wireLanding() { return wireLanding; }, set wireLanding(v) { wireLanding = v; },
    }),
  });

  let landingLive = true;
  const landingEvents = new AbortController();
  function stopLanding() { landingLive = false; landingEvents.abort(); }

  function wireSphere() {
    const landing = $("landing"), orb = $("lgOrb"), dot = $("lgDot"), drop = $("drop");
    if (!landing || !orb || !dot || !drop) return;
    if (!drop.getBoundingClientRect().width) { setTimeout(wireSphere, 200); return; }
    const size = 360;
    const core = orb.querySelector("i"), seam = orb.querySelector("u");
    let p0, rest, top;
    const measure = () => {
      p0 = landing.getBoundingClientRect();
      const d = drop.getBoundingClientRect();
      rest = d.right - p0.left + 48;
      top = d.top - p0.top + d.height / 2 - size / 2;
      orb.style.width = orb.style.height = size + "px";
      orb.style.left = rest + "px"; orb.style.top = top + "px";
    };
    measure();
    const d0 = dot.getBoundingClientRect();
    const sx = d0.left - p0.left + d0.width / 2 - (rest + size / 2);
    const sy = d0.top - p0.top + d0.height / 2 - (top + size / 2);
    const s0 = d0.width / size;
    const b = {px: sx, py: sy, sc: s0, tx: 0, ty: 0, busy: true};
    const paint = () => {
      orb.style.transform = `translate(${b.px.toFixed(1)}px,${b.py.toFixed(1)}px) scale(${b.sc.toFixed(3)})`;
      seam.style.transform = `rotate(${((b.px - sx) / (Math.PI * size) * 360).toFixed(1)}deg)`;
    };
    const squish = () => [core, seam].forEach((el) => { el.classList.remove("squish"); void el.offsetWidth; el.classList.add("squish"); });
    const ring = () => {
      const r = orb.getBoundingClientRect(), i = document.createElement("i");
      i.className = "ring";
      i.style.left = (r.left + window.scrollX) + "px"; i.style.top = (r.top + window.scrollY) + "px";
      i.style.width = r.width + "px"; i.style.height = r.height + "px";
      document.body.appendChild(i); setTimeout(() => i.remove(), 900);
    };
    orb.addEventListener("click", () => { squish(); ring(); });
    paint(); orb.classList.add("live");
    const enter = () => {
      if (!landingLive) return;
      if (REDUCED) { b.px = 0; b.py = 0; b.sc = 1; b.busy = false; paint(); return; }
      dot.classList.remove("kick"); void dot.offsetWidth; dot.classList.add("kick");
      const t0 = performance.now() + 180, dur = 1500, lift = 140;
      const step = (t) => {
        if (!landingLive) return;
        const p = Math.max(0, Math.min(1, (t - t0) / dur)), e = 1 - Math.pow(1 - p, 3);
        b.px = sx * (1 - e); b.py = sy * (1 - e) - Math.sin(p * Math.PI) * lift; b.sc = s0 + (1 - s0) * e; paint();
        if (p < 1) requestAnimationFrame(step); else { b.busy = false; wake(); }
      };
      requestAnimationFrame(step);
    };
    setTimeout(enter, 400);
    document.addEventListener("mousemove", (e) => {
      if (REDUCED || b.busy || !landingLive || !orb.offsetParent) return;
      const r = orb.getBoundingClientRect();
      const dx = e.clientX - (r.left + r.width / 2), dy = e.clientY - (r.top + r.height / 2);
      const d = Math.hypot(dx, dy) || 1, k = Math.min(36, d * .1);
      b.tx = dx / d * k; b.ty = dy / d * k;
      orb.style.setProperty("--hx", (34 + dx / d * 20) + "%"); orb.style.setProperty("--hy", (32 + dy / d * 20) + "%");
      wake();
    }, {signal: landingEvents.signal});
    let frame = null;
    const wake = () => {
      if (frame === null && landingLive && !REDUCED && !document.hidden && orb.offsetParent)
        frame = requestAnimationFrame(loop);
    };
    const loop = () => {
      frame = null;
      if (!landingLive || document.hidden || !orb.offsetParent || b.busy) return;
      const moving = Math.abs(b.tx - b.px) > .01 || Math.abs(b.ty - b.py) > .01;
      b.px = moving ? b.px + (b.tx - b.px) * .06 : b.tx;
      b.py = moving ? b.py + (b.ty - b.py) * .06 : b.ty;
      paint();
      if (moving) wake();
    };
    landingEvents.signal.addEventListener("abort", () => cancelAnimationFrame(frame), {once:true});
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) { cancelAnimationFrame(frame); frame = null; }
      else wake();
    }, {signal: landingEvents.signal});
    const relayout = () => { if (landingLive) { measure(); paint(); wake(); } };
    window.addEventListener("resize", relayout, {signal: landingEvents.signal});
    if (document.fonts && document.fonts.ready) document.fonts.ready.then(relayout);
  }

  function wireCoin() {
    const dot = $("lgDot");
    if (!dot) return;
    dot.addEventListener("click", (e) => {
      e.stopPropagation();
      dot.classList.remove("spin"); void dot.offsetWidth; dot.classList.add("spin");
      if (REDUCED) return;
      const r = dot.getBoundingClientRect();
      for (let i = 0; i < 14; i++) {
        const c = document.createElement("i"); c.className = "coin";
        const a = (Math.random() * Math.PI) - Math.PI, d = 60 + Math.random() * 120;
        c.style.left = (r.left + window.scrollX + 1) + "px"; c.style.top = (r.top + window.scrollY + 1) + "px";
        c.style.setProperty("--dx", Math.cos(a) * d + "px"); c.style.setProperty("--dy", (Math.abs(Math.sin(a)) * d + 140) + "px");
        c.style.animationDelay = (Math.random() * .12) + "s";
        document.body.appendChild(c); setTimeout(() => c.remove(), 1400);
      }
    });
  }

  function wireLanding() {
    const landing = $("landing");
    if (!landing) return;
    const rv = [...landing.querySelectorAll(".rv")];
    requestAnimationFrame(() => rv.forEach((el, i) => {
      el.style.transitionDelay = (i * 70) + "ms"; el.classList.add("in");
      setTimeout(() => { el.style.transitionDelay = ""; }, 600 + i * 70);
    }));
    const drop = $("drop");
    drop.addEventListener("mousemove", (e) => {
      if (REDUCED) return;
      const r = drop.getBoundingClientRect();
      const x = (e.clientX - r.left) / r.width - .5, y = (e.clientY - r.top) / r.height - .5;
      drop.style.setProperty("--ry", (x * 10) + "deg"); drop.style.setProperty("--rx", (-y * 8) + "deg");
    });
    drop.addEventListener("mouseleave", () => { drop.style.setProperty("--ry", "0deg"); drop.style.setProperty("--rx", "0deg"); });
    wireCoin();
    wireSphere();
    offerWiki(landing);
  }

  function offerWiki(landing) {
    const board = window.BigCopilotBoard;
    if (!board || !board.hasWiki || !board.hasWiki()) return;
    const row = document.createElement("p");
    row.className = "rv in lg-wiki";
    row.style.cssText = "margin:-14px 0 0;font-size:12.5px;color:var(--ink-3)";
    const link = document.createElement("button");
    link.type = "button";
    link.className = "lg-text";
    link.id = "lgWikiLink";
    link.addEventListener("click", openWiki);
    row.append(link, document.createTextNode(""));
    labelWikiOffer(row);
    ($("entryRow") || landing).after(row);
    if (wikiHash()) openWiki();
    window.addEventListener("hashchange", () => { if (!onBoard() && wikiHash()) openWiki(); });
  }
  function labelCopy() {
    document.querySelectorAll("button.copy").forEach((btn) => { btn.textContent = tt("land.copy", "Copy"); });
  }
  function labelWikiOffer(row) {
    const link = row && row.querySelector("#lgWikiLink");
    if (!link) return;
    link.textContent = tt("land.wiki", "Browse the wiki");
    link.title = tt("land.wiki.title", "The game's own help, read out of the installed game: businesses, products, furniture, recipes and where to buy them.");
    link.nextSibling.textContent = " " + tt("land.wiki.after", "— no save needed");
  }
  const wikiHash = () => /^#wiki(\/|$)/.test(location.hash);
  function openWiki() {
    if (!boardReady()) return;
    const board = window.BigCopilotBoard;
    if (!board || !board.browseWiki || !board.browseWiki()) return;
    enterBoard();
  }

  function labelSnapshot() {
    if (canHandle) return;
    const title = window.isSecureContext
      ? tt("land.folder.snapshot", "Choose the folder named Big Ambitions inside SaveGames. In this browser the choice is a snapshot; Update opens the picker again.")
      : tt("land.folder.snapshot.http", "Choose the folder named Big Ambitions inside SaveGames. Watching a folder takes Chrome or Edge on an HTTPS or localhost address, so here the choice is a snapshot; Update opens the picker again.");
    const fb = $("folderBtn");
    if (fb) { fb.removeAttribute("data-tt-title"); fb.title = title; }
  }

  function relabel() {
    if (strip.words) { strip.head = say(strip.words[0]); strip.meta = say(strip.words[1]); }
    const port = portNoteUp();
    if (noted.words) { noted.text = say(noted.words[0]); noted.sub = say(noted.words[1]); }
    if (port) portNote = noted.text;
    landingRich();
    if ($("savePlatform")) showSaveLocation($("savePlatform").value);
    localeState();
    labelSnapshot();
    labelControls();
    labelSavePicker();
    if (saveGroups && !savePicker.hidden) fillSaveMenu(saveGroups);
    else if (saveSel.options.length) paintSavePicker();
    labelWikiOffer(document.querySelector(".lg-wiki"));
    labelCopy();
    syncWatchBtn();
  }
  if (typeof ttOnChange === "function") ttOnChange(() => queueMicrotask(relabel));

  window.addEventListener("DOMContentLoaded", async () => {
    landingRich();
    wireSaveLocation();
    dropForeignLocale();
    localeState();
    if (boardReady()) startWorker();
    labelSnapshot();

    const takeEntries = async (entries, fromFolder, gen) => {
      const locale = entries.find((e) => isLocale(e.file));
      const wanted = entries.filter((e) => isSave(e.file) || isMeta(e.file));
      const saves = wanted.filter((e) => isSave(e.file));
      if (!saves.length) {
        if (locale) takeLocale(locale.file);
        if (gen !== undefined && gen === sourceGen) {
          finishAttempt(gen);
          state("bad", () => tt("app.nosave", "No save found"));
          note("bad", () => tt("app.nosave.folder", "No .hsg save in that folder."), () => tt("app.nosave.other", "Choose another folder or a save file."), true);
        } else if (!locale) note("warn", () => tt("app.drop.neither", "That is neither a .hsg save nor en.json."));
        return;
      }
      const newest = newestOf(saves.map((e) => e.file));
      gen = becomeSource(fromFolder ? "snapshot" : "file", {name: fromFolder ? "" : newest.name, gen});
      if (gen === null || !startAttempt(gen)) return;
      state("busy", () => tt("app.open.selected", "Opening the selected save…"));
      if (locale) await takeLocale(locale.file, false);
      if (gen !== sourceGen) return;
      if (fromFolder) {
        const moved = await refreshSaveMenu(wanted, gen);
        if (gen !== sourceGen) return;
        await loadFromEntries(wanted, "", moved, gen);
      } else {
        buildFrom(newest, "", gen);
      }
    };
    const take = (files) => {
      const list = [...files];
      takeEntries(entriesOf(list), list.some((f) => f.webkitRelativePath));
    };
    const walkEntry = (entry, depth, out, rel) => new Promise((resolve) => {
      if (entry.isFile) { entry.file((f) => { out.push({file: f, dir: rel || "."}); resolve(); }, resolve); return; }
      if (!entry.isDirectory || depth > 3) { resolve(); return; }
      const below = depth === 0 ? "" : rel ? `${rel}/${entry.name}` : entry.name;
      const reader = entry.createReader();
      const batch = () => reader.readEntries(async (entries) => {
        if (!entries.length) { resolve(); return; }
        for (const en of entries) await walkEntry(en, depth + 1, out, below);
        batch();
      }, resolve);
      batch();
    });
    const takeDrop = async (dt) => {
      const items = [...(dt.items || [])].filter((it) => it.kind === "file");
      const asked = macPicker ? [] : items.map((it) => typeof it.getAsFileSystemHandle === "function" ? it.getAsFileSystemHandle().catch(() => null) : null);
      const entries = items.map((it) => typeof it.webkitGetAsEntry === "function" ? it.webkitGetAsEntry() : null);
      const files = [...dt.files];
      if (!items.length && !files.length) return;
      if (files.length && files.every(isLocale) && !entries.some(en => en && en.isDirectory)) { take(files); return; }
      const gen = supersede();
      if (!startAttempt(gen)) return;
      note("");
      state("busy", () => tt("app.open.selected", "Opening the selected save…"));
      const dirs = (await Promise.all(asked)).filter((h) => h && h.kind === "directory");
      if (gen !== sourceGen) return;
      if (dirs.length && canHandle) { await takeHandle(dirs[0], () => tt("app.open.walking", "Looking through the folder"), gen); return; }
      const dirEntries = entries.filter((en) => en && en.isDirectory);
      if (dirEntries.length) {
        startAttempt(gen);
        state("busy", () => tt("app.open.walking", "Looking through the folder"));
        const out = [];
        for (const en of dirEntries) await walkEntry(en, 0, out, "");
        if (gen !== sourceGen) return;
        const seen = new Set(out.map((e) => `${e.file.name}@${e.file.lastModified}`));
        const loose = files.filter((f) => (isSave(f) || isLocale(f)) && !seen.has(`${f.name}@${f.lastModified}`)).map((f) => ({file: f, dir: "."}));
        takeEntries(out.concat(loose), true, gen);
        return;
      }
      takeEntries(entriesOf(files), files.some((f) => f.webkitRelativePath), gen);
    };

    $("folderBtn").addEventListener("click", pickFolder);
    if ($("linkBtn")) $("linkBtn").addEventListener("click", () => {
      if (typeof featureDiscovery !== "undefined") featureDiscovery.visit("game-link");
      linkToGame();
    });
    $("snapshotExport")?.addEventListener("click", () => exportSnapshot(lastGood, readerHeld, (file) => lastGood === file && lastFile === file));
    $("recoverBtn").addEventListener("click", () => (choosesFile() ? $("savePick").click() : pickFolder()));
    $("reloadBtn").addEventListener("click", () => location.reload());
    if ($("reportBtn")) $("reportBtn").addEventListener("click", (e) => openReport(e.currentTarget));
    document.addEventListener("click", (e) => {
      const control = e.target.closest && e.target.closest("[data-bug-report]");
      if (control) { e.preventDefault(); openReport(control); }
    });
    $("savePickLabel").addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); $("savePick").click(); }
    });
    $("updateBtn").addEventListener("click", update);
    $("folderPick").addEventListener("change", (e) => take(e.target.files));
    $("savePick").addEventListener("change", (e) => take(e.target.files));
    $("localePick").addEventListener("change", (e) => take(e.target.files));
    $("localeChip").addEventListener("click", () => $("localePick").click());
    $("localeReset").addEventListener("click", resetLocale);
    document.addEventListener("click", closeMenu);
    document.addEventListener("keydown", (e) => { if (e.key === "Escape") closeMenu(); });
    document.addEventListener("visibilitychange", () => { if (!document.hidden && watchTimer) checkFolder(); });

    const over = (on) => { const d = $("drop"); if (d) d.classList.toggle("lg-over", on); };
    let depth = 0;
    document.addEventListener("dragenter", (e) => { e.preventDefault(); depth++; over(true); });
    document.addEventListener("dragover", (e) => { e.preventDefault(); });
    document.addEventListener("dragleave", () => { if (--depth <= 0) { depth = 0; over(false); } });
    document.addEventListener("drop", (e) => { e.preventDefault(); depth = 0; over(false); takeDrop(e.dataTransfer); });

    labelCopy();
    document.querySelectorAll("button.copy").forEach((btn) => btn.addEventListener("click", async () => {
      const text = $(btn.dataset.copy).textContent;
      try { await navigator.clipboard.writeText(text); btn.textContent = tt("land.copy.done", "Copied"); }
      catch (e) { btn.textContent = tt("land.copy.manual", "Select and copy"); }
      setTimeout(() => { btn.textContent = tt("land.copy", "Copy"); }, 1800);
    }));
    $("forgetHistory").addEventListener("click", () => {
      try { localStorage.removeItem(HISTORY_KEY); } catch (e) {}
      historyHeld = null;
      if (storeTrouble && storeTrouble.key === HISTORY_KEY) storeTrouble = null;
      if (worker && !readerError) worker.postMessage({kind: "forget"});
      note("info", () => tt("app.history.forgotten", "History forgotten. The next save starts a fresh record."));
    });

    await resumeSource();
  });

  async function resumeSource() {
    const resumeGen = sourceGen;
    wireLanding();
    if (!startAttempt(resumeGen)) return;
    state("busy", () => tt("app.open.previous", "Checking for a previous save…"));
    const rememberedLink = stored.get(LINK_KEY);
    if (rememberedLink) {
      linkUrl = loopbackOrigin(rememberedLink) || LINK_DEFAULT;
      place();
      paintStrip();
      await loadFromLink(() => tt("app.open.link", "Opening the game link"), resumeGen);
      return;
    }
    const rememberedHandle = canHandle ? await handles.get("saves") : null;
    if (resumeGen !== sourceGen) return;
    dirHandle = rememberedHandle;
    place();
    paintStrip();
    if (rememberedHandle) {
      let permission;
      try { permission = await rememberedHandle.queryPermission({mode: "read"}); }
      catch (e) {
        if (resumeGen !== sourceGen) return;
        finishAttempt(resumeGen);
        state("bad", () => tt("app.folder.unchecked", "Could not check folder access"), rememberedHandle.name);
        note("bad", errWords(e), () => tt("app.folder.unchecked.fix", "Open the save or choose the folder again."), true);
        return;
      }
      if (resumeGen !== sourceGen || dirHandle !== rememberedHandle) return;
      if (permission === "granted") {
        startAttempt(resumeGen, true);
        await loadFromHandle(rememberedHandle, () => tt("app.open.remembered", "Opening the remembered save"));
        return;
      }
      finishAttempt(resumeGen);
      idleState();
      note("info", () => tt("app.folder.allow", "Allow folder access to reopen your save."));
    } else {
      finishAttempt(resumeGen);
      idleState();
      offerReopen();
    }
  }
})();
