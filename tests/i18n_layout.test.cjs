const {test, before} = require('node:test');
const assert = require('node:assert/strict');
const {en, enRe} = require('./_i18n.cjs');
const fs = require('node:fs');
const path = require('node:path');

const ROOT = path.join(__dirname, '..');
const WEB = path.join(ROOT, 'web');
const WIDTHS = [360, 1500, 1501];
const CONVERTED = {
  nav: '#nav, #navRefs, #localNav, #arrive .nx-back, #phoneNav, #companyNav, #supplyNav, #growthNav, #staffingNav, #clock > b, '
    + '#clock > small:not(.fv-diffline), #clock .flag, #clock .fv-diff, #ssField',
  foot: '.sitefoot',
  f: '.find .what, .find .more, .sp-find .what, .sp-find .more',
  'sp.py': '#sitePanel .sp-hchip .fix',
  land: '#welcomeLede, #drop, #entryRow, .lg-wiki, #saveLocation, #srcSlot, #help',
  app: '#srcStrip, #srcNote, #srcMenu, #live em',
  upd: '#releaseBanner, #newsStrip',
  comm: '.community-dialog',
  map: '#cityMapPage .map-head .layers, #cityMapPage .fswitch, #cityMapPage .filters .lab, #cityMapPage .fchip.cat, '
    + '#cityMapPage .fchip.show, #cityMapPage .fchip.num, #cityMapPage .fnew, #cityMapPage .fhead, #cityMapPage .places .empty, '
    + '#cityMapPage .site .nums, #cityMapPage .site .go2',
  today: '#kpis, #alertHead, #alerts .amt, #alerts .ov-band, #alerts .ov-det, #alerts .ov-act, #alerts .ov-x .lab, '
    + '#ovMore, #ovNews, #alertMinor .td-count, #silenced, #secMoves',
  sb: '#sbMode, #sbView, #sbStrip, #pageSupply .sb-verdict, #pageSupply .sb-ramp, '
    + '#pageSupply .sb-more, #pageSupply .sb-part, #pageSupply .sb-clear, #pageSupply thead, #pageSupply .sb-v, '
    + '#pageSupply .sb-stats, #pageSupply .cnt, #pageSupply .how, #pageSupply .sb-chg small, '
    + '#pageSupply .sb-unit, #pageSupply td .sub, #pageSupply .chip, #pageSupply .sb-staff .sechead, #pageSupply .sb-hc, '
    + '#pageSupply .sb-stot, #pageSupply .sb-flowleg, #pageSupply svg text.col, #pageSupply .imp-unit, #pageSupply .up',
  'sb.ck': '#pageSupply .sb-ckwhy',
  gr: '#secMarket, #secPlan, #secIngredients',
  co: '#secDaily .sechead, #dailyBox .chartbox, #rhythmSites thead, #rhythmSites td:not(.l), #rhythmSites td.l + td.l, '
    + '#secPortfolio .sechead, #portfolio thead, #portfolio tfoot, #portfolio tr.chain, #portfolio tr.kid td:not(.l), '
    + '#secProducts .sechead, #secProducts thead, #secProducts td:not(.l), #secProducts > p, '
    + '#secPayroll .sechead, #secPayroll > p, #secGoals, '
    + '#secStandards .sechead, #secStandards .nx-card b > span, #secPrices .sechead, #secPrices [data-price-guide] small, '
    + '#secSchedules .sechead, #secSchedules .st, #secSchedules .nx-btn, '
    + '#secNeeds .sechead, #secNeeds .nx-btn, #secNeeds p.quiet, '
    + '#secStaff .hs-head h2, #secStaff .hs-link, #secStaff .hs-fbar, #secStaff thead, #secStaff .hs-roles td:not(.l), '
    + '#secStaff .hs-re, #secStaff .hs-facts2, #secStaff .hs-note, #secStaff .hs-find h4, #secStaff .hs-find li > span, '
    + '#secStaff .hs-find a, #secStaff .hs-find-advice, #secStaff .hs-order, #secStaff .hs-quick .qh, '
    + '#secStaff .hs-quick .fld > span:first-child, #secStaff .hs-quick summary, #secStaff .hs-match.none, #secStaff .hs-quick [data-hq-go]',
  wiki: '#wikiRoot .wk-top, #wikiRoot .wk-legend, #wikiRoot .sechead h2, #wikiRoot .wk-group > h3, #wikiRoot .wk-sub, #wikiRoot .wk-state, #wikiRoot .wk-foot, '
    + '#wikiRoot .wk-crumb > a:first-child, #wikiRoot .wk-titlerow .chips, #wikiRoot .wk-tiles .lab, #wikiRoot .wk-tiles .kpi:nth-child(3) .sub, '
    + '#wikiRoot .wk-card:not(.svc) dt, #wikiRoot .wk-pill.on, #wikiRoot .wk-pill.no, #wikiRoot .wk-pill.unknown, '
    + '#wikiRoot .wk-lane h3, #wikiRoot .wk-key, #wikiRoot .wk-savebox .wk-lab, #wikiRoot .wk-savebox.empty, '
    + '#wikiRoot #wk-prices > .sechead, #wikiRoot #wk-prices > p, #wikiRoot .wk-prices thead',
  sp: '#sitePanel .ss-crumb:not(.from), #sitePanel .sechead h2, #sitePanel .sstat .lab, #sitePanel .sstat small:not(.sp-tname), '
    + '#sitePanel thead, #sitePanel .sp-step:not(.sp-add), #sitePanel .sp-nowplan, #sitePanel .sp-daytabs, '
    + '#sitePanel .sp-typed, #sitePanel .sp-ba .lab, #sitePanel .sp-findmore, #sitePanel .sp-pick, '
    + '#sitePanel .sp-nhead .lab, #sitePanel .sp-nmore summary, #sitePanel .hours .dd, #sitePanel .sp-days, '
    + '#sitePanel p.quiet, #sitePanel .sp-read:not(.sp-readout), #sitePanel .sp-noplan',
};
const UNTRANSLATED = 'code, #srcMeta, #releaseDetails, .save-current, .save-group-label, .save-option-meta, .community-card h3, .community-card p';
const MEASURED = 'button, .chip, .seg a, th, .tile .lab';

const {layoutFixture} = require('./_i18n_layout.cjs');
const fixture = layoutFixture();
const {site} = fixture;
let browser, TABLE, PAYLOAD;
before(async () => { ({browser, TABLE, PAYLOAD} = await fixture.start()); });

test('?ui=de reaches the board: Python\'s messages in the table, and their English still read', async t => {
  const {page, errors, fetched} = await site(t, {ui: 'de'});
  const stamp = await page.evaluate(() => window.LEDGER_BUILD);
  assert.ok(stamp);
  assert.deepEqual(fetched, [`/i18n/de.json?v=${stamp}`]);
  assert.equal(await page.evaluate(() => document.documentElement.lang), 'de');
  assert.equal(await page.evaluate(() => document.documentElement.classList.contains('tt-wait')), false);
  const staff = await page.evaluate(() => {
    const row = D.alerts.find(a => a.group === 'staff');
    return [row.text, enOf(row, 'text'), dataEn().alerts.find(a => a.group === 'staff').text];
  });
  assert.deepEqual(staff, [TABLE['f.staff.none'], PAYLOAD.alerts.find(a => a.group === 'staff').text, PAYLOAD.alerts.find(a => a.group === 'staff').text]);
  assert.ok((await page.locator('#alertSection').innerText()).includes(TABLE['f.staff.none']));
  const read = await page.evaluate(() => {
    const wire = {text: ['f.staff.none', {}], limit: ['f.staff.none', {}]};
    const row = ttPayload({group: 'order', text: 'Coffee is 1,500 short of its week', amt: {n: 1500, unit: 'units short'}, i18n: wire});
    const cap = ttPayload({limit: 'the building', heldBy: [['door']], i18n: wire});
    return [row.text !== enOf(row, 'text'), findingAmount(row), cap.limit !== 'the building', spLimitShow(cap)];
  });
  assert.deepEqual(read, [true, `1.500<small>${TABLE['today.amt.unitsShort']}</small>`, true, 'door']);
  assert.deepEqual(await page.evaluate(() => [NUM_LOCALE, fmt(1234.4), tt('f.x', '{n:,}', {n: 1234})]),
    ['de-DE', '$1.234', '1.234']);
  assert.deepEqual(await page.evaluate(() => { ttSetTable('en', null);
    return [NUM_LOCALE, fmt(1234.4), document.documentElement.lang, D.alerts.find(a => a.group === 'staff').text]; }),
    ['en-US', '$1,234', 'en', 'No staff assigned']);
  assert.deepEqual(errors, []);
});

test('a cap chip keys on what held its hours, whatever language its words are in', async t => {
  const payload = JSON.parse(JSON.stringify(PAYLOAD));
  const findings = payload.hourFindings.filter(f => f.limit);
  assert.ok(findings.length, 'the fixture has capped hours');
  findings.forEach(f => { f.i18n = {...(f.i18n || {}), limit: ['f.staff.none', {}]}; });
  const chips = async ui => {
    const {page, errors} = await site(t, {ui, payload});
    const got = await page.evaluate(key => {
      openSite(key, false);
      const chips = [...document.querySelectorAll('#sitePanel .sp-hchip.cap')].map(e =>
        [e.dataset.show, e.classList.contains('sp-bcap'), e.querySelectorAll('svg').length]);
      const ceiling = [...document.querySelectorAll('#sitePanel .sp-ceil > span')].map(e => e.className);
      return {chips, ceiling};
    }, findings[0].key);
    assert.deepEqual(errors, []);
    return got;
  };
  const en = await chips(''), de = await chips('de');
  assert.ok(en.chips.length);
  assert.ok(en.ceiling.some(c => c.split(" ").includes("on")), `the fixture lights part of the ceiling: ${JSON.stringify(en.ceiling)}`);
  assert.deepEqual(de, en);
});

test('with no ?ui the page asks for no table and shows the English', async t => {
  const {page, errors, fetched} = await site(t);
  assert.deepEqual(fetched, []);
  assert.equal(await page.evaluate(() => document.documentElement.lang), 'en');
  assert.equal(await page.evaluate(() => D.alerts.find(a => a.group === 'staff').text), PAYLOAD.alerts.find(a => a.group === 'staff').text);
  assert.equal(await page.evaluate(() => NUM_LOCALE), 'en-US');
  assert.match(await page.locator('#alertSection').innerText(), new RegExp(PAYLOAD.alerts.find(a => a.group === 'staff').text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')));
  assert.deepEqual(errors, []);
});

async function views(page){
  return page.evaluate(() => {
    const out = [];
    PAGES.forEach(p => {
      if(SUBS[p.id]) SUBS[p.id].items.forEach(([id]) => out.push([p.id, id, null]));
      else out.push([p.id, null, null]);
    });
    (D.businesses || []).forEach(b => out.push(['company', 'results', b.key]));
    if(D.premises) out.push(['map', 'finder', null]);
    if(typeof showWikiRoute === 'function') out.push(['wiki', 'guide', null]);
    return out;
  });
}
async function show(page, [pageId, sub, site]){
  await page.evaluate(async ([pageId, sub, site]) => {
    showPage(pageId, false);
    if(pageId === 'map' && typeof cityMapPage !== 'undefined' && cityMapPage){
      await cityMapPage.ready;
      if(sub === 'finder'){
        openFinder({});
        await cityMapPage.ready;
        const first = document.querySelector('#cityMapPage .place.fr');
        if(first) await cityMapPage.select(first.dataset.pick, false);
      }
    } else if(pageId === 'wiki' && typeof wikiStatus !== 'undefined'){
      for(let i = 0; i < 400 && wikiStatus !== 'ready' && wikiStatus !== 'error'; i++) await new Promise(r => setTimeout(r, 25));
      showWikiRoute(sub === 'guide' ? 'wiki/businesstypes-bookstore' : 'wiki');
    } else if(sub) showSub(pageId, sub);
    if(site) openSite(site, false);
  }, [pageId, sub, site]);
  await page.waitForTimeout(50);
}
async function measure(page){
  return page.evaluate(([sel, converted, skip]) => {
    const root = document.documentElement;
    const shown = el => el.offsetParent !== null || el.getClientRects().length > 0;
    const own = el => [...el.querySelectorAll('.feature-new')].reduce((s, b) => s.replace(b.textContent, ''), el.textContent);
    const over = [...document.querySelectorAll(sel)]
      .filter(el => shown(el) && el.scrollWidth > el.clientWidth + 1)
      .map(el => `${el.tagName.toLowerCase()}${el.className ? '.' + String(el.className).split(' ')[0] : ''}: ${own(el).trim().slice(0, 40)}`);
    const english = [];
    for(const [area, where] of Object.entries(converted)){
      document.querySelectorAll(where).forEach(host => {
        const walk = document.createTreeWalker(host, NodeFilter.SHOW_TEXT);
        let open = 0;
        for(let n = walk.nextNode(); n; n = walk.nextNode()){
          const carried = open, text = n.textContent;
          open = Math.max(0, open + (text.match(/\[/g) || []).length - (text.match(/\]/g) || []).length);
          if(!n.parentElement || !shown(n.parentElement) || n.parentElement.closest(skip)) continue;
          if(n.parentElement.closest('[translate="no"]')) continue;
          let outside = '['.repeat(carried) + text;
          for(let was = ''; was !== outside;){ was = outside; outside = outside.replace(/\[[^[\]]*\]/g, ''); }
          outside = outside.replace(/^[^]*\]/, '').replace(/\[[^]*$/, '').replace(/[\d\s.,:;$%+\-–—×·/()!?%'"‹›…#]+/g, '');
          if(outside.length > 1) english.push(`${area}: ${n.textContent.trim().slice(0, 60)}`);
        }
      });
    }
    return {scroll: root.scrollWidth > root.clientWidth + 1, over, english};
  }, [MEASURED, CONVERTED, UNTRANSLATED]);
}

test('the pseudo-locale fits at every width, on every page, view and site panel', async t => {
  for(const width of WIDTHS){
    const en = await site(t, {width});
    const xx = await site(t, {ui: 'de', width});
    for(const view of await views(xx.page)){
      await show(en.page, view);
      await show(xx.page, view);
      const before = await measure(en.page), now = await measure(xx.page);
      const where = `${width}px ${view.filter(Boolean).join(' › ')}`;
      assert.ok(!now.scroll || before.scroll, `${where}: the page scrolls sideways`);
      const fresh = now.over.filter(o => o.includes('[') && !before.over.includes(o));
      assert.deepEqual(fresh, [], `${where}: text wider than its box`);
      assert.deepEqual(now.english, [], `${where}: English in a converted area`);
    }
    assert.deepEqual(xx.errors, [], `${width}px`);
  }
});


const LINK_HEALTH = {schemaVersion: 1, stamp: 's1', busy: false, company: 'Costy Co', character: 'alice',
  day: 12, hour: 9, minute: 5, refreshedAt: '2026-09-25T09:05:00Z', writes: []};
async function shell(t, {ui = '', width = 1280, remembered = false, permission = 'granted', held = false} = {}){
  const context = await browser.newContext({viewport: {width, height: 900}, locale: 'en-US', reducedMotion: 'reduce'});
  /* The game link is 127.0.0.1 and this page is not: a browser with Local
     Network Access (Edge, newer Chrome) holds the request for a prompt nobody
     answers. The player grants it once; here it is granted up front. A
     browser without the permission ignores it. */
  await context.grantPermissions(['local-network-access']).catch(() => {});
  t.after(() => context.close());
  await context.addInitScript(({remembered, permission, held}) => {
    let hold = held ? new Promise(resolve => { window.readSave = resolve; }) : null;
    const file = (name, time) => {
      const value = new File(['save'], name, {lastModified: time});
      value.arrayBuffer = async () => {
        if(hold){
          window.reading = true;
          const fail = await hold;
          hold = null;
          if(fail) throw new DOMException('The file changed', 'NotReadableError');
        }
        return new ArrayBuffer(8);
      };
      return {kind: 'file', name, getFile: async () => value};
    };
    const folder = (name, entries) => ({name, kind: 'directory',
      async queryPermission(){ return permission; }, async requestPermission(){ return 'granted'; },
      async *values(){ yield* entries; }});
    const meta = {kind: 'file', name: 'Recover #4.hsg.meta', getFile: async () => ({name: 'Recover #4.hsg.meta', lastModified: 1,
      async text(){ return JSON.stringify({characterData: {name: 'Alice'}, day: 4, isRecoverSave: true}); }})};
    const handle = folder('Saves', [folder('alice', [file('Recover #4.hsg', 1000), file('Recover #3.hsg', 2000), meta]),
      folder('bob', [file('Recover #1.hsg', 500)])]);
    window.showDirectoryPicker = async () => handle;
    const db = {close(){}, transaction(){
      return {objectStore: () => ({get(){
        const req = {};
        setTimeout(() => { req.result = remembered ? handle : null; req.onsuccess?.(); });
        return req;
      }, put(){}})};
    }};
    window.indexedDB.open = () => { const req = {}; setTimeout(() => { req.result = db; req.onsuccess?.(); }); return req; };
    window.Worker = class { constructor(){ window.reader = this; this.messages = []; } postMessage(m){ if (m.kind !== "init") this.messages.push(m); } terminate(){} };
  }, {remembered, permission, held});
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push(e.message));
  const json = (route, body) => route.fulfill({contentType: 'application/json', body: JSON.stringify(body)});
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if(url.host === '127.0.0.1:8322' && url.pathname === '/health') return json(route, LINK_HEALTH);
    if(url.host === '127.0.0.1:8322' && url.pathname === '/save')
      return route.fulfill({body: 'save', headers: {'X-Game-Link-Stamp': LINK_HEALTH.stamp, 'Access-Control-Allow-Origin': '*',
        'Access-Control-Expose-Headers': 'X-Game-Link-Stamp'}});
    if(url.hostname !== 'i18n.test' || url.pathname.startsWith('/fonts/')) return route.abort();
    if(url.pathname === '/version.json')
      return json(route, {version: 'ffffffffff', latest: {pr: 1, date: '2999-01-01', title: 'A newer page', summary: 'What changed.'}});
    if(url.pathname === '/api/community/presence') return json(route, {count: 12, nextHeartbeatIn: 300});
    if(url.pathname === '/api/community/features') return json(route, {features: [
      {id: 'a', title: 'A feature', description: 'What it does.', votes: 1},
      {id: 'b', title: 'Another feature', description: 'What that does.', votes: 12, voted: true}]});
    if(url.pathname === '/i18n/de.json') return json(route, TABLE);
    const file = path.join(WEB, url.pathname === '/' ? 'index.html' : decodeURIComponent(url.pathname));
    if(!fs.existsSync(file)) return route.fulfill({status: 404, body: ''});
    return route.fulfill({path: file});
  });
  await page.goto(`http://i18n.test/${ui ? `?ui=${ui}` : ''}`);
  if(ui) await page.waitForFunction(() => ttLang === 'de');
  await page.waitForFunction(() => !document.getElementById('releaseBanner').hidden);
  if(remembered && permission === 'granted' && !held){
    await page.waitForFunction(() => window.reader && window.reader.messages.length > 0);
    await page.evaluate(raw => {
      const m = window.reader.messages[0];
      window.reader.onmessage({data: {kind: 'built', id: m.id, history: '', data: JSON.stringify(raw)}});
    }, PAYLOAD);
    await page.waitForFunction(() => document.body.classList.contains('has-board'));
  }
  return {page, errors};
}

const SHELL_VIEWS = {
  landing: async page => { await page.evaluate(() => { document.getElementById('help').open = true; }); },
  menu: async page => {
    await page.evaluate(() => { document.getElementById('menuBtn').click(); document.getElementById('help').open = true; });
    await page.evaluate(() => document.querySelector('.save-trigger').click());
  },
  vote: async page => {
    await page.evaluate(() => document.querySelector('[data-community-open]').click());
    await page.waitForSelector('.community-vote');
  },
};

test('the pseudo-locale fits the landing and the shell at every width', async t => {
  for(const width of WIDTHS){
    for(const remembered of [false, true]){
      const en = await shell(t, {width, remembered});
      const xx = await shell(t, {ui: 'de', width, remembered});
      for(const [name, open] of Object.entries(SHELL_VIEWS)){
        if((name === 'landing') === remembered) continue;
        await open(en.page);
        await open(xx.page);
        const before = await measure(en.page), now = await measure(xx.page);
        const where = `${width}px ${name}`;
        assert.ok(!now.scroll || before.scroll, `${where}: the page scrolls sideways`);
        const fresh = now.over.filter(o => o.includes('[') && !before.over.includes(o));
        assert.deepEqual(fresh, [], `${where}: text wider than its box`);
        assert.deepEqual(now.english, [], `${where}: English in a converted area`);
      }
      assert.deepEqual(en.errors, [], `${width}px, English`);
      assert.deepEqual(xx.errors, [], `${width}px`);
    }
  }
});

test('a change of language rewrites the save menu that was built before it, and back', async t => {
  const {page, errors} = await shell(t, {remembered: true});
  await SHELL_VIEWS.menu(page);
  const menu = () => page.evaluate(() => ({
    titles: [...document.querySelectorAll('.save-option-title')].map(el => el.textContent),
    days: [...document.querySelectorAll('.save-option-meta')].map(el => el.textContent.split(' · ')[0]).filter(s => /\d/.test(s) && !/:/.test(s)),
    trigger: document.querySelector('.save-trigger').getAttribute('aria-label'),
  }));
  const english = await menu();
  assert.deepEqual(english.titles.slice(0, 2), [en("app.pick.any"), en("app.pick.character")]);
  assert.ok(english.titles.includes(en("app.pick.autosave", {"n":4})), english.titles.join(' | '));
  assert.ok(english.days.includes(en('app.pick.day.head', {day:4})), english.days.join(' | '));
  assert.match(english.trigger, enRe("app.pick.label.current", {} , {"anchor":"start"}));
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  const pseudo = await menu();
  assert.equal(pseudo.titles.length, english.titles.length);
  for(const title of pseudo.titles) assert.match(title, /^\[.*\]$/, `untranslated entry: ${title}`);
  assert.ok(pseudo.days.length && pseudo.days.every(d => /^\[.*\]$/.test(d)), pseudo.days.join(' | '));
  assert.match(pseudo.trigger, /^\[/);
  await page.evaluate(() => ttSetTable('en', null));
  assert.deepEqual(await menu(), english);
  assert.deepEqual(errors, []);
});

test('a change of language says the strip\'s headline and note again, and a param never becomes markup', async t => {
  const {page, errors} = await shell(t, {remembered: true});
  await page.evaluate(() => document.getElementById('forgetHistory').click());
  const strip = () => page.evaluate(() => [document.getElementById('srcStatus').textContent, document.getElementById('srcNote').textContent]);
  const english = await strip();
  assert.deepEqual(english, [en("app.state.current"), en("app.history.forgotten")]);
  await page.evaluate(() => { document.getElementById('lgHelpAutosave').dataset.build = '<b>x</b><a>y</a><img src=x>&amp;'; });
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  for(const text of await strip()) assert.match(text, /^\[.*\]$/, text);
  const help = await page.evaluate(() => {
    const el = document.getElementById('lgHelpAutosave');
    return {tags: el.querySelectorAll('*').length, text: el.textContent};
  });
  assert.equal(help.tags, 0);
  assert.ok(help.text.includes('<b>x</b><a>y</a><img src=x>&amp;'), help.text);
  await page.evaluate(() => ttSetTable('en', null));
  assert.deepEqual(await strip(), english);
  assert.deepEqual(errors, []);
});

test('a change of language writes the strip\'s file line again, for a save and for the game link', async t => {
  const {page, errors} = await shell(t, {remembered: true});
  const meta = () => page.locator('#srcMeta').textContent();
  const folder = await meta();
  assert.match(folder, new RegExp(' \u00b7 ' + enRe('app.file.autosave').source + ' \u00b7 ' + enRe('app.build.took').source.replace('.+?', '\\d+\\.\\d') + '$'));
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  const pseudo = await meta();
  assert.match(pseudo, /\[áútóšávé fróm .*\] · \[búílt íñ \d+,\d š·+\]$/, pseudo);
  await page.evaluate(() => ttSetTable('en', null));
  assert.equal(await meta(), folder);
  await page.evaluate(() => document.getElementById('linkBtn').click());
  await page.waitForFunction(() => window.reader.messages.length > 1);
  await page.evaluate(raw => {
    const m = window.reader.messages.at(-1);
    window.reader.onmessage({data: {kind: 'built', id: m.id, history: '', data: JSON.stringify(raw)}});
  }, PAYLOAD);
  await page.waitForFunction(expected => document.getElementById('srcMeta').textContent.includes(' \u00b7 ' + expected + ' \u00b7 '), en('app.link.source'));
  const linked = await meta();
  assert.match(linked, new RegExp('^Costy Co \u00b7 ' + enRe('app.link.when', {day:12, at:'09:05'}).source + ' \u00b7 ' + enRe('app.link.source').source + ' \u00b7 ' + enRe('app.build.took').source));
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  assert.match(await meta(), /^Costy Co · \[dáý 12, 09:05·+\] · \[gámé líñk·+\] · \[búílt íñ /);
  await page.evaluate(() => ttSetTable('en', null));
  assert.equal(await meta(), linked);
  assert.deepEqual(errors, []);
});

const EN_JSON = {name: 'en.json', mimeType: 'application/json',
  buffer: Buffer.from(JSON.stringify({'ba:neighborhood_global': 'Global', menu_options_others_language: 'Language'}))};
async function askAgain(page){
  await page.setInputFiles('#localePick', EN_JSON);
  await page.waitForFunction(() => !!localStorage.getItem('ledger_locale'));
}
const stripText = page => page.evaluate(() => [document.getElementById('srcStatus').textContent, document.getElementById('srcMeta').textContent]);
const listen = page => page.evaluate(() => {
  const el = document.getElementById('srcStatus');
  window.heard = [];
  new MutationObserver(records => records.forEach(r => r.addedNodes.forEach(n => window.heard.push(n.textContent))))
    .observe(el, {childList: true});
});
const heard = page => page.evaluate(() => window.heard);

test('a save the game rewrote mid-read says so, and the build asked for meanwhile still runs', async t => {
  const {page, errors} = await shell(t, {remembered: true, held: true});
  await page.waitForFunction(() => window.reading);
  await askAgain(page);
  await listen(page);
  await page.evaluate(() => window.readSave(true));
  await page.waitForFunction(() => window.reader.messages.length === 1);
  assert.ok((await heard(page)).includes(en('app.build.failed') + ': ' + en('app.build.rewritten')),
    (await heard(page)).join(' | '));
  assert.deepEqual(errors, []);
});

test('a reader that answers nonsense says so, and the build asked for meanwhile still runs', async t => {
  const {page, errors} = await shell(t, {remembered: true, permission: 'granted', held: true});
  await page.evaluate(() => window.readSave(false));
  await page.waitForFunction(() => window.reader && window.reader.messages.length === 1);
  await askAgain(page);
  await listen(page);
  await page.evaluate(() => { const m = window.reader.messages[0]; window.reader.onmessage({data: {kind: 'nonsense', id: m.id}}); });
  await page.waitForFunction(() => window.reader.messages.length === 2);
  assert.ok((await heard(page)).includes(en('app.build.failed') + ': ' + en('app.reader.invalid.bare')), (await heard(page)).join(' | '));
  await page.evaluate(() => { const m = window.reader.messages[1]; window.reader.onmessage({data: {kind: 'nonsense', id: m.id}}); });
  await page.waitForFunction(expected => document.getElementById('srcStatus').textContent === expected, en('app.build.failed') + ': ' + en('app.reader.invalid.bare'));
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  assert.match((await stripText(page))[0], /^\[.*\]: \[Íñválíd réádér réšpóñšé·+\]$/);
  assert.deepEqual(errors, []);
});

test('a folder named like a word of the page keeps its name in every language', async t => {
  const {page, errors} = await shell(t, {remembered: true, permission: 'prompt'});
  const strip = () => page.evaluate(() => [document.getElementById('srcStatus').textContent, document.getElementById('srcMeta').textContent]);
  await page.waitForFunction(() => document.getElementById('srcMeta').textContent === 'Saves');
  assert.deepEqual(await strip(), [en("app.state.remembered"), 'Saves']);
  await page.evaluate(table => ttSetTable('de', table), TABLE);
  const [head, folder] = await strip();
  assert.match(head, /^\[.*\]$/);
  assert.equal(folder, 'Saves');
  assert.deepEqual(errors, []);
});

test('the landing\'s sentences with markup are the markup\'s English when no table is loaded', async t => {
  const {page, errors} = await shell(t);
  const html = fs.readFileSync(path.join(WEB, 'index.html'), 'utf8');
  const markup = await page.evaluate(html => {
    const doc = new DOMParser().parseFromString(html, 'text/html');
    return ['lgHelpFolder', 'lgHelpFind', 'lgHelpAutosave', 'lgHelpLinked', 'localeOther']
      .map(id => [id, doc.getElementById(id).innerHTML, document.getElementById(id).innerHTML]);
  }, html);
  for(const [id, before, now] of markup) assert.equal(now, before, id);
  assert.deepEqual(errors, []);
});

test('plain community landing help preserves the trusted Workshop link with a safe localized label', async t => {
  const {page, errors} = await shell(t);
  const wording = 'Collega il gioco con la mod Big Copilot Link del Workshop.';
  const label = 'Scarica "Big Copilot" & mod';
  const trusted = await page.locator('#modLink').getAttribute('href');
  assert.equal(trusted, 'https://steamcommunity.com/sharedfiles/filedetails/?id=3806322395');
  await page.evaluate(({wording, label}) => ttSetTable('it', {
    'land.help.linked2': wording, 'app.strip.mod': label,
  }), {wording, label});
  const link = page.locator('#lgHelpLinked a');
  await link.waitFor({state: 'attached'});
  assert.equal(await link.count(), 1);
  assert.equal(await link.getAttribute('href'), trusted);
  assert.equal(await link.getAttribute('target'), '_blank');
  assert.equal(await link.getAttribute('rel'), 'noopener');
  assert.equal(await link.textContent(), label);
  assert.equal(await link.locator('*').count(), 0, 'localized action label is written as text');
  assert.equal(await page.locator('#lgHelpLinked').textContent(), wording + ' ' + label);
  await page.evaluate(({wording, label}) => ttSetTable('it', {
    'land.help.linked2': wording, 'app.strip.mod': label,
  }), {wording, label});
  assert.equal(await link.count(), 1);
  await page.evaluate(() => ttSetTable('en', null));
  assert.equal(await link.count(), 1);
  assert.equal(await link.textContent(), 'Big Copilot Link mod');
  assert.equal(await page.locator('#lgHelpLinked b').count(), 2);
  assert.deepEqual(errors, []);
});

test('the Growth page fits in the pseudo-locale, with a market and a plan', async t => {
  const payload = JSON.parse(fs.readFileSync(path.join(ROOT, 'tests', 'fixtures', 'payload_snapshot', 'data_day47_history.json'), 'utf8'));
  for(const width of [360, 1280]){
    const en = await site(t, {width, payload});
    const xx = await site(t, {ui: 'de', width, payload});
    for(const view of ['types', 'mine', 'new', 'plan']){
      for(const {page} of [en, xx]) await page.evaluate(v => {
        showPage('growth', false);
        if(v === 'plan') showSub('growth', 'plan');
        else { showSub('growth', 'market'); marketView = v; drawMovers(); drawMarket(); }
      }, view);
      await xx.page.waitForTimeout(50);
      const before = await measure(en.page), now = await measure(xx.page);
      const names = await xx.page.evaluate(() => {
        const norm = s => String(s).replace(/[\d\s.,:;$%+\-–—×·/()!?%'"‹›…#]+/g, '');
        const out = new Set(), add = s => { if(s) out.add(norm(s)); };
        Object.values(D.names || {}).forEach(add);
        const m = D.market, p = D.plan;
        m.hoods.forEach(h => { add(hoodName(h)); add(shortHood(hoodName(h))); add(HOOD_TAGS[h]); });
        [...m.types, ...(m.offices || [])].forEach(r => add(r.type));
        m.rows.forEach(r => add(r.item));
        m.hype.forEach(h => h.items.forEach(add));
        m.shortages.forEach(s => { add(s.item); add(s.where); });
        (m.movers || []).forEach(x => x.items.forEach(add));
        Object.values(p.catalogue).forEach(c => add(c.type));
        Object.values(p.items || {}).forEach(add);
        p.recipes.forEach(r => { add(r.item); r.ingredients.forEach(i => add(i.item)); });
        return [...out];
      });
      const norm = s => s.replace(/[\d\s.,:;$%+\-–—×·/()!?%'"‹›…#]+/g, '');
      const where = `${width}px growth ${view}`;
      const past = p => p.evaluate(() => [...document.querySelectorAll('#pageGrowth *')]
        .filter(e => e.getClientRects().length && !e.closest('.scrollx') && e.getBoundingClientRect().right > document.documentElement.clientWidth + 1)
        .map(e => `${e.tagName.toLowerCase()}.${String(e.className).split(' ')[0]}`));
      const wasPast = await past(en.page);
      assert.deepEqual((await past(xx.page)).filter(e => !wasPast.includes(e)), [], `${where}: the page scrolls sideways`);
      assert.deepEqual(now.over.filter(o => o.includes('[') && !before.over.includes(o)), [], `${where}: text wider than its box`);
      assert.deepEqual(now.english.filter(e => e.startsWith('gr: ') && !names.includes(norm(e.slice(4)))), [],
        `${where}: English in a converted area`);
    }
    assert.deepEqual(xx.errors, [], `${width}px`);
  }
});
