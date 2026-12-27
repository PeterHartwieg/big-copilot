import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync, realpathSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import { selectPython } from './verify.mjs';

export const ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
export const INVENTORY = 'tools/comment_excuses.tsv';
export const HEADER = 'path\tline\tcategory\tfingerprint';
export const CATEGORIES = ['workaround', 'known-gap', 'todo', 'temporary', 'skipped', 'imperfect-choice'];
export const EXCLUDED = ['mockup/', 'tests/fixtures/', 'web/fonts/', 'web/pyodide/'];
export const MESSAGE = 'no code comments; fix the problem or open an issue.';

const BY_NAME = { '.gitignore': 'ignore', '.ignore': 'ignore', '.gitattributes': 'ignore', '.assetsignore': 'ignore', _headers: 'ignore', _redirects: 'ignore' };
const BY_EXTENSION = {
  '.py': 'python', '.js': 'js', '.cjs': 'js', '.mjs': 'js', '.cs': 'csharp', '.rs': 'rust', '.html': 'html', '.css': 'css',
  '.sql': 'sql', '.ps1': 'powershell', '.sh': 'shell', '.yml': 'yaml', '.yaml': 'yaml', '.jsonc': 'jsonc', '.toml': 'toml',
};
const SOURCE_TYPES = { '.mjs': ['module'], '.cjs': ['commonjs'] };

export function languageOf(file) {
  if (EXCLUDED.some(prefix => file.startsWith(prefix))) return null;
  const base = path.posix.basename(file);
  return BY_NAME[base] || BY_EXTENSION[path.posix.extname(base)] || null;
}

const SLOT = /^__[A-Z0-9_]+__$/;
const LICENSE = /^\s*(?:!\s*)?(?:@license|@preserve|copyright\b)/i;

function jsDirective(type, value) {
  if (type === 'Shebang') return true;
  if (/^\s*eslint-(?:disable|enable)(?:-next-line|-line)?(?:\s|$)/.test(value)) return true;
  if (/^\s*@ts-(?:check|nocheck|ignore|expect-error)\b/.test(value)) return true;
  if (/^\s*@vitest-environment\s+\S+\s*$/.test(value)) return true;
  if (type === 'Line') return /^\/\s*<reference\s[^>]*\/>\s*$/.test(value);
  return SLOT.test(value) || LICENSE.test(value) || /^\s*[#@]__(?:PURE|NO_SIDE_EFFECTS)__\s*$/.test(value)
    || /^\s*eslint(?:-env)?\s+\S/.test(value)
    || /^\s*globals?\s+[\w$]+(?:\s*:\s*\w+)?(?:\s*,\s*[\w$]+(?:\s*:\s*\w+)?)*\s*$/.test(value);
}

let linter;
function jsComments(text, sourceTypes = ['module', 'commonjs', 'script']) {
  if (!linter) {
    const require = createRequire(path.join(ROOT, 'package.json'));
    linter = new (require('eslint').Linter)({ configType: 'flat' });
  }
  let failure;
  for (const sourceType of sourceTypes) {
    let comments = null;
    const plugin = { rules: { all: { meta: {}, create: context => ({ Program() { comments = context.sourceCode.getAllComments(); } }) } } };
    const messages = linter.verify(text, [{ languageOptions: { ecmaVersion: 'latest', sourceType }, plugins: { comments: plugin }, rules: { 'comments/all': 'error' } }], 'scan.js');
    failure = messages.find(message => message.fatal);
    if (!failure) return comments.map(c => ({ start: c.range[0], end: c.range[1], directive: jsDirective(c.type, c.value) }));
  }
  throw new Error(`line ${failure.line}: ${failure.message}`);
}

function blockEnd(text, i, close) {
  const end = text.indexOf(close, i);
  return end < 0 ? text.length : end + close.length;
}

function lineEnd(text, i) {
  const end = text.indexOf('\n', i);
  return end < 0 ? text.length : end;
}

function quoted(text, i, quote, { escape = '\\', doubled = false } = {}) {
  let j = i + 1;
  while (j < text.length) {
    const c = text[j];
    if (escape && c === escape) j += 2;
    else if (c === quote && doubled && text[j + 1] === quote) j += 2;
    else if (c === quote) return j + 1;
    else j++;
  }
  return j;
}

function cssComments(text) {
  const out = [];
  for (let i = 0; i < text.length;) {
    const c = text[i];
    if (c === '"' || c === "'") i = quoted(text, i, c);
    else if (c === '/' && text[i + 1] === '*') {
      const end = blockEnd(text, i + 2, '*/');
      const value = text.slice(i + 2, end - 2);
      out.push({ start: i, end, directive: SLOT.test(value) || LICENSE.test(value) });
      i = end;
    } else i++;
  }
  return out;
}

function htmlComments(text) {
  const out = [];
  const lower = text.toLowerCase();
  const shift = offset => unit => ({ ...unit, start: unit.start + offset, end: unit.end + offset });
  for (let i = 0; i < text.length;) {
    if (text.startsWith('<!--', i)) {
      const end = blockEnd(text, i + 4, '-->');
      const value = text.slice(i + 4, end - 3);
      out.push({ start: i, end, directive: SLOT.test(value) || /^\[if\s[\s\S]*\]$|^\s*<!\[endif\]\s*$|^\[endif\]$/.test(value) });
      i = end;
    } else if (text[i] === '<' && /[a-z]/i.test(text[i + 1] || '')) {
      const tag = /^<([a-z][\w-]*)/i.exec(text.slice(i, i + 64))[1].toLowerCase();
      let j = i + 1 + tag.length, quote = null, previous = '';
      for (; j < text.length; j++) {
        const c = text[j];
        if (quote) { if (c === quote) quote = null; }
        else if ((c === '"' || c === "'") && previous === '=') quote = c;
        else if (c === '>') break;
        if (!/\s/.test(c)) previous = c;
      }
      const attributes = text.slice(i + 1 + tag.length, j);
      j++;
      if (tag === 'script' || tag === 'style') {
        const close = lower.indexOf(`</${tag}`, j);
        const stop = close < 0 ? text.length : close;
        const body = text.slice(j, stop);
        const type = /\btype\s*=\s*["']?([^"'\s>]+)/i.exec(attributes)?.[1]?.toLowerCase();
        if (tag === 'style') out.push(...cssComments(body).map(shift(j)));
        else if (!type || type === 'module' || /^(?:text|application)\/(?:java|ecma)script$/.test(type)) {
          out.push(...jsComments(body, type === 'module' ? ['module'] : ['script']).map(shift(j)));
        }
        i = stop;
      } else i = j;
    } else i++;
  }
  return out;
}

function csharpComments(text) {
  const out = [];
  let i = 0;
  const string = () => {
    let j = i, dollars = 0, verbatim = false;
    while (text[j] === '$' || text[j] === '@') { if (text[j] === '$') dollars++; else verbatim = true; j++; }
    if (text[j] !== '"') { i = j > i ? j : i + 1; return; }
    let quotes = 0;
    while (text[j + quotes] === '"') quotes++;
    if (!verbatim && quotes >= 3) {
      const close = '"'.repeat(quotes);
      j += quotes;
      while (j < text.length && !text.startsWith(close, j)) {
        if (dollars && text[j] === '{') {
          let run = 0;
          while (text[j + run] === '{') run++;
          if (run >= dollars) { i = j + run; code(dollars); j = i; } else j += run;
        } else j++;
      }
      i = Math.min(text.length, j + quotes);
      return;
    }
    j++;
    while (j < text.length) {
      const c = text[j];
      if (!verbatim && c === '\\') j += 2;
      else if (c === '"' && verbatim && text[j + 1] === '"') j += 2;
      else if (c === '"') { j++; break; }
      else if (dollars && c === '{' && text[j + 1] === '{') j += 2;
      else if (dollars && c === '{') { i = j + 1; code(1); j = i; }
      else j++;
    }
    i = j;
  };
  const code = (hole = 0) => {
    let depth = 0;
    while (i < text.length) {
      const c = text[i], d = text[i + 1];
      if (c === '/' && d === '/') { const end = lineEnd(text, i); out.push({ start: i, end, directive: false }); i = end; }
      else if (c === '/' && d === '*') { const end = blockEnd(text, i + 2, '*/'); out.push({ start: i, end, directive: false }); i = end; }
      else if (c === "'") i = quoted(text, i, "'");
      else if (c === '"' || ((c === '$' || c === '@') && /[$@"]/.test(d || ''))) string();
      else if (!hole) i++;
      else if ('([{'.includes(c)) { depth++; i++; }
      else if (depth && ')]}'.includes(c)) { depth--; i++; }
      else if (c === '}') { i += hole; return; }
      else if (!depth && c === ':' && d === ':') i += 2;
      else if (!depth && c === ':') { const close = text.indexOf('}', i); i = close < 0 ? text.length : close + hole; return; }
      else i++;
    }
  };
  code();
  return out;
}

function rustComments(text) {
  const out = [];
  for (let i = 0; i < text.length;) {
    const c = text[i], d = text[i + 1];
    if (c === '/' && d === '/') {
      const end = lineEnd(text, i);
      out.push({ start: i, end, directive: false });
      i = end;
    } else if (c === '/' && d === '*') {
      let depth = 1, j = i + 2;
      while (j < text.length && depth > 0) {
        if (text[j] === '/' && text[j + 1] === '*') { depth++; j += 2; }
        else if (text[j] === '*' && text[j + 1] === '/') { depth--; j += 2; }
        else j++;
      }
      out.push({ start: i, end: j, directive: false });
      i = j;
    } else if ((c === 'r' || (c === 'b' && d === 'r') || (c === 'c' && d === 'r'))
        && (i === 0 || !/[A-Za-z0-9_]/.test(text[i - 1]))) {
      let j = i + (c === 'r' ? 1 : 2);
      let hashes = 0;
      while (text[j] === '#') { hashes++; j++; }
      if (text[j] === '"') {
        const close = '"' + '#'.repeat(hashes);
        i = blockEnd(text, j + 1, close);
      } else {
        i++;
      }
    } else if (c === '"') {
      i = quoted(text, i, '"');
    } else if (c === "'") {
      if (d === '\\') {
        i = quoted(text, i, "'");
      } else if (d && text[i + 2] === "'") {
        i += 3;
      } else {
        i++;
      }
    } else {
      i++;
    }
  }
  return out;
}

function sqlComments(text) {
  const out = [];
  for (let i = 0; i < text.length;) {
    const c = text[i], d = text[i + 1];
    if (c === "'" || c === '"') i = quoted(text, i, c, { escape: null, doubled: true });
    else if (c === '-' && d === '-') { const end = lineEnd(text, i); out.push({ start: i, end, directive: false }); i = end; }
    else if (c === '/' && d === '*') { const end = blockEnd(text, i + 2, '*/'); out.push({ start: i, end, directive: false }); i = end; }
    else i++;
  }
  return out;
}

const WORD_START = /[\s;&|()]/;

function shellComments(text, base = 0) {
  const out = [];
  const heredocs = [];
  for (let i = 0; i < text.length;) {
    const c = text[i];
    if (c === '\n') {
      i++;
      while (heredocs.length) {
        const { tag, strip } = heredocs.shift();
        for (;;) {
          if (i >= text.length) break;
          const end = lineEnd(text, i);
          const line = text.slice(i, end);
          i = end + 1;
          if ((strip ? line.replace(/^\t+/, '') : line) === tag) break;
        }
      }
    } else if (c === '\\') i += 2;
    else if (c === "'") i = quoted(text, i, "'", { escape: null });
    else if (c === '"') i = quoted(text, i, '"');
    else if (c === '<' && text[i + 1] === '<' && text[i + 2] !== '<') {
      const m = /^<<(-?)\s*(['"]?)([\w-]+)\2/.exec(text.slice(i, i + 80));
      if (m) { heredocs.push({ tag: m[3], strip: m[1] === '-' }); i += m[0].length; } else i += 2;
    } else if (c === '#' && (i === 0 || WORD_START.test(text[i - 1]))) {
      const end = lineEnd(text, i);
      const value = text.slice(i, end);
      out.push({ start: base + i, end: base + end, directive: (base + i === 0 && value.startsWith('#!')) || /^#\s*shellcheck\s/.test(value) });
      i = end;
    } else i++;
  }
  return out;
}

function powershellComments(text) {
  const out = [];
  for (let i = 0; i < text.length;) {
    const c = text[i];
    if (c === '@' && (text[i + 1] === '"' || text[i + 1] === "'") && /^\r?\n/.test(text.slice(i + 2, i + 4))) {
      const close = text.indexOf(`\n${text[i + 1]}@`, i + 2);
      i = close < 0 ? text.length : close + 3;
    } else if (c === "'") i = quoted(text, i, "'", { escape: null, doubled: true });
    else if (c === '"') i = quoted(text, i, '"', { escape: '`', doubled: true });
    else if (c === '`') i += 2;
    else if (c === '<' && text[i + 1] === '#') {
      const end = blockEnd(text, i + 2, '#>');
      out.push({ start: i, end, directive: /^<#\s*\.(?:SYNOPSIS|DESCRIPTION)\b/.test(text.slice(i, end)) });
      i = end;
    } else if (c === '#' && (i === 0 || /[\s;({})]/.test(text[i - 1]))) {
      const end = lineEnd(text, i);
      out.push({ start: i, end, directive: /^#requires\s/i.test(text.slice(i, end)) });
      i = end;
    } else i++;
  }
  return out;
}

function tomlComments(text) {
  const out = [];
  for (let i = 0; i < text.length;) {
    const c = text[i];
    if (text.startsWith('"""', i) || text.startsWith("'''", i)) i = blockEnd(text, i + 3, text.slice(i, i + 3));
    else if (c === '"') i = quoted(text, i, '"');
    else if (c === "'") i = quoted(text, i, "'", { escape: null });
    else if (c === '#') { const end = lineEnd(text, i); out.push({ start: i, end, directive: false }); i = end; }
    else i++;
  }
  return out;
}

function yamlComments(text) {
  const out = [];
  let block = null;
  const flush = stop => {
    if (block?.shell && block.from !== null) out.push(...shellComments(text.slice(block.from, stop), block.from));
    block = null;
  };
  let quote = null, flow = 0, plainIndent = null, pending = null;
  for (let start = 0; start < text.length;) {
    const end = lineEnd(text, start);
    const line = text.slice(start, end);
    const indent = line.length - line.trimStart().length;
    const continued = quote !== null;
    if (!continued && !flow && block && (!line.trim() || indent > block.indent)) {
      if (block.from === null && line.trim()) block.from = start;
      start = end + 1;
      continue;
    }
    if (!continued) flush(start);
    const marker = !continued && /^(?:---|\.\.\.)(?:\s|$)/.test(line);
    if (marker) { plainIndent = null; pending = null; flow = 0; }
    if (plainIndent !== null && line.trim() && indent <= plainIndent) plainIndent = null;
    let plain = plainIndent !== null;
    let owner = plain ? plainIndent : pending ?? indent - 1, token = owner, open = null;
    for (let i = marker ? 3 : 0; i < line.length; i++) {
      const c = line[i];
      const spaced = i + 1 >= line.length || /\s/.test(line[i + 1]);
      if (quote) {
        if (quote === "'" && c === "'" && line[i + 1] === "'") i++;
        else if (quote === '"' && c === '\\') i++;
        else if (c === quote) { quote = null; open = false; if (line[i + 1] === ':') { i++; owner = token; open = true; } }
      } else if (c === '#' && (i === 0 || /\s/.test(line[i - 1]))) {
        out.push({ start: start + i, end, directive: /^#\s*(?:yaml-language-server|ci-cost-lint):/.test(line.slice(i)) });
        plain = false;
        break;
      } else if (/\s/.test(c)) continue;
      else if (plain) {
        if (c === ':' && (spaced || (flow && /[,\]}]/.test(line[i + 1])))) { plain = false; owner = token; open = true; }
        else if (flow && /[,\]}]/.test(c)) { plain = false; if (c !== ',') flow--; }
      } else if (c === '"' || c === "'") { quote = c; token = i; open = false; }
      else if (c === '!' || c === '&') { while (i + 1 < line.length && !/[\s,[\]{}]/.test(line[i + 1])) i++; }
      else if (c === '[' || c === '{') { flow++; open = false; }
      else if (flow && (c === ']' || c === '}')) flow--;
      else if (flow && c === ',') continue;
      else if ((c === '-' || c === ':' || c === '?') && spaced) { owner = c === ':' ? owner : i; open = true; }
      else { plain = true; token = i; open = false; }
    }
    const scalar = !continued && !quote && !flow && /^\s*(?:-\s+)?([\w.-]+):\s*[|>][+-]?\d*\s*(?:#.*)?$/.exec(line);
    if (scalar) block = { indent, shell: scalar[1] === 'run', from: null };
    if (line.trim()) plainIndent = plain && !scalar && !quote && !flow ? owner : null;
    if (open !== null) pending = open && !flow && !quote ? owner : null;
    start = end + 1;
  }
  flush(text.length);
  return out.sort((a, b) => a.start - b.start);
}

function ignoreComments(text) {
  return [...text.matchAll(/^[ \t]*#.*$/gm)].map(m => ({ start: m.index + m[0].length - m[0].trimStart().length, end: m.index + m[0].length, directive: false }));
}

const LEXERS = {
  js: (text, file) => jsComments(text, SOURCE_TYPES[path.posix.extname(file)]),
  jsonc: text => jsComments(`(${text}\n)`, ['script']).map(u => ({ ...u, start: u.start - 1, end: u.end - 1 })),
  html: htmlComments, css: cssComments, csharp: csharpComments, rust: rustComments, sql: sqlComments, shell: text => shellComments(text),
  powershell: powershellComments, toml: tomlComments, yaml: yamlComments, ignore: ignoreComments,
};

export function pythonUnits(texts, { root = ROOT, env = process.env } = {}) {
  if (!Object.keys(texts).length) return {};
  const python = selectPython(env);
  const result = spawnSync(python, [path.join(root, 'tools', 'comment_check.py')], { input: Buffer.from(JSON.stringify(texts), 'utf8'), encoding: 'utf8', maxBuffer: 1 << 30, env: { ...env, PYTHONIOENCODING: 'utf-8' } });
  if (result.error || result.status !== 0) throw new Error(`comment_check.py failed: ${result.error?.message || result.stderr}`);
  return JSON.parse(result.stdout);
}

export const fingerprint = text => createHash('sha256').update(text.replace(/\s+/g, ' ').trim()).digest('hex').slice(0, 12);

function lineStarts(text) {
  const starts = [0];
  for (let i = text.indexOf('\n'); i >= 0; i = text.indexOf('\n', i + 1)) starts.push(i + 1);
  return starts;
}

function lineOf(starts, offset) {
  let low = 0, high = starts.length - 1;
  while (low < high) {
    const mid = (low + high + 1) >> 1;
    if (starts[mid] <= offset) low = mid; else high = mid - 1;
  }
  return low + 1;
}

export function groupUnits(text, raw) {
  const starts = lineStarts(text);
  const groups = [];
  for (const unit of [...raw].sort((a, b) => a.start - b.start)) {
    const line = lineOf(starts, unit.start), endLine = lineOf(starts, Math.max(unit.start, unit.end - 1));
    const kind = unit.kind || 'comment';
    const ownLine = !text.slice(starts[line - 1], unit.start).trim() && !text.slice(unit.end, lineEnd(text, unit.end)).trim();
    const item = { start: unit.start, end: unit.end, line, endLine, ownLine };
    const last = groups.at(-1);
    if (last && kind === 'comment' && last.kind === 'comment' && !unit.directive && !last.directive && ownLine && last.ownLine && last.endLine + 1 === line) {
      last.spans.push(item);
      last.end = unit.end;
      last.endLine = endLine;
    } else groups.push({ kind, directive: Boolean(unit.directive), line, endLine, start: unit.start, end: unit.end, ownLine, spans: [item] });
  }
  for (const group of groups) {
    group.text = group.spans.map(span => text.slice(span.start, span.end)).join('\n');
    group.fingerprint = fingerprint(group.text);
  }
  return groups;
}

export function commentUnits(files, options = {}) {
  const python = {};
  const out = {};
  for (const [file, text] of Object.entries(files)) {
    const language = languageOf(file);
    if (language === 'python') python[file] = text;
    else if (language) {
      try { out[file] = { units: groupUnits(text, LEXERS[language](text, file)) }; }
      catch (error) { out[file] = { error: error.message }; }
    }
  }
  for (const [file, result] of Object.entries(pythonUnits(python, options))) {
    out[file] = result.error ? result : { units: groupUnits(python[file], result.units) };
  }
  return out;
}

export function parseInventory(text) {
  const rows = [], errors = [];
  const lines = text.split(/\r?\n/);
  if (lines[0] !== HEADER) errors.push(`${INVENTORY}:1: the header must be ${JSON.stringify(HEADER)}`);
  lines.slice(1).forEach((line, index) => {
    if (!line) return;
    const fields = line.split('\t');
    const [file, at, category, print] = fields;
    if (fields.length !== 4 || !/^\d+$/.test(at) || !CATEGORIES.includes(category) || !/^[0-9a-f]{12}$/.test(print)) {
      errors.push(`${INVENTORY}:${index + 2}: a row is path, line, category (${CATEGORIES.join(', ')}) and a 12-digit fingerprint`);
    } else rows.push({ file, line: Number(at), category, fingerprint: print, row: index + 2 });
  });
  return { rows, errors };
}

export function check(files, inventoryText, options = {}) {
  const { rows, errors } = parseInventory(inventoryText);
  const failures = errors.map(message => ({ message }));
  const allowed = new Map();
  for (const row of rows) {
    const key = `${row.file}\t${row.fingerprint}`;
    if (!allowed.has(key)) allowed.set(key, []);
    allowed.get(key).push(row);
  }
  const matched = new Map();
  const units = commentUnits(files, options);
  for (const file of Object.keys(units).sort()) {
    const result = units[file];
    if (result.error) { failures.push({ file, line: 0, message: `${file}: cannot be read for comments: ${result.error}` }); continue; }
    for (const unit of result.units) {
      if (unit.directive) continue;
      const row = allowed.get(`${file}\t${unit.fingerprint}`)?.shift();
      if (row) matched.set(row, unit.line);
      else failures.push({ file, line: unit.line, message: `${file}:${unit.line}: ${MESSAGE}` });
    }
  }
  const stale = rows.filter(row => !matched.has(row));
  const moved = rows.filter(row => matched.has(row) && matched.get(row) !== row.line);
  return { failures, stale, moved, matched, rows, units };
}

export function trackedFiles(root = ROOT) {
  const result = spawnSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (result.error || result.status !== 0) throw new Error(`git ls-files failed: ${result.error?.message || result.stderr}`);
  return result.stdout.split('\0').filter(file => file && languageOf(file));
}

export function readTracked(root = ROOT) {
  return Object.fromEntries(trackedFiles(root).map(file => [file, readFileSync(path.join(root, file), 'utf8')]));
}

export function main(args = process.argv.slice(2), { root = ROOT, log = console.log } = {}) {
  const files = readTracked(root);
  const inventoryPath = path.join(root, INVENTORY);
  const inventory = readFileSync(inventoryPath, 'utf8');
  const result = check(files, inventory, { root });
  if (args.includes('--json')) {
    log(JSON.stringify(result.units));
    return 0;
  }
  if (args.includes('--lines')) {
    const lines = [HEADER, ...result.rows.map(row => [row.file, result.matched.get(row) ?? row.line, row.category, row.fingerprint].join('\t'))];
    writeFileSync(inventoryPath, lines.join('\n') + '\n');
    log(`${INVENTORY}: line numbers refreshed`);
  }
  for (const row of result.stale) log(`notice: ${INVENTORY}:${row.row}: ${row.file} no longer has this comment; the row can go`);
  if (result.moved.length && !args.includes('--lines')) log(`notice: ${result.moved.length} rows of ${INVENTORY} name an old line; node tools/comment_check.mjs --lines refreshes them`);
  for (const failure of result.failures) log(failure.message);
  return result.failures.length ? 1 : 0;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { process.exitCode = main(); }
  catch (error) { console.error(`comment check stopped: ${error.message}`); process.exitCode = 1; }
}
