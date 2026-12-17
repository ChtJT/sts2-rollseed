'use strict';
const assert = require('node:assert/strict');
const {create, execute, advance, retryAfter} = require('../web/search.js');

const version = '0.115.0';
const first = 'ZZZZZZZZZZZY';
const query = {party:{version}, start:first, budget:4, limit:3};
function record(start, scanned, found, seeds = [], reason, estimated = 100) {
  return {start, version, next:advance(start, scanned), scanned, found, done:!!reason,
    stop_reason:reason, estimated_seeds:estimated, results:seeds.map(seed => ({version, seed}))};
}
function stream(...rows) {
  const raw = rows.map(r => typeof r === 'string' ? r : JSON.stringify(r) + '\n').join('');
  const data = new TextEncoder().encode(raw);
  let i = 0;
  return {body:{getReader() {return {
    async read() {
      const chunk = data.slice(i, i + 11);
      i += chunk.length;
      return {done:!chunk.length, value:chunk};
    },
    releaseLock(){}
  };}}};
}
async function simulate(request, options = {}) {
  const q = {...query, ...options.query};
  const s = create(q, {auto_ms:600000}, options.auto !== false);
  const results = [], delays = [], calls = [];
  const controller = new AbortController();
  let now = 0;
  const update = rows => results.push(...rows.map(r => r.seed));
  await execute(q,s,{
    update, signal:controller.signal, now:() => now, random:() => 0,
    wait:async ms => {delays.push(ms); now += ms; if (options.cancelWait) controller.abort();},
    request:async body => { calls.push(body); now += options.cost ?? 100; return request(body, calls.length); }
  });
  return {s, results, delays, calls};
}

async function run() {
  const pool=(seeds,done=false)=>({...record(first,0,seeds.length,seeds,done?'limit':undefined),cached:seeds.length});
  const cached=['ABCDEF123456','ZZZZZZ123456','000000000005'];
  const hot=await simulate(()=>stream(pool(cached,true)),{query:{start:''}});
  assert.deepEqual(hot.results,cached);
  assert.equal(hot.s.scanned,0);
  assert.equal(hot.s.cached,3);
  assert.equal(hot.s.next,first);
  const partial=await simulate((body,i)=>i===1?stream(pool(cached.slice(0,2))):stream(record(body.start,1,1,[first],'limit')),{query:{start:''}});
  assert.deepEqual(partial.results,[...cached.slice(0,2),first]);
  assert.deepEqual(partial.calls.map(q=>[q.start,q.limit]),[['',3],[first,1]]);
  assert.equal(partial.s.scanned,1);
  assert.equal(partial.s.cached,2);
  const sparse=await simulate(()=>stream(pool([cached[0]]),record(first,4,1,[],'budget',10000000)),{query:{start:''}});
  assert.equal(sparse.s.tier,'gpu_reserved');
  await assert.rejects(simulate(()=>stream(pool(cached,true))),/种子池/);
  await assert.rejects(simulate(()=>stream(pool(cached,true)),{query:{start:'',fresh:true}}),/种子池/);
  await assert.rejects(simulate(()=>stream(pool([cached[0],cached[0]])),{query:{start:''}}),/种子池/);
  assert.equal(advance(first,2),'000000000000');
  assert.equal(advance('00000000000H',1),'00000000000J');
  assert.equal(retryAfter('3'),3000);
  assert.equal(retryAfter('bad date'),0);
  assert.equal(retryAfter('Thu, 01 Jan 1970 00:00:00 GMT'),0);
  // Commit only complete rows, retry on partial EOF, 429 and network loss.
  const {s,results,delays,calls} = await simulate(({start}, n) => {
    switch (n) {
      case 1: return stream(record(start,0,0),record(start,2,1,[first]),'{"next":"CORRUPT');
      case 2: throw Object.assign(new Error('繁忙'),{status:429,retryAfterMs:4000});
      case 3: throw new TypeError('network');
      case 4: return stream(record(start,0,0),record(start,4,1,[advance(start,1)],'budget'));
      case 5: return stream(record(start,0,0),record(start,3,0,[],'cpu_slice'));
      case 6: return stream(record(start,0,0),record(start,2,1,[advance(start,1)],'limit'));
      default: throw new Error('Too many calls');
    }
  });
  assert.equal(s.reason,'limit');
  assert.equal(s.scanned,11);
  assert.equal(s.next,advance(first,11));
  assert.deepEqual(results,[first,advance(first,3),advance(first,10)]);
  assert.deepEqual(calls.map(c=>c.start),[0,2,2,2,6,9].map(i => advance(first,i)));
  assert.deepEqual(calls.map(c=>c.limit),[3,2,2,2,1,1]);
  assert.deepEqual(delays,[650,4000,2600,260,260]);
  const rare = await simulate(({start})=>stream(record(start,4,0,[],'wall_slice',24001)));
  assert.equal(rare.s.tier,'gpu_reserved');
  assert.equal(rare.s.reason,'estimate');
  assert.equal(rare.s.next,advance(first,4));
  // At exactly 10 minutes expected, allow another slice. An observed hit
  // beats the prior, even with an extremely large independence estimate.
  const edge = await simulate(({start},n)=>stream(n===1 ? record(start,4,0,[],'budget',24000)
    : record(start,2,1,[start],'limit',Number.MAX_SAFE_INTEGER)),{query:{limit:1}});
  assert.equal(edge.calls.length,2);
  assert.equal(edge.s.reason,'limit');
  const slow = await simulate(({start})=>stream(record(start,1,0,[],'wall_slice',1)),{cost:600001});
  assert.equal(slow.s.reason,'timeout');
  assert.equal(slow.s.tier,'gpu_reserved');
  const manual = await simulate(({start})=>stream(record(start,1,0,[],'cpu_slice',999999999)),{auto:false});
  assert.equal(manual.s.reason,'cpu_slice');
  assert.equal(manual.s.tier,'cpu');
  const resume = await simulate((q,n)=>n===1 ? stream(record(first,0,0)) :
    stream(record(q.start,3,2,[first,'000000000000'],'limit')),{query:{start:'',limit:2}});
  assert.equal(resume.calls[1].start,first);
  const busy = () => { throw Object.assign(new Error('busy'), {status:429}); };
  await assert.rejects(simulate(busy,{cancelWait:true}), {name:'AbortError'});
  let tries = 0;
  await assert.rejects(simulate(()=>{tries++;busy();}), /busy/);
  assert.equal(tries,5);
  for (const malformed of [
    {next:first}, {version:'0.113.1'}, {found:1}, {scanned:5,next:advance(first,5)},
    {found:1,results:[{version,seed:advance(first,2)}]},
    {found:2,results:[{version,seed:first},{version,seed:first}]}
  ]) {
    await assert.rejects(simulate(({start})=>stream({...record(start,2,0,[],'budget'),...malformed})),/已停止/);
  }
  console.log('Search continuation passed: timeout, estimates, cursor ordering, wrap, truncation, rate limit and cancellation');
}
run().catch(e=>{console.error(e);process.exitCode=1;});
