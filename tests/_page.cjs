'use strict';

const {after} = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {spawnSync} = require('node:child_process');
const {selectPython} = require('../tools/verify.mjs');

const ROOT = path.join(__dirname, '..');
const WEB = path.join(ROOT, 'web');

const MIME = Object.freeze({
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.webp': 'image/webp',
  '.woff2': 'font/woff2',
  '.wasm': 'application/wasm',
  '.xml': 'application/xml',
  '.txt': 'text/plain; charset=utf-8',
});
const mimeOf = name => MIME[path.extname(name).toLowerCase()] || 'application/octet-stream';

function launch(options = {}) {
  const {chromium} = require('playwright');
  return chromium.launch({headless: true, channel: process.env.PLAYWRIGHT_CHANNEL, ...options});
}

function suiteBrowser(options = {}) {
  let launched = null;
  after(async () => {
    const browser = await launched?.catch(() => null);
    await browser?.close();
  });
  return () => (launched ||= launch(options));
}

function abortExternal(target) {
  return target.route('https://**', route => route.abort());
}

function collectErrors(page, t = null) {
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  if (t) t.after(() => assert.deepEqual(errors, [], 'no script error on the page'));
  return errors;
}

const rendered = new Map();
function runRender(payloadFile) {
  const load = payloadFile
    ? `d = json.load(open(${JSON.stringify(payloadFile)}, encoding="utf-8"))`
    : 'd = None';
  const made = spawnSync(selectPython(), ['-c', `
import json, sys
from ba_dashboard import render
${load}
sys.stdout.buffer.write(render(d).encode("utf-8"))`], {cwd: ROOT, maxBuffer: 64 * 1024 * 1024});
  assert.equal(made.status, 0, made.stderr?.toString());
  return made.stdout.toString('utf8');
}
function renderBoard(payloadFile = null) {
  const key = payloadFile || '';
  if (!rendered.has(key)) {
    try { rendered.set(key, {html: runRender(payloadFile)}); } catch (error) { rendered.set(key, {error}); }
  }
  const {html, error} = rendered.get(key);
  if (error) throw error;
  return html;
}

function boardHtml(payloadFile = null) {
  return process.env.BOARD_TARGET === 'web'
    ? fs.readFileSync(path.join(WEB, 'index.html'), 'utf8')
    : renderBoard(payloadFile);
}

function serveWeb(target, {host, only = null, files = {}}) {
  const allowed = only && new Set(only);
  return target.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.hostname !== host) return route.abort();
    const name = url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname);
    if (Object.hasOwn(files, name)) {
      const own = files[name];
      return typeof own === 'function' ? own(route)
        : route.fulfill({contentType: mimeOf(name), body: own});
    }
    if (allowed && !allowed.has(name)) return route.abort();
    const file = path.join(WEB, name);
    if (!file.startsWith(WEB + path.sep) || !fs.existsSync(file)) return route.fulfill({status: 404, body: ''});
    return route.fulfill({path: file});
  });
}

async function openPage(t, browser, {
  html = null, url = html === null ? null : 'https://board.test/', hash = '',
  viewport = {width: 1280, height: 900}, reducedMotion = undefined, context: options = {},
  allowErrors = false, waitUntil = 'load',
} = {}) {
  const context = await browser.newContext({viewport, ...(reducedMotion ? {reducedMotion} : {}), ...options});
  t.after(() => context.close());
  await abortExternal(context);
  if (html !== null) {
    const at = new URL(url);
    await context.route(`${at.origin}/**`, route => new URL(route.request().url()).pathname === at.pathname
      ? route.fulfill({contentType: MIME['.html'], body: html}) : route.fulfill({status: 404, body: ''}));
  }
  const page = await context.newPage();
  const errors = collectErrors(page, allowErrors ? null : t);
  if (url !== null) await page.goto(url + hash, {waitUntil});
  return {page, context, errors};
}

function loadPayload(page, payload) {
  return page.evaluate(raw => { document.body.classList.add('has-board'); takeData(raw); boot(); }, payload);
}

module.exports = {
  ROOT, WEB, MIME, mimeOf, launch, suiteBrowser, abortExternal, collectErrors,
  renderBoard, boardHtml, serveWeb, openPage, loadPayload,
};
