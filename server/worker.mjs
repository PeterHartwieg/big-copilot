import FEATURES from "./features.json";
import {isRequestId, listRequests, voteRequest, suggestRequest, cleanupRequestVotes, cleanupRequestText} from "./feature_requests.mjs";
import { handleTranslations, cleanupTranslationVotes } from "./translations.mjs";
import { json, singleString } from "./http.mjs";
import { announcerDue, announceChangelog } from "./discord_announcer.mjs";

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const PSEUDO_IPV4 = /^2(4[0-9]|5[0-5])\./;
const LOCAL_HOSTS = new Set(["localhost", "127.0.0.1", "[::1]"]);
const LOCAL_FALLBACK_IP = "127.0.0.1";
const COUNT_WINDOW = 600;
const HEARTBEAT_AFTER = 300;
const REFRESH_AFTER = 240;
const COUNT_CACHE_TTL = 60;
const MAX_BODY_BYTES = 1024;
const COUNT_CACHE_PATH = "/api/community/_presence-count-v1";

const REPORT_MAX_BYTES = 8 * 1024 * 1024;
const REPORT_TEXT_MAX = 5000;
const REPORT_PART_MAX = 24 * 1024;
const REPORT_DETAILS_MAX = 256 * 1024;
const REPORT_ERROR = /^[A-Z]\w{0,79}(?: in (?:[A-Za-z_]\w{0,79}|<(?:module|lambda|genexpr|listcomp|dictcomp|setcomp)>) \([A-Za-z_]\w{0,56}\.py line [0-9]{1,7}\))?$/;
const REPORT_PARTS = ["report", "save", "details"];
const REPORT_BROWSERS = { chrome: "Chrome", edge: "Edge", firefox: "Firefox", safari: "Safari", other: "Other" };
const REPORT_SOURCES = { folder: "Save folder", file: "One save file", link: "Game link", none: "No save loaded" };
const REPORT_REPO = "PeterHartwieg/big-copilot";
const REPORT_LABEL = "bug-report";
const REPORT_ISSUE_URL = /^https:\/\/github\.com\/PeterHartwieg\/big-copilot\/issues\/[1-9][0-9]*$/;
const GITHUB_TIMEOUT_MS = 15000;
const REPORT_TRIES = 3;
const REPORT_SWEEP_AFTER_MS = 60 * 60 * 1000;
const REPORT_DAILY_CAP = 50;

const routes = {
  "/api/translations": { operation: "translations", method: "GET", write: false, handler: handleTranslations },
  "/api/translations/entry": { operation: "translations", method: "GET", write: false, handler: handleTranslations },
  "/api/translations/overlay": { operation: "translations", method: "GET", write: false, handler: handleTranslations },
  "/api/translations/suggest": { operation: "translations", method: "POST", write: true, handler: handleTranslations, maxBodyBytes: 16384, limiter: "TRANSLATION_SUGGEST_LIMITER" },
  "/api/translations/vote": { operation: "translations", method: "POST", write: true, handler: handleTranslations },
  "/api/community/presence": { operation: "presence", method: "POST", write: true, handler: presence, limiter: "PRESENCE_LIMITER" },
  "/api/community/vote": { operation: "vote", method: "POST", write: true, handler: vote },
  "/api/community/suggest": { operation: "features", method: "POST", write: true, handler: suggest, maxBodyBytes: 8192, limiter: "SUGGEST_LIMITER" },
  "/api/community/features": { operation: "features", method: "GET", write: false, handler: features },
  "/api/report": {
    operation: "report", method: "POST", write: false, handler: report, limiter: "REPORT_LIMITER",
    bindings: ["REPORTS", "GITHUB_REPORT_TOKEN"],
  },
};

export default {
  async fetch(request, env, ctx) {
    const diagnostic = { operation: "request", category: "unexpected" };
    try {
      return await handleApi(request, env, diagnostic, ctx);
    } catch {
      reportFailure(diagnostic);
      return json({ error: "Service unavailable" }, 503);
    }
  },
  async scheduled(controller, env) {
    const reportTick = controller.cron === "* * * * *";
    const dailyTick = controller.cron !== "* * * * *";
    const db = dailyTick ? env.COMMUNITY_DB : null;
    const results = await Promise.allSettled([
      env.REPORTS && (reportTick || !controller.cron) ? sweepReports(env.REPORTS) : null,
      announcerDue(controller) ? announceChangelog(env) : null,
      db && env.ASSETS ? cleanupTranslationVotes(env) : null,
      db ? (async () => db.batch([
        db.prepare("DELETE FROM community_presence WHERE last_seen <= ?1")
          .bind(Math.floor(Date.now() / 1000) - 24 * 60 * 60),
        FEATURES.length
          ? db.prepare(`DELETE FROM community_votes WHERE feature_id NOT IN (${FEATURES.map((_, i) => `?${i + 1}`).join(", ")})`).bind(...FEATURES.map((f) => f.id))
          : db.prepare("DELETE FROM community_votes"),
        cleanupRequestVotes(db),
        cleanupRequestText(db, Math.floor(Date.now() / 1000)),
      ]))() : null,
    ]);
    const failed = results.find((r) => r.status === "rejected");
    if (failed) throw failed.reason;
  },
};

function reportFailure({ operation, category }) {
  console.error({
    event: "community_api_failure",
    operation: ["presence", "vote", "features", "report", "translations"].includes(operation) ? operation : "request",
    category: ["configuration", "limiter", "database", "storage", "github"].includes(category) ? category : "unexpected",
  });
}

async function handleApi(request, env, diagnostic, ctx) {
  const { pathname, origin } = new URL(request.url);
  if (!pathname.startsWith("/api/")) return env.ASSETS.fetch(request);
  const route = routes[pathname];
  if (!route) return json({ error: "Not found" }, 404);
  if (request.method !== route.method) return json({ error: "Method not allowed" }, 405);
  diagnostic.operation = route.operation;
  const { COMMUNITY_DB: db, COMMUNITY_IP_SECRET: secret } = env;
  const limiter = env[route.limiter || "COMMUNITY_LIMITER"];
  const unbound = (route.database !== false && !db) || (route.bindings || []).some((name) => !env[name]);
  if (unbound || !limiter || !secret) {
    reportFailure({ operation: route.operation, category: "configuration" });
    return json({ error: "Service unavailable" }, 503);
  }
  const ip = clientIp(request);
  if (!ip) return json({ error: "Invalid request" }, 400);
  const sign = await signer(secret);
  const key = await sign("rate:" + rateIdentity(ip));
  diagnostic.category = "limiter";
  const { success } = await limiter.limit({ key });
  diagnostic.category = "unexpected";
  if (!success) return json({ error: "Too many requests" }, 429, { "retry-after": "60" });
  let body = null;
  if (route.write) {
    body = await readJson(request, origin, route.maxBodyBytes);
    if (body instanceof Response) return body;
    if (body === null) return json({ error: "Invalid request" }, 400);
  }
  return route.handler(request, env, body, ip, sign, diagnostic, ctx);
}

async function presence(request, env, body, _ip, _sign, diagnostic) {
  const browserId = singleString(body, "browserId");
  if (!browserId || !UUID_RE.test(browserId)) return json({ error: "Invalid request" }, 400);
  const id = browserId.toLowerCase();
  const db = env.COMMUNITY_DB;
  const now = Math.floor(Date.now() / 1000);
  const cacheUrl = new URL(COUNT_CACHE_PATH, request.url).toString();
  let snapshot = null;
  try {
    const hit = await caches.default.match(cacheUrl);
    if (hit) snapshot = await hit.json();
  } catch {}
  diagnostic.category = "database";
  const statements = [
    db.prepare(
      "INSERT INTO community_presence (browser_id, last_seen) VALUES (?1, ?2) " +
        "ON CONFLICT (browser_id) DO UPDATE SET last_seen = excluded.last_seen " +
        "WHERE community_presence.last_seen <= ?3"
    ).bind(id, now, now - REFRESH_AFTER),
    db.prepare("SELECT last_seen FROM community_presence WHERE browser_id = ?1").bind(id),
  ];
  if (!snapshot) statements.push(
    db.prepare("SELECT COUNT(*) AS n FROM community_presence WHERE last_seen > ?1").bind(now - COUNT_WINDOW),
  );
  const [, row, total] = await db.batch(statements);
  diagnostic.category = "unexpected";
  if (!snapshot) {
    snapshot = { count: total.results[0].n, countedAt: now };
    try {
      await caches.default.put(
        cacheUrl,
        new Response(JSON.stringify(snapshot), {
          headers: { "content-type": "application/json", "cache-control": `public, max-age=${COUNT_CACHE_TTL}` },
        }),
      );
    } catch {}
  }
  const stored = row.results[0]?.last_seen ?? now;
  return json({
    count: snapshot.count,
    countedAt: snapshot.countedAt,
    nextHeartbeatIn: Math.max(1, stored + HEARTBEAT_AFTER - now),
  });
}

async function vote(_request, env, body, ip, sign, diagnostic) {
  const featureId = singleString(body, "featureId");
  if (isRequestId(featureId)) {
    diagnostic.category = "database";
    const result = await voteRequest(env.COMMUNITY_DB, featureId, await sign(`request-vote:${ip}`), Math.floor(Date.now() / 1000), diagnostic);
    diagnostic.category = "unexpected";
    return json(result.body, result.status);
  }
  const feature = FEATURES.find((f) => f.id === featureId);
  if (!feature) return json({ error: "Unknown feature" }, 400);
  const db = env.COMMUNITY_DB;
  const voterHash = await sign(`vote:${feature.id}:${ip}`);
  diagnostic.category = "database";
  const [, total] = await db.batch([
    db.prepare(
      "INSERT INTO community_votes (feature_id, voter_hash, created_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING"
    ).bind(feature.id, voterHash, Math.floor(Date.now() / 1000)),
    db.prepare("SELECT COUNT(*) AS n FROM community_votes WHERE feature_id = ?1").bind(feature.id),
  ]);
  diagnostic.category = "unexpected";
  return json({ feature: { ...feature, votes: total.results[0].n, voted: true } });
}

async function suggest(_request, env, body, ip, sign, diagnostic) {
  diagnostic.category = "database";
  const result = await suggestRequest(env.COMMUNITY_DB, body, await sign(`request-vote:${ip}`), Math.floor(Date.now() / 1000), diagnostic);
  diagnostic.category = "unexpected";
  return json(result.body, result.status);
}

async function features(request, env, _body, ip, sign, diagnostic) {
  const after = new URL(request.url).searchParams.get("after") || "";
  if (after && !isRequestId(after)) return json({error: "Invalid request"}, 400);
  diagnostic.category = "database";
  const visitor = await listRequests(env.COMMUNITY_DB, await sign(`request-vote:${ip}`), after, diagnostic);
  diagnostic.category = "unexpected";
  if (after || !FEATURES.length) return json(visitor.body);
  const db = env.COMMUNITY_DB;
  const statements = [];
  for (const feature of FEATURES) {
    const voterHash = await sign(`vote:${feature.id}:${ip}`);
    diagnostic.category = "database";
    statements.push(
      db.prepare("SELECT COUNT(*) AS n FROM community_votes WHERE feature_id = ?1").bind(feature.id),
      db.prepare("SELECT COUNT(*) AS n FROM community_votes WHERE feature_id = ?1 AND voter_hash = ?2").bind(feature.id, voterHash),
    );
    diagnostic.category = "unexpected";
  }
  diagnostic.category = "database";
  const results = await db.batch(statements);
  diagnostic.category = "unexpected";
  return json({
    features: [...FEATURES.map((feature, i) => ({
      ...feature,
      votes: results[2 * i].results[0].n,
      voted: results[2 * i + 1].results[0].n > 0,
    })), ...visitor.body.features],
    nextAfter: visitor.body.nextAfter,
  });
}

async function report(request, env, _body, _ip, _sign, diagnostic, ctx) {
  const { origin } = new URL(request.url);
  if (request.headers.get("Origin") !== origin) return json({ error: "Invalid request" }, 400);
  const type = (request.headers.get("Content-Type") || "").split(";")[0].trim().toLowerCase();
  if (type !== "multipart/form-data" || !request.body) return json({ error: "Invalid request" }, 400);
  const declared = request.headers.get("Content-Length");
  if (declared === null || !/^[0-9]{1,12}$/.test(declared)) return json({ error: "Length required" }, 411);
  if (Number(declared) > REPORT_MAX_BYTES) return json({ error: "Request too large" }, 413);
  const raw = await readCapped(request.body, REPORT_MAX_BYTES);
  if (!raw) return json({ error: "Request too large" }, 413);
  let form;
  try {
    form = await new Response(raw, { headers: { "content-type": request.headers.get("Content-Type") } }).formData();
  } catch {
    return json({ error: "Invalid request" }, 400);
  }
  const parts = reportParts(form);
  const facts = parts && reportFacts(parts.report, parts.details !== null);
  if (!facts) return json({ error: "Invalid request" }, 400);
  diagnostic.category = "database";
  const allowed = await claimReportSlot(env.COMMUNITY_DB);
  diagnostic.category = "unexpected";
  if (!allowed) return json({ error: "Service unavailable" }, 503, { "retry-after": reportRetryAfter() });
  const work = fileReport(env, parts, facts, diagnostic);
  if (ctx && typeof ctx.waitUntil === "function") ctx.waitUntil(work.catch(() => {}));
  return work;
}

async function claimReportSlot(db) {
  const day = new Date().toISOString().slice(0, 10);
  const row = await db.prepare(
    "INSERT INTO report_budget (day, n) VALUES (?1, 1) " +
      "ON CONFLICT (day) DO UPDATE SET n = n + 1 WHERE n < ?2 " +
      "RETURNING n"
  ).bind(day, REPORT_DAILY_CAP).first();
  return Boolean(row);
}

function reportRetryAfter() {
  const now = Date.now();
  const next = Date.parse(new Date(now).toISOString().slice(0, 10) + "T00:00:00.000Z") + 24 * 60 * 60 * 1000;
  return String(Math.max(1, Math.ceil((next - now) / 1000)));
}

async function fileReport(env, parts, facts, diagnostic) {
  const attached = { save: parts.save !== null, details: parts.details !== null };
  const folder = attached.save || attached.details
    ? `${new Date().toISOString().slice(0, 10)}-${crypto.randomUUID()}` : "";
  const written = [];
  if (folder) {
    diagnostic.category = "storage";
    try {
      const put = async (name, value, contentType) => {
        const key = `${folder}/${name}`;
        written.push(key);
        await env.REPORTS.put(key, value, { httpMetadata: { contentType } });
      };
      const { text: _text, error: _error, ...shared } = facts;
      await put("report.json", JSON.stringify({ ...shared, ...attached, receivedAt: new Date().toISOString() }), "application/json");
      if (attached.details) await put("details.json", parts.details, "text/plain; charset=utf-8");
      if (attached.save) await put("save.hsg", await parts.save.arrayBuffer(), "application/octet-stream");
    } catch {
      await removeReport(env.REPORTS, written);
      reportFailure({ operation: "report", category: "storage" });
      return json({ error: "Service unavailable" }, 503);
    }
  }
  diagnostic.category = "github";
  let issue = null;
  try {
    issue = await openIssue(env.GITHUB_REPORT_TOKEN, reportTitle(facts), reportBody(facts, folder, attached));
  } catch {
    issue = null;
  }
  diagnostic.category = "unexpected";
  if (!issue) {
    const cleaned = await removeReport(env.REPORTS, written);
    reportFailure({ operation: "report", category: cleaned ? "github" : "storage" });
    return json({ error: "Service unavailable" }, 503);
  }
  if (folder) {
    const marked = await retried(() => env.REPORTS.put(`${folder}/issue.json`, JSON.stringify(issue), {
      httpMetadata: { contentType: "application/json" },
    }));
    if (!marked) reportFailure({ operation: "report", category: "storage" });
  }
  return json({ issue }, 201);
}

function reportParts(form) {
  const names = [...form.keys()];
  if (names.length !== new Set(names).size || names.some((name) => !REPORT_PARTS.includes(name))) return null;
  const report = form.get("report");
  const save = form.get("save");
  const details = form.get("details");
  const bytes = (text) => new TextEncoder().encode(text).byteLength;
  if (typeof report !== "string" || bytes(report) > REPORT_PART_MAX) return null;
  if (save !== null && (typeof save === "string" || !(save.size > 0) || save.size > REPORT_MAX_BYTES)) return null;
  if (details !== null && (typeof details !== "string" || !details || bytes(details) > REPORT_DETAILS_MAX)) return null;
  return { report, save, details };
}

function reportFacts(raw, withDetails) {
  let data;
  try {
    data = JSON.parse(raw);
  } catch {
    return null;
  }
  if (typeof data !== "object" || data === null || Array.isArray(data)) return null;
  const keys = ["text", "siteBuild", "gameBuild", "runningBuild", "browser", "source", "error"];
  if (Object.keys(data).some((key) => !keys.includes(key))) return null;
  const { text, siteBuild, gameBuild = null, runningBuild = null, browser, source, error = null } = data;
  if (typeof text !== "string" || text.length > REPORT_TEXT_MAX) return null;
  const said = text.replace(/\r\n?/g, "\n").replace(/[\u0000-\u0008\u000b-\u001f\u007f]/g, "").trim();
  if (!said) return null;
  if (typeof siteBuild !== "string" || !/^(?:[0-9a-f]{10}|dev)$/.test(siteBuild)) return null;
  const buildNumber = (v) => v === null || (Number.isSafeInteger(v) && v > 0 && v < 1000000);
  if (!buildNumber(gameBuild) || !buildNumber(runningBuild)) return null;
  if (typeof browser !== "string" || !Object.hasOwn(REPORT_BROWSERS, browser)) return null;
  if (typeof source !== "string" || !Object.hasOwn(REPORT_SOURCES, source)) return null;
  if (error !== null && (typeof error !== "string" || !REPORT_ERROR.test(error) || !withDetails)) return null;
  return { text: said, siteBuild, gameBuild, runningBuild, browser, source, error };
}

function reportBuildCell(facts) {
  const game = facts.runningBuild;
  const save = facts.gameBuild;
  if (game === null && save === null) return "unknown";
  return `game ${game === null ? "unknown" : game}, save ${save === null ? "unknown" : save}`;
}

function reportTitle(facts) {
  const first = facts.text.split("\n").map((line) => line.replace(/\s+/g, " ").trim()).find(Boolean) || "";
  const chars = [...first];
  return `Bug report: ${chars.length > 60 ? chars.slice(0, 59).join("") + "…" : first}`;
}

function fenced(text) {
  const runs = text.match(/`+/g) || [];
  const tick = "`".repeat(Math.max(3, ...runs.map((run) => run.length + 1)));
  return `${tick}text\n${text}\n${tick}`;
}

function reportBody(facts, folder, attached) {
  const yes = (on) => (on ? "yes" : "no");
  const rows = [
    ["Site build", "`" + facts.siteBuild + "`"],
    ["Game build", reportBuildCell(facts)],
    ["Browser", REPORT_BROWSERS[facts.browser]],
    ["Source", REPORT_SOURCES[facts.source]],
    ["Save attached", yes(attached.save)],
    ["Technical details attached", yes(attached.details)],
  ];
  if (folder) rows.push(["Private folder", "`" + folder + "`"]);
  const lines = [
    "Sent with the bug report form on the site.",
    "",
    "### What went wrong",
    "",
    fenced(facts.text),
    "",
    "### Details",
    "",
    "| | |",
    "| --- | --- |",
    ...rows.map(([name, value]) => `| ${name} | ${value} |`),
  ];
  if (facts.error) lines.push("", "### Error", "", fenced(facts.error));
  if (folder) lines.push("", "The attachments are kept privately for 30 days and are never published here.");
  return lines.join("\n");
}

async function openIssue(token, title, body) {
  const res = await fetch(`https://api.github.com/repos/${REPORT_REPO}/issues`, {
    method: "POST",
    headers: {
      authorization: `Bearer ${token}`,
      accept: "application/vnd.github+json",
      "content-type": "application/json",
      "user-agent": "big-copilot-report",
      "x-github-api-version": "2022-11-28",
    },
    body: JSON.stringify({ title, body, labels: [REPORT_LABEL] }),
    signal: AbortSignal.timeout(GITHUB_TIMEOUT_MS),
  });
  if (res.status !== 201) return null;
  const data = await res.json();
  const number = data && data.number;
  const url = data && data.html_url;
  if (!Number.isSafeInteger(number) || number < 1 || typeof url !== "string" || !REPORT_ISSUE_URL.test(url)) return null;
  return { number, url };
}

async function removeReport(bucket, keys) {
  return !keys.length || retried(() => bucket.delete(keys));
}

async function retried(task) {
  for (let attempt = 0; attempt < REPORT_TRIES; attempt++) {
    if (attempt) await new Promise((resolve) => setTimeout(resolve, 250 * attempt));
    try {
      await task();
      return true;
    } catch {}
  }
  return false;
}

const REPORT_SWEEP_CHECKPOINT = "_bigcopilot-report-sweep-v1.json";
const REPORT_SWEEP_CALLS = 192;
const REPORT_SWEEP_LEASE_MS = 16 * 60 * 1000;

async function sweepReports(bucket, now = Date.now()) {
  let remaining = REPORT_SWEEP_CALLS - 3;
  const saved = await bucket.get(REPORT_SWEEP_CHECKPOINT);
  let state = { version: 2, after: "", folder: null, phase: "scan", cursor: null, partAfter: "", end: false };
  if (saved && saved.size > 8192 && saved.body) await saved.body.cancel();
  if (saved && saved.size <= 8192) {
    let candidate;
    try { candidate = await saved.json(); } catch { /* Repair invalid JSON below. */ }
    if (candidate && candidate.version === 2 && typeof candidate.after === "string"
        && candidate.after.length <= 1024 && ["scan", "validate", "delete"].includes(candidate.phase)
        && (candidate.cursor === null || (typeof candidate.cursor === "string" && candidate.cursor.length <= 4096))
        && typeof candidate.partAfter === "string" && candidate.partAfter.length <= 1024
        && typeof candidate.end === "boolean"
        && (candidate.phase === "scan" || candidate.folder)
        && (!candidate.folder || (typeof candidate.folder.name === "string"
          && candidate.folder.name.length > 0 && candidate.folder.name.length <= 1024
          && !candidate.folder.name.includes("/") && typeof candidate.folder.issue === "boolean"
          && Number.isFinite(candidate.folder.newest)))) state = candidate;
  }
  if (Number.isFinite(state.leaseUntil) && state.leaseUntil > now
      && state.leaseUntil <= now + REPORT_SWEEP_LEASE_MS) return;
  state.leaseUntil = now + REPORT_SWEEP_LEASE_MS;
  const lease = await bucket.put(REPORT_SWEEP_CHECKPOINT, JSON.stringify(state), {
    onlyIf: saved ? {etagMatches: saved.etag} : {etagDoesNotMatch: "*"},
    httpMetadata: {contentType: "application/json"},
  });
  if (!lease) return;
  const call = async (method, ...args) => { remaining--; return bucket[method](...args); };
  const finish = () => { state.folder = null; state.phase = "scan"; state.cursor = null; state.partAfter = ""; };
  let page = null, index = 0;
  try {
    while (remaining >= 4) {
      if (state.phase !== "scan") {
        const prefix = `${state.folder.name}/`;
        const changed = object => object.key === `${prefix}issue.json`
          || (new Date(object.uploaded).getTime() || now) > state.folder.newest;
        let part;
        try {
          part = await call("list", { prefix, ...(state.cursor ? {cursor: state.cursor}
            : {startAfter: state.partAfter || undefined}), limit: 1000 });
        } catch (error) {
          if (!state.cursor) throw error;
          state.cursor = null;
          part = await call("list", { prefix, startAfter: state.partAfter || undefined, limit: 1000 });
        }
        if (part.objects.some(changed)) { finish(); continue; }
        if (state.phase === "delete") {
          if (await call("head", `${prefix}issue.json`)) { finish(); continue; }
          if (part.objects.length) await call("delete", part.objects.map(object => object.key));
        }
        if (part.objects.length) state.partAfter = part.objects.at(-1).key;
        state.cursor = part.truncated && !part.objects.length ? part.cursor : null;
        if (!part.truncated) {
          if (state.phase === "validate") { state.phase = "delete"; state.partAfter = ""; }
          else finish();
        }
        continue;
      }
      if (state.end) {
        state.after = ""; state.end = false; state.cursor = null;
        break;
      }
      if (!page) {
        try {
          page = await call("list", { ...(state.cursor ? { cursor: state.cursor }
            : { startAfter: state.after || undefined }), limit: 1000 });
        } catch (error) {
          if (!state.cursor) throw error;
          state.cursor = null;
          page = await call("list", { startAfter: state.after || undefined, limit: 1000 });
        }
        index = 0;
      }
      if (index === page.objects.length) {
        state.cursor = page.truncated && !page.objects.length ? page.cursor : null;
        if (!page.truncated) {
          state.end = true;
          if (state.folder && !state.folder.issue && now - state.folder.newest > REPORT_SWEEP_AFTER_MS)
            state.phase = "validate";
          else finish();
        }
        page = null;
        continue;
      }
      const object = page.objects[index];
      const cut = object.key.indexOf("/");
      const name = cut < 1 ? null : object.key.slice(0, cut);
      if (name && state.folder && state.folder.name !== name) {
        if (!state.folder.issue && now - state.folder.newest > REPORT_SWEEP_AFTER_MS) {
          state.phase = "validate"; state.cursor = null;
        } else finish();
        continue;
      }
      state.after = object.key;
      state.cursor = null;
      index++;
      if (!name) continue;
      if (!state.folder) state.folder = { name, issue: false, newest: 0 };
      state.folder.issue ||= object.key.slice(cut + 1) === "issue.json";
      state.folder.newest = Math.max(state.folder.newest, new Date(object.uploaded).getTime() || now);
    }
  } finally {
    state.leaseUntil = 0;
    await bucket.put(REPORT_SWEEP_CHECKPOINT, JSON.stringify(state), {
      onlyIf: {etagMatches: lease.etag},
      httpMetadata: { contentType: "application/json" },
    });
  }
}

async function signer(secret) {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  return async (message) => {
    const mac = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(message));
    return [...new Uint8Array(mac)].map((b) => b.toString(16).padStart(2, "0")).join("");
  };
}

function rateIdentity(ip) {
  const raw = String(ip).trim();
  let bare = raw;
  if (bare.startsWith("[")) {
    const end = bare.indexOf("]");
    if (end > 1) bare = bare.slice(1, end);
  }
  const zone = bare.indexOf("%");
  const addr = (zone === -1 ? bare : bare.slice(0, zone)).trim();
  if (isIpv4(addr)) return addr;
  const groups = parseIpv6(addr);
  if (!groups) return raw;
  return ipv4Mapped(groups) || formatIpv6([groups[0], groups[1], groups[2], groups[3], 0, 0, 0, 0]);
}

function isIpv4(addr) {
  const parts = addr.split(".");
  if (parts.length !== 4) return false;
  return parts.every((part) => /^\d{1,3}$/.test(part) && Number(part) <= 255);
}

function parseIpv6(addr) {
  if (!addr) return null;
  let text = addr.toLowerCase();
  if (text.includes("%") || text.includes("[") || text.includes("]")) return null;
  if (text.includes(".")) {
    const v4 = /^(.*:)(\d{1,3}(?:\.\d{1,3}){3})$/.exec(text);
    if (!v4) return null;
    const octets = v4[2].split(".");
    if (octets.some((part) => Number(part) > 255)) return null;
    const high = (Number(octets[0]) << 8) | Number(octets[1]);
    const low = (Number(octets[2]) << 8) | Number(octets[3]);
    text = `${v4[1]}${high.toString(16)}:${low.toString(16)}`;
  }
  const halves = text.split("::");
  if (halves.length > 2) return null;
  const read = (side) => {
    if (side === "") return [];
    const parts = side.split(":");
    if (parts.some((part) => !/^[0-9a-f]{1,4}$/.test(part))) return null;
    return parts.map((part) => parseInt(part, 16));
  };
  const compressed = halves.length === 2;
  const left = read(halves[0]);
  const right = compressed ? read(halves[1]) : [];
  if (left === null || right === null) return null;
  const missing = 8 - left.length - right.length;
  if (compressed ? missing < 1 : missing !== 0) return null;
  return compressed ? [...left, ...Array(missing).fill(0), ...right] : left;
}

function ipv4Mapped(groups) {
  for (let i = 0; i < 5; i++) if (groups[i] !== 0) return null;
  if (groups[5] !== 0xffff) return null;
  return `${groups[6] >> 8}.${groups[6] & 255}.${groups[7] >> 8}.${groups[7] & 255}`;
}

function formatIpv6(groups) {
  let bestStart = -1;
  let bestLen = 0;
  for (let i = 0; i < groups.length; i++) {
    if (groups[i] !== 0) continue;
    let end = i;
    while (end < groups.length && groups[end] === 0) end++;
    if (end - i > bestLen) {
      bestStart = i;
      bestLen = end - i;
    }
    i = end - 1;
  }
  const hex = groups.map((group) => group.toString(16));
  if (bestLen < 2) return hex.join(":");
  return `${hex.slice(0, bestStart).join(":")}::${hex.slice(bestStart + bestLen).join(":")}`;
}

function clientIp(request) {
  const v6 = request.headers.get("CF-Connecting-IPv6");
  const v4 = request.headers.get("CF-Connecting-IP");
  const ip = v4 && PSEUDO_IPV4.test(v4) ? v6 : v4;
  if (ip) return ip;
  if (LOCAL_HOSTS.has(new URL(request.url).hostname)) return LOCAL_FALLBACK_IP;
  return null;
}

async function readJson(request, origin, maxBytes = MAX_BODY_BYTES) {
  if (request.headers.get("Origin") !== origin) return null;
  const type = (request.headers.get("Content-Type") || "").split(";")[0].trim().toLowerCase();
  if (type !== "application/json" || !request.body) return null;
  const raw = await readCapped(request.body, maxBytes);
  if (!raw) return json({ error: "Request too large" }, 413);
  try {
    return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(raw));
  } catch {
    return null;
  }
}

async function readCapped(body, limit) {
  const reader = body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const raw = new Uint8Array(size);
  let offset = 0;
  for (const chunk of chunks) {
    raw.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return raw;
}
