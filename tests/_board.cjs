'use strict';

const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const {execFileSync} = require('node:child_process');
const {selectPython} = require('../tools/verify.mjs');

const ROOT = path.join(__dirname, '..');
const SECTION_META = execFileSync(selectPython(),
  ['-c', 'import json, ba_dashboard; print(json.dumps(ba_dashboard.section_metadata()))'],
  {cwd: ROOT, encoding: 'utf8'}).trim();
const template = name => fs.readFileSync(path.join(ROOT, 'template', name), 'utf8');
const BOARD_PARTS = [['/*__BOARD_STAFF__*/', 'board-staff.js'], ['/*__BOARD_WRITE__*/', 'board-write.js']];
function boardScript(){
  let board = template('board.js');
  for (const [slot, name] of BOARD_PARTS) {
    const parts = board.split(new RegExp(slot.replace(/[*/]/g, '\\$&') + '\\r?\\n'));
    if (parts.length !== 2) throw new Error(`template/board.js must carry ${slot} once`);
    board = parts[0] + template(name) + parts[1];
  }
  return board;
}
const SOURCE = template('mod-economy-model.js') + '\n'
  + template('mod-demand-model.js') + '\n'
  + template('open-store-model.js') + '\n'
  + template('open-factory-model.js') + '\n'
  + template('street-food-model.js') + '\n'
  + boardScript().replace('/*__SECTION_META__*/{}', () => SECTION_META);
const I18N = fs.readFileSync(path.join(ROOT, 'web', 'i18n.js'), 'utf8');

const inert = new Proxy(function(){}, {
  get(_, key){
    if(key === Symbol.toPrimitive) return () => 0;
    if(key === Symbol.iterator) return function*(){};
    if(key === 'length') return 0;
    return inert;
  },
  apply: () => inert,
  construct: () => inert,
  set: () => true,
});

function loadBoard(globals = {}, {edit = null, i18n = null} = {}){
  const context = vm.createContext({
    document: inert, window: inert, navigator: inert, location: inert, history: inert,
    localStorage: inert, sessionStorage: inert, matchMedia: inert, getComputedStyle: inert,
    ResizeObserver: inert, IntersectionObserver: inert, MutationObserver: inert,
    Event: inert, CustomEvent: inert, fetch: inert, CSS: inert,
    setTimeout: () => 0, clearTimeout(){}, setInterval: () => 0, clearInterval(){},
    requestAnimationFrame: () => 0, addEventListener(){},
    featureDiscovery: inert,
    console, URL, URLSearchParams,
    ...globals,
  });
  vm.runInContext(i18n ? i18n(I18N) : I18N, context, {filename: 'web/i18n.js'});
  vm.runInContext(edit ? edit(SOURCE) : SOURCE, context, {filename: 'template/board.js'});
  return context;
}

function recordingDocument(){
  const elements = new Map();
  const element = id => {
    if(!elements.has(id)){
      const own = {};
      elements.set(id, new Proxy(function(){}, {
        get: (_, key) => key in own ? own[key] : inert[key],
        set(_, key, value){ own[key] = value; return true; },
        apply: () => inert,
      }));
    }
    return elements.get(id);
  };
  const document = new Proxy(function(){}, {
    get: (_, key) => key === 'getElementById' ? element : inert[key],
    apply: () => inert,
    set: () => true,
  });
  return {document, element};
}

module.exports = {loadBoard, recordingDocument, SOURCE, BOARD_PARTS};
