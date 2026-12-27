(function () {
  "use strict";

  const BR_API = "/api/report";
  const BR_TEXT_MAX = 5000;
  const BR_TRACE_MAX = 100000;
  const BR_ERROR_MAX = 2000;
  const BR_DETAILS_MAX = 250 * 1024;
  const BR_THEME_KEY = "ba_dash_theme";

  function brBrowser(nav) {
    const ua = String((nav && nav.userAgent) || "");
    if (/\bEdg(?:e|A|iOS)?\//.test(ua)) return "edge";
    if (/\b(?:Firefox|FxiOS)\//.test(ua)) return "firefox";
    if (/\b(?:Chrome|Chromium|CriOS)\//.test(ua)) return "chrome";
    if (/\bSafari\//.test(ua)) return "safari";
    return "other";
  }

  function brPlatform(nav) {
    const said = String((nav && ((nav.userAgentData && nav.userAgentData.platform) || nav.platform || nav.userAgent)) || "");
    if (/win/i.test(said)) return "windows";
    if (/mac|iphone|ipad|ios/i.test(said)) return "mac";
    if (/linux|android|cros|x11/i.test(said)) return "linux";
    return "other";
  }

  function brSettings(env) {
    let theme;
    try { theme = env.storage ? env.storage.getItem(BR_THEME_KEY) : null; } catch (e) { theme = null; }
    const lang = String((env.doc && env.doc.documentElement && env.doc.documentElement.lang) || "");
    return {
      language: /^[a-z]{2,3}(?:-[A-Za-z0-9]{2,8})?$/.test(lang) ? lang : "en",
      theme: theme === "light" || theme === "dark" ? theme : "auto",
      platform: brPlatform(env.nav),
    };
  }

  const BR_PY_HEAD = "Traceback (most recent call last):";
  const BR_PY_FRAME = /^ {2}File "(?:[^"\n]*\/)?([A-Za-z_]\w{0,56}\.py)", line (\d{1,7}), in ([A-Za-z_]\w{0,79}|<(?:module|lambda|genexpr|listcomp|dictcomp|setcomp)>)$/;
  const BR_PY_CLASS = /^(?:[A-Za-z_]\w*\.)*([A-Z]\w{0,79})(?::|$)/;
  const BR_NAME = /^[A-Z]\w{0,79}$/;
  function brErrorLine(ctx) {
    const lines = String(ctx.trace || "").split("\n");
    if (lines[0].trim() === BR_PY_HEAD) {
      let frame = null, i = 1;
      for (; i < lines.length && /^\s/.test(lines[i]); i++) {
        const m = BR_PY_FRAME.exec(lines[i]);
        if (m) frame = m;
      }
      const kind = i < lines.length ? BR_PY_CLASS.exec(lines[i]) : null;
      if (!kind) return "";
      return frame ? `${kind[1]} in ${frame[3]} (${frame[1]} line ${frame[2]})` : kind[1];
    }
    return BR_NAME.test(String(ctx.errorName || "")) ? ctx.errorName : "";
  }

  function brDetails(ctx, env) {
    const settings = brSettings(env);
    const error = String(ctx.error || "").slice(0, BR_ERROR_MAX);
    let trace = String(ctx.trace || "").slice(-BR_TRACE_MAX);
    const size = (text) => new TextEncoder().encode(text).byteLength;
    for (;;) {
      const body = JSON.stringify({error, trace, settings});
      if (size(body) <= BR_DETAILS_MAX || !trace) return body;
      trace = trace.slice(Math.ceil(trace.length / 4));
    }
  }

  const brBuild = (v) => (Number.isSafeInteger(v) && v > 0 && v < 1000000 ? v : null);
  const brSiteBuild = (v) => (typeof v === "string" && /^[0-9a-f]{10}$/.test(v) ? v : "dev");
  const BR_SOURCES = ["folder", "file", "link", "none"];

  function brParts(ctx, choice, env) {
    const report = {
      text: String(choice.text || "").replace(/\r\n?/g, "\n").replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "").trim().slice(0, BR_TEXT_MAX),
      siteBuild: brSiteBuild(ctx.siteBuild),
      gameBuild: brBuild(choice.gameBuild),
      runningBuild: brBuild(choice.runningBuild),
      browser: brBrowser(env.nav),
      source: BR_SOURCES.includes(ctx.source) ? ctx.source : "none",
    };
    if (choice.details) {
      const line = brErrorLine(ctx);
      if (line) report.error = line;
    }
    const parts = [["report", JSON.stringify(report)]];
    if (choice.details) {
      parts.push(["details", brDetails(ctx, env)]);
    }
    if (choice.save && choice.bytes && choice.bytes.byteLength) {
      parts.push(["save", new Blob([choice.bytes], {type: "application/octet-stream"}), "save.hsg"]);
    }
    return parts;
  }

  let brDialog = null;
  let brEls = null;
  let brCtx = null;
  let brBytes = null;
  let brGame = null;
  let brRunning = null;
  let brKnown = {bytes: undefined, build: undefined, running: undefined};
  let brSent = null;
  let brBusy = false;
  let brSeq = 0;
  let brModal = null;

  function brKit() {
    if (window.BigCopilotDialog) return window.BigCopilotDialog;
    return {
      modal(dialog, {held, onClose}) {
        let opener = null;
        dialog.addEventListener("click", (event) => {
          const r = dialog.getBoundingClientRect();
          if (!held() && event.target === dialog && (event.clientX < r.left || event.clientX > r.right || event.clientY < r.top || event.clientY > r.bottom)) dialog.close();
        });
        dialog.addEventListener("close", () => {
          if (opener && document.contains(opener)) opener.focus();
          opener = null;
          onClose();
        });
        return {show(from) { opener = from || null; dialog.showModal(); }};
      },
      status: (cls) => brEl("p", cls, {role: "status", "aria-live": "polite"}),
      relabel(fn) { if (typeof ttOnChange === "function") ttOnChange(() => queueMicrotask(fn)); },
      json: (res) => res.json().catch(() => null),
    };
  }

  const brEnv = () => ({storage: brStorage(), doc: document, nav: navigator});
  function brStorage() { try { return window.localStorage; } catch (e) { return null; } }

  function brEl(tag, cls, attrs) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    for (const [k, v] of Object.entries(attrs || {})) el.setAttribute(k, v);
    return el;
  }

  function brFeedbackHref() {
    const a = document.querySelector("a[data-sf-feedback]");
    return a ? a.getAttribute("href") : "";
  }

  function brBuildDialog() {
    const dlg = brKit();
    const dialog = brEl("dialog", "br-dialog", {"aria-labelledby": "brTitle"});
    const form = brEl("form", "br-form", {novalidate: ""});
    const head = brEl("div", "br-head");
    const title = brEl("h2", "", {id: "brTitle"});
    const close = brEl("button", "ibtn br-x", {type: "button"});
    close.textContent = "×";
    close.addEventListener("click", () => brDialog.close());
    head.append(title, close);

    const body = brEl("div", "br-body");
    const intro = brEl("p", "br-intro");
    const err = brEl("p", "br-err");
    const errHead = brEl("span", "br-err-head");
    const errLine = brEl("code", "br-err-line");
    err.append(errHead, errLine);
    const label = brEl("label", "br-label", {for: "brText"});
    const text = brEl("textarea", "br-text", {id: "brText", rows: "6", maxlength: String(BR_TEXT_MAX), "aria-describedby": "brPublic"});
    const pub = brEl("p", "br-public", {id: "brPublic"});
    const box = (id) => {
      const wrap = brEl("div", "br-opt");
      const lab = brEl("label", "br-check");
      const input = brEl("input", "", {type: "checkbox", id, "aria-describedby": id + "Hint"});
      const words = brEl("span", "br-check-words");
      lab.append(input, words);
      const hint = brEl("p", "br-hint", {id: id + "Hint"});
      wrap.append(lab, hint);
      return {wrap, input, words, hint};
    };
    const save = box("brSave");
    const details = box("brDetails");
    const preview = brEl("details", "br-preview");
    const previewHead = brEl("summary");
    const previewBody = brEl("ul", "br-preview-list");
    preview.append(previewHead, previewBody);
    const status = dlg.status("br-status");
    const privacy = brEl("a", "br-privacy", {href: "privacy.html", target: "_blank", rel: "noopener"});
    body.append(intro, err, label, text, pub, save.wrap, details.wrap, preview, status, privacy);

    const foot = brEl("div", "br-foot");
    const cancel = brEl("button", "btn2", {type: "button"});
    cancel.addEventListener("click", () => brDialog.close());
    const send = brEl("button", "btn2 primary", {type: "submit"});
    foot.append(cancel, send);
    form.append(head, body, foot);
    dialog.append(form);

    form.addEventListener("submit", (event) => { event.preventDefault(); brSend(); });
    save.input.addEventListener("change", brPreview);
    details.input.addEventListener("change", brPreview);
    brModal = dlg.modal(dialog, {held: () => brBusy, onClose: () => { if (!brBusy) brRelease(); }});
    dialog.addEventListener("cancel", (event) => { if (brBusy) event.preventDefault(); });
    brEls = {title, close, intro, err, errHead, errLine, label, text, pub, save, details, preview, previewHead, previewBody, status, privacy, cancel, send};
    document.body.appendChild(dialog);
    dlg.relabel(brLabel);
    brDialog = dialog;
  }

  function brLabel() {
    if (!brEls) return;
    const e = brEls;
    e.title.textContent = tt("br.title", "Report a bug");
    e.close.setAttribute("aria-label", tt("br.close", "Close"));
    e.intro.textContent = tt("br.intro", "Tell us what went wrong and what you expected instead. With your save attached, the problem can be reproduced.");
    e.errHead.textContent = tt("br.err.head", "The error on screen:");
    e.label.textContent = tt("br.text.label", "What went wrong?");
    e.text.setAttribute("placeholder", tt("br.text.placeholder", "What you did, what you saw, and what you expected"));
    e.pub.textContent = tt("br.text.public", "This text is published on GitHub, where anyone can read it.");
    e.save.words.textContent = tt("br.save", "Attach my save");
    e.details.words.textContent = tt("br.details", "Attach technical details");
    e.details.hint.textContent = tt("br.details.hint", "The kind of error and where in Big Copilot's code it happened are published with your text. The error message, the full error and your language, theme and system are kept privately for 30 days.");
    e.previewHead.textContent = tt("br.preview", "What is published");
    e.privacy.textContent = tt("br.privacy", "How a bug report is kept and deleted");
    e.cancel.textContent = brSent ? tt("br.close", "Close") : tt("br.cancel", "Cancel");
    e.send.textContent = tt("br.send", "Send report");
    brSaveHint();
    brPreview();
  }

  function brSaveHint() {
    const s = brEls.save;
    const ready = brKnown.bytes;
    s.input.disabled = brBusy || !!brSent || ready === null;
    if (ready === null) s.input.checked = false;
    s.hint.textContent = ready === undefined ? tt("br.save.wait", "Getting the save ready…")
      : ready ? brCtx && brCtx.saveName
        ? tt("br.save.hint.file", "{file} is sent only if you tick this. It is kept privately for 30 days and never published.", {file: brCtx.saveName})
        : tt("br.save.hint.opt", "Your save is sent only if you tick this. It is kept privately for 30 days and never published.")
      : tt("br.save.none", "No save is held on this page, so none can be attached.");
  }

  const brSourceWords = (source) => source === "folder" ? tt("br.src.folder", "Save folder")
    : source === "file" ? tt("br.src.file", "One save file")
    : source === "link" ? tt("br.src.link", "Game link")
    : tt("br.src.none", "No save loaded");
  const brBrowserWords = {chrome: "Chrome", edge: "Edge", firefox: "Firefox", safari: "Safari"};

  function brBuildLine() {
    if (brKnown.build === undefined || brKnown.running === undefined) return tt("br.pv.build.wait", "Game build: reading…");
    const game = brKnown.running, save = brKnown.build;
    if (game == null && save == null) return tt("br.pv.build.none", "Game build: unknown");
    if (game == null) return tt("br.pv.build.save", "Game build: game unknown, save {save}", {save});
    if (save == null) return tt("br.pv.build.game", "Game build: game {game}, save unknown", {game});
    return tt("br.pv.build.both", "Game build: game {game}, save {save}", {game, save});
  }

  function brPreview() {
    if (!brEls || !brCtx) return;
    const e = brEls;
    const browser = brBrowser(navigator);
    const lines = [
      tt("br.pv.site", "Site build: {build}", {build: brSiteBuild(brCtx.siteBuild)}),
      brBuildLine(),
      tt("br.pv.browser", "Browser: {name}", {name: brBrowserWords[browser] || tt("br.pv.other", "other")}),
      tt("br.pv.source", "Source: {source}", {source: brSourceWords(brCtx.source)}),
      e.save.input.checked ? tt("br.pv.save.yes", "Save attached: yes, kept privately") : tt("br.pv.save.no", "Save attached: no"),
    ];
    const where = brErrorLine(brCtx);
    if (e.details.input.checked && where) lines.push(tt("br.pv.error", "Error: {line}", {line: where}));
    e.previewBody.replaceChildren(...lines.map((line) => { const li = brEl("li"); li.textContent = line; return li; }));
  }

  function brStatus(text, link) {
    const s = brEls.status;
    s.textContent = text;
    s.className = "br-status" + (link && link.tone ? " " + link.tone : "");
    if (link && link.href) {
      s.append(" ");
      const a = brEl("a", "", {href: link.href, target: "_blank", rel: "noopener"});
      a.textContent = link.words;
      s.append(a);
    }
    if (text && typeof s.scrollIntoView === "function") s.scrollIntoView({block: "nearest"});
  }

  function brLock(on) {
    brBusy = on;
    const e = brEls;
    e.text.disabled = on || !!brSent;
    e.details.input.disabled = on || !!brSent;
    e.send.disabled = on || !!brSent;
    e.send.hidden = !!brSent;
    e.cancel.disabled = on;
    e.close.disabled = on;
    brSaveHint();
  }

  function brOpen(ctx, opener) {
    if (!brDialog) brBuildDialog();
    if (typeof brDialog.showModal !== "function") return;
    const seq = ++brSeq;
    brCtx = Object.assign({siteBuild: "dev", source: "none", error: "", trace: "", errorName: ""}, ctx || {});
    brSent = null;
    brBusy = false;
    brKnown = {bytes: undefined, build: undefined, running: undefined};
    const e = brEls;
    e.save.input.checked = false;
    e.details.input.checked = false;
    e.preview.open = false;
    e.err.hidden = !brCtx.error;
    e.errLine.textContent = brCtx.error || "";
    brStatus("");
    brLabel();
    brLock(false);
    brModal.show(opener);
    e.text.focus();
    brBytes = Promise.resolve(typeof brCtx.bytes === "function" ? brCtx.bytes() : null).catch(() => null);
    brGame = Promise.resolve(typeof brCtx.gameBuild === "function" ? brCtx.gameBuild() : brCtx.gameBuild).catch(() => null);
    brRunning = Promise.resolve(typeof brCtx.runningBuild === "function" ? brCtx.runningBuild() : brCtx.runningBuild).catch(() => null);
    brBytes.then((bytes) => { if (seq === brSeq) { brKnown.bytes = bytes && bytes.byteLength ? bytes : null; brSaveHint(); brPreview(); } });
    brGame.then((build) => { if (seq === brSeq) { brKnown.build = brBuild(build); brPreview(); } });
    brRunning.then((build) => { if (seq === brSeq) { brKnown.running = brBuild(build); brPreview(); } });
  }

  function brRelease() {
    brSeq++;
    brCtx = null;
    brBytes = brGame = brRunning = null;
    brKnown = {bytes: undefined, build: undefined, running: undefined};
  }

  async function brSend() {
    if (brBusy || brSent) return;
    const e = brEls;
    const text = e.text.value.replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "").trim();
    if (!text) { brStatus(tt("br.empty", "Describe what went wrong first."), {tone: "bad"}); e.text.focus({preventScroll: true}); return; }
    const seq = brSeq;
    const ctx = brCtx, saveOn = e.save.input.checked, detailsOn = e.details.input.checked;
    const bytesSoon = saveOn ? brBytes : null, buildSoon = brGame, runningSoon = brRunning;
    brLock(true);
    brStatus(tt("br.sending", "Sending…"));
    let res;
    try {
      const [bytes, gameBuild, runningBuild] = await Promise.all([bytesSoon, buildSoon, runningSoon]);
      const parts = brParts(ctx, {text, save: saveOn, details: detailsOn, bytes, gameBuild, runningBuild}, brEnv());
      const form = new FormData();
      for (const [name, value, file] of parts) { if (file) form.append(name, value, file); else form.append(name, value); }
      res = await fetch(BR_API, {method: "POST", body: form, cache: "no-store"});
    } catch (err) { res = null; }
    if (seq !== brSeq) return;
    if (!brDialog.open) { brLock(false); brRelease(); return; }
    let issue = null;
    if (res && res.status === 201) {
      const data = await brKit().json(res);
      issue = brIssue(data && data.issue);
    }
    if (issue) {
      brSent = issue;
      e.text.value = "";
      brLock(false);
      brLabel();
      brStatus(tt("br.done", "Thank you. The report is on GitHub."), {href: issue.url, words: tt("br.done.link", "Open issue #{n}", {n: issue.number}), tone: "ok"});
      e.cancel.focus();
      return;
    }
    brLock(false);
    const discord = brFeedbackHref();
    const away = discord ? {href: discord, words: tt("br.fail.discord", "Send it to the Discord support channel instead."), tone: "bad"} : {tone: "bad"};
    if (res && res.status === 429) brStatus(tt("br.limited", "Too many reports from this connection. Try again in a minute."), {tone: "bad"});
    else if (res && res.status === 413) brStatus(tt("br.toolarge", "The save is too large to send."), away);
    else brStatus(tt("br.fail", "The report could not be sent."), away);
  }

  function brIssue(raw) {
    if (!raw || !Number.isSafeInteger(raw.number) || raw.number < 1 || typeof raw.url !== "string") return null;
    let url;
    try { url = new URL(raw.url); } catch (e) { return null; }
    if (url.protocol !== "https:" || url.hostname !== "github.com" || url.pathname !== "/PeterHartwieg/big-copilot/issues/" + raw.number) return null;
    return {number: raw.number, url: url.href};
  }

  window.BigCopilotReport = {open: brOpen, parts: brParts, errorLine: brErrorLine, settings: brSettings, browser: brBrowser, issue: brIssue};
})();
