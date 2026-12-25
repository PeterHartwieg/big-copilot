import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';

const require = createRequire(import.meta.url);
const js = require('@eslint/js');
const globals = require('globals');

const ROOT = path.dirname(fileURLToPath(import.meta.url));
const read = rel => fs.readFileSync(path.join(ROOT, rel), 'utf8').replace(/\r\n/g, '\n');
const listed = (folder, suffix) => fs.readdirSync(path.join(ROOT, folder)).filter(name => name.endsWith(suffix)).sort().map(name => `${folder}/${name}`);

const DECL = /^(?:async\s+)?function\s*\*?\s*([A-Za-z_$][\w$]*)|^class\s+([A-Za-z_$][\w$]*)|^(?:const|let|var)\s+(.*)$/;

function declarators(rest) {
  const names = [];
  let depth = 0, start = 0, quote = null;
  const take = segment => { const m = /^\s*([A-Za-z_$][\w$]*)\s*(?:=(?![=>])|;|$)/.exec(segment); if (m) names.push(m[1]); };
  for (let i = 0; i < rest.length; i++) {
    const c = rest[i];
    if (quote) { if (c === '\\') i++; else if (c === quote) quote = null; continue; }
    if (c === '"' || c === "'" || c === '`') quote = c;
    else if (c === '/' && rest[i + 1] === '/') { rest = rest.slice(0, i); break; }
    else if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) depth--;
    else if (c === ',' && depth === 0) { take(rest.slice(start, i)); start = i + 1; }
  }
  take(rest.slice(start));
  return names;
}

const topLevelNames = text => text.split('\n').flatMap(line => {
  const m = DECL.exec(line);
  return !m ? [] : m[3] !== undefined ? declarators(m[3]) : [m[1] || m[2]];
});

const assigned = text => [...text.matchAll(/\b(?:window|globalThis|self)\.([A-Za-z_$][\w$]*)\s*=(?![=>])/g)].map(m => m[1]);

function inlineScripts(rel) {
  return [...read(rel).matchAll(/<script(\s[^>]*)?>([\s\S]*?)<\/script>/g)].filter(([, attrs = '']) => {
    const type = /\btype\s*=\s*["']?([^"'\s>]+)/.exec(attrs);
    return !/\bsrc\s*=/.test(attrs) && (!type || /^(text|application)\/javascript$/i.test(type[1]));
  }).map(m => m[2]).join('\n');
}

// The words a file uses outside comments, less the names it declares anywhere
// itself, which are its own locals (a second top-level one is the duplicate
// the test catches). Rough by design: a stray mention only hides a finding.
function mentions(rel) {
  const text = read(rel).replace(/\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->|(^|[^:\\'"`\w])\/\/.*$/gm, '$1');
  const local = new Set([...text.matchAll(/\b(?:const|let|var|class|function\s*\*?)\s+([A-Za-z_$][\w$]*)/g)].map(m => m[1]));
  return new Set((text.match(/[A-Za-z_$][\w$]*/g) || []).filter(word => !local.has(word)));
}

const SUITES = listed('tests', '.cjs');
const writable = names => Object.fromEntries([...names].map(name => [name, 'writable']));

const USED_ELSEWHERE = new Map();

function pageScope(sources) {
  const texts = new Map(sources.map(rel => [rel, rel.endsWith('.html') ? inlineScripts(rel) : read(rel)]));
  const declared = new Map([...texts].map(([rel, text]) => [rel, topLevelNames(text)]));
  const onWindow = [...texts.values()].flatMap(assigned);
  const readers = new Map([...sources, ...SUITES].map(rel => [rel, mentions(rel)]));
  return {
    all: writable(new Set([...declared.values()].flat().concat(onWindow))),
    configs: sources.filter(rel => rel.endsWith('.js')).map(rel => {
      const own = new Set(declared.get(rel));
      const others = [...readers.keys()].filter(other => other !== rel);
      const used = [...own].filter(name => others.some(other => readers.get(other).has(name)));
      USED_ELSEWHERE.set(rel, [...new Set([...(USED_ELSEWHERE.get(rel) || []), ...used])]);
      const shared = sources.filter(other => other !== rel).flatMap(other => declared.get(other)).concat(onWindow);
      return { files: [rel], languageOptions: { globals: writable(shared.filter(name => !own.has(name))) } };
    }),
  };
}

const page = {
  rules: {
    'shared-scope': {
      meta: { type: 'problem', docs: { description: 'Marks the top-level names another script of the page uses' }, schema: [] },
      create(context) {
        const names = USED_ELSEWHERE.get(path.relative(ROOT, context.filename).split(path.sep).join('/')) || [];
        return { Program(node) { for (const name of names) context.sourceCode.markVariableAsUsed(name, node); } };
      },
    },
  },
};

const BOARD = pageScope(['web/i18n.js', 'template/board.html', ...listed('template', '.js'),
  'web/map.js', 'web/wiki.js', 'web/update.js', 'web/app.js', 'web/community.js', 'web/report.js']);
const TRANSLATE = pageScope(['web/i18n.js', 'template/translate.html', 'web/translate.js']);

const UNUSED = { args: 'none', caughtErrors: 'none', ignoreRestSiblings: true };

export default [
  {
    ignores: ['.claude/', 'node_modules/', 'tests/fixtures/', 'web/py/', 'web/assets/', 'web/pyodide/', 'web/wiki/',
      'web/translate/', 'docs/', 'mockup/', 'research/', 'build/', 'dist/', '.wrangler/'],
  },
  js.configs.recommended,
  {
    linterOptions: { reportUnusedDisableDirectives: 'error' },
    rules: {
      ...Object.fromEntries(['no-undef', 'no-redeclare', 'no-dupe-keys', 'no-unreachable', 'no-dupe-else-if',
        'no-self-assign'].map(rule => [rule, 'error'])),
      'no-unused-vars': ['error', UNUSED],
      'no-empty': ['error', { allowEmptyCatch: true }],
      'no-control-regex': 'off',
    },
  },

  {
    files: ['template/**/*.js', 'web/**/*.js'],
    ignores: ['web/worker.js'],
    languageOptions: { sourceType: 'script', globals: globals.browser },
  },
  ...BOARD.configs,
  ...TRANSLATE.configs,
  {
    files: [...USED_ELSEWHERE.keys()],
    plugins: { page },
    rules: { 'page/shared-scope': 'error' },
  },
  {
    files: ['template/*-model.js'],
    languageOptions: { globals: globals.commonjs },
  },
  {
    files: ['web/worker.js'],
    languageOptions: { sourceType: 'script', globals: globals.worker },
  },
  {
    files: ['**/*.mjs'],
    ignores: ['server/**'],
    languageOptions: { sourceType: 'module', globals: globals.node },
  },
  {
    files: ['server/**/*.mjs'],
    languageOptions: { sourceType: 'module', globals: globals.serviceworker },
  },
  {
    files: ['**/*.cjs'],
    languageOptions: { sourceType: 'commonjs', globals: globals.node },
  },
  {
    files: ['tests/**/*.cjs'],
    languageOptions: { globals: { ...globals.browser, ...BOARD.all, ...TRANSLATE.all } },
  },
  ...SUITES.map(rel => ({ files: [rel], languageOptions: { globals: writable(assigned(read(rel))) } })),
  {
    files: ['mod/workshop/render.cjs'],
    languageOptions: { globals: globals.browser },
  },

  {
    files: ['web/app.js'],
    rules: { 'no-unused-vars': ['error', { ...UNUSED, varsIgnorePattern: '^lookRun$' }], 'no-func-assign': 'off' },
  },
];
