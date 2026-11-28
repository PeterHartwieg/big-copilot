'use strict';

const show = s => JSON.stringify(s.length > 70 ? s.slice(0, 67) + '...' : s);

function count(src, anchor){
  let n = 0;
  for (let i = src.indexOf(anchor); i >= 0; i = src.indexOf(anchor, i + 1)) n++;
  return n;
}

function at(src, anchor, {from = 0, once = true} = {}){
  const i = src.indexOf(anchor, from);
  if (i < 0) throw new Error(`slice anchor not found: ${show(anchor)}` + (from ? ` (after offset ${from})` : ''));
  if (once) {
    const n = count(src, anchor);
    if (n !== 1) throw new Error(`slice anchor ${show(anchor)} is in the source ${n} times, expected once`);
  }
  return i;
}

function between(src, a, b, {once = true, from = 0, endAfter = null, last = false} = {}){
  const start = at(src, a, {from, once});
  let searchFrom = start + a.length;
  if (endAfter !== null) {
    const mid = at(src, endAfter, {from: searchFrom});
    searchFrom = mid + endAfter.length;
  }
  const end = last ? src.lastIndexOf(b) : src.indexOf(b, searchFrom);
  if (end < searchFrom)
    throw new Error(`slice end anchor not found after ${show(endAfter ?? a)}: ${show(b)}`);
  return src.slice(start, end);
}

module.exports = {at, between, count};
