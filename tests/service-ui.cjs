// Optional end-to-end check with a local browser and server on a random loopback port.
'use strict';
const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { once } = require('node:events');
const { resolve } = require('node:path');
const {advance} = require('../web/search.js');
const { chromium } = require(process.env.PLAYWRIGHT_CORE || 'playwright-core');

async function run() {
  const program = resolve(process.argv[2] || 'target/release/spirelens');
  const service = spawn(program, ['serve', '--port', '0'], {stdio:['ignore', 'pipe', 'inherit']});
  let browser;
  try {
    const [banner] = await Promise.race([
      once(service.stdout, 'data'),
      once(service, 'exit').then(() => { throw new Error('Server failed to start'); })
    ]);
    const origin = banner.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    browser = await chromium.launch({headless:true, executablePath:process.env.CHROMIUM || undefined});
    const page = await browser.newPage({viewport:{width:1350, height:950}});
    page.setDefaultTimeout(7000);
    const errors = [], requests = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('request', r => { if (r.method() === 'POST') requests.push(r.postDataJSON()); });
    await page.route('**/*', r => r.request().url().startsWith(origin + '/') ? r.continue() : r.abort());
    const events = await browser.newPage({viewport:{width:1366,height:768}});
    events.setDefaultTimeout(6000);
    events.on('pageerror',e=>errors.push(e.message));
    await events.route('**/*', r=>r.request().url().startsWith(origin+'/')?r.continue():r.abort());
    await events.goto(origin);
    await events.selectOption('#tree .kind','eventstatic');
    await events.click('#tree .value');
    await events.fill('.picker input','DollRoom');
    assert.match(await events.locator('.pickerlist').innerText(),/仅第 2 幕/);
    await events.fill('.picker input','UnrestSite');
    await events.click('.pickerlist [title=UnrestSite]');
    assert.match(await events.locator('#tree .event-hint').innerText(),/生命/);
    const pos = events.locator('#tree .range input').first();
    assert.equal(await pos.getAttribute('max'),'23');
    await pos.fill('4'); await pos.blur();
    await events.click('#settings summary');
    await events.fill('#start','CX79FHSKHB1L');
    await events.fill('#limit','1');
    await events.click('#go');
    await events.locator('#results').getByText('详情').first().click();
    await events.click('[data-key=map]');
    const queue = events.locator('.event-queue').first();
    await queue.locator('summary').click();
    assert.match(await queue.locator('li.hit').innerText(),/候选 4 · 原 6/);
    assert.equal(await queue.locator('li.skipped').count(),9);
    await events.click('[data-key=why]');
    assert.match(await events.locator('.why').innerText(),/原始第 6 位/);
    await events.click('#close');
    await events.selectOption('#tree .act','2');
    assert(await events.isDisabled('#go'));
    await events.click('#tree .value');
    await events.fill('.picker input','FakeMerchant');
    assert.match(await events.locator('.pickerlist').innerText(),/仅单人/);
    await events.click('#close');
    await events.selectOption('#tree .kind','event');
    await events.click('#tree .value');
    await events.click('.pickerlist [title=FakeMerchant]');
    assert.match(await events.locator('#tree .event-hint').innerText(),/本局会跳过/);
    assert(!(await events.isDisabled('#go')));
    await events.close();
    const el = s => page.locator(s);
    const click = s => el(s).click();
    const set = async (s, v) => { await el(s).fill(String(v)); await el(s).blur(); };
    await page.goto(origin);
    await el('#verline').getByText('服务端计算').waitFor();
    assert.equal(await el('#verNum').textContent(),'0.115.0');
    for (const [width, height] of [[1366,768],[1024,720],[1440,940],[1350,950]]) {
      await page.setViewportSize({width, height});
      await page.waitForFunction(() => {
        const r = document.querySelector('#go').getBoundingClientRect();
        return r.top > 0 && r.bottom <= innerHeight &&
          document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2).id === 'go';
      });
      assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    }
    await click('#unlocks summary');
    await el('#cardGroups select').first().selectOption('1');
    await click('#merchantTiming summary');
    await el('#shopAfter').selectOption('3');
    await click('#version');
    await el('.vopt').filter({hasText:'0.113.1'}).click();
    await page.waitForFunction(() => document.querySelector('#verNum').textContent === '0.113.1');
    if (await el('#modal').isVisible()) await click('#close');
    assert.equal(await el('#cardGroups select').first().inputValue(),'1');
    assert.equal(await el('#shopAfter').inputValue(),'3');
    await click('#version');
    await el('.vopt').filter({hasText:'0.115.0'}).click();
    await page.waitForFunction(() => document.querySelector('#verNum').textContent === '0.115.0');
    if (await el('#modal').isVisible()) await click('#close');
    await click('#loadPreset');
    await el('.preset').filter({hasText:'铁甲首店打折坚毅'}).locator('button').click();
    await el('.gkind').selectOption('players');
    await click('#settings summary');
    assert(await el('#workers').isDisabled());
    await set('#limit', 45);
    assert(await el('#autoSearch').isChecked());
    await set('#budget', 50000001);
    assert.equal(await el('#limit').inputValue(), '20');
    assert.equal(await el('#budget').inputValue(), '50000000');
    await set('#start', 'CX79FHSKHB1L');
    await set('#limit', 1);
    const response = page.waitForResponse(r => r.url().endsWith('/api/search'));
    await click('#go');
    const stream = await response;
    assert.equal(stream.headers()['content-encoding'], 'gzip');
    await el('#results .result').waitFor();
    assert.equal(requests.length, 1);
    assert.equal(requests[0].party.version,'0.115.0');
    assert.equal(requests[0].compact, true);
    assert.equal(requests[0].workers, 0);
    assert.match(await el('#results').innerText(), /条件全部命中/);
    assert.equal(await el('#results .seatline').count(), 3);
    await click('#results .star');
    await page.route('**/api/inspect', route => route.fulfill({status:503,body:'unavailable'}), {times:1});
    const detail = () => el('#results').getByText('详情').first().click();
    await detail();
    await el('#body').getByText('重试').click();
    await click('[data-key=merchant]');
    assert.equal(await el('.stock .shelf li').count(), 39);
    assert.match(await el('.stock article').first().innerText(), /坚毅\s+打折\s+25 金/);
    assert.deepEqual(requests.at(-1), {seed:'CX79FHSKHB1L', party:requests[0].party});
    await click('[data-key=why]');
    assert.match(await el('.tabpanel').innerText(), /满足当前全部条件/);
    await click('#close');
    const before = requests.length;
    await detail();
    await el('.detail').waitFor();
    assert.equal(requests.length, before);
    await click('#close');
    const cursor = await el('#pNext').textContent();
    await el('#autoSearch').uncheck();
    await page.route('**/api/search', route => route.fulfill({status:429,body:'rate limit'}), {times:1});
    await click('#resume');
    await page.waitForFunction(() => document.querySelector('#pMsg').textContent.includes('请求过多'));
    assert.equal(await el('#pNext').textContent(), cursor);
    await click('#resume');
    await el('#results .result').nth(1).waitFor();
    assert.equal(requests.at(-1).start, cursor);
    assert.equal(requests.at(-1).compact, true);
    await el('#autoSearch').check();
    await set('#limit',2);
    await set('#budget',1);
    const begin = requests.length;
    // A real one-seed query returns one match. Follow with a busy proxy,
    // then an interrupted NDJSON tail and a cancellable backoff.
    let seen = 0;
    const pattern = '**/api/search';
    const frame = (body, scanned, done, estimate) => JSON.stringify({
      start:body.start,next:advance(body.start,scanned),scanned,found:0,results:[],done,
      estimated_seeds:estimate,version:body.party.version,stop_reason:done?'budget':undefined
    })+'\n';
    await page.route(pattern, async route=>{
      const body = route.request().postDataJSON();
      seen++;
      if (seen === 1) return route.continue();
      if (seen === 2) return route.fulfill({status:429,headers:{'Retry-After':'1'},body:'busy'});
      if (seen === 3) return route.fulfill({body:frame(body,1,false,3)+'{"done":'});
      return route.fulfill({status:429,headers:{'Retry-After':'5'},body:'busy'});
    },{times:4});
    await click('#go');
    await page.waitForFunction(()=>document.querySelector('#pMsg').textContent.includes('请求过多'));
    await page.waitForFunction(()=>document.querySelector('#pMsg').textContent.includes('连接中断'));
    await page.waitForFunction(()=>document.querySelector('#pScanned').textContent==='2');
    assert.equal(await el('#results .result').count(),1);
    await page.waitForFunction(()=>document.querySelector('#pMsg').textContent.includes('请求过多'));
    await click('#pStop');
    await el('#progress[data-status=stopped]').waitFor();
    assert.deepEqual(requests.slice(begin,begin+4).map(q=>q.start),['CX79FHSKHB1L',cursor,cursor,advance(cursor,1)]);
    assert.deepEqual(requests.slice(begin,begin+4).map(q=>q.limit),[2,1,1,1]);
    await page.route(pattern,route=>route.fulfill({body:frame(route.request().postDataJSON(),1,true,1000000000000)}),{times:1});
    await click('#go');
    await el('#tierNotice').waitFor();
    assert.match(await el('#tierNotice').textContent(),/GPU.*未接入/);
    assert.equal(await el('#pNext').textContent(),cursor);
    assert(await el('#resume').isVisible());
    await page.route(pattern,route=>route.fulfill({status:429,headers:{'Retry-After':'5'},body:'busy'}),{times:1});
    await click('#resume');
    await page.waitForFunction(()=>document.querySelector('#pMsg').textContent.includes('请求过多'));
    await click('#go');
    await el('#progress[data-status=stopped]').waitFor();
    assert.equal(await el('#pNext').textContent(),cursor);
    assert(await el('#tierNotice').isHidden());
    await page.setViewportSize({width:375,height:812});
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.evaluate(() => window.scrollTo(0,0));
    await click('#go');
    await el('#results .result').first().waitFor();
    await page.waitForFunction(() => {
      const r = document.querySelector('#progress').getBoundingClientRect();
      return r.top >= document.querySelector('header').getBoundingClientRect().bottom && r.bottom <= innerHeight;
    });
    if (await el('#pStop').isVisible()) await click('#pStop');
    await el('#pStop').waitFor({state:'hidden'});
    await click('#nav [data-page=saved]');
    await el('#library').getByText('详情').click();
    await el('.detail').waitFor();
    await click('[data-key=merchant]');
    assert.equal(await el('.stock article').count(), 3);
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(errors, []);
    console.log('Service browser passed: Beta switching, compact gzip, detail retry/cache, rate limit, partial retry, cancellation, GPU advisory, saved, mobile');
  } finally {
    service.kill();
    if (browser) await browser.close();
  }
}
run().catch(e => { console.error(e); process.exitCode = 1; });
