'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const SNAPSHOTS = path.join(__dirname, 'fixtures', 'payload_snapshot');

const EXTRA_KEYS = {
  top: {},
  business: {
    notTrading: 'ba_alerts.py _not_trading_notes(), b["notTrading"] = failed',
  },
};

let known = null;
function payloadKeys() {
  if(known) return known;
  const top = new Set(Object.keys(EXTRA_KEYS.top));
  const business = new Set(Object.keys(EXTRA_KEYS.business));
  const files = fs.readdirSync(SNAPSHOTS).filter(f => f.endsWith('.json'));
  assert.ok(files.length, `no payload snapshots in ${SNAPSHOTS}`);
  for(const file of files){
    const payload = JSON.parse(fs.readFileSync(path.join(SNAPSHOTS, file), 'utf8'));
    Object.keys(payload).forEach(k => top.add(k));
    for(const b of payload.businesses || []) Object.keys(b).forEach(k => business.add(k));
  }
  known = {top, business};
  return known;
}

function assertPayloadShape(D, label) {
  const {top, business} = payloadKeys();
  const where = `${label}: the hand-built D`;
  assert.ok(D && typeof D === 'object', `${where} is not an object`);
  const unknownTop = Object.keys(D).filter(k => !top.has(k));
  assert.deepEqual(unknownTop, [], `${where} has top-level keys no extract() payload carries: ` +
    `${unknownTop.join(', ')}. Rename them to the payload's (tests/fixtures/payload_snapshot/), ` +
    'or list a real key the snapshots miss in EXTRA_KEYS in tests/_payload_contract.cjs with its reason.');
  (D.businesses || []).forEach((b, i) => {
    const unknown = Object.keys(b || {}).filter(k => !business.has(k));
    assert.deepEqual(unknown, [], `${where}.businesses[${i}] has keys no extract() business carries: ` +
      `${unknown.join(', ')}. Rename them to the payload's, or list a client-side key in ` +
      'EXTRA_KEYS in tests/_payload_contract.cjs with its reason.');
  });
}

module.exports = {assertPayloadShape, payloadKeys, EXTRA_KEYS};
