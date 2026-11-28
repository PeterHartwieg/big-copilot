'use strict';

const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const ROOT = path.join(__dirname, '..');
const PY = process.env.PYTHON || 'python';

const UI_LANGS = JSON.parse(/const TT_LANGS = (\[[^\]]*\]);/
  .exec(fs.readFileSync(path.join(ROOT, 'web', 'i18n.js'), 'utf8'))[1]);

let table = null;
function sources(){
  const files = ['tools/i18n.py', 'ba_dashboard.py', 'ba_alerts.py', 'build_web.py', 'tools/wiki_sample.json'];
  for (const dir of ['template', 'web']) {
    for (const name of fs.readdirSync(path.join(ROOT, dir))) {
      if (dir === 'template' || name.endsWith('.js')) files.push(`${dir}/${name}`);
    }
  }
  return files.sort().map(f => {
    try { const st = fs.statSync(path.join(ROOT, f)); return `${f}:${st.size}:${st.mtimeMs}`; } catch (e) { return `${f}:-`; }
  }).join('|');
}
function catalogue(){
  if (table) return table;
  const cache = path.join(require('node:os').tmpdir(),
    `big-copilot-i18n-${require('node:crypto').createHash('sha1').update(ROOT).digest('hex').slice(0, 12)}.json`);
  let sig = null;
  try {
    sig = sources();
    const kept = JSON.parse(fs.readFileSync(cache, 'utf8'));
    if (kept.sig === sig) return (table = kept.table);
  } catch (e) {}
  const out = spawnSync(PY, [path.join('tools', 'i18n.py'), 'extract'], {cwd: ROOT, maxBuffer: 16 * 1024 * 1024});
  if (out.status !== 0) {
    throw new Error(`tools/i18n.py extract failed (${out.error ? out.error.message : `exit ${out.status}`}): ${out.stderr}`);
  }
  table = JSON.parse(out.stdout.toString('utf8'));
  try {
    if (sig) { const part = `${cache}.${process.pid}`; fs.writeFileSync(part, JSON.stringify({sig, table})); fs.renameSync(part, cache); }
  } catch (e) {}
  return table;
}

function useCatalogue(t){ table = t; }

function english(key){
  const t = catalogue();
  if (typeof t[key] === 'string') return t[key];
  if (typeof t[`${key}_other`] === 'string') return {one: t[`${key}_one`], other: t[`${key}_other`]};
  throw new Error(`no catalogue key ${JSON.stringify(key)}`);
}

const ttEnglishOf = (base, params) => i18n().ttEnglish(base, params);

let runtime = null;
function i18n(){
  if (runtime) return runtime;
  const ctx = {Intl, console, document: undefined, window: undefined, localStorage: undefined};
  vm.createContext(ctx);
  const src = fs.readFileSync(path.join(ROOT, 'web', 'i18n.js'), 'utf8');
  vm.runInContext(src + '\n;globalThis.__tt = {ttText, ttEnglish};', ctx);
  runtime = ctx.__tt;
  return runtime;
}

function en(key, params = {}, {cap = false} = {}){
  const s = i18n().ttText(key, english(key), params);
  return cap ? s.replace(/^./, c => c.toUpperCase()) : s;
}

function enBetween(key, a, b, params = {}){
  const base = english(key);
  const t = typeof base === 'object' ? ttEnglishOf(base, params) : base;
  const from = a === null ? 0 : t.indexOf(`{${a}}`) + `{${a}}`.length;
  const to = b === null ? t.length : t.indexOf(`{${b}}`, from);
  if ((a !== null && from < `{${a}}`.length) || to < 0) throw new Error(`${key} has no {${a}} … {${b}}`);
  return t.slice(from, to).replace(/\{[^{}]*\}/g, '');
}

const escape = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const PLACEHOLDER = /\{(\w+)(?::([^{}]+))?\}/g;

function enRe(key, params = {}, {flags = '', anchor = null, text = false, cap = false} = {}){
  const base = english(key);
  const counted = typeof params.n === 'number';
  const patterns = [];
  params = Object.fromEntries(Object.entries(params).map(([k, v]) =>
    v instanceof RegExp ? [k, `\u0003${patterns.push(v.source) - 1}\u0003`] : [k, v]));
  const templates = typeof base === 'object'
    ? (counted ? [ttEnglishOf(base, params)] : [base.one, base.other])
    : [base];
  let forms = templates.map(t => i18n().ttText(key,
    text ? t.replace(/<[^>]*>/g, '') : t.replace(/<[^>]*>/g, tag => `\u0001${tag}\u0002`), params));
  if (cap) forms = forms.map(f => f.replace(/^((?:\u0001[^\u0002]*\u0002)*)(.)/, (m, tags, c) => tags + c.toUpperCase()));
  forms = [...new Set(forms)];
  const plain = s => {
    let src = '', last = 0;
    for (const m of s.matchAll(PLACEHOLDER)) {
      src += escape(s.slice(last, m.index)) + '.+?';
      last = m.index + m[0].length;
    }
    return src + escape(s.slice(last));
  };
  const one = s => s.split(/\u0001([^\u0002]*)\u0002/).map((part, i) => i % 2 ? `(?:${escape(part)})?` : plain(part)).join('');
  let src = forms.length > 1 ? `(?:${forms.map(one).join('|')})` : one(forms[0]);
  src = src.replace(/\u0003(\d+)\u0003/g, (m, i) => `(?:${patterns[Number(i)]})`);
  if (anchor === 'start' || anchor === 'full') src = '^' + src;
  if (anchor === 'full') src += '$';
  return new RegExp(src, flags);
}

const textRe = (key, params = {}, options = {}) => enRe(key, params, {...options, text: true});
const enText = (key, params = {}) => en(key, params).replace(/<[^>]*>/g, '');

function wire(row, field){
  const w = row && row.i18n && row.i18n[field];
  assert.ok(Array.isArray(w), `${field} carries no i18n wire: ${JSON.stringify(row && row[field])}`);
  return w;
}

const ANY = Symbol('any message param');
const msgParam = key => ({[ANY]: key});

function checkParams(got, want, where){
  for (const [name, value] of Object.entries(want)) {
    assert.ok(got && Object.prototype.hasOwnProperty.call(got, name), `${where}: no param ${name} in ${JSON.stringify(got)}`);
    if (value && typeof value === 'object' && value[ANY]) {
      const m = got[name] && got[name].m;
      assert.ok(Array.isArray(m), `${where}: param ${name} is not a message: ${JSON.stringify(got[name])}`);
      assert.equal(m[0], value[ANY], `${where}: param ${name}`);
    } else {
      assert.deepEqual(got[name], value, `${where}: param ${name}`);
    }
  }
}

function assertMsg(row, field, key, params = {}){
  const [k, p] = wire(row, field);
  assert.equal(k, key, `${field}: ${JSON.stringify(row[field])}`);
  checkParams(p, params, `${field} ${key}`);
  return p;
}

function findMsg(w, key){
  if (!w || typeof w !== 'object') return null;
  if (Array.isArray(w) && typeof w[0] === 'string' && w.length >= 1 && (w[1] === undefined || typeof w[1] === 'object')) {
    if (w[0] === key) return w;
    return findMsg(w[1], key);
  }
  if (Array.isArray(w)) {
    for (const x of w) { const f = findMsg(x, key); if (f) return f; }
    return null;
  }
  if (Array.isArray(w.m)) return findMsg(w.m, key);
  for (const v of Object.values(w)) { const f = findMsg(v, key); if (f) return f; }
  return null;
}

module.exports = {UI_LANGS, catalogue, useCatalogue, english, en, enBetween, enText, enRe, textRe, escapeRe: escape, wire, assertMsg, msgParam, findMsg};
