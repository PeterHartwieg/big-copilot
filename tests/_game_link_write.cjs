const {before, beforeEach, after} = require('node:test');
const assert = require('node:assert/strict');
const {en, enRe, enText: textEn, textRe} = require('./_i18n.cjs');
const {spawn, spawnSync} = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {chromium} = require('playwright');
const H = require('./_page.cjs');

const root = path.join(__dirname, '..');
const web = path.join(root, 'web');
const PYTHON = process.env.PYTHON || 'python';
const TOKEN = 'approvedTokenForThePageAAAAAAAAAAAAAAAAAAAA';
const APPROVAL = 'ledger_link_approval';
const ORIGIN = 'http://localhost:9321';
const GIFTS = 'ba:street_secondavenue#10';
const BARE = 'ba:street_fifthavenue#4';
const TYPES = {'.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.svg': 'image/svg+xml'};

let browser, mock, mockUrl, payload, dir;
function withImportFacts(text) {
  const d = JSON.parse(text);
  const facts = d.supply.facts = d.supply.facts || {};
  Object.entries(d.supply.factories.depots || {}).forEach(([s, lines]) => Object.entries(lines).forEach(([slug, line]) => {
    const use = line.weekly || 0;
    (facts[s] = facts[s] || {})[slug] = {st: 'covered', why: null, lvl: 'ok', role: 'depot', cad: 'weekly', use,
      need: use, have: use, setTo: null, parts: {lines: 0, sites: use, route: 0}, imp: true};
  }));
  return JSON.stringify(d);
}

before(async () => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), 'game-link-write-'));
  const save = path.join(dir, 'link.hsg'), data = path.join(dir, 'payload.json');
  const made = spawnSync(PYTHON, [path.join(root, 'tests', 'es3_fixture.py'), save, data], {cwd: root});
  assert.equal(made.status, 0, made.stderr?.toString());
  payload = withImportFacts(fs.readFileSync(data, 'utf8'));
  mock = spawn(PYTHON, ['-u', path.join(root, 'tools', 'game_link_mock.py'), save, '--port', '0',
    '--character', 'default', '--company', 'Link Co', '--day', '34', '--hour', '14'], {cwd: root});
  mockUrl = await new Promise((resolve, reject) => {
    let out = '';
    mock.stdout.on('data', (chunk) => {
      out += chunk;
      const m = /at (http:\/\/127\.0\.0\.1:\d+)\//.exec(out);
      if (m) resolve(m[1]);
    });
    mock.stderr.on('data', (chunk) => { out += chunk; });
    mock.on('exit', (code) => reject(new Error(`the mock exited (${code}): ${out}`)));
  });
  browser = await H.launch({args: ['--disable-features=LocalNetworkAccessChecks']});
});
after(async () => {
  await browser?.close();
  mock?.kill();
  fs.rmSync(dir, {recursive: true, force: true});
});

async function configure(body) {
  const res = await fetch(mockUrl + '/debug/config', {method: 'POST', body: JSON.stringify(body),
    headers: {'Content-Type': 'application/json'}});
  return res.json();
}
const applied = async () => (await (await fetch(mockUrl + '/debug/writes')).json()).writes;

beforeEach(async () => {
  const state = await configure({reset: true, refuseWrite: null, busyWrites: 0,
    writes: ['uniforms', 'imports', 'schedule'], pair: 'approve', pairDelay: 1.0, pairCooldowns: [10, 30, 120],
    rejectTokens: false, tokens: {}, importTerms: {}});
  assert.equal(state.applied, 0, 'the mock starts each scenario with nothing applied');
});

async function linked(t, {writes = ['uniforms', 'imports', 'schedule'], approved = false, stored = null, link = true,
                          data = payload, viewport = {width: 1280, height: 1000}, clock = false} = {}) {
  await configure({reset: true, refuseWrite: null, busyWrites: 0, writes, pairDelay: 0.25, pairCooldowns: [0],
                   tokens: approved ? {[TOKEN]: ORIGIN} : {}});
  const code = approved ? {link: mockUrl, token: TOKEN} : stored;
  const context = await browser.newContext({viewport, reducedMotion: 'reduce'});
  t.after(async () => {
    for (const p of context.pages()) await p.unrouteAll({behavior: 'ignoreErrors'});
    await context.unrouteAll({behavior: 'ignoreErrors'});
    await context.close();
  });
  await context.addInitScript(({data, code}) => {
    window.builds = 0;
    window.baseData = data;
    window.buildData = null;
    window.Worker = class {
      postMessage(msg) {
        if (msg.kind !== 'build') return;
        window.builds++;
        if (window.holdBuilds) return;
        queueMicrotask(() => this.onmessage({data: {id: msg.id, kind: 'built', history: '{}', data: window.buildData || data}}));
      }
      terminate() {}
    };
    if (code) localStorage.setItem('ledger_link_approval', JSON.stringify({[code.link]: code.token}));
  }, {data, code});
  await H.abortExternal(context);
  await context.route(ORIGIN + '/**', (route) => {
    const file = path.join(web, decodeURIComponent(new URL(route.request().url()).pathname.slice(1)) || 'index.html');
    if (!file.startsWith(web) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) return route.fulfill({status: 404, body: ''});
    return route.fulfill({contentType: TYPES[path.extname(file)] || 'application/octet-stream', body: fs.readFileSync(file)});
  });
  const page = await context.newPage();
  if (clock) await page.clock.install();
  const errors = H.collectErrors(page);
  t.after(() => assert.deepEqual(errors, [], 'no script error on the page'));
  await page.goto(`${ORIGIN}/#link=${mockUrl}`);
  if (link) {
    await page.locator('#linkBtn').click();
    await page.waitForFunction(current => document.body.classList.contains('has-board')
      && document.getElementById('srcStatus').textContent === current, en('app.state.current'));
  }
  return page;
}

const button = (page, key, label = en('sp.gw.uni.button')) =>
  page.locator(`#alerts [data-gw="uniforms"][data-gw-sites*='${JSON.stringify(key).slice(1, -1)}']`, {hasText: label}).first();
const passOn = (route, res) => route.fulfill({response: res}).catch((err) => {
  if (!/disposed|closed/i.test(err.message)) throw err;
});
async function holdSave(page) {
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  await page.route(`${mockUrl}/save`, async (route) => {
    const res = await route.fetch();
    await held;
    await passOn(route, res);
  });
  return release;
}
async function holdRefresh(page) {
  let release;
  const held = new Promise((resolve) => { release = resolve; });
  const handler = async (route) => {
    if (route.request().method() === 'POST') await held;
    await route.continue().catch((err) => {
      if (!/disposed|closed/i.test(err.message)) throw err;
    });
  };
  await page.route(`${mockUrl}/refresh`, handler);
  return async () => { release(); await page.unroute(`${mockUrl}/refresh`, handler); };
}
const dialog = (page) => page.locator('dialog.gw-dlg');
const pair = (page) => page.locator('dialog.gw-dlg[data-phase="approval"]');
const WAITING = en('nav.dlg.say.waiting');
const ready = (page, timeout) => page.locator('dialog.gw-dlg[data-phase="ready"]').waitFor(timeout ? {timeout} : undefined);
const kept = (page) => page.evaluate(({key, link}) => (JSON.parse(localStorage.getItem(key) || '{}') || {})[link] || null,
  {key: APPROVAL, link: mockUrl});

const until = async (test, ms) => {
  const end = Date.now() + ms;
  while (!(await test()) && Date.now() < end) await new Promise((resolve) => setTimeout(resolve, 50));
};
const setAgain = (page) => dialog(page).locator('[data-gw-b="again"]');
const setAgainOn = (page, timeout) => page.waitForFunction(() => {
  const b = document.querySelector('dialog.gw-dlg .gw-foot [data-gw-b="again"]');
  return b && !b.disabled;
}, null, timeout ? {timeout} : undefined);
const watchNow = (page) => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
const mockStamp = async () => (await (await fetch(mockUrl + '/health')).json()).stamp;

async function otherCompany(page) {
  const health = async (route) => {
    const res = await route.fetch();
    const body = await res.json();
    await route.fulfill({response: res, json: Object.assign(body, {company: 'Other Co', stamp: `${body.stamp}-other`})});
  };
  const save = async (route) => {
    const headers = Object.assign({}, route.request().headers());
    delete headers['if-none-match'];
    const res = await route.fetch({headers});
    const stamp = `${res.headers()['x-game-link-stamp']}-other`;
    await route.fulfill({response: res, headers: Object.assign({}, res.headers(), {'x-game-link-stamp': stamp, etag: `"${stamp}"`})});
  };
  await page.route(`${mockUrl}/health`, health);
  await page.route(`${mockUrl}/save`, save);
  return async () => { await page.unroute(`${mockUrl}/health`, health); await page.unroute(`${mockUrl}/save`, save); };
}
const NOT_LINKED = en('nav.dlg.undone.unlinked');
async function undoneAndOpen(page) {
  await button(page, GIFTS).click();
  await dialog(page).locator('[data-gw-b="apply"]').click();
  await dialog(page).getByText(en("sp.gw.uni.done.one", {preset:"Default", n:1, shop:"HART. Gifts"})).waitFor();
  await dialog(page).locator('[data-gw-b="undo"]').click();
  await dialog(page).getByText(en("sp.gw.uni.undone", {"n":1})).waitFor();
  await setAgainOn(page, 20000);
}

const DEPOT_ADDRESS = {street: 'ba:street_pier', number: 9};
async function supply(page) {
  await page.evaluate(() => { showPage('supply'); showSub('supply', 'imports'); sbWhich = 'all'; sbMode.imports = 'all'; sbSelOff = true; sbSel = null;
    drawSupplyStrip(); drawImportsView(); wireAll(); });
  return page.locator('#secImports');
}
const importRow = (page, text) => page.locator('#secImports tr[data-slug]', {hasText: text});
async function setTo(page, text, value) {
  const box = importRow(page, text).locator('input[data-imp]');
  await box.fill(String(value));
  await box.press('Enter');
  await page.waitForFunction(({text, value}) => [...document.querySelectorAll('#secImports tr[data-slug]')]
    .some((tr) => tr.textContent.includes(text) && tr.classList.contains('imp-changed')
      && tr.querySelector('input[data-imp]').value === String(value)), {text, value});
}
const applyImports = (page) => page.locator('#secImports > .gw-acts [data-gw="imports"]');

function drawnPayload() {
  const file = path.join(dir, 'drawn.hsg');
  const code = [
    'import json, sys',
    'sys.path.insert(0, "tests")',
    'import es3_fixture as f, ba_dashboard',
    'from ba_save import Names, load_save',
    'c = f.link_company()',
    'gifts = next(b for b in c["BuildingRegistrations"] if b["BusinessName"] == "HART. Gifts")',
    'gifts["orderHistory"] = [{"dayNumber": d, "totalCustomers": 400, "itemSales": [',
    '    {"itemName": "ba:itemname_paperbag", "amountSold": 800, "totalPrice": 800.0}]} for d in range(27, 34)]',
    'c["logisticsManagerPlans"] = [{"targetAddress": f.address("ba:street_pier", 9), "destinations": [',
    '    {"deliveryTargetAddress": f.address("ba:street_secondavenue", 10),',
    '     "stockTargets": [{"itemName": "ba:itemname_paperbag", "targetAmount": 2000}]}]}]',
    `open(${JSON.stringify(file)}, "wb").write(f.encode(c))`,
    `sys.stdout.write(json.dumps(ba_dashboard.extract(load_save(${JSON.stringify(file)}), Names({}), None)))`,
  ].join('\n');
  const out = spawnSync(PYTHON, ['-c', code], {cwd: root, maxBuffer: 32 * 1024 * 1024});
  assert.equal(out.status, 0, out.stderr?.toString());
  return JSON.parse(out.stdout.toString());
}

const footOnScreen = (page) => dialog(page).evaluate((d) => [...d.querySelectorAll('.gw-foot, .gw-foot button')]
  .every((e) => { const r = e.getBoundingClientRect(); return r.top >= 0 && r.bottom <= innerHeight + 0.5; }));
const ANA = 'AAAAemployeeAAAAAAAAAAAA', BEN = 'BBBBemployeeBBBBBBBBBBBB', DEE = 'DDDDemployeeDDDDDDDDDDDD';
const REGISTER = 'REGISTERaaaaaaaaaaaaaa==ue', CLEAN = 'CLEANcccccccccccccccccc==ue';
const CORNER = 'ba:street_broadway#2';
const GIFTS_ADDRESS = {street: 'ba:street_secondavenue', number: 10};
function withRosters({hq = false} = {}) {
  const d = JSON.parse(payload);
  const gifts = d.staffing.find((r) => r.key === GIFTS);
  Object.assign(gifts, {
    stations: [{id: CLEAN, name: 'Cleaning station', skill: 'ba:skill_cleaning', rate: null},
               {id: REGISTER, name: 'Register', skill: 'ba:skill_customerservice', rate: 20}],
    people: [{id: ANA, name: 'Ana Silva'}, {id: BEN, name: 'Ben Ode'}, {id: DEE, name: 'Dee Lund'}],
    roles: [{skill: 'ba:skill_customerservice', label: 'Customer service', stations: [1]}],
    shifts: [{d: 1, s: 1, f: 8, t: 20, p: 1}, {d: 2, s: 1, f: 8, t: 20, p: 2}, {d: 2, s: 0, f: 8, t: 20, p: null, k: 'clean'}],
    bench: [{p: 2, skill: 'ba:skill_customerservice', skills: ['ba:skill_customerservice']}],
    addPeople: {assign: [{id: DEE, name: 'Dee Lund', skill: 'ba:skill_customerservice', role: 'Customer service', p: 2}],
                hire: [{skill: 'ba:skill_cleaning', role: 'Cleaning', people: 1}], people: 2, hoursUncovered: 24},
    headcount: {},
    current: {shifts: 2, fragments: 0, coverFragments: 0, cleaning: 1, security: 0,
              list: [{d: 0, s: 0, f: 0, t: 12, p: 0, k: 'clean'}, {d: 1, s: 1, f: 8, t: 20, p: 0}]},
  });
  Object.assign(gifts.fullCover, {shifts: [{d: 1, s: 1, f: 0, t: 12, p: 0}, {d: 1, s: 1, f: 12, t: 24, p: 1}],
    bench: [], headcount: {}, openNow: false, addPeople: {assign: [], hire: [], people: 0, hoursUncovered: 0}});
  const corner = d.staffing.find((r) => r.key === CORNER);
  Object.assign(corner, {shifts: [{d: 3, s: 1, f: 8, t: 20, p: 0}], headcount: {}});
  if (hq) d.businesses.find((b) => b.key === GIFTS).typeSlug = 'ba:businesstype_headquarters';
  return JSON.stringify(d);
}
async function followPrints(page, key, {undo = true} = {}) {
  const follow = async (route) => {
    const req = route.request();
    const sent = JSON.parse(req.postData() || '{}');
    if (req.method() !== 'POST' || sent.dryRun || (sent.kind && sent.kind !== 'schedule')) return route.fallback();
    const res = await route.fetch();
    const body = await res.json();
    if (res.status() === 200 && body.after && body.after.print) {
      await page.evaluate(({key, print, undo, opened}) => {
        const d = JSON.parse(window.buildData || window.baseData);
        d.businesses.find((b) => b.key === key).shiftPrint = print;
        const full = (d.staffing.find((r) => r.key === key) || {}).fullCover;
        if (full && (undo || opened)) full.openNow = !undo;
        window.buildData = JSON.stringify(d);
      }, {key, print: body.after.print, undo: !!body.undo, opened: !!body.openedHours});
    }
    await route.fulfill({response: res, json: body});
  };
  await page.route(`${mockUrl}/write/schedule`, follow);
  if (undo) await page.route(`${mockUrl}/write/undo`, follow);
}
const dryRunOf = (page, kind) => page.waitForRequest((req) => req.url().endsWith(`/write/${kind}`) && req.method() === 'POST'
  && JSON.parse(req.postData() || '{}').dryRun === true);
async function roster(page, key, plan = 'demand') {
  await page.evaluate(({key, plan}) => { spPlanWrite(key, plan); openRoute('staffing/schedules', {pick: key}); }, {key, plan});
  return page.locator('#sp-roster');
}

const HIRE = {
  ida: 'IIIIcandidateIIIIIIIIIII', oskar: 'OOOOcandidateOOOOOOOOOOO', ben: 'BBBBemployeeBBBBBBBBBBBB',
  ana: 'AAAAemployeeAAAAAAAAAAAA', cy: 'CCCCemployeeCCCCCCCCCCCC',
  gifts: {street: 'ba:street_secondavenue', number: 10}, corner: {street: 'ba:street_broadway', number: 2},
  giftsRegister: 'REGISTERaaaaaaaaaaaaaa==ue', cornerRegister: 'REGISTERaaaaaaaaaaaaaa==ay',
};
const WRITES_WITH_HIRE = ['uniforms', 'imports', 'schedule', 'hire'];
const printOf = (key) => JSON.parse(payload).businesses.find((b) => b.key === key).shiftPrint;

function hireBody() {
  const at = (who, post, d) => ({d, shifts: [{f: 8, t: 20, employeeId: who, itemInstanceId: post}]});
  return {
    sites: [{address: HIRE.gifts, expect: printOf(GIFTS), openAllHours: false,
             days: [at(HIRE.ana, HIRE.giftsRegister, 1), at(HIRE.ida, HIRE.giftsRegister, 3), at(HIRE.oskar, HIRE.giftsRegister, 4)]},
            {address: HIRE.corner, expect: printOf('ba:street_broadway#2'), openAllHours: false,
             days: [at(HIRE.cy, HIRE.cornerRegister, 2), at(HIRE.ben, HIRE.cornerRegister, 3)]}],
    hires: [{candidateId: HIRE.ida, address: HIRE.gifts, expect: {wage: 26.5}, seenHoursLeft: 71},
            {candidateId: HIRE.oskar, address: HIRE.gifts, expect: {wage: 22.0}, seenHoursLeft: 5}],
    moves: [{employeeId: HIRE.ben, from: HIRE.gifts, to: HIRE.corner}],
  };
}
const sourceWrite = (page, kind, body, dryRun) =>
  page.evaluate(({kind, body, dryRun}) => window.LEDGER_SOURCE.write(kind, body, {dryRun}), {kind, body, dryRun});

const RENT_ITEM = {address: {street: 'ba:street_secondavenue', number: 10}, pricePerSqm: 3.73,
                   expect: {pricePerSqm: 3.74, pendingPricePerSqm: 0}};

module.exports = {assert, en, enRe, textEn, textRe, spawn, spawnSync, fs, os, path, chromium, root, web, PYTHON, TOKEN, APPROVAL, ORIGIN, GIFTS, BARE, TYPES, withImportFacts, configure, applied, linked, button, passOn, holdSave, holdRefresh, dialog, pair, WAITING, ready, kept, until, setAgain, setAgainOn, watchNow, mockStamp, otherCompany, NOT_LINKED, undoneAndOpen, DEPOT_ADDRESS, supply, importRow, setTo, applyImports, drawnPayload, footOnScreen, ANA, BEN, DEE, REGISTER, CLEAN, CORNER, GIFTS_ADDRESS, withRosters, followPrints, dryRunOf, roster, HIRE, WRITES_WITH_HIRE, printOf, hireBody, sourceWrite, RENT_ITEM,
  get browser(){ return browser; },
  get mock(){ return mock; },
  get mockUrl(){ return mockUrl; },
  get payload(){ return payload; },
  get dir(){ return dir; },
};
