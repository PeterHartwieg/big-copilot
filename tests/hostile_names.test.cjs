const {test, before, after} = require('node:test');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {chromium} = require('playwright');

const root = path.join(__dirname, '..');
const PYTHON = process.env.PYTHON || 'python';
const NAMES = JSON.parse(spawnSync(PYTHON, ['-c',
  'import json, sys; sys.path.insert(0, "tests"); import hostile_names_fixture as h; '
  + 'print(json.dumps({k: getattr(h, k) for k in ["SHOP", "GIFTS", "DEPOT", "FACTORY", "PRODUCT", "PERSON", "RIVAL_SHOP", "INGREDIENT"]}))'],
{cwd: root}).stdout.toString());
const base = name => name.replace(/^\[[^\]]*\]\s*/, '');

let browser, html;
before(async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'hostile-names-'));
  try {
    const out = path.join(dir, 'board.html');
    const made = spawnSync(PYTHON, [path.join(root, 'tests', 'hostile_names_fixture.py'), out], {cwd: root});
    assert.equal(made.status, 0, made.stderr?.toString());
    html = fs.readFileSync(out, 'utf8');
  } finally { fs.rmSync(dir, {recursive: true, force: true}); }
  browser = await chromium.launch({headless: true, channel: process.env.PLAYWRIGHT_CHANNEL});
});
after(async () => { await browser?.close(); });

async function board(t, width = 1280){
  const context = await browser.newContext({viewport: {width, height: 1000}});
  t.after(() => context.close());
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(String(e)));
  t.after(() => assert.deepEqual(errors, [], 'no script error on the page'));
  await context.route('https://**', route => route.abort());
  await context.route('http://board.test/**', route =>
    route.fulfill({contentType: 'text/html; charset=utf-8', body: html}));
  await page.goto('http://board.test/');
  return page;
}
const injected = page => page.evaluate(() => ({
  grown: [...document.querySelectorAll('bc-xss, img[src="x"], [onmouseover]')].map(el => {
    const host = el.closest('[id]');
    return `${el.tagName.toLowerCase()} in #${host ? host.id : '?'}`;
  }),
  ran: window.__xss ?? null,
}));
const clean = {grown: [], ran: null};

test('the payload inlined in the page survives "</script>" and "<!--<script" in a name', async t => {
  const page = await board(t);
  assert.equal(await page.evaluate(() => typeof D !== 'undefined' && !!D), true, 'the board has its numbers');
  assert.deepEqual(await page.evaluate(() => D.businesses.map(b => b.name).slice(0, 4)),
    [NAMES.SHOP, NAMES.GIFTS, NAMES.DEPOT, NAMES.FACTORY]);
  assert.match(await page.title(), /^Hostile <bc-xss> & <\/script> Co · Big Copilot$/);
});

test('every page, view and site page prints the names as text', async t => {
  const page = await board(t);
  const seen = {};
  const views = await page.evaluate(() => PAGES.map(p => [p.id, SUBS[p.id] ? SUBS[p.id].items.map(i => i[0]) : [null]]));
  for (const [p, subs] of views) {
    for (const v of subs) {
      await page.evaluate(([p, v]) => { showPage(p); if (v) showSub(p, v); }, [p, v]);
      assert.deepEqual(await injected(page), clean, `${p}${v ? `/${v}` : ''}`);
      seen[`${p}${v ? `/${v}` : ''}`] = await page.evaluate(() =>
        [...document.querySelectorAll('.page')].find(el => !el.hidden).textContent);
    }
  }
  for (const v of ['changes', 'imports', 'deliveries', 'production', 'flow']) {
    await page.evaluate(v => { showPage('supply'); sbWhich = 'all'; sbMode.imports = sbMode.deliveries = sbMode.production = 'all';
      showSub('supply', v); drawSupplyView(v); wireAll(); }, v);
    assert.deepEqual(await injected(page), clean, `supply/${v}, everything`);
  }
  await page.evaluate(() => { showPage('company'); showSub('company', 'results'); });
  await page.$$eval('#secPortfolio tr.chain', rows => rows.forEach(r => r.click()));
  assert.deepEqual(await injected(page), clean, 'chains unfolded');
  for (const v of ['types', 'mine', 'new']) {
    await page.evaluate(v => { showPage('growth'); showSub('growth', 'market'); marketView = v; showAllMarket = true; drawMarket(); }, v);
    assert.deepEqual(await injected(page), clean, `market ${v}`);
    assert.ok((await page.locator('#market').textContent()).toLowerCase().replace(/[^a-z]/g, '').includes('bcxssxy'), `market ${v} names the neighbourhood`);
    if (v === 'mine') assert.ok((await page.locator('#market').textContent()).includes(NAMES.PRODUCT), `market ${v} names the product`);
  }
  assert.ok((await page.locator('#movers').textContent()).toLowerCase().replace(/[^a-z]/g, '').includes('bcxssxy'), 'the demand wave names the neighbourhood');
  await page.evaluate(() => {
    showPage('growth'); showSub('growth', 'plan'); planType = 'ba:businesstype_liquorstore'; planCounts = {}; drawPlan();
  });
  await page.$$eval('#planBody a[data-d="1"]', links => links.forEach(a => a.click()));
  assert.deepEqual(await injected(page), clean, 'plan a chain');
  assert.ok(await page.locator('#ingBody tr').count() >= 1, 'the ingredient table is drawn');
  await page.evaluate(() => { showPage('supply'); sbMode.production = 'all'; showSub('supply', 'production'); drawSupplyView('production'); wireAll(); });
  assert.deepEqual(await injected(page), clean, 'factory lines');
  assert.ok(await page.locator('#secProduction select.linepick').count() >= 1, 'the picker is drawn');
  await page.evaluate(() => { sbMode.imports = 'all'; showSub('supply', 'imports'); drawSupplyView('imports'); wireAll(); });
  assert.ok((await page.locator('#secImports').textContent()).includes(NAMES.INGREDIENT), 'the depot line is named');
  const sites = await page.evaluate(() => D.businesses.filter(b => b.status !== 'home').map(b => b.key));
  const heads = [];
  for (const key of sites) {
    await page.evaluate(k => openSite(k), key);
    assert.deepEqual(await injected(page), clean, `site ${key}`);
    heads.push(await page.locator('#sitePanel .sitehead h2').innerText());
    seen[key] = await page.locator('#sitePanel').textContent();
  }
  for (const name of [NAMES.SHOP, NAMES.GIFTS, NAMES.DEPOT, NAMES.FACTORY])
    assert.ok(heads.some(h => h.split('\n')[0].trim() === base(name)), `${base(name)} heads its page: ${heads.join(' | ')}`);

  const has = (where, text) => assert.ok(seen[where].includes(text), `${where} shows ${text}`);
  has('today', base(NAMES.SHOP));
  has('company/products', NAMES.PRODUCT);
  has('growth/market', NAMES.PRODUCT);
  has('company/results', NAMES.DEPOT.split(' <img')[0]);
  has(sites[0], NAMES.PRODUCT);
  has(sites[0], NAMES.PERSON);
  has(sites[1], 'Bc XssGiftshop');
  has(sites[1], '19 Broadway bc-xssstreet');
  assert.ok((await page.locator('#flow').textContent()).includes('<bc-xss>'), 'the flow box names the tag');
  assert.deepEqual(await injected(page), clean);
});

test('the goods-flow chain on a phone prints the names as text, overview and each site followed', async t => {
  const page = await board(t, 390);
  await page.evaluate(() => { showPage('supply'); showSub('supply', 'flow'); drawSupplyView('flow'); wireAll(); drawFlow(); });
  assert.equal(await page.locator('#flowChain').isVisible(), true, 'the chain is drawn at 390 px');
  assert.deepEqual(await injected(page), clean, 'the chain');
  const chain = () => page.locator('#flowChain').textContent();
  assert.ok((await chain()).includes('<bc-xss>'), 'the chain names the tag');
  for (const g of await page.$$eval('#flowChain [data-fc-group]', gs => gs.map(el => el.dataset.fcGroup))) {
    await page.evaluate(g => { flowOpenGroup = g; drawFlow(); }, g);
    assert.deepEqual(await injected(page), clean, `group ${g}`);
  }
  const ids = await page.evaluate(() => D.supply.graph.nodes.map(n => n.id));
  const seen = [];
  for (const id of ids) {
    await page.evaluate(id => flowFocus(id), id);
    assert.deepEqual(await injected(page), clean, `following ${id}`);
    seen.push(await chain());
  }
  for (const name of [NAMES.DEPOT, NAMES.FACTORY])
    assert.ok(seen.some(text => text.includes(base(name))), `${base(name)} is followed by name`);
});

test('the search palette lists the names as text', async t => {
  const page = await board(t);
  for (const q of ['Tom', 'Depot', 'Brew', 'Beer', 'Corner']) {
    await page.evaluate(q => ssOpen(q), q);
    assert.ok(await page.locator('#ssPal').isVisible() || await page.locator('#ssInput').isVisible(), 'the palette is open');
    assert.equal(await page.locator('#ssInput').inputValue(), q);
    assert.deepEqual(await injected(page), clean, `search ${q}`);
    await page.evaluate(() => ssClose());
  }
});
