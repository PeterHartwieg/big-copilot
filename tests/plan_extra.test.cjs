const {boardHtml} = require('./_page.cjs');
const {test, before, after} = require('node:test');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const path = require('node:path');
const {chromium} = require('playwright');

const root = path.join(__dirname, '..');
const FLORIST = 'ba:businesstype_florist', GIFT = 'ba:businesstype_giftshop', ITEM = 'ba:itemname_';
const KEY = 'ba_plan_extra_v1:plan-fixture';
let browser, html, plan;

function planData(){
  const code = 'import sys, json; sys.path.insert(0, "tests")\n'
    + 'from test_plan_regressions import PlannerRegressions\n'
    + 'PlannerRegressions.setUpClass(); t = PlannerRegressions()\n'
    + 'shop = lambda soda: {"status": "retail", "revenue": 1000, "typeSlug": "' + FLORIST + '", "lines": ['
    + '{"slug": "' + ITEM + 'cheapflower", "price": 25, "rate": 150}, {"slug": "' + ITEM + 'expensiveflower", "price": 40, "rate": 150},'
    + ' {"slug": "' + ITEM + 'energydrink", "price": 4, "rate": 20}]'
    + ' + ([{"slug": "' + ITEM + 'sodacan", "price": 3, "rate": 30}] if soda else [])}\n'
    + 'print(json.dumps(t.plan(businesses=[shop(True), shop(False), shop(False), shop(False)])))';
  const result = spawnSync(process.env.PYTHON || 'python', ['-c', code], {cwd: root, maxBuffer: 16 * 1024 * 1024});
  assert.equal(result.status, 0, result.stderr?.toString());
  return JSON.parse(result.stdout.toString());
}

before(async () => {
  html = boardHtml();
  plan = planData();
  browser = await chromium.launch({headless: true, channel: process.env.PLAYWRIGHT_CHANNEL});
});
after(async () => { await browser?.close(); });

async function board(saved, viewport = {width: 1280, height: 1000}){
  const page = await browser.newPage({viewport});
  await page.route('https://**', route => route.abort());
  await page.route('http://board.test/**', route => route.fulfill({contentType: 'text/html', body: html}));
  await page.goto('http://board.test/');
  await page.evaluate(([plan, saved, key]) => {
    localStorage.clear();
    if(saved) localStorage.setItem(key, saved);
    D = {meta: {character: 'plan-fixture', save: 'Fixture', day: 10}, businesses: [],
      supply: {shops: [], idle: [], imports: [], factories: {sites: [], depots: {}, depotOther: {}}}, plan};
    document.body.classList.add('has-board');
    document.querySelectorAll('.page').forEach(el => { el.hidden = el.id !== 'pageGrowth'; });
    document.querySelectorAll('#pageGrowth section').forEach(el => { el.hidden = false; el.classList.add('measured'); });
    planType = 'ba:businesstype_florist'; planCounts = {}; planExtra = null;
    drawPlan(); wirePlan();
  }, [plan, saved || null, KEY]);
  return page;
}
const ingRows = page => page.$$eval('#ingBody tr', rows => rows.map(tr => ({
  name: tr.dataset.name, by: tr.cells[1].textContent.trim(), week: tr.querySelector('.wk').textContent})));
const line = (page, slug) => page.locator(`#planBody tr.line[data-slug="${slug}"]`);
const perShop = (page, slug) => page.evaluate(slug => ofTable.rows.find(r => r.slug === slug).perShop, slug);
const added = slugs => JSON.stringify({[FLORIST]: Object.fromEntries(slugs.map(s => [ITEM + s, null]))});

test('the catalogue offers what a Florist can additionally sell, heaviest first', () => {
  const extra = plan.catalogue[FLORIST].extra;
  assert.deepEqual(extra.map(([slug]) => slug.replace(ITEM, '')),
    ['sodacan', 'energydrink', 'umbrella', 'cheapgift', 'expensivegift']);
  assert.equal(plan.own[FLORIST].perDay[ITEM + 'sodacan'], 30);
  assert.deepEqual(plan.own[FLORIST].sellers, {[ITEM + 'sodacan']: 1, [ITEM + 'energydrink']: 4});
});

test('adding a product gives it a line, a typed rate reworks Supplies, and its raw material joins Ingredients', async () => {
  const page = await board();
  try{
    assert.equal(await page.locator('#planBody tr.line').count(), 2);
    assert.match(await page.locator('.pc-add').textContent(), /Add product\s*5 more/);
    const before = (await ingRows(page)).map(r => r.name);

    await page.click('.pc-add');
    const pop = page.locator('#pcPop');
    assert.equal(await pop.isVisible(), true);
    assert.match(await pop.locator('.pc-pop-h b').textContent(), /^Florist also sells$/i);
    assert.match(await pop.locator('[data-pc-pick$="umbrella"]').textContent(), /75%/);
    await pop.locator('[data-pc-pick$="umbrella"]').click();
    assert.equal(await pop.isVisible(), false);

    const umbrella = line(page, ITEM + 'umbrella');
    assert.equal(await umbrella.count(), 1);
    assert.match(await page.locator('.pc-add').textContent(), /4 more/);
    const field = umbrella.locator('[data-pc-rate]');
    assert.equal(await field.inputValue(), '110');
    assert.match(await umbrella.locator('.pc-rate').textContent(), /your estimate/);

    const fresh = (await ingRows(page)).filter(r => !before.includes(r.name));
    assert.ok(fresh.length >= 1, 'the umbrella brings raw material of its own');
    const umbrellaName = await page.evaluate(slug => ofLines().find(l => l.slug === slug).name, ITEM + 'umbrella');
    fresh.forEach(r => assert.equal(r.by, umbrellaName));

    await field.fill('40');
    assert.match(await umbrella.locator('.covers .sub').textContent(), /shops take 1,120/);
    assert.equal(await page.evaluate(() => document.activeElement && document.activeElement.dataset.pcRate), ITEM + 'umbrella');
    assert.deepEqual(JSON.parse(await page.evaluate(key => localStorage.getItem(key), KEY)), {[FLORIST]: {[ITEM + 'umbrella']: 40}});
    assert.match(await page.getAttribute('#vFootMade', 'data-tip'), /^The shops take 9,520 units a week/);

    assert.match(await line(page, ITEM + 'cheapflower').locator('.covers .sub').textContent(), /shops take 4,200/);

    await umbrella.locator('.pc-x').click();
    assert.equal(await line(page, ITEM + 'umbrella').count(), 0);
    assert.deepEqual((await ingRows(page)).map(r => r.name), before);
  } finally { await page.close(); }
});

test('a product every shop sells runs on its measured rate, with no field', async () => {
  const page = await board(added(['energydrink']));
  try{
    const drink = line(page, ITEM + 'energydrink');
    assert.equal(await drink.count(), 1);
    assert.equal(await drink.locator('[data-pc-rate]').count(), 0);
    assert.equal(await perShop(page, ITEM + 'energydrink'), 20);
    assert.match(await drink.locator('.covers .sub').textContent(), /shops take 560/);
  } finally { await page.close(); }
});

test('a product only some shops trial is spread over all of them, and stays the player\'s to type', async () => {
  const page = await board(added(['sodacan']));
  try{
    const soda = line(page, ITEM + 'sodacan');
    assert.equal(await soda.locator('[data-pc-rate]').inputValue(), '8');
    assert.match(await soda.locator('.pc-rate em').getAttribute('data-tip'), /^1 of your 4 Florist shops sell this/);
    assert.match(await soda.locator('.covers .sub').textContent(), /shops take 224/);
    await soda.locator('[data-pc-rate]').fill('25');
    assert.match(await soda.locator('.covers .sub').textContent(), /shops take 700/);
  } finally { await page.close(); }
});

test('a typed rate is restored from storage, and survives a type switch and a live redraw', async () => {
  const page = await board(JSON.stringify({[FLORIST]: {[ITEM + 'umbrella']: 40}}));
  try{
    assert.equal(await line(page, ITEM + 'umbrella').locator('[data-pc-rate]').inputValue(), '40');
    await page.evaluate(gift => { planType = gift; planCounts = {}; drawPlan(); }, GIFT);
    assert.equal(await line(page, ITEM + 'umbrella').locator('[data-pc-rate]').count(), 0);
    await page.evaluate(f => { planType = f; planCounts = {}; drawPlan(); }, FLORIST);
    const field = line(page, ITEM + 'umbrella').locator('[data-pc-rate]');
    assert.equal(await field.inputValue(), '40');
    await field.click();
    await page.evaluate(() => { const el = document.querySelector('[data-pc-rate]'); el.setSelectionRange(1, 1); drawPlan(); });
    assert.deepEqual(await page.evaluate(() => {
      const a = document.activeElement;
      return [a && a.dataset.pcRate, a && a.selectionStart];
    }), [ITEM + 'umbrella', 1]);
  } finally { await page.close(); }
});

test('a typed rate reads a decimal comma or point, thousands separators, and never goes below 0', async () => {
  const page = await board(added(['umbrella']));
  try{
    const field = line(page, ITEM + 'umbrella').locator('[data-pc-rate]');
    const cases = [['12,5', 12.5], ['12.5', 12.5], ['1,200', 1200], ['1.200', 1200], ['-5', 0], ['', 0], ['0', 0], ['7,25', 7.3]];
    for(const [text, rate] of cases){
      await field.fill(text);
      assert.equal(await field.inputValue(), text, 'the text stays as typed');
      assert.equal(await perShop(page, ITEM + 'umbrella'), rate, text);
    }
    await field.fill('12,5');
    assert.match(await line(page, ITEM + 'umbrella').locator('.covers .sub').textContent(), /shops take 350/);
    await field.fill('');
    await page.evaluate(() => drawPlan());
    assert.deepEqual(await page.evaluate(() => { const a = document.activeElement; return [a.dataset.pcRate, a.value]; }),
      [ITEM + 'umbrella', '']);
    await page.keyboard.type('3');
    assert.equal(await line(page, ITEM + 'umbrella').locator('[data-pc-rate]').inputValue(), '3');
  } finally { await page.close(); }
});

test('the Add product row goes once everything is added', async () => {
  const page = await board(added(['sodacan', 'energydrink', 'umbrella', 'cheapgift']));
  try{
    await page.click('.pc-add');
    await page.locator('#pcPop [data-pc-pick$="expensivegift"]').click();
    assert.equal(await page.locator('.pc-add').count(), 0);
    assert.equal(await page.evaluate(() => document.activeElement.dataset.pcX), ITEM + 'expensivegift');
  } finally { await page.close(); }
});

test('the picker closes on Escape and on a press outside it', async () => {
  const page = await board();
  try{
    await page.click('.pc-add');
    await page.keyboard.press('Escape');
    assert.equal(await page.locator('#pcPop').isVisible(), false);
    assert.equal(await page.evaluate(() => document.activeElement.classList.contains('pc-add')), true);
    await page.click('.pc-add');
    await page.mouse.click(5, 990);
    assert.equal(await page.locator('#pcPop').isVisible(), false);
  } finally { await page.close(); }
});

test('in a short window the picker stays inside it and its list scrolls', async () => {
  const page = await board(null, {width: 1280, height: 420});
  try{
    await page.evaluate(() => {
      const b = document.querySelector('.pc-add');
      window.scrollBy(0, b.getBoundingClientRect().top - 194);
    });
    await page.click('.pc-add');
    const scrolled = await page.evaluate(() => window.scrollY);
    const box = await page.locator('#pcPop').boundingBox();
    assert.ok(box.y >= 12 && box.y + box.height <= 420 - 12 + 1, JSON.stringify(box));
    assert.ok(await page.evaluate(() => { const p = document.getElementById('pcPop'); return p.scrollHeight > p.clientHeight; }));
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    for(let i = 0; i < 4; i++) await page.mouse.wheel(0, 200);
    await page.waitForTimeout(200);
    assert.ok(await page.evaluate(() => document.getElementById('pcPop').scrollTop > 0), 'the list stayed scrolled');
    assert.equal(await page.evaluate(() => window.scrollY), scrolled, 'the page under it did not scroll');
    const last = page.locator('#pcPop .pc-opt').last();
    const lb = await last.boundingBox();
    assert.ok(lb.y + lb.height <= box.y + box.height + 1, JSON.stringify({lb, box}));
    await last.click();
    assert.equal(await line(page, ITEM + 'expensivegift').count(), 1);
  } finally { await page.close(); }
});
