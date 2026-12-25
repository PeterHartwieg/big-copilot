const {test} = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const {en} = require('./_i18n.cjs');
const {suiteBrowser, renderBoard, openPage} = require('./_page.cjs');

const browser = suiteBrowser();
const html = renderBoard(path.join(__dirname, 'fixtures', 'payload_snapshot', 'data_day47_history.json'));

const board = async (t, hash = '#overview', width = 1440) => {
  const {page} = await openPage(t, await browser(), {html, hash, viewport: {width, height: 900}, reducedMotion: 'reduce'});
  await page.waitForFunction(() => typeof hasData === 'function' && hasData());
  return page;
};
const redraw = (page, change) => page.evaluate(change).then(() => page.evaluate(() => { ovForget(); drawAlerts(); }));

test('the Overview says how much needs the player and where, or that the game can go on', async t => {
  const page = await board(t);
  const title = page.locator('#ovTitle');
  assert.equal(await title.innerText(), en('today.verdict.crit', {n: 4}));
  await redraw(page, () => { D.alerts = D.alerts.filter(a => a.level !== 'critical'); });
  assert.equal(await title.innerText(), en('today.verdict.none'));
  assert.equal(await page.locator('.ov-say p').innerText(), en('today.verdict.wait'));
});

test('findings of one business sit together, its name once, and only the first carries the filled button', async t => {
  const page = await board(t);
  const rows = await page.$$eval('#alerts .find', els => els.filter(e => e.getClientRects().length).map(e => ({
    band: ['crit', 'watch', 'opp'].find(k => e.classList.contains(k)), place: e.dataset.place, same: e.classList.contains('ov-same')})));
  rows.forEach((r, i) => {
    const prev = rows[i - 1];
    assert.equal(r.same, !!prev && prev.band === r.band && prev.place === r.place, JSON.stringify([prev, r]));
  });
  const places = rows.filter(r => r.band === 'crit').map(r => r.place);
  assert.equal(places.filter((p, i) => p !== places[i - 1]).length, new Set(places).size, 'no business comes back later in the list');
  assert.equal(await page.locator('#alerts .nx-btn.pri').count(), 1);
});

test('Next walks from one finding to the following one without the Overview, and Back returns', async t => {
  const page = await board(t);
  const ids = await page.$$eval('#alerts .find[data-id]', els => els.map(e => e.dataset.id));
  await page.locator('#alerts .find .nx-btn').first().click();
  const next = page.locator('#arrive [data-nx="next"]');
  await next.waitFor();
  const at = () => page.evaluate(() => routeArrival.finding);
  assert.equal(await at(), ids[0]);
  await next.click();
  await page.waitForFunction(id => routeArrival && routeArrival.finding === id, ids[1]);
  await next.click();
  await page.waitForFunction(id => routeArrival && routeArrival.finding === id, ids[2]);
  await page.goBack();
  await page.waitForFunction(id => routeArrival && routeArrival.finding === id, ids[1]);
  await page.goBack();
  await page.waitForFunction(id => routeArrival && routeArrival.finding === id, ids[0]);
});

test('the sidebar counts what is left to change in Supply, whichever page opened first', async t => {
  const page = await board(t, '#businesses/results');
  await page.waitForFunction(() => !document.querySelector('#nav [data-area-count="supply"]').hidden);
  const shown = await page.locator('#nav [data-area-count="supply"]').textContent();
  assert.equal(shown, String(await page.evaluate(() => routeCount('supply/changes'))));
});

test('Portfolio leaves out a cost no business has, and brings it back when one does', async t => {
  const page = await board(t, '#businesses/results');
  const heads = () => page.$$eval('#secPortfolio thead th', els => els.map(e => e.textContent.trim()));
  assert.equal((await heads()).includes(en('co.col.marketing')), false);
  await page.evaluate(() => { D.businesses[0].marketing = 120; drawPortfolio(); });
  assert.equal((await heads()).includes(en('co.col.marketing')), true);
});
