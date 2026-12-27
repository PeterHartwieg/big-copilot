'use strict';
const {test} = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const H = require('./_page.cjs');
const {en} = require('./_i18n.cjs');
const browser = H.suiteBrowser();
const fixture = path.join(__dirname, 'fixtures/payload_snapshot/data_day47_history.json');

async function board(t, hash, viewport = {width: 1280, height: 720}){
  const {page} = await H.openPage(t, await browser(), {html: H.boardHtml(fixture), hash, viewport, reducedMotion: 'reduce'});
  await page.waitForFunction(() => typeof hasData === 'function' && hasData());
  return page;
}

async function runsOut(page, amounts){
  return page.evaluate(amounts => {
    const retail = () => D.businesses.filter(b => b.status === 'retail');
    while(retail().length < amounts.length) D.businesses.push({...retail()[0], key: `ba:street_more#${D.businesses.length}`, name: `More Shop ${D.businesses.length}`});
    const shops = retail().slice(0, amounts.length);
    const ask = {};
    D.alerts = shops.map((b, i) => {
      b.type = 'Gym';
      const a = {group: 'wholesale', level: 'critical', site: b.name, siteKey: b.key, id: `w-${i}`, worth: null, unit: '',
        text: `${b.name} Energy Drink runs out before Monday; 0 left at 17/day`, ev: {slug: 'ba:itemname_energydrink'}};
      ask[a.id] = [{key: `buy-${i}`, kind: 'once', mode: null, current: null, proposed: amounts[i]}];
      return a;
    });
    D.minor = {gate: 0, rows: []};
    alertGroupPrefs.wholesale = true;
    ovPlanRows = a => ask[a.id] || [];
    openRoute('overview'); drawAlerts(); wireAll();
    return shops.map(b => b.key);
  }, amounts);
}

test('the same shortage and purchase at several sites is one headline over selectable sites', async t => {
  const page = await board(t, '#overview');
  await runsOut(page, [22, 22]);
  assert.equal(await page.locator('#alerts .ov-group').count(), 1);
  const head = await page.locator('#alerts .ov-gh').innerText();
  assert.match(head, /Energy Drink runs out before Monday/);
  assert.ok(head.includes(en('today.do.once', {n: 22})), head);
  assert.equal(await page.locator('#alerts .ov-group .find.ov-in').count(), 2);
  assert.equal(await page.locator('#alerts .ov-group .find.ov-in .ov-act').count(), 2, 'each site keeps its own action');
  assert.match(await page.locator('#alertSection .sev').first().innerText(), /2/, 'the count stays in sites');
});

test('a different purchase splits its site out of the group', async t => {
  const page = await board(t, '#overview');
  await runsOut(page, [22, 40]);
  assert.equal(await page.locator('#alerts .ov-group').count(), 0);
  const all = await page.locator('#alerts').innerText();
  assert.ok(all.includes(en('today.do.once', {n: 22})) && all.includes(en('today.do.once', {n: 40})), all);
});

const markBought = (page, ...keys) => page.evaluate(keys => {
  const d = sbData(); keys.forEach(k => d.marks.add(k)); drawAlerts(); wireAll();
}, keys);

test('a marked purchase leaves the group instruction, and a fully marked group gives none', async t => {
  const page = await board(t, '#overview');
  await runsOut(page, [22, 22, 22]);
  await markBought(page, 'buy-0');
  const group = page.locator('#alerts .ov-group');
  assert.equal(await group.count(), 1);
  assert.equal(await group.locator('.find').count(), 2);
  assert.equal(await group.locator('.find[data-id="w-0"]').count(), 0);
  assert.ok((await group.locator('.ov-do').innerText()).includes(en('today.do.once', {n: 22})));
  const marked = page.locator('#alerts .find[data-id="w-0"]');
  assert.equal(await marked.count(), 1, 'the marked finding stays listed');
  assert.equal(await marked.locator('.ov-do').count(), 0);
  await markBought(page, 'buy-1', 'buy-2');
  assert.equal(await group.locator('.find').count(), 3);
  assert.equal(await page.locator('#alerts .ov-do').count(), 0);
});

test('marking a change in Supply redraws Overview on the way back', async t => {
  const page = await board(t, '#overview');
  const stale = await page.evaluate(() => {
    openRoute('supply/deliveries');
    const d = sbData(); sbSaveMarks(d);
    return [...pageStale].filter(r => r[0] === 'today').length;
  });
  assert.ok(stale > 0);
  await page.evaluate(() => openRoute('overview'));
  assert.equal(await page.evaluate(() => [...pageStale].filter(r => r[0] === 'today').length), 0);
});

test('Needs a change lists open purchases before unplanned shelves; Everything and a chosen sort do not', async t => {
  const page = await board(t, '#supply/deliveries');
  const order = (mode, sort, marked = []) => page.evaluate(([mode, sort, marked]) => {
    const s = D.businesses.findIndex(b => b.status === 'retail');
    const shelf = (slug, st) => ({s, slug, item: slug, sold: 5, stock: 1, target: 0, st});
    D.supply.shops = [...Array.from({length: 20}, (_, i) => shelf(`plain${String(i).padStart(2, '0')}`, 'noplan')), shelf('zbuy1', 'tight'), shelf('zbuy2', 'tight')];
    D.supply.facts = {[s]: Object.fromEntries(D.supply.shops.map(r => [r.slug, {st: r.st, lvl: 'info', why: ''}]))};
    D.supply.idle = [];
    const real = sbData(), rows = ['zbuy1', 'zbuy2'].map((slug, i) => ({i, key: slug, kind: 'once', site: s, slug, item: slug, current: null, proposed: 22}));
    const d = {...real, rows, marks: new Set(marked), at: new Map(rows.map(r => [`${s}|${r.slug}`, [r]]))};
    sbWhich = mode; supplySort.shops = sort;
    const box = document.createElement('div');
    box.innerHTML = sbShopsPart(d, new Set(), 'deliveries').html;
    return [...box.querySelectorAll('tbody td.nm')].map(td => td.textContent.trim());
  }, [mode, sort, marked]);
  assert.deepEqual((await order('changes', null)).slice(0, 3), ['zbuy1', 'zbuy2', 'plain00']);
  const partly = await order('changes', null, ['zbuy1']);
  assert.deepEqual([partly[0], partly.at(-1)], ['zbuy2', 'zbuy1']);
  assert.deepEqual((await order('all', null)).slice(-2), ['zbuy1', 'zbuy2']);
  assert.equal((await order('changes', {col: 1, dir: 1}))[0], 'plain00');
});

test('the severity filter says what a press does, in the right number', async t => {
  const page = await board(t, '#overview');
  await runsOut(page, [22, 22]);
  const crit = page.locator('#alertSection .sev').first();
  const tip = () => crit.evaluate(el => el.dataset.tip || el.title);
  assert.equal(await tip(), en('today.sev.hide.crit', {n: 2}));
  await crit.click();
  assert.equal(await tip(), en('today.sev.show.crit', {n: 2}));
  await runsOut(page, [22]);
  assert.match(await tip(), /critical finding$/);
});

test('a change that rounds to nothing is a neutral zero', async t => {
  const page = await board(t, '#overview');
  const cells = await page.evaluate(() => [-0.004, 0.004, -0.02].map(v => { const d = document.createElement('div'); d.innerHTML = wow(v, 1000, 1004, ''); return [d.textContent, d.firstChild.className]; }));
  assert.deepEqual(cells.map(c => c[0]), ['0%', '0%', '-2%']);
  assert.equal(cells[0][1], cells[1][1]);
  assert.notEqual(cells[0][1], cells[2][1]);
});

const manySites = page => page.evaluate(() => {
  const base = D.businesses.find(b => b.status === 'retail');
  for(let i = 0; i < 30; i++) D.businesses.push({...base, key: `ba:street_extra#${i}`, name: `Extra Shop ${i}`, address: `${i} Extra Street`});
  drawSchedules(); wireAll();
});

test('the Schedules picker searches, and a late pick keeps its place in the list', async t => {
  const page = await board(t, '#staffing/schedules');
  await manySites(page);
  const late = page.locator('[data-sched-pick="ba:street_extra#28"]');
  await late.scrollIntoViewIfNeeded();
  const before = await page.evaluate(() => $('schPick').scrollTop);
  assert.ok(before > 0);
  await late.click();
  assert.ok(Math.abs(await page.evaluate(() => $('schPick').scrollTop) - before) < 60);
  assert.equal(await late.getAttribute('aria-pressed'), 'true');
  assert.match(await page.locator('[data-sched-open]').innerText(), /Extra Shop 28/, 'the chosen site is pinned');
  await page.locator('#schFind').fill('extra shop 7');
  assert.equal(await page.locator('#schPick .sch-item:visible').count(), 1);
  await page.locator('#schFind').fill('zzz');
  assert.equal(await page.locator('#schPick .sch-nomatch').innerText(), en('co.sched.find.none'));
});

test('on a phone the chosen site opens the list, and a pick closes it and shows the schedule', async t => {
  const page = await board(t, '#staffing/schedules', {width: 390, height: 844});
  await manySites(page);
  const cur = page.locator('[data-sched-open]');
  assert.equal(await cur.getAttribute('aria-expanded'), 'false');
  assert.equal(await page.locator('#schPick').isVisible(), false);
  await cur.click();
  assert.equal(await cur.getAttribute('aria-expanded'), 'true');
  await page.locator('[data-sched-pick="ba:street_extra#28"]').click();
  assert.equal(await page.locator('#schPick').isVisible(), false);
  const at = await page.locator('#schDetail h3').boundingBox();
  assert.ok(at.y >= 0 && at.y < 400, `the schedule is in view: ${at.y}`);
  assert.equal(await cur.isVisible(), true, 'the way back');
});

test('a schedule search does not follow the player into another company or a list without a search field', async t => {
  const page = await board(t, '#staffing/schedules', {width: 390, height: 844});
  const small = await page.evaluate(() => D.businesses.length);
  await manySites(page);
  const cur = page.locator('[data-sched-open]');
  const search = async () => {
    if(await cur.getAttribute('aria-expanded') !== 'true') await cur.click();
    await page.locator('#schFind').fill('extra shop 7');
    assert.equal(await page.locator('#schPick .sch-item:visible').count(), 1);
  };
  await search();
  await page.evaluate(() => { D.meta.character = 'another-company'; drawSchedules(); wireAll(); });
  assert.equal(await page.locator('#schFind').inputValue(), '');
  assert.ok(await page.locator('#schPick .sch-item:visible').count() > 1);
  await search();
  await page.evaluate(small => {
    D.businesses.length = small; D.supply.factories.sites = [];
    D.businesses.filter(b => b.status === 'retail' || b.status === 'office').slice(3).forEach(b => { b.status = 'vacant'; });
    drawSchedules(); wireAll();
  }, small);
  assert.equal(await page.locator('#schFind').count(), 0);
  assert.ok(await page.locator('#schPick .sch-item:visible').count() > 0);
  assert.equal(await page.locator('#schPick .sch-nomatch').isVisible(), false);
});

test('an early company gets one sentence and one link in each empty view', async t => {
  const page = await board(t, '#overview');
  await page.evaluate(() => {
    D.businesses = []; D.alerts = []; D.minor = {gate: 0, rows: []}; D.staffing = []; D.officeStaffing = [];
    D.hiring = {...D.hiring, sites: []}; D.candidates = []; D.wholesale = {available: true, margin: .15, rows: []};
    drawAlerts(); drawSchedules(); drawStaff();
  });
  assert.equal(await page.locator('#alertSection .sev').count(), 0);
  assert.ok((await page.locator('#alertSection').innerText()).includes(en('today.alerts.none.start')));
  const quiet = await page.evaluate(() => ['secSchedules', 'secStaff'].map(id => ({
    links: $(id).querySelectorAll('a').length, controls: $(id).querySelectorAll('button, select, input').length})));
  assert.deepEqual(quiet, [{links: 1, controls: 0}, {links: 1, controls: 0}]);
});

test('narrowing Goods flow to a phone leaves no desktop canvas behind', async t => {
  const page = await board(t, '#supply/flow');
  const canvas = () => page.evaluate(() => { const s = $('sbFlowScroll'); return [s.getBoundingClientRect().height, s.style.height]; });
  assert.ok((await canvas())[0] > 100);
  await page.setViewportSize({width: 390, height: 844});
  await page.waitForFunction(() => !$('flowChain').hidden);
  assert.deepEqual(await canvas(), [0, '']);
  await page.setViewportSize({width: 1280, height: 720});
  await page.waitForFunction(() => $('flowChain').hidden && $('sbFlowScroll').getBoundingClientRect().height > 100);
});

test('the phone keeps the open Supply tab in view and names its last button More', async t => {
  const page = await board(t, '#supply/changes', {width: 390, height: 844});
  for(const view of ['production', 'flow', 'changes', 'deliveries']){
    await page.evaluate(view => openRoute(`supply/${view}`), view);
    const box = await page.locator('#localNav a.on').boundingBox();
    assert.ok(box.x >= 0 && box.x + box.width <= 390, `${view}: ${JSON.stringify(box)}`);
  }
  assert.equal(await page.locator('#phoneMore').innerText(), en('nav.more.phone.short'));
  assert.equal(await page.locator('#phoneMore').getAttribute('aria-label'), en('nav.more.phone'));
});

test('a planner map fits the whole city once its panel has settled, and leaves a chosen zoom alone', async t => {
  const page = await board(t, '#expansion/factory', {width: 1440, height: 950});
  await page.evaluate(() => { document.querySelector('[data-of-target="new"]')?.click(); });
  await page.evaluate(() => { ofStep = 'where'; ofDraw(); });
  await page.waitForFunction(() => ofFinder && ofFinder.svg && ofFinder.box);
  const fits = () => page.evaluate(() => { ofFinder.rect = null; const want = ofFinder.fitBox(ofFinder.assets.viewBox); return ofFinder.box.every((v, i) => Math.abs(v - want[i]) < 1); });
  await page.waitForTimeout(300);
  assert.equal(await fits(), true);
  const zoomed = await page.evaluate(() => { ofFinder.zoom(.4); return [...ofFinder.box]; });
  await page.setViewportSize({width: 1280, height: 800});
  await page.waitForTimeout(300);
  assert.deepEqual(await page.evaluate(() => [...ofFinder.box]), zoomed);
});

test('the payback summary is a median', async t => {
  const page = await board(t, '#estate/buy');
  const head = await page.evaluate(() => { const d = document.createElement('div'); d.innerHTML = reBuyCtl({buy: [100, 1810, 5000].map(payback => ({payback}))}); return d.querySelector('.re-head').textContent; });
  assert.equal(head, en('re.payback.median', {d: en('re.days.long', {n: 1800})}));
});

test('each Overview badge keeps the number of the view it opens when the production basis changes', async t => {
  const page = await board(t, '#overview');
  for(const basis of ['cap', 'dem']){
    const got = await page.evaluate(basis => {
      sizing = basis; szPick(basis); renderAll();
      const badge = id => { const el = q(`[data-ov-count="${id}"]`); return el.hidden ? 0 : parseInt(el.textContent, 10) || 0; };
      return {imports: q('#planImportsCard .soon').textContent, left: routeCount('supply/imports'),
        tasks: ['deliveries', 'production'].map(badge), views: ['deliveries', 'production'].map(v => routeCount(`supply/${v}`) || 0)};
    }, basis);
    assert.deepEqual(got.tasks, got.views, basis);
    if(got.left > 1) assert.equal(got.imports, en('today.moves.plan.badge.many', {n: got.left}), basis);
    else if(got.left) assert.equal(got.imports, en('today.moves.plan.badge.one'), basis);
  }
});
