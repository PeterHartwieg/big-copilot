const TT_EMBED = /*__UI_TABLE__*/null;
const TT_SITE = /*__TT_SITE__*/false;
const TT_CATALOGUES = /*__TT_CATALOGUES__*/null;
const TT_KEY = "ba_dash_names";
const TT_LANGS = ["en", "de", "es", "fr", "it", "pt", "tr", "ru", "ko"];
const TT_NUM_LOCALES = {en: "en-US", de: "de-DE", es: "es-ES", fr: "fr-FR", it: "it-IT", pt: "pt-BR", tr: "tr-TR",
                        ru: "ru-RU", ko: "ko-KR"};
const TT_SPEC = /\{(\w+)(?::([^{}]+))?\}/g;
const TT_TOKEN = /⟦(ba:[^⟧|\s]+)(?:\|([^⟧]*))?⟧/g;
const TT_EN = Symbol("english text");
const TT_ATTRS = [["data-tt-title", "title"], ["data-tt-aria-label", "aria-label"],
  ["data-tt-placeholder", "placeholder"], ["data-tt-tip", "data-tip"]];
const TT_SELECTOR = "[data-tt]," + TT_ATTRS.map(([a]) => `[${a}]`).join(",");
const TT_WAIT_MS = 400;

let ttLang = "en", ttTable = null, ttSeq = 0, ttWant = "en";
const ttListeners = [];
const ttRules = new Map();
const ttOrig = typeof WeakMap === "function" ? new WeakMap() : new Map();

const ttOwn = (o, k) => !!o && Object.prototype.hasOwnProperty.call(o, k);
const ttKnown = lang => TT_LANGS.includes(lang);
const ttNumLocale = () => TT_NUM_LOCALES[ttLang] || "en-US";
function ttCategory(lang, n){
  if(!ttRules.has(lang)){
    let r;
    try{ r = new Intl.PluralRules(lang); }catch(e){ r = new Intl.PluralRules("en"); }
    ttRules.set(lang, r);
  }
  return ttRules.get(lang).select(Number.isFinite(n) ? n : 0);
}
function ttNum(v, opts){
  try{ if(typeof num === "function") return num(v, opts); }catch(e){}
  return new Intl.NumberFormat(ttNumLocale(), opts).format(Number(v));
}
function ttDay(d){
  switch(((Math.trunc(Number(d)) % 7) + 7) % 7){
    case 0: return tt("day.0", "Sunday");
    case 1: return tt("day.1", "Monday");
    case 2: return tt("day.2", "Tuesday");
    case 3: return tt("day.3", "Wednesday");
    case 4: return tt("day.4", "Thursday");
    case 5: return tt("day.5", "Friday");
    default: return tt("day.6", "Saturday");
  }
}
function ttFormat(v, spec){
  if(v && typeof v === "object" && Array.isArray(v.m)) return ttWire(v.m);
  if(spec === "day") return ttDay(v);
  if(typeof v !== "number") return String(v ?? "");
  if(!spec) return ttLang === "en" ? String(v) : ttNum(v, {useGrouping: false, maximumFractionDigits: 3});
  if(spec === ",") return ttNum(v);
  if(spec === "$") return (v < 0 ? "-" : "") + "$" + ttNum(Math.round(Math.abs(v)));
  if(spec === "$c"){
    const a = Math.abs(v), s = v < 0 ? "-" : "";
    if(a >= 1e6){
      const d = a >= 1e7 ? 1 : 2;
      return s + "$" + ttNum(a / 1e6, {minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: false}) + "M";
    }
    if(a >= 1e3) return s + "$" + ttNum(Math.round(a / 1e3), {useGrouping: false}) + "k";
    return s + "$" + ttNum(Math.round(a), {useGrouping: false});
  }
  const fixed = /^(,)?\.(\d)f$/.exec(spec);
  if(fixed){
    const d = Number(fixed[2]);
    return ttNum(v, {minimumFractionDigits: d, maximumFractionDigits: d, useGrouping: !!fixed[1]});
  }
  return String(v);
}
const ttNamesIn = s => [...String(s).matchAll(TT_SPEC)].map(m => m[1]);
const ttFits = (s, p) => ttNamesIn(s).every(name => ttOwn(p, name));
const ttFill = (s, p) => String(s).replace(TT_SPEC, (m, name, spec) => ttOwn(p, name) ? ttFormat(p[name], spec) : m);
function ttLookup(key, p){
  const T = ttTable;
  if(!T) return null;
  if(typeof T[key] === "string") return T[key];
  const cat = ttCategory(ttLang, Number(p.n));
  const s = ttOwn(T, `${key}_${cat}`) ? T[`${key}_${cat}`] : T[`${key}_other`];
  return typeof s === "string" ? s : null;
}
function ttEnglish(en, p){
  if(en && typeof en === "object"){
    const cat = ttCategory("en", Number(p.n));
    return String(ttOwn(en, cat) ? en[cat] : en.other ?? "");
  }
  return String(en ?? "");
}
function ttNames(s){
  if(s.indexOf("⟦") < 0) return s;
  try{
    if(typeof gnString === "function")
      return gnString(s, gnTable, ((typeof dataEn === "function" && dataEn()) || {}).names || {});
  }catch(e){}
  return s.replace(TT_TOKEN, (m, key, english) => english || key);
}
function tt(key, en, params){ return ttText(key, en, params); }
function ttText(key, en, params){
  const p = params || {};
  let s = ttLookup(key, p);
  if(s === null || !ttFits(s, p)) s = ttEnglish(en, p);
  return ttNames(ttFill(s, p));
}
function ttWire(w, english){
  const key = w[0], p = (w[1] && typeof w[1] === "object") ? w[1] : {};
  const en = english ?? w[2] ?? "";
  if(!ttTable) return String(en);
  const s = ttLookup(key, p);
  if(s === null || !ttFits(s, p)) return String(en);
  return ttNames(ttFill(s, p));
}
function enOf(row, field){
  const en = row && row[TT_EN];
  return en && ttOwn(en, field) ? en[field] : row ? row[field] : undefined;
}
function ttPayload(v){
  if(!ttTable || !v || typeof v !== "object") return v;
  if(Array.isArray(v)){ v.forEach(ttPayload); return v; }
  const wires = v.i18n;
  if(wires && typeof wires === "object" && !Array.isArray(wires)){
    let en = null;
    for(const f of Object.keys(wires)){
      if(!Array.isArray(wires[f]) || typeof v[f] !== "string") continue;
      const s = ttWire(wires[f], v[f]);
      if(s === v[f]) continue;
      if(!en){
        en = v[TT_EN] || (v[TT_EN] = {});
      }
      if(!ttOwn(en, f)) en[f] = v[f];
      v[f] = s;
    }
  }
  for(const k of Object.keys(v)) if(k !== "i18n") ttPayload(v[k]);
  return v;
}
function ttOrigOf(el){
  let rec = ttOrig.get(el);
  if(!rec){ rec = {attrs: {}}; ttOrig.set(el, rec); }
  return rec;
}
function tApply(root){
  if(typeof document === "undefined") return;
  root = root || document;
  if(!root.querySelectorAll) return;
  const els = [...root.querySelectorAll(TT_SELECTOR)];
  if(root.matches && root.matches(TT_SELECTOR)) els.unshift(root);
  for(const el of els){
    const rec = ttOrigOf(el);
    const key = el.getAttribute("data-tt");
    if(key && !(el.children && el.children.length)){
      if(rec.text === undefined) rec.text = el.textContent;
      const want = ttTable ? ttText(key, rec.text) : rec.text;
      if(el.textContent !== want) el.textContent = want;
    }
    for(const [a, target] of TT_ATTRS){
      const k = el.getAttribute(a);
      if(!k) continue;
      if(!ttOwn(rec.attrs, target)) rec.attrs[target] = el.getAttribute(target);
      const en = rec.attrs[target];
      if(en === null) continue;
      const want = ttTable ? ttText(k, en) : en;
      if(el.getAttribute(target) !== want) el.setAttribute(target, want);
    }
  }
}
function ttWhenDom(fn){
  if(typeof document !== "undefined" && document.readyState === "loading")
    document.addEventListener("DOMContentLoaded", fn, {once: true});
  else fn();
}
function setUiLocale(lang){
  const code = ttKnown(lang) ? lang : "en";
  try{ document.documentElement.lang = code; }catch(e){}
  return TT_NUM_LOCALES[code] || "en-US";
}
function ttOnChange(fn){ if(typeof fn === "function") ttListeners.push(fn); }
function ttSetTable(lang, table){
  ttLang = lang || "en";
  ttWant = ttLang;
  ttTable = ttLang !== "en" && table && typeof table === "object" && Object.keys(table).length ? table : null;
  if(!ttTable) ttLang = "en";
  setUiLocale(ttLang);
  ttWhenDom(() => { tApply(); ttContributionLinks(); });
  ttListeners.slice().forEach(fn => { try{ fn(ttLang); }catch(e){ console.error(e); } });
}
const ttTables = new Map();
function ttLoad(lang){
  if(ttTables.has(lang)) return ttTables.get(lang);
  const v = encodeURIComponent((typeof window !== "undefined" && window.LEDGER_BUILD) || "");
  const got = fetch(`${TT_SITE ? "/" : ""}i18n/${encodeURIComponent(lang)}.json${v ? `?v=${v}` : ""}`)
    .then(r => { if(!r.ok) throw new Error(`i18n/${lang}.json: ${r.status}`); return r.json(); });
  ttTables.set(lang, got);
  got.catch(() => ttTables.delete(lang));
  return got;
}
function ttKeepsMarkup(text, markup = []){
  const tag = /<[^<>]*>/g;
  if(!Array.isArray(markup) || text.replace(tag, "").includes("<")) return false;
  const pieces = text.match(tag) || [], want = [...markup].sort(), got = [...pieces].sort();
  if(got.length !== want.length || got.some((p, i) => p !== want[i])) return false;
  const open = [];
  for(const piece of pieces){
    const m = /^<(\/?)([a-z][a-z\d]*)(?=[\s>/])/i.exec(piece);
    if(!m) return false;
    const name = m[2].toLowerCase();
    if(name === "br") continue;
    if(!m[1]) open.push(name);
    else if(open.pop() !== name) return false;
  }
  return !open.length;
}
function ttCommunityValid(text, rule){
  if(typeof text !== "string" || !text.trim() || !rule || [...text].length > Math.min(rule.maxLength || 2000, 2000)) return false;
  if(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f]/.test(text)
    || /&(?:#(?:x[\da-f]+|\d+);?|[a-z][a-z\d]+;|lt|gt|amp|quot|(?:apos|nbsp)(?![a-z\d]))/i.test(text)
    || !ttKeepsMarkup(text, rule.markup)
    || /[{}]/.test(text.replace(TT_SPEC, ""))) return false;
  const tokens = new Set([...text.matchAll(TT_SPEC)].map(m => `${m[1]}:${m[2] || ""}`));
  return Array.isArray(rule.allowed) && Array.isArray(rule.required)
    && [...tokens].every(t => rule.allowed.includes(t))
    && rule.required.every(group => Array.isArray(group) && group.some(t => tokens.has(t)));
}
function ttCommunityMerge(lang, bundled, manifest, overlay){
  if(manifest?.schemaVersion !== 1 || manifest.lang !== lang || overlay?.schemaVersion !== 1 || overlay.lang !== lang) return bundled;
  const merged = {...bundled};
  for(const [key, row] of Object.entries(overlay.translations || {})){
    const entry = ttOwn(manifest.entries, key) ? manifest.entries[key] : null;
    if(entry && row && row.sourceVersion === entry.sourceVersion && ttCommunityValid(row.text, entry.validation)) merged[key] = row.text;
  }
  return merged;
}
async function ttLoadCommunity(lang, bundled, seq){
  if(!TT_SITE || lang === "en") return;
  const v = encodeURIComponent((typeof window !== "undefined" && window.LEDGER_BUILD) || "");
  const read = async url => { const r = await fetch(url); if(!r.ok) throw new Error("translation overlay unavailable"); return r.json(); };
  try{
    const overlay = await read(`/api/translations/overlay?lang=${encodeURIComponent(lang)}`);
    if(seq !== ttSeq || !Object.keys(overlay?.translations || {}).length) return;
    const manifest = await read(`/translations/${encodeURIComponent(lang)}.manifest.json${v ? `?v=${v}` : ""}`);
    if(seq !== ttSeq || !TT_CATALOGUES?.[lang] || manifest.revision !== TT_CATALOGUES[lang]) return;
    const merged = ttCommunityMerge(lang, bundled, manifest, overlay);
    if(Object.keys(merged).some(key => merged[key] !== bundled?.[key])) ttSetTable(lang, merged);
  }catch(e){ /* Bundled wording stays usable when the API or manifest is unavailable. */ }
}
function ttContributionLinks(){
  if(!TT_SITE || typeof document === "undefined") return;
  let lang = ttLang;
  try{ if(typeof gnLang === "string") lang = gnLang; }catch(e){}
  if(!ttKnown(lang)) lang = "en";
  document.querySelectorAll("[data-translate-link]").forEach(a => a.setAttribute("href", `/translate/${lang === "en" ? "" : `?lang=${encodeURIComponent(lang)}`}`));
}
async function setUiLang(lang){
  if(!ttKnown(lang)) lang = "en";
  const seq = ++ttSeq;
  ttWant = lang;
  let table = null;
  if(lang !== "en"){
    try{ table = await ttLoad(lang); }catch(e){ if(seq === ttSeq) ttWant = ttLang; return false; }
  }
  if(seq !== ttSeq) return false;
  ttSetTable(lang, table);
  ttLoadCommunity(lang, table || {}, seq);
  return true;
}
function ttStored(){
  if(!TT_SITE) return "";
  try{ return localStorage.getItem(TT_KEY) || ""; }catch(e){ return ""; }
}
(function ttBoot(){
  if(typeof document === "undefined" || typeof location === "undefined") return;
  let want = null;
  try{ want = new URLSearchParams(location.search).get("ui"); }catch(e){}
  if(TT_EMBED && TT_EMBED.lang && TT_EMBED.table && want !== "en"){
    ttSetTable(TT_EMBED.lang, TT_EMBED.table);
    return;
  }
  if(!want) want = ttStored();
  if(!want || want === "en" || !ttKnown(want)) return;
  const html = document.documentElement;
  html.classList.add("tt-wait");
  try{
    const style = document.createElement("style");
    style.textContent = "html.tt-wait body{visibility:hidden}";
    (document.head || html).appendChild(style);
  }catch(e){}
  const show = () => html.classList.remove("tt-wait");
  const timer = setTimeout(show, TT_WAIT_MS);
  setUiLang(want).finally(() => { clearTimeout(timer); ttWhenDom(show); });
})();
