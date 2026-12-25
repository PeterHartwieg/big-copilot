'use strict';

const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');

const web = path.join(__dirname, '..', 'web');
const app = fs.readFileSync(path.join(web, 'app.js'), 'utf8');
const i18n = fs.readFileSync(path.join(web, 'i18n.js'), 'utf8');

function element(tag = 'div') {
  const attrs = {};
  return {
    tagName: String(tag).toUpperCase(), hidden: false, textContent: '', innerHTML: '', className: '',
    title: '', value: '', dataset: {}, style: {setProperty() {}},
    classList: {add() {}, remove() {}, toggle() {}, contains: () => false},
    setAttribute(name, value) { attrs[name] = String(value); },
    getAttribute: (name) => (name in attrs ? attrs[name] : null),
    hasAttribute: (name) => name in attrs,
    removeAttribute(name) { delete attrs[name]; },
    addEventListener() {}, removeEventListener() {},
    append() {}, prepend() {}, appendChild: (child) => child,
    querySelector: () => element(), querySelectorAll: () => [],
    contains: () => false, focus() {},
  };
}

const named = (key) => typeof key === 'string';
function refuse(key) {
  throw new TypeError(`web/app.js hands ${key} to the tests to read only (BigCopilotShell.scope)`);
}

function loadShell({globals = {}, byId = null} = {}) {
  const ids = new Map();
  const context = vm.createContext({
    console, URL, AbortController, Intl, queueMicrotask,
    setTimeout: () => 0, clearTimeout() {},
    navigator: {},
    localStorage: {getItem: () => null, setItem() {}, removeItem() {}},
    location: {hash: '', hostname: 'bigcopilot.test'},
    document: {
      hidden: false,
      body: element('body'),
      createElement: element,
      getElementById: byId || ((id) => {
        if (!ids.has(id)) ids.set(id, element());
        return ids.get(id);
      }),
      querySelector: () => null, querySelectorAll: () => [],
      addEventListener() {}, removeEventListener() {},
    },
    addEventListener() {}, removeEventListener() {},
    ...globals,
  });
  context.window = context;
  vm.runInContext(i18n, context);
  vm.runInContext(app, context, {filename: 'web/app.js'});
  const shell = context.BigCopilotShell;
  const own = shell.scope;
  const scope = new Proxy(context, {
    has: (g, key) => (named(key) && key in own) || key in g,
    get: (g, key) => (named(key) && key in own ? own[key] : g[key]),
    set(g, key, value) {
      if (!(named(key) && key in own)) g[key] = value;
      else if (!Reflect.set(own, key, value)) refuse(key);
      return true;
    },
  });
  context.__appScope = new Proxy(own, {
    has: (o, key) => named(key) && key in o,
    get: (o, key) => (named(key) ? o[key] : undefined),
    set(o, key, value) {
      if (!Reflect.set(o, key, value)) refuse(key);
      return true;
    },
  });
  const run = (code) => vm.runInContext(`with (__appScope) {\n${code}\n}`, context);
  return {shell, context, scope, run};
}

module.exports = {loadShell, element};
