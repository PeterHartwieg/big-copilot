const {test} = require('node:test');
const assert = require('node:assert/strict');
const {suiteBrowser, openPage, serveWeb} = require('./_page.cjs');

const browser = suiteBrowser();
const FILES = ['/index.html', '/app.js', '/worker.js', '/community.js', '/community.css',
  '/maps/locations.json', '/maps/map-background.svg', '/wiki-data.min.json'];

async function open(t, {colorScheme = 'dark'} = {}) {
  const {page, errors} = await openPage(t, await browser(), {context: {colorScheme}, allowErrors: true});
  page.setDefaultTimeout(0);
  page.setDefaultNavigationTimeout(0);
  await serveWeb(page, {host: 'theme.test', only: FILES});
  await page.goto('http://theme.test/');
  return {page, errors};
}

const ground = page => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
const attr = page => page.evaluate(() => document.documentElement.getAttribute('data-theme'));
const press = (page, mode) => page.locator(`.sf-landing [data-theme-set="${mode}"]`).click();

test('a chosen theme wins over the system setting, and auto gives it back', async t => {
  const {page, errors} = await open(t, {colorScheme: 'dark'});
  const dark = await ground(page);
  assert.equal(await attr(page), null, 'nothing is remembered on a first visit');

  await press(page, 'light');
  assert.equal(await attr(page), 'light');
  const light = await ground(page);
  assert.notEqual(light, dark, 'the palette actually changed');
  assert.equal(await page.evaluate(() => getComputedStyle(document.documentElement).colorScheme), 'light');

  await press(page, 'dark');
  assert.equal(await attr(page), 'dark');
  assert.equal(await ground(page), dark);

  await press(page, 'auto');
  assert.equal(await attr(page), null, 'auto removes the attribute rather than naming a theme');
  assert.equal(await ground(page), dark, 'and so follows the system setting again');
  assert.deepEqual(errors, []);
});

test('the choice survives a reload without a flash of the system palette', async t => {
  const {page, errors} = await open(t, {colorScheme: 'dark'});
  await press(page, 'light');
  const light = await ground(page);

  await page.addInitScript(() => {
    const setAttribute = Element.prototype.setAttribute;
    window.firstThemeWrite = null;
    Element.prototype.setAttribute = function (name, value) {
      if (name === 'data-theme' && this === document.documentElement && !window.firstThemeWrite) {
        window.firstThemeWrite = {value, beforeBody: document.body === null};
      }
      return setAttribute.call(this, name, value);
    };
  });
  await page.reload();

  assert.equal(await attr(page), 'light', 'the choice is remembered');
  assert.equal(await ground(page), light);
  assert.deepEqual(await page.evaluate(() => window.firstThemeWrite),
    {value: 'light', beforeBody: true},
    'the remembered theme is applied from the head, before the body exists to paint');
  assert.deepEqual(errors, []);
});

test('both footers carry the control and agree on what is pressed', async t => {
  const {page} = await open(t);
  assert.equal(await page.locator('[data-theme-set="light"]').count(), 2);
  await press(page, 'light');
  assert.equal(await page.locator('[data-theme-set][aria-pressed="true"]').count(), 2);
  assert.deepEqual(
    await page.locator('[data-theme-set][aria-pressed="true"]').evaluateAll(els => els.map(e => e.dataset.themeSet)),
    ['light', 'light']);
});

test('a blocked localStorage still switches the theme for this page', async t => {
  const {page, errors} = await open(t);
  await page.addInitScript(() => {
    Object.defineProperty(window, 'localStorage', {get() { throw new Error('blocked'); }});
  });
  await page.reload();
  await press(page, 'light');
  assert.equal(await attr(page), 'light');
  assert.deepEqual(errors, []);
});
