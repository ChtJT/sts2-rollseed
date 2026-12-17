'use strict';
const assert=require('node:assert/strict');
const V=require('../web/spec.js');
const {tasks}=require('../web/search.js');
const {spec}=require('./phase-c.cjs');

module.exports=async function phaseC(browser,origin){
  const page=await browser.newPage({viewport:{width:1370,height:900}});
  page.setDefaultTimeout(7000);
  await page.context().grantPermissions(['clipboard-read','clipboard-write'],{origin});
  const errors=[],posts=[],requests=[];
  const el=s=>page.locator(s),click=s=>el(s).first().click();
  const change=async(s,v)=>{await el(s).fill(String(v));await el(s).blur();};
  const draft=()=>page.evaluate(()=>JSON.parse(localStorage['spirelens.draft']).byVersion['0.115.0']);
  const task=()=>page.evaluate(()=>JSON.parse(sessionStorage['spirelens.task.v1']));
  const noOverflow=async()=>assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth &&
    [...document.querySelectorAll('dialog[open]')].every(d=>d.scrollWidth<=d.clientWidth+1)), 'horizontal overflow');
  page.on('pageerror',e=>errors.push(e.message));
  page.on('request',r=>{
    const path=new URL(r.url()).pathname;
    requests.push(path);
    if(r.method()==='POST')posts.push([path,r.postDataJSON()]);
  });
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
    await page.waitForLoadState('networkidle');
    assert.deepEqual(requests.slice().sort(),['/','/api/catalog','/tower.svg','/ui.css','/ui.js']);
    const shot=async name=>{
      if(process.env.ATLAS_SHOTS)await page.screenshot({path:'target/'+name+'.png'});
    };
    await click('#loadPreset');
    await el('.preset').filter({hasText:'前 10 层双精英与商店'}).getByText('分析示例',{exact:true}).click();
    await click('#output [data-key=atlas]');
    await el('.atlas-board').waitFor();
    assert.equal(await el('.atlas-code input').inputValue(),'3455545545');
    assert.equal(posts.at(-1)[1].seed,'000000000002');
    assert.deepEqual(posts.at(-1)[1].spec.root,spec.root);
    await click('#nav [data-page=search]');
    await load(spec);
    await click('.time-card[data-kind=path] .card-open');
    assert.equal(await el('.path-control .path-count').count(),2);
    assert.equal(await el('.path-control .path-resolve').inputValue(),'Event');
    await el('.path-add').selectOption('rest');
    assert.equal(await el('.path-count').count(),3);
    await click('.path-count[data-room=rest] .path-del');
    await el('.path-order').selectOption('Event');
    assert.equal((await draft()).spec.root.children[0].order.at(-1),'Event');
    await click('.path-chip:last-child .path-del');
    assert.deepEqual((await draft()).spec,spec);
    await shot('editor');
    await click('#logicView');
    assert.equal(await el('.path-control').count(),1);
    await click('#timelineView');
    await run('000000000002');
    assert.deepEqual(posts.at(-1)[1].spec,spec);
    assert(tasks.valid(await task()));
    const saved=posts.length;
    await page.reload();
    await el('#results .result').first().waitFor();
    assert.equal(posts.length,saved);
    await click('.go-route');
    await el('.route').waitFor();
    assert.match(await el('.route').innerText(),/同一路线[\s\S]*3455545545[\s\S]*问号房/);
    await click('.copy-route');
    await page.waitForFunction(async()=>(await navigator.clipboard.readText()).includes('3455545545'));
    await click('#modal [data-key=atlas]');
    await el('.atlas-board').waitFor();
    assert.equal(await el('.atlas-node.chosen').count(),10);
    await noOverflow();
    await shot('atlas');
    const first=posts.length;
    await click('.atlas-buttons button');
    assert.equal(await el('.atlas-node.chosen').count(),9);
    assert.match(await el('.atlas-summary').innerText(),/路线已改变/);
    await click('.atlas-next .next-point');
    assert.equal(await el('.atlas-node.chosen').count(),10);
    await click('.atlas-buttons button:nth-child(2)');
    assert.equal(await el('.atlas-node.chosen').count(),1);
    await click('.atlas-board .possible');
    assert.equal(await el('.atlas-node.chosen').count(),2);
    await click('.atlas-tabs [data-act="3"]');
    assert.equal(await el('.atlas-node.chosen').count(),0);
    await click('.atlas-buttons button:nth-child(3)');
    assert.equal(await el('.atlas-node.chosen').count(),10);
    assert.equal(posts.length,first);
    await click('.atlas-copy');
    await page.waitForFunction(async()=>(await navigator.clipboard.readText()).includes('总层')||
      (await navigator.clipboard.readText()).includes('命中路线'));
    await el('.atlas-settings input[type=checkbox]').check();
    await el('.atlas-board').waitFor();
    await click('.atlas-tabs [data-act="2"]');
    assert.equal(await el('.atlas-node').count(),18);
    assert.equal(posts.length,first+1);
    await click('.atlas-buttons button:nth-child(3)');
    assert.equal(await el('.atlas-node.chosen').count(),10);
    await page.setViewportSize({width:375,height:821});
    await noOverflow();await shot('atlas-mobile');
    await click('#close');
    await el('.stage:has(.time-card[data-kind=path])').evaluate(x=>{x.open=true;});
    await click('.time-card[data-kind=path] .card-open');
    await el('#mobileCard .path-control').waitFor();
    await noOverflow();
    assert.deepEqual(errors,[]);
    console.log('Route UI passed: connected search, two editors, refresh, replay, branching, clipboard, compass and mobile');
  }catch(e){
    console.error('Route UI',errors,await el('#specError').textContent().catch(()=>''),await el('#body').innerText().catch(()=>'').then(x=>x.slice(-240)));
    if(process.env.ATLAS_SHOTS)await page.screenshot({path:'target/atlas-fail.png'});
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
