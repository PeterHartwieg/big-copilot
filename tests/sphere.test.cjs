const {test} = require('node:test');
const assert = require('node:assert/strict');
const {suiteBrowser, renderBoard, openPage} = require('./_page.cjs');
const browser = suiteBrowser();
async function entranceOver(page){
  await page.waitForFunction(()=>window.__sphereIdle(),null,{polling:50});
}
async function fixture(t,reduced){
  const {page,errors}=await openPage(t,await browser(),{html:renderBoard(),url:'https://sphere.test/',
    viewport:{width:1920,height:960},reducedMotion:reduced?'reduce':undefined,allowErrors:true});
  await page.evaluate(()=>{ $('title').textContent='Big Copilot'; wireSphere(); });
  await page.locator('#orb.live').waitFor();
  return {page,errors};
}
async function rollOut(page,count){
  await page.click('.wordmark');
  await page.waitForFunction(k=>document.querySelectorAll('.orb').length>=k,count,{timeout:5000});
  await entranceOver(page);
}
const orbs=page=>page.locator('.orb').count();

test('the map hook swallows every shelf ball one after another and the shelf recovers',async t=>{
  const {page,errors}=await fixture(t);
  try{
    await entranceOver(page);
    await rollOut(page,2);await rollOut(page,3);
    assert.equal(await orbs(page),3);
    const started=await page.evaluate(()=>window.__consumeBalls(600,400,()=>window.__eaten=(window.__eaten||0)+1));
    assert.equal(started,3);
    await page.waitForFunction(()=>document.querySelectorAll('.orb').length===0,null,{polling:50});
    assert.equal(await orbs(page),0);
    assert.equal(await page.evaluate(()=>window.__eaten),3);
    assert.equal(await page.evaluate(()=>window.__consumeBalls(600,400)),0);
    await page.click('.wordmark');
    await page.waitForFunction(()=>document.querySelectorAll('.orb').length===1,undefined,{timeout:2000});
    assert.deepEqual(errors,[]);
  }finally{await page.close();}
});

test('with reduced motion the hook empties the shelf at once and reports each ball',async t=>{
  const {page,errors}=await fixture(t,true);
  try{
    await entranceOver(page);
    assert.equal(await orbs(page),1);
    const started=await page.evaluate(()=>window.__consumeBalls(600,400,()=>window.__eaten=(window.__eaten||0)+1));
    assert.equal(started,1);
    assert.equal(await orbs(page),0);
    assert.equal(await page.evaluate(()=>window.__eaten),1);
    assert.deepEqual(errors,[]);
  }finally{await page.close();}
});
