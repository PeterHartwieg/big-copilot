const {test} = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const {loadBoard} = require('./_board.cjs');

const context = loadBoard();
const run = code => vm.runInContext(code, context);
const plain = v => JSON.parse(JSON.stringify(v));

function memory(){
  const box = {};
  context.localStorage = {
    getItem(k){ return Object.prototype.hasOwnProperty.call(box, k) ? box[k] : null; },
    setItem(k, v){ box[k] = String(v); },
  };
  return box;
}

const weekly = {
  id: 'w:shop#3|wh#1|0', shop: 'shop#3', s: 0, supplier: 'wh#1',
  supplierName: 'Warehouse & Co', enabled: true, mode: 'weekly', next: 40, fee: 100,
  items: [
    {slug: 'soda', item: 'Soda', amount: 40, price: 2},
    {slug: 'gift', item: 'Gift', amount: 10, price: 5},
  ],
};
const agent = {
  contract: 'C1', who: 'Mara', importer: 'Jet Cargo', smart: false, repeating: true,
  urgent: false, active: true, next: 50,
  products: [
    {slug: 'sugar', item: 'Sugar', s: 0, key: 'hub#1', where: 'Hub', amount: 5000},
    {slug: 'flour', item: 'Flour', s: 1, key: 'factory#2', where: 'Factory', amount: 100},
  ],
};
const link = {writes: ['wholesale', 'imports'], features: ['wholesale.undo'], stamp: 'stamp-1'};
const newer = {...link, features: ['wholesale.undo', 'wholesale.edit']};

function setBoard(){
  context.__roles = {managers: [], agents: [agent]};
  context.__wholesale = {rows: [], margin: 0.15, available: true, suppliers: [
    {key: 'wh#1', name: 'Warehouse & Co', products: ['soda', 'gift', 'beer']}], contracts: [weekly]};
  run(`D = {meta: {character: 'Ann'}, businesses: [
    {key: 'shop#3', name: 'Shop', status: 'retail'},
    {key: 'hub#1', name: 'Hub', status: 'support'},
    {key: 'factory#2', name: 'Factory', status: 'support'}],
    supply: {roles: __roles}, wholesale: __wholesale, names: {}}`);
}

test('a wholesale contract and an import contract pre-fill their current lines', () => {
  setBoard();
  const order = context.poFromWholesale(weekly);
  assert.equal(order.kind, 'wholesale');
  assert.deepEqual(plain(order.lines.map(l => [l.slug, l.item, l.amount, l.price, l.expect])), [
    ['soda', 'Soda', 40, 2, 40], ['gift', 'Gift', 10, 5, 10]]);
  const open = context.poFormBody(order, context.poLines(order), {write: true, reason: ''});
  assert.match(open, /Warehouse &amp; Co/);
  assert.match(open, /Weekly/);
  assert.match(open, /next delivery day 40/);
  assert.match(open, /value="40"/);
  assert.match(open, /value="10"/);
  assert.match(open, /data-po-amount="0"/);

  const imp = context.poFromAgent(agent);
  assert.equal(imp.mode, 'weekly');
  assert.deepEqual(plain(imp.lines.map(l => [l.slug, l.amount, l.warehouse, l.s, l.expect])), [
    ['sugar', 5000, 'hub#1', 0, 5000], ['flour', 100, 'factory#2', 1, 100]]);
  const read = context.poFormBody(imp, context.poLines(imp), context.poGate(imp, null));
  assert.match(read, /Sugar/);
  assert.match(read, />5,000</);
  assert.doesNotMatch(read, /data-po-amount/);
});

test('each import line names the warehouse it goes to, in the form and the review', () => {
  setBoard();
  const twice = {...agent, products: [
    {slug: 'soda', item: 'Soda', s: 1, key: 'hub#1', where: 'Hub', amount: 10},
    {slug: 'soda', item: 'Soda', s: 2, key: 'factory#2', where: 'Factory', amount: 20}]};
  const imp = context.poFromAgent(twice);
  const form = context.poFormBody(imp, context.poLines(imp), {write: true, reason: ''});
  assert.match(form, /aria-label="Soda for Hub"/);
  assert.match(form, /aria-label="Soda for Factory"/);
  const diff = context.poAnswerDiff(imp, imp.lines, imp.lines.map(l => ({...l, amount: l.amount + 1})), {rows: [{products: [
    {itemName: 'soda', warehouse: {street: 'hub', number: 1}, amount: 11, unitPrice: 1},
    {itemName: 'soda', warehouse: {street: 'factory', number: 2}, amount: 21, unitPrice: 1}]}]});
  assert.match(diff, /Soda <span class="sub">Hub<\/span>/);
  assert.match(diff, /Soda <span class="sub">Factory<\/span>/);
});

test('an open form is checked against the contract as it is now before each write', () => {
  setBoard();
  try {
    const order = context.poFromWholesale(weekly);
    assert.equal(context.poStale(order, link), '');
    weekly.enabled = false;
    assert.match(context.poStale(order, link), /will not start it again/);
    weekly.enabled = true;
    weekly.items[0].amount = 41;
    assert.match(context.poStale(order, link), /open Edit again/);
    weekly.items[0].amount = 40;
    context.__wholesale.contracts = [];
    assert.match(context.poStale(order, link), /no longer in the save/);
    const again = context.poFromSnap(context.poSnapshot(order));
    assert.equal(context.poStale(again, link), '');
    context.__wholesale.contracts = [weekly];
    assert.match(context.poStale(again, link), /in the save again/);

    const imp = context.poFromAgent(agent);
    assert.equal(context.poStale(imp, link), '');
    context.__roles.agents = [{...agent, urgent: true}];
    assert.match(context.poStale(imp, link), /urgent import/);
    context.__roles.agents = [{...agent, active: false}];
    assert.match(context.poStale(imp, link), /will not start it again/);
  } finally {
    context.__roles.agents = [agent];
  }
});

test('a missing or older Link, a stopped contract and a one-off stay read-only', () => {
  const order = context.poFromWholesale(weekly);
  const imp = context.poFromAgent(agent);
  assert.deepEqual(plain(context.poGate(order, null)), {write: false, reason: 'missing'});
  assert.deepEqual(plain(context.poGate(order, {writes: []})), {write: false, reason: 'old'});
  assert.match(context.poGateSay(context.poGate(order, null), order),
    /Update Big Copilot Link to version 0\.7\.0 or later/);
  assert.match(context.poGateSay(context.poGate(imp, {writes: ['wholesale']}), imp),
    /Update the Big Copilot Link mod to change imports from here/);

  const stopped = context.poFromWholesale({...weekly, enabled: false});
  assert.deepEqual(plain(context.poGate(stopped, link)), {write: false, reason: 'stopped'});
  assert.match(context.poGateSay(context.poGate(stopped, link), stopped), /will not start it again/);
  const stoppedImport = context.poFromAgent({...agent, active: false});
  assert.equal(context.poGate(stoppedImport, link).reason, 'stopped');

  assert.equal(context.poGate(context.poFromWholesale({...weekly, mode: 'once'}), link).reason, 'phase2');
  assert.equal(context.poGate(context.poFromWholesale({...weekly, mode: 'urgent'}), link).reason, 'phase2');
  assert.equal(context.poGate(context.poFromAgent({...agent, smart: false, repeating: false}), link).reason, 'phase2');
  assert.equal(context.poGate(context.poFromAgent({...agent, smart: true, repeating: false}), link).reason, 'phase2');
  assert.equal(context.poGate(context.poFromAgent({...agent, urgent: true}), link).reason, 'urgent');
  assert.equal(context.poGate(context.poFromAgent({...agent, smart: true, urgent: true}), link).reason, 'urgent');
  assert.match(context.poGateSay({write: false, reason: 'phase2'}, order), /later Link update/);
  assert.match(context.poGateSay({write: false, reason: 'urgent'}, order), /urgent import/);

  assert.deepEqual(plain(context.poGate(order, link)), {write: true, reason: ''});
  assert.deepEqual(plain(context.poGate(context.poFromAgent({...agent, smart: true}), link)), {write: true, reason: ''});
});

test('clearing every line points at BizMan, and a wholesale line cannot drop to zero yet', () => {
  const order = context.poFromWholesale(weekly);
  const none = order.lines.map(l => ({...l, amount: 0}));
  assert.match(context.poBlock(order, none, link), /Cancel the contract in BizMan/);
  assert.match(context.poBlock(order, [], link), /does not delete an order/);
  assert.match(context.poBlock(order, [{...order.lines[0], amount: 0}, order.lines[1]], link), /at least 1/);
  assert.match(context.poBlock(order, [{...order.lines[0], amount: 1.5}, order.lines[1]], link), /whole number/);
  assert.equal(context.poBlock(order, order.lines, link), '');

  const imp = context.poFromAgent(agent);
  assert.equal(context.poBlock(imp, [{...imp.lines[0], amount: 0}, imp.lines[1]], link), '');
  assert.match(context.poBlock(imp, imp.lines.map(l => ({...l, amount: 0})), link), /BizMan/);
  assert.match(context.poBlock(imp, [{...imp.lines[0], warehouse: null}, imp.lines[1]], link), /no warehouse/);
});

test('a Link with wholesale.edit opens one-off orders and line removal, and nothing urgent or stopped', () => {
  const order = context.poFromWholesale(weekly);
  const once = context.poFromWholesale({...weekly, mode: 'once'});
  const open = c => plain(context.poGate(c, newer));
  for (const c of [order, once, context.poFromAgent(agent), context.poFromAgent({...agent, repeating: false})])
    assert.deepEqual(open(c), {write: true, reason: ''});
  for (const c of [context.poFromWholesale({...weekly, mode: 'urgent'}), context.poFromAgent({...agent, urgent: true})]){
    assert.deepEqual(open(c), {write: false, reason: 'rush'});
    assert.match(context.poGateSay(context.poGate(c, newer), c), /cannot be changed from here/);
  }
  assert.equal(open(context.poFromWholesale({...weekly, mode: 'once', enabled: false})).reason, 'stopped');
  assert.equal(open(context.poFromAgent({...agent, repeating: false, active: false})).reason, 'stopped');
  assert.equal(context.poGate(order, {...newer, writes: ['imports']}).reason, 'old');

  const drop = [{...order.lines[0], amount: 0}, order.lines[1]];
  assert.equal(context.poBlock(order, drop, newer), '');
  assert.match(context.poBlock(order, drop, link), /at least 1/);
  assert.match(context.poBlock(order, drop.map(l => ({...l, amount: 0})), newer), /Cancel the contract in BizMan/);
  const body = context.poWholesaleBody(once, drop, newer);
  assert.equal(body.mode, 'edit');
  assert.deepEqual(plain(body.items), [{item: 'soda', amount: 0}, {item: 'gift', amount: 10}]);
  assert.equal(context.poWholesaleBody(order, order.lines, link).mode, 'weekly');

  const again = context.poFromSnap(context.poSnapshot(order));
  assert.equal(context.poWholesaleBody(again, again.lines, newer).mode, 'weekly');
  assert.match(context.poBlock(again, drop, newer), /at least 1/);
});

test('the review says which line goes, also when the game refuses', () => {
  setBoard();
  const order = context.poFromWholesale(weekly);
  const drop = [{...order.lines[0], amount: 0}, order.lines[1]];
  for (const row of [{cost: 150, items: [{item: 'gift', amount: 10}]}, {error: 'supplier_closed'}]){
    const html = context.poAnswerDiff(order, order.lines, drop, {rows: [row]});
    assert.match(html, /Soda<\/td><td>40<\/td><td>Removed</);
    assert.match(html, /Gift<\/td><td>10<\/td><td>10</);
  }
});

test('the diff names each line old to new, the cost, and a moved delivery day', () => {
  const before = [
    {slug: 'soda', item: 'Soda', amount: 40, warehouse: ''},
    {slug: 'gift', item: 'Gift', amount: 10, warehouse: ''},
  ];
  const after = [
    {slug: 'soda', item: 'Soda', amount: 90, warehouse: ''},
    {slug: 'gift', item: 'Gift', amount: 4, warehouse: ''},
    {slug: 'beer', item: 'Beer', amount: 3, warehouse: ''},
  ];
  const diff = context.poDiff(before, after, {costBefore: 230, costAfter: 1980, dayBefore: 40, dayAfter: 43});
  assert.deepEqual(plain(diff.rows.map(r => [r.item, r.old, r.neu])), [
    ['Soda', 40, 90], ['Gift', 10, 4], ['Beer', null, 3]]);
  assert.match(diff.dayNote, /from day 40 to day 43/);
  assert.equal(context.poDiff(before, before, {dayBefore: 40, dayAfter: 40}).dayNote, '');
  assert.equal(context.poDiff(before, after, {dayBefore: 40}).dayNote, '');
  const html = context.poDiffHtml(diff);
  assert.match(html, /Now/);
  assert.match(html, /After/);
  assert.match(html, /Soda/);
  assert.match(html, /Cost goes from \$230 to \$1,980/);
  assert.match(html, /from day 40 to day 43/);

  const order = context.poFromWholesale(weekly);
  assert.equal(context.poCost(order, order.lines), 40 * 2 + 10 * 5 + 100);
  const fresh = {...order, reenter: true, next: null};
  const quoted = context.poAnswerDiff(fresh, [], order.lines, {rows: [{
    cost: 500, nextDeliveryDay: 48, items: [{item: 'soda', amount: 40}, {item: 'gift', amount: 10}]}]});
  assert.match(quoted, /—/);
  assert.match(quoted, /The game quotes \$500/);
  assert.doesNotMatch(quoted, /moves from day/);
  const live = context.poAnswerDiff(order, order.lines, order.lines, {rows: [{cost: 260}]});
  assert.match(live, /The game quotes \$260/);
  assert.doesNotMatch(live, /Cost goes from/);
  assert.equal(context.poModeLabel('<b>x</b>'), '&lt;b&gt;x&lt;/b&gt;');
});

test('an edit reuses the weekly wholesale body and leaves a stopped import unstarted', () => {
  const order = context.poFromWholesale(weekly);
  const body = context.poWholesaleBody(order, order.lines, link);
  assert.equal(body.mode, 'weekly');
  assert.equal(Object.hasOwn(body, 'edit'), false);
  assert.deepEqual(plain(body.address), {street: 'shop', number: 3});
  assert.deepEqual(plain(body.supplier), {street: 'wh', number: 1});
  assert.deepEqual(plain(body.items), [{item: 'soda', amount: 40}, {item: 'gift', amount: 10}]);

  const imp = context.poFromAgent(agent);
  const sent = context.poImportBody(imp, imp.lines.map((l, i) => ({...l, amount: i === 0 ? 4800 : l.amount})));
  assert.equal(sent.contracts.length, 1);
  assert.equal(sent.contracts[0].activate, false);
  assert.equal(sent.contracts[0].id, 'C1');
  assert.deepEqual(plain(sent.contracts[0].products[0]), {
    itemName: 'sugar', warehouse: {street: 'hub', number: 1}, amount: 4800, expect: 5000});
  const stopped = context.poFromAgent({...agent, active: false});
  assert.equal(context.poImportBody(stopped, stopped.lines).contracts[0].activate, false);
});

test('copy keeps the lines in this browser and restore puts a cancelled order back', () => {
  memory();
  const order = context.poFromWholesale(weekly);
  const text = context.poRemember(context.poSnapshot(order, order.lines));
  assert.match(text, /Warehouse & Co/);
  assert.match(text, /Soda: 40/);
  assert.match(text, /Gift: 10/);
  const saved = context.poRecall('wholesale', order.id);
  assert.equal(saved.v, 1);
  assert.deepEqual(plain(saved.lines.map(l => [l.slug, l.amount])), [['soda', 40], ['gift', 10]]);

  const raised = {...saved, lines: saved.lines.map(l => l.slug === 'soda' ? {...l, amount: 77} : l)};
  const over = context.poRestoreLines(order.lines, raised);
  assert.deepEqual(plain(over.map(l => [l.slug, l.amount])), [['soda', 77], ['gift', 10]]);
  const withNew = context.poRestoreLines(order.lines.slice(0, 1), saved);
  assert.deepEqual(plain(withNew.map(l => l.slug)), ['soda', 'gift']);

  const cancelled = context.poRestoreLines([], saved);
  assert.deepEqual(plain(cancelled.map(l => [l.slug, l.amount])), [['soda', 40], ['gift', 10]]);

  const imp = context.poFromAgent(agent);
  const snap = context.poSnapshot(imp);
  snap.lines = [...snap.lines, {slug: 'new', item: 'New', amount: 3, warehouse: 'hub#1'}];
  const kept = context.poRestoreLines(imp.lines, snap);
  assert.deepEqual(plain(kept.map(l => l.slug)), ['sugar', 'flour']);
  assert.equal(context.poRestoreLines([], snap).length, 3);

  context.localStorage = {getItem(){ return {not: 'a string'}; }, setItem(){ throw new Error('private'); }};
  assert.deepEqual(plain(context.poReadAll()), {});
  assert.doesNotThrow(() => context.poWriteAll({a: 1}));
});

test('Deliveries lists both kinds of contract, and a copied order survives without Link', () => {
  memory();
  setBoard();
  const html = context.poContractsHtml('deliveries');
  assert.match(html, /data-po-edit="wholesale"/);
  assert.match(html, /data-po-edit="import"/);
  assert.match(html, /Warehouse &amp; Co/);
  assert.match(html, /Soda/);
  assert.match(html, /Sugar/);
  assert.match(html, />Edit</);

  context.poRemember(context.poSnapshot(context.poFromWholesale({...weekly, id: 'gone', supplierName: 'Old Market'})));
  const roles = context.poContractsHtml('roles');
  assert.match(roles, /Copied orders/);
  assert.match(roles, /with or without Link/);
  assert.match(roles, /data-po-copied="wholesale\|gone"/);
  assert.match(roles, /Old Market/);
  assert.match(roles, />Supplier</);
  assert.doesNotMatch(roles, /data-po-edit="import"/);

  run(`D.meta = {character: 'Bea', save: 'Other'}`);
  assert.doesNotMatch(context.poContractsHtml('roles'), /Copied orders/);
  assert.equal(context.poRecall('wholesale', 'gone'), null);
  run(`D.meta = {character: 'Ann'}`);
  assert.match(context.poContractsHtml('roles'), /data-po-copied="wholesale\|gone"/);
});

test('putting a cancelled weekly order back is a new weekly write, not a restart', () => {
  const again = context.poFromSnap(context.poSnapshot(context.poFromWholesale(weekly)));
  assert.equal(again.reenter, true);
  assert.deepEqual(plain(context.poGate(again, link)), {write: true, reason: ''});
  assert.equal(context.poWholesaleBody(again, again.lines, link).mode, 'weekly');
  const imp = context.poFromSnap(context.poSnapshot(context.poFromAgent(agent)));
  assert.deepEqual(plain(context.poGate(imp, link)), {write: false, reason: 'gone'});
  assert.match(context.poGateSay(context.poGate(imp, null), imp), /entered again in BizMan/);
});

test('an unknown price, fee or quote stays unknown instead of becoming $0', () => {
  setBoard();
  const known = context.poFromWholesale(weekly);
  assert.match(context.poAnswerDiff(known, known.lines, known.lines, {rows: [{error: 'shop_closed', cost: null}]}),
    /The order on the board costs \$230/);
  const noFee = context.poFromWholesale({...weekly, fee: null});
  const noPrice = context.poFromWholesale({...weekly, items: [{slug: 'soda', item: 'Soda', amount: 40, price: null}]});
  for (const order of [noFee, noPrice]){
    const back = context.poFromSnap(context.poSnapshot(order));
    for (const o of [order, back])
      assert.doesNotMatch(context.poAnswerDiff(o, o.lines, o.lines, {rows: [{error: 'shop_closed', cost: null}]}), /\$/);
  }
  assert.equal(context.poSnapshot(noFee).fee, null);
  assert.equal(context.poSnapshot(noPrice).lines[0].price, null);

  const imp = context.poFromAgent({...agent, products: [agent.products[0]]});
  const product = {itemName: 'sugar', warehouse: {street: 'hub', number: 1}, amount: 6000, unitPrice: 5.5};
  const review = row => context.poAnswerDiff(imp, imp.lines, imp.lines, {rows: [row]});
  assert.doesNotMatch(review({nextDeliveryTotal: null, products: [product]}), /\$/);
  assert.doesNotMatch(review({error: 'not_found', nextDeliveryTotal: null, products: [{...product, unitPrice: null}]}), /\$/);
  const quoted = review({nextDeliveryTotal: 33000, products: [{...product, unitPrice: null}]});
  assert.match(quoted, /The game quotes \$33,000/);
  assert.doesNotMatch(quoted, /Cost goes from/);
});

test('an import compares costs only when the quote covers the whole order', () => {
  setBoard();
  const product = {itemName: 'sugar', warehouse: {street: 'hub', number: 1}, amount: 6000, unitPrice: 5.5};
  const review = (smart, nextDeliveryTotal) => {
    const imp = context.poFromAgent({...agent, smart, products: [agent.products[0]]});
    return context.poAnswerDiff(imp, imp.lines, imp.lines, {rows: [{nextDeliveryTotal, products: [{...product, smart}]}]});
  };
  assert.match(review(false, 33000), /Cost goes from \$27,500 to \$33,000/);
  for (const partial of [review(true, 6600), review(true, 33000), review(false, 6600)]){
    assert.doesNotMatch(partial, /Cost goes from/);
    assert.match(partial, /The game quotes/);
  }
});
