'use strict';
const assert=require('node:assert/strict');
const V=require('../web/spec.js');
const {tasks}=require('../web/search.js');
const {scene,cape,events,transform,cases}=require('./phase-b.cjs');

module.exports=async function phaseB(browser,origin){
  const page=await browser.newPage({viewport:{width:1370,height:900}});
  page.setDefaultTimeout(7000);
  await page.context().grantPermissions(['clipboard-read','clipboard-write'],{origin});
  const errors=[],posts=[];
  const el=s=>page.locator(s),click=s=>el(s).first().click();
  const change=async(s,v)=>{await el(s).fill(String(v));await el(s).blur();};
  const draft=()=>page.evaluate(()=>JSON.parse(localStorage['spirelens.draft']).byVersion['0.115.0']);
  const task=()=>page.evaluate(()=>JSON.parse(sessionStorage['spirelens.task.v1']));
  const noOverflow=async()=>assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth &&
    [...document.querySelectorAll('dialog[open]')].every(d=>d.scrollWidth<=d.clientWidth+1)), 'horizontal overflow');
  page.on('pageerror',e=>errors.push(e.message));
  page.on('request',r=>{if(r.method()==='POST')posts.push([new URL(r.url()).pathname,r.postDataJSON()]);});
  await page.route('**/*',r=>r.request().url().startsWith(origin+'/')?r.continue():r.abort());
  const load=async spec=>{
    await click('#shareSpec');
    await el('#shareCode').fill(await V.share(spec));
    await el('#body').getByText('载入条件',{exact:true}).click();
    await el('#modal').waitFor({state:'hidden'});
    assert.deepEqual((await draft()).spec,spec);
  };
  const run=async seed=>{
    if (!await el('#settings details').evaluate(x=>x.open)) await click('#settings summary');
    await change('#start',seed);await change('#limit',1);await change('#budget',100);
    await el('#autoSearch').uncheck();
    assert(await el('#go').isEnabled(),await el('#specError').textContent());
    await click('#go');
    await el('#progress[data-status=done]').waitFor();
    await el('#results .result').first().waitFor();
    assert.equal(await el('#results .seed').first().innerText(),seed);
  };
  try {
    await page.goto(origin);await el('.timeline').waitFor();
    const catalog=await page.evaluate(async()=> (await fetch('/api/catalog?version=0.115.0',{headers:{'X-SpireLens':'1'}})).json());
    assert.equal(catalog.effects.branches.length,36);
    for(const b of catalog.effects.branches) {
      const a=V.actions[b.event+'.'+b.branch];
      assert.deepEqual([a.slot,a.stream,a.count],[b.slot,b.stream,b.count]);
    }
    await load(scene);
    await click('.card-open');
    assert.equal(await el('.drill-pin').count(),2);
    await el('.drill-type').selectOption({label:'结算后实际留下的诅咒'});
    await click('.drill-pin[data-field="finalCurses"] .pin-target');
    await click('.picker [title=SHAME]');await click('.multiple .primary');
    assert.deepEqual((await draft()).spec.root.children[0].children[0].slots.finalCurses.all,['SHAME']);
    await click('.drill-pin[data-field="finalCurses"] button.text');
    assert.deepEqual((await draft()).spec,scene);
    await click('#logicView');assert.equal(await el('.drill-pin').count(),2);
    await click('#timelineView');
    await run('R93J1P8CQA34');
    const q=posts.at(-1)[1];
    assert.deepEqual(q.spec,scene);
    assert(!q.filter&&!q.party);
    const t=await task();
    assert(tasks.valid(t));
    assert.equal(t.results[0].scenario,2);
    assert.equal(t.results[0].score,5);
    const bad=structuredClone(t);bad.results[0].scenario=1;
    assert(!tasks.valid(bad));
    bad.results[0].scenario=2;bad.results[0].score=99;assert(!tasks.valid(bad));
    const saved=posts.length;
    await page.reload();await el('.result .scenario-label').waitFor();
    assert.equal(posts.length,saved);
    assert.match(await el('.result').first().innerText(),/方案 2[^]*涅奥骨骰[^]*加分 \+5|加分 \+5[^]*方案 2/);
    await click('.go-route');
    await el('.route').waitFor();
    assert.deepEqual(posts.at(-1)[1],{seed:'R93J1P8CQA34',spec:scene});
    assert.match(await el('.route').innerText(),/第 2 套方案[\s\S]*领取[\s\S]*骨骰[\s\S]*最后附带 羞耻/);
    await click('.copy-route');
    await page.waitForFunction(async()=>(await navigator.clipboard.readText()).includes('最后附带 羞耻'));
    await click('.tabs [data-key=effects]');
    assert.match(await el('.draws').innerText(),/结算后留下[\s\S]*消耗次数/);
    await click('.tabs [data-key=why]');
    assert.match(await el('.draws').innerText(),/方案 2/);
    await click('#close');
    await load(cases[1][0]);await click('.card-open');
    assert.equal(await el('.drill-pin[data-field="capsule"]').count(),1);
    await load(events);await click('.card-open');
    assert.equal(await el('.editing .relation').inputValue(),'immediately');
    await run('CX79FHSKHB1L');
    await click('.go-route');await el('.route').waitFor();
    assert.match(await el('.route').innerText(),/紧接着是[\s\S]*有效第 4 位 · 原始第 6 位/);
    await click('#close');
    await load(cape);await click('.card-open');
    assert.equal(await el('.editing input[aria-label*="生成流 G"]').inputValue(),'0');
    await click('[data-page=inspect]');await el('#code').fill('C1EV0052');await click('#go');
    await click('#output .tabs [data-key=route]');await el('#output .route').waitFor();
    assert.match(await el('.route').innerText(),/披风[\s\S]*负罪、羞耻/);
    await noOverflow();
    await page.setViewportSize({width:376,height:825});
    await noOverflow();await click('.tabs [data-key=effects]');await noOverflow();
    await click('[data-page=search]');
    await load(transform);
    await el('.stage:has(.time-card[data-kind=outcome])').evaluate(x=>{x.open=true;});
    await click('.time-card[data-kind=outcome] .card-open');
    await el('#mobileCard').waitFor();
    assert.equal(await el('#mobileCard .event-src').count(),2);
    assert(!await el('#mobileCard .mode').isDisabled());
    await noOverflow();await click('#finishCard');await noOverflow();
    assert.deepEqual(errors,[]);
    console.log('Phase B browser passed: nested draws, pick scoring, refresh, verified route, cape and event order, small screens');
  } catch(e) {
    console.error('Phase B browser',errors,await el('#specError').textContent().catch(()=>''),
      (await el('dialog[open]').allTextContents()).join(' ').slice(0,400));
    throw e;
  } finally {await page.close();}
};

if (require.main===module) (async()=>{
  const {spawn}=require('node:child_process');
  const {once}=require('node:events');
  const {resolve}=require('node:path');
  const {chromium}=require(process.env.PLAYWRIGHT_CORE||'playwright-core');
  const service=spawn(resolve(process.argv[2]||'target/release/spirelens'),['serve','--port','0'],{stdio:['ignore','pipe','inherit']});
  let browser;
  try {
    const [banner]=await Promise.race([once(service.stdout,'data'),once(service,'exit').then(()=>{throw Error('service exited');})]);
    const origin=banner.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||undefined});
    await module.exports(browser,origin);
  } finally {service.kill();if(browser)await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
