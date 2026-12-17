// Exercise real navigation and streaming. Only the loopback proxy in this
// test can pause the stream between an acknowledged frame and a partial one.
'use strict';
const assert = require('node:assert/strict');
const {spawn}=require('node:child_process');
const {once}=require('node:events');
const {createServer}=require('node:http');
const {resolve}=require('node:path');
const {chromium}=require(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const {tasks:T,advance}=require('../web/search.js');
async function run() {
  const service=spawn(resolve(process.argv[2]||'target/release/spirelens'),
    ['serve','--port','0','--cache-mb','0'],{stdio:['ignore','pipe','inherit']});
  let browser, proxy, mode='pause', origin;
  const errors=[], calls=[];
  try {
    const [banner]=await Promise.race([once(service.stdout,'data'),once(service,'exit').then(()=>{throw Error('start');})]);
    const server=banner.toString().match(/http:\/\/127\.0\.0\.1:\d+/)[0];
    proxy=createServer(async(req,res)=>{
      try {
        assert(req.url.startsWith('/') && !req.url.startsWith('//'));
        let body='';
        for await(const data of req) body+=data;
        const search=req.url==='/api/search', type=mode;
        const q=body && JSON.parse(body);
        if (search) {
          calls.push({time:Date.now(),...q});
          if (type==='busy') {
            mode='finish';
            res.writeHead(429,{'Retry-After':'2'}); res.end('busy');return;
          }
          if (type==='empty') {
            res.writeHead(200,{'Content-Type':'application/x-ndjson'});
            res.write(JSON.stringify({start:q.start,version:q.party.version,done:false,found:0,
              scanned:17,next:advance(q.start,17),results:[]})+'\n');
            return;
          }
          if (type==='pause') body=JSON.stringify({...q,limit:Math.min(3,q.limit-1)});
        }
        const src=await fetch(server+req.url,{method:req.method,body:body||undefined,
          headers:{'Content-Type':'application/json','X-SpireLens':'1','Accept-Encoding':'identity'}});
        const raw=await src.text();
        res.writeHead(src.status,{'Content-Type':src.headers.get('content-type')||'text/plain'});
        if (search && type==='pause') {
          assert.equal(src.status,200,raw);
          const lines=raw.trim().split('\n').map(s=>JSON.parse(s));
          const last=lines.at(-1);
          assert(last.found>=1);
          last.done=false;
          delete last.stop_reason;
          res.write(lines.map(x=>JSON.stringify(x)+'\n').join('')+'{"done":true,"next":"BAD');
        } else res.end(raw);
      } catch(e) {errors.push(String(e));res.destroy();}
    });
    proxy.listen(0,'127.0.0.1');await once(proxy,'listening');
    origin='http://127.0.0.1:'+proxy.address().port;
    browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||undefined});
    async function page(context) {
      const p=await context.newPage();
      p.setDefaultTimeout(8000);
      p.on('pageerror',err=>errors.push(err.message));
      await p.route('**/*',r=>r.request().url().startsWith(origin+'/')?r.continue():r.abort());
      await p.goto(origin);
      await p.locator('#verline button').waitFor();
      return p;
    }
    async function start(p) {
      await p.click('#settings summary');
      await p.fill('#limit','5');
      await p.fill('#start','CX79FHSKHB1L');
      await p.click('#go');
      await p.locator('#progress').waitFor();
      await p.waitForFunction(()=>document.querySelector('#pScanned')?.textContent!=='0');
    }
    const record=p=>p.evaluate(k=>JSON.parse(sessionStorage.getItem(k)),T.currentKey);
    const hits=p=>p.locator('#results .seed').allTextContents();
    const pending=p=>p.locator('#restoreCancel').waitFor();
    const complete=p=>p.locator('#progress[data-status=done]').waitFor();
    const summary=async p=>({count:(await hits(p)).length,saved:await record(p),status:await p.locator('#pStorage').textContent()});
    const c=await browser.newContext({viewport:{width:1250,height:840}});
    const p=await page(c);
    await start(p);
    const first=await summary(p);
    assert(first.saved,JSON.stringify(first));
    assert.equal(first.count,3);assert.equal(first.saved.cursor.found,3);
    assert.equal(first.saved.cursor.next,await p.locator('#pNext').textContent());
    const prior=await hits(p);
    mode='busy';await p.reload();await pending(p);
    assert.deepEqual(await hits(p),prior);
    assert.equal(await p.locator('#restoreCancel').textContent(),'取消');
    await p.waitForFunction(()=>document.querySelector('#pMsg')?.innerText.includes('请求过多'));
    await complete(p);
    assert.equal(calls.length,3);
    for (const q of calls.slice(1)) {
      assert.equal(q.start,first.saved.cursor.next);
      assert.equal(q.limit,2);
      assert.deepEqual(q.party,calls[0].party);assert.deepEqual(q.filter,calls[0].filter);
    }
    assert(calls[2].time-calls[1].time>=1990);
    const all=await hits(p);assert.equal(all.length,5);assert.equal(new Set(all).size,5);
    await p.reload();await complete(p);assert.deepEqual(await hits(p),all);
    assert(await p.locator('#restore').isHidden());assert.equal(calls.length,3);
    await p.locator('#results .go-route').first().click();
    await p.locator('.itinerary').waitFor();await p.click('#close');
    await p.locator('#results .star').first().click();
    await p.click('#nav [data-page=saved]');await p.locator('#library .recent').waitFor();
    await p.click('#nav [data-page=search]');
    await p.click('#settings summary');
    mode='empty';await p.click('#go');await p.waitForFunction(()=>document.querySelector('#pScanned')?.textContent==='17');
    await p.reload();await pending(p);
    assert.equal(await p.locator('#pScanned').textContent(),'17');
    assert.equal((await hits(p)).length,0);
    assert.equal(await p.locator('#restoreCancel').textContent(),'只看结果'); // 20-second guard
    await p.evaluate(k=>sessionStorage.removeItem(k),T.tabKey);
    await p.reload();await pending(p);
    await p.click('#restoreCancel');
    const afterCancel=calls.length;
    await p.waitForTimeout(2700); assert.equal(calls.length,afterCancel);
    await p.reload();await pending(p);
    assert.equal(await p.locator('#restoreCancel').textContent(),'只看结果');
    mode='pause';await p.click('#restoreContinue');
    await p.locator('#results .seed').nth(2).waitFor();
    assert.equal(calls.at(-1).start,advance('CX79FHSKHB1L',17));
    await p.click('#pStop');await p.locator('#progress[data-status=stopped]').waitFor();
    const afterStop=await record(p);
    await p.reload();await pending(p);
    assert.equal(await p.locator('#restoreCancel').textContent(),'只看结果');
    assert.deepEqual(await hits(p),afterStop.results.map(x=>x.seed));
    if (!await p.locator('#level').isVisible()) await p.click('#teamShell > summary');
    await p.selectOption('#level','2');
    await p.reload();await p.locator('.recent').waitFor();
    assert.equal(await p.locator('#level').inputValue(),'2');
    assert.equal(await p.locator('#progress').count(),0);
    assert.match(await p.locator('.recent').innerText(),/条件与当前不同/);
    await p.close();
    const p2=await page(c);
    await p2.locator('.recent').waitFor();
    const firstRow=p2.locator('.recent article').first();
    mode='empty';await firstRow.getByText('继续',{exact:true}).click();
    await p2.waitForFunction(()=>document.querySelector('#progress')?.dataset.status==='running');
    await p2.waitForFunction(()=>document.querySelector('#pScanned').textContent!=='0');
    assert.equal(calls.at(-1).start,afterStop.cursor.next);
    const copy=await record(p2);
    const other=await page(c);
    await other.evaluate(([k,v])=>sessionStorage.setItem(k,JSON.stringify(v)),[T.currentKey,copy]);
    const racing=calls.length;
    await other.reload();await pending(other);
    assert.match(await other.locator('#restore').innerText(),/另一个标签页/);
    assert(await other.locator('#resume').isHidden());assert.equal(calls.length,racing);
    await p2.click('#pStop'); await p2.locator('#progress[data-status=stopped]').waitFor();
    await other.locator('#restoreContinue').waitFor();
    // Both handlers must contend for the lock. Waiting for layout stability
    // here merely tests that a disabled control cannot be clicked.
    await Promise.all([p2,other].map(page=>page.evaluate(()=>document.querySelector('#resume').click())));
    await other.waitForTimeout(500);
    assert.equal(calls.length,racing+1);
    const owner=(await p2.isVisible('#pStop'))?p2:other;
    await owner.click('#pStop');
    await owner.locator('#progress[data-status=stopped]').waitFor();
    await c.close();
    const mobile=await browser.newContext({viewport:{width:375,height:812}, reducedMotion:'reduce'});
    const m=await page(mobile);mode='pause';await start(m);await m.locator('#results .seed').nth(2).waitFor();
    await m.reload();await pending(m);
    assert.equal(await m.locator('#restore').getAttribute('role'),'status');
    assert(await m.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await m.locator('#restoreCancel').press('Enter');
    await m.evaluate(k=>{
      const t=JSON.parse(sessionStorage.getItem(k));
      t.round.elapsed=t.elapsed=600000;t.rev+=100;t.status='interrupted';t.stopReason='unload';
      sessionStorage.setItem(k,JSON.stringify(t));
    },T.currentKey);
    await m.reload();await pending(m);
    assert.equal(await m.locator('#restoreContinue').textContent(),'开始新一轮');
    await m.evaluate(k=>sessionStorage.setItem(k,'{bad'),T.currentKey);
    await m.reload();await m.locator('.recent').waitFor();
    assert.equal(await m.locator('#progress').count(),0);assert(!(await record(m)));
    await m.locator('.recent article').first().getByText('载入结果').click();
    await m.click('#version');await m.locator('.vopt').filter({hasText:'0.113.1'}).click();
    await m.waitForFunction(()=>document.querySelector('#verNum').textContent==='0.113.1');
    await m.reload();await m.locator('.recent').waitFor();
    assert.equal(await m.locator('#verNum').textContent(),'0.113.1');
    await m.locator('.recent').getByText('切换并恢复').first().click();
    await m.locator('#results .seed').first().waitFor();
    assert.equal(await m.locator('#verNum').textContent(),'0.115.0');
    await mobile.close();
    // Restrict just the task record. Draft, favorite and preview storage
    // should continue to work, and a seed-only card can fetch its details.
    const quota=await browser.newContext();
    await quota.addInitScript(([key,list])=>{
      const set=Storage.prototype.setItem;
      Storage.prototype.setItem=function(k,v){
        if ((k===key || k===list) && (v.includes('"acts"') || sessionStorage.getItem('block')))
          throw new DOMException('full','QuotaExceededError');
        return set.call(this,k,v);
      };
    },[T.currentKey,T.listKey]);
    const q=await page(quota);mode='finish';await start(q);await complete(q);
    assert((await record(q)).trimmed);
    await q.reload();await complete(q);
    assert.match(await q.locator('#results').innerText(),/详情需重新分析/);
    const counted=calls.length;
    await q.locator('.go-route').first().click();await q.locator('.itinerary').waitFor();await q.click('#close');
    assert.equal(calls.length,counted);
    await q.evaluate(()=>sessionStorage.setItem('block','1'));
    await q.click('#go');await complete(q);
    assert.match(await q.locator('#pStorage').textContent(),/存储不可用/);
    assert.equal((await hits(q)).length,5);
    await quota.close();
    const stale=await browser.newContext();
    const s=await page(stale);
    mode='pause'; await start(s);
    await s.locator('#results .seed').nth(2).waitFor();
    await s.evaluate(()=>window.dispatchEvent(new PageTransitionEvent('pagehide',{persisted:true})));
    await s.evaluate(()=>window.dispatchEvent(new PageTransitionEvent('pageshow',{persisted:true})));
    await pending(s);
    assert.equal(await s.locator('#restoreCancel').textContent(),'只看结果');
    await s.evaluate(k=>{
      const t=JSON.parse(sessionStorage.getItem(k));
      t.createdAt-=120000; t.updatedAt-=100000;t.rev+=100;
      sessionStorage.setItem(k,JSON.stringify(t));
    },T.currentKey);
    await s.reload();await pending(s);assert.equal(await s.locator('#restoreCancel').textContent(),'只看结果');
    await stale.close();
    assert.deepEqual(errors,[]);
    console.log('Restore browser passed: partial stream, exact cursor, remaining count, 429, reload, stop, cooldown, reopen, race, mobile, damaged state, version, draft, quota, page restoration and expiry');
  } finally {
    service.kill();
    if (browser) await browser.close();
    proxy?.closeAllConnections(); proxy?.close();
  }
}
run().catch(e=>{console.error(e);process.exitCode=1;});
