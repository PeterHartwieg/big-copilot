const {boardHtml} = require('./_page.cjs');
const {test, before, after} = require('node:test');
const assert = require('node:assert/strict');
const {en} = require('./_i18n.cjs');
const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const {chromium} = require('playwright');
const root = path.join(__dirname, '..');
const geometry = JSON.parse(fs.readFileSync(path.join(root, 'web/maps/locations.json')));
const at = key => geometry.buildings.find(b => b.key === key);
const HK = ['ba:street_broadwaystreet#1', 'ba:street_broadwaystreet#2', 'ba:street_firstavenue#1', 'ba:street_firstavenue#10', 'ba:street_firstavenue#11',
  'ba:street_firstavenue#12', 'ba:street_firstavenue#13'];
const MT = ['ba:street_broadwaystreet#10', 'ba:street_broadwaystreet#11', 'ba:street_broadwaystreet#13'];
const CLOTHES = 'ba:businesstype_clothingstore', COFFEE = 'ba:businesstype_coffeeshop', LAW = 'ba:businesstype_lawfirm';
const hoodKey = name => `ba:neighborhood_${name.toLowerCase().replace(/[^a-z]/g, '')}`;
const HK_HOOD = hoodKey("Hell's Kitchen"), MT_HOOD = hoodKey('Midtown');
const site = (key, over) => {
  const b = {key, address: at(key).address, hood: hoodKey(at(key).hood), type: 'retail',
    size: 'C', m2: 225, traffic: 50, cap: 30, rent: 100, status: 'vacant', occupant: null, ...over};
  return {deposit: b.rent == null ? null : b.rent * 6, ...b};
};
const PREMISES = {
  buildings: [
    site(HK[0], {traffic: 60, rent: 140, owner: 'city'}),
    site(MT[0], {traffic: 50, m2: 285, cap: 40, rent: 300}),
    site(MT[1], {traffic: 20, m2: 120, cap: 15, rent: 60}),
    site(HK[1], {traffic: 80, rent: 180, status: 'rival', owner: 'rival', ownerRival: 7, occupantRival: 3,
      occupant: {name: 'Bean There', type: 'Coffee Shop', typeSlug: COFFEE}}),
    site(MT[2], {status: 'mine', owner: 'you', occupant: {name: 'HART. Gym', type: 'Gym', typeSlug: 'ba:businesstype_gym'}}),
    site(HK[4], {type: 'office', size: 'J', m2: 180, cap: 10, rent: 90, traffic: 45}),
    site(HK[2], {status: 'mine', owner: 'city'}),
    site(HK[3], {status: 'mine', owner: 'you', occupant: {name: 'HART. Wear', type: 'Clothing Store', typeSlug: CLOTHES}}),
    site(HK[5], {status: 'mine', occupant: {name: 'HART. Threads', type: 'Clothing Store', typeSlug: CLOTHES}}),
    site(HK[6], {status: 'mine', type: 'office', size: 'J', m2: 180, cap: 10}),
  ],
  forSale: [{key: HK[0], address: at(HK[0]).address, hood: HK_HOOD, type: 'retail', size: 'C', m2: 225, price: 750000}],
  demand: {
    [HK_HOOD]: [
      {slug: CLOTHES, type: 'Clothing Store', demand: 77, providers: 2, mine: false, category: 'retail'},
      {slug: COFFEE, type: 'Coffee Shop', demand: 40, providers: 1, mine: false, category: 'retail'},
      {slug: LAW, type: 'Law Firm', demand: 60, providers: 0, mine: false, category: 'office'},
    ],
    [MT_HOOD]: [
      {slug: CLOTHES, type: 'Clothing Store', demand: 50, providers: 3, mine: false, category: 'retail'},
      {slug: COFFEE, type: 'Coffee Shop', demand: 90, providers: 1, mine: false, category: 'retail'},
    ],
  },
  rivals: 12, rivalNames: {},
  rent: {constant: 30, rates: {}, officeFactor: 1.033, check: {leases: 3, worst: 0.003},
    deposit: {factors: {lease: 62.84, warehouse: 93.61}, check: {deposits: 6, worst: 0.004}}},
  caps: {retail: {C: 30}, office: {J: 10}},
};

let browser, server, url, html;
before(async () => {
  html = boardHtml();
  server = http.createServer((req, res) => {
    const route = req.url.split('?')[0];
    const files = {'/maps/locations.json': ['locations.json', 'application/json'],
      '/maps/map-background.svg': ['map-background.svg', 'image/svg+xml'],
      '/maps/floor-plans.json': ['floor-plans.json', 'application/json']};
    if(files[route]){ res.setHeader('Content-Type', files[route][1]); res.end(fs.readFileSync(path.join(root, 'web/maps', files[route][0]))); }
    else { res.setHeader('Content-Type', 'text/html'); res.end(html); }
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  url = `http://127.0.0.1:${server.address().port}`;
  browser = await chromium.launch({headless: true, channel: process.env.PLAYWRIGHT_CHANNEL});
});
after(async () => { await browser?.close(); await new Promise(resolve => server?.close(resolve)); });

async function fixture({character = 'plan-a', preset = {cat: 'retail', type: CLOTHES, hoods: [HK_HOOD]}, stored = null} = {}){
  const page = await browser.newPage({viewport: {width: 1440, height: 1000}});
  const errors = []; page.on('pageerror', e => errors.push(e.message));
  await page.route('https://**', r => r.abort());
  await page.goto(url);
  await page.evaluate(({premises, character, stored, keys}) => {
    window.__writes = [];
    const set = Storage.prototype.setItem;
    Storage.prototype.setItem = function(k, v){ window.__writes.push(String(k)); return set.call(this, k, v); };
    for(const fn of ['replaceState', 'pushState']){
      const orig = history[fn].bind(history);
      history[fn] = (st, ...rest) => { window.__writes.push(`history.${fn}:${JSON.stringify(st)}`); return orig(st, ...rest); };
    }
    if(stored) localStorage.setItem(`ba_finder_v1:${character}`, JSON.stringify(stored));
    window.__writes = [];
    const store = (key, name, hasTraded) => ({key, name, address: '', type: 'Clothing Store', typeSlug: 'ba:businesstype_clothingstore',
      status: 'retail', hasTraded, profit: 0, rent: 100, staff: 0, opened: 18, lines: []});
    D = {meta: {character, day: 20, save: 'Plan'}, businesses: [store(keys[0], 'HART. Wear', false), store(keys[1], 'HART. Threads', true)], alerts: [], minor: {rows: []},
      supply: {shops: []}, daily: [], premises, market: {hoods: [], rows: [], types: [], offices: []}};
    refreshCityMaps();
  }, {premises: PREMISES, character, stored, keys: [HK[3], HK[5]]});
  const state = await page.evaluate(() => JSON.stringify(history.state));
  await page.evaluate(preset => {
    const host = document.createElement('div');
    host.id = 'planHost';
    host.style.cssText = 'position:fixed;left:0;top:0;width:1300px;z-index:1000;background:var(--ground)';
    document.body.appendChild(host);
    window.__planned = [];
    window.__plan = new CityMapView(host, {plan: {preset, onPlan: key => window.__planned.push(key), label: () => 'Plan it here'}});
    return window.__plan.ready;
  }, preset);
  await page.locator('#planHost .place.fr').first().waitFor();
  return {page, errors, state};
}
const rowKeys = page => page.$$eval('#planHost .place.fr', rows => rows.map(r => r.dataset.pick));
const finderWrites = page => page.evaluate(() => window.__writes.filter(w => /ba_finder|^history\./.test(w)));

test('a plan finder opens on the plan: its type fixed, its neighbourhood, premises to rent', async () => {
  const {page, errors} = await fixture();
  try{
    assert.equal(await page.locator('#planHost.city-map.finder.fplan').count(), 1);
    assert.equal(await page.locator('#planHost .places').isVisible(), true);
    assert.equal(await page.locator('#planHost [data-f="tog"]').count(), 0);
    assert.equal(await page.locator('#planHost .map-head').count(), 0);
    assert.equal(await page.locator('#planHost [data-action="full"]').count(), 0);
    assert.deepEqual(await page.$$eval('#planHost .filters .frow:not([hidden]) .lab', l => l.map(x => x.textContent)),
      ['type', 'show', 'where', 'size', 'cap', 'traffic'].map(k => en('map.row.' + k)));
    assert.equal(await page.locator('#planHost .fchip.cat').count(), 0);
    assert.equal(await page.locator('#planHost select[data-f="type"]').count(), 0);
    assert.equal(await page.locator('#planHost .fsaved').count(), 0);
    assert.equal(await page.locator('#planHost .fplan-type').textContent(), 'Clothing Store');
    assert.equal(await page.locator('#planHost .fplan-note').textContent(), en('map.fplan.from'));
    assert.deepEqual(await page.$$eval('#planHost .fchip.show', c => c.map(x => [x.dataset.show, x.classList.contains('on')])), [['rent', true]]);
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2]]);
    assert.deepEqual(await page.$$eval('#planHost .fchip.hd', c => c.map(x => [x.dataset.h, x.classList.contains('on')])),
      [[HK_HOOD, true], [MT_HOOD, false]]);
    await page.locator(`#planHost .fchip.hd[data-h="${MT_HOOD}"]`).click();
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2], MT[0], MT[1]]);
    assert.deepEqual(await page.$$eval('#planHost .place.fr .v.sc', v => v.map(x => x.textContent)), ['46', '39', '25', '10']);
    await page.locator('#planHost .fhead [data-s="traffic"]').click();
    assert.deepEqual(await rowKeys(page), [HK[0], MT[0], HK[2], MT[1]]);
    await page.locator('#planHost .fhead [data-s="m2"]').click();
    assert.deepEqual(await rowKeys(page), [MT[0], HK[0], HK[2], MT[1]]);
    await page.locator('#planHost input[data-f="minTraffic"]').fill('30');
    assert.deepEqual(await rowKeys(page), [MT[0], HK[0], HK[2]]);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

test('a picked row opens its card with the plan\'s button, which hands the building to the plan', async () => {
  const {page, errors} = await fixture({preset: {cat: 'retail', type: CLOTHES, hoods: null}});
  try{
    await page.locator(`#planHost .place[data-pick="${MT[0]}"]`).click();
    await page.locator('#planHost .site.in').waitFor();
    const card = page.locator('#planHost .site');
    const facts = await card.locator('.facts span').allTextContents();
    for(const want of [en('map.fact.cap') + '40', en('map.fact.rent') + '$300', en('map.fact.deposit') + '$1,800']) assert.ok(facts.includes(want), `${want} in ${facts}`);
    const go = card.locator('[data-action="plan"]');
    assert.equal(await go.isVisible(), true);
    assert.equal(await go.textContent(), 'Plan it here');
    assert.equal(await go.getAttribute('class'), 'os-cta sm fplan-go');
    assert.equal(await card.locator('.go2').isVisible(), false);
    assert.equal(await card.locator('.mf-grow').count(), 0);
    assert.equal(await card.locator('h3 a').count(), 0);
    await go.click();
    assert.deepEqual(await page.evaluate(() => window.__planned), [MT[0]]);
    for(const key of [HK[1], MT[2], HK[5], HK[6]]){
      await page.evaluate(key => window.__plan.select(key), key);
      await page.waitForFunction(key => window.__plan.selected === key && document.querySelector('#planHost .site.in'), key);
      assert.equal(await go.isVisible(), false, key);
      assert.equal(await card.locator('a.ss-sl').count(), 0, key);
    }
    for(const key of [HK[2], HK[3]]){
      await page.evaluate(key => window.__plan.select(key), key);
      await page.waitForFunction(key => window.__plan.selected === key && document.querySelector('#planHost .site.in'), key);
      assert.equal(await go.isVisible(), true, key);
      await go.click();
    }
    assert.deepEqual(await page.evaluate(() => window.__planned), [MT[0], HK[2], HK[3]]);
    assert.equal(await page.locator(`#planHost .place[data-pick="${HK[2]}"]`).count(), 1);
    assert.equal(await page.locator(`#planHost .place[data-pick="${HK[3]}"]`).count(), 0);
    const rentedRow = page.locator(`#planHost .place[data-pick="${HK[2]}"]`);
    assert.match(await rentedRow.innerText(), /Already rented/);
    assert.equal(await rentedRow.locator(".dep").innerText(), "$0");
    await page.locator("#planHost .fhead [data-s=deposit]").click();
    assert.equal((await rowKeys(page))[0], HK[2]);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

test('planFor asks the plan\'s new question from the top; the same question keeps the reader\'s place', async () => {
  const {page, errors} = await fixture({preset: {cat: 'retail', type: CLOTHES, hoods: null}});
  try{
    await page.locator(`#planHost .place[data-pick="${HK[0]}"]`).click();
    await page.locator('#planHost .site.in').waitFor();
    await page.locator('#planHost input[data-f="minM2"]').fill('200');
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2], MT[0]]);
    await page.evaluate(() => window.__plan.planFor({cat: 'retail', type: 'ba:businesstype_clothingstore', hoods: null}));
    await page.evaluate(() => window.__plan.ready);
    assert.equal(await page.evaluate(() => window.__plan.selected), HK[0]);
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2], MT[0]]);
    await page.evaluate(coffee => window.__plan.planFor({cat: 'retail', type: coffee, hoods: null}), COFFEE);
    await page.waitForFunction(() => document.querySelector('#planHost .fplan-type').textContent === 'Coffee Shop');
    assert.equal(await page.evaluate(() => window.__plan.selected), null);
    assert.equal(await page.locator('#planHost .site').isVisible(), false);
    assert.deepEqual(await rowKeys(page), [MT[0], HK[0], HK[2], MT[1]]);
    assert.deepEqual(await page.$$eval('#planHost .place.fr .v.sc', v => v.map(x => x.textContent)), ['45', '24', '20', '18']);
    assert.equal(await page.locator('#planHost input[data-f="minM2"]').inputValue(), '0');
    assert.equal(await page.locator('#planHost .places .list').evaluate(l => l.scrollTop), 0);
    await page.evaluate(law => window.__plan.planFor({cat: 'office', type: law, hoods: null}), LAW);
    await page.waitForFunction(() => document.querySelector('#planHost .fplan-type').textContent === 'Law Firm');
    assert.deepEqual(await rowKeys(page), [HK[6], HK[4]]);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

test('a plan finder stores nothing and never touches the history entry', async () => {
  const stored = {cat: 'office', type: LAW, show: 'takeover', hoods: [MT_HOOD], layouts: [], minM2: 500, maxM2: 0,
    minCap: 0, maxCap: 0, minTraffic: 0, sort: 'traffic', sortPicked: true};
  const {page, errors, state} = await fixture({stored});
  try{
    assert.equal(await page.locator('#planHost .fplan-type').textContent(), 'Clothing Store');
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2]]);
    assert.equal(await page.locator('#planHost input[data-f="minM2"]').inputValue(), '0');
    await page.locator(`#planHost .fchip.hd[data-h="${MT_HOOD}"]`).click();
    await page.locator('#planHost .fhead [data-s="cap"]').click();
    await page.locator('#planHost input[data-f="maxCap"]').fill('35');
    await page.locator(`#planHost .place[data-pick="${HK[0]}"]`).click();
    await page.locator('#planHost .site.in').waitFor();
    await page.locator('#planHost .site [data-action="plan"]').click();
    await page.locator('#planHost .site [data-action="close"]').click();
    await page.evaluate(coffee => window.__plan.planFor({cat: 'retail', type: coffee, hoods: null}), COFFEE);
    await page.evaluate(() => { refreshCityMaps(); return window.__plan.ready; });
    assert.deepEqual(await finderWrites(page), []);
    assert.equal(await page.evaluate(() => JSON.stringify(history.state)), state);
    assert.deepEqual(await page.evaluate(k => JSON.parse(localStorage.getItem(k)), 'ba_finder_v1:plan-a'), stored);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

test('the City map page\'s finder and a plan\'s finder never see each other', async () => {
  const {page, errors} = await fixture();
  try{
    await page.evaluate(() => showPage('map'));
    await page.locator('#cityMapPage .map-canvas').waitFor();
    await page.waitForFunction(() => document.querySelector('#cityMapPage .map-canvas')?.getAttribute('viewBox'));
    await page.evaluate(() => { document.getElementById('planHost').style.display = 'none'; });
    await page.locator('#cityMapPage .fswitch .ibtn').click();
    await page.locator('#cityMapPage .place.fr').first().waitFor();
    assert.deepEqual(await page.evaluate(() => [cityMapPage.fs.cat, cityMapPage.fs.type, cityMapPage.fs.hoods]), ['retail', '', null]);
    assert.deepEqual(await page.$$eval('#cityMapPage .place.fr', r => r.map(x => x.dataset.pick)), [HK[0], MT[0], HK[2], MT[1]]);
    assert.equal(await page.locator('#cityMapPage .fplan-type').count(), 0);
    assert.equal(await page.locator('#cityMapPage .fplan-go').count(), 1);
    await page.locator('#cityMapPage .fchip.cat[data-cat="office"]').click();
    await page.locator(`#cityMapPage .place[data-pick="${HK[4]}"]`).click();
    await page.locator('#cityMapPage .site.in').waitFor();
    assert.equal(await page.locator('#cityMapPage .site .fplan-go').isVisible(), false);
    assert.equal(await page.evaluate(() => JSON.parse(localStorage.getItem('ba_finder_v1:plan-a')).cat), 'office');
    assert.deepEqual(await page.evaluate(() => [window.__plan.fs.cat, window.__plan.fs.type, window.__plan.fs.hoods, window.__plan.fs.on]),
      ['retail', CLOTHES, [HK_HOOD], true]);
    await page.evaluate(() => { document.getElementById('planHost').style.display = ''; window.__plan.planFor(window.__plan.planning.preset); return window.__plan.ready; });
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2]]);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});

test('a new character keeps the plan\'s question; a plan whose host is gone is let go', async () => {
  const {page, errors} = await fixture();
  try{
    await page.locator(`#planHost .place[data-pick="${HK[0]}"]`).click();
    await page.locator('#planHost .site.in').waitFor();
    await page.evaluate(() => { D = {...D, meta: {...D.meta, character: 'plan-b'}}; refreshCityMaps(); });
    await page.waitForFunction(() => window.__plan.selected === null);
    assert.deepEqual(await page.evaluate(() => [window.__plan.fs.cat, window.__plan.fs.type, window.__plan.fs.hoods, window.__plan.fs.on]),
      ['retail', CLOTHES, [HK_HOOD], true]);
    assert.deepEqual(await rowKeys(page), [HK[0], HK[2]]);
    await page.evaluate(() => { document.getElementById('planHost').remove(); refreshCityMaps(); });
    assert.equal(await page.evaluate(() => mapViews.has(window.__plan)), false);
    assert.deepEqual(await finderWrites(page), []);
    assert.deepEqual(errors, []);
  } finally { await page.close(); }
});
