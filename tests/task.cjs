'use strict';
const assert = require('node:assert/strict');
const search = require('../web/search.js');
const T = search.tasks;
const clone=x=>JSON.parse(JSON.stringify(x));
const version='0.115.0', start='ZZZZZZZZZZZY';
const query={start,party:{version,players:['Silent'],ascension:0,picks:['']},compact:true,workers:0,
  limit:3,budget:100,filter:{kind:'all',min:1,children:[
    {kind:'opening',value:'golden_pearl',who:0,act:1,from:1,to:1,tier:'Common'}]}};
const result={version,seed:start,compact:true,players:[{hero:'Silent',pick:'',offer:['golden_pearl','a','b']}],
  acts:Array(3).fill({map:'Underdocks',bosses:['Boss'],ancient:'Neow'})};
const service={auto_ms:600000,slice_wall_ms:20000};
const session=search.create(query,service,true);
let clock=123456789;
const changed={scanned:2,next:'000000000000',found:1,elapsed:250000,slices:1};
Object.assign(session,changed);
const run={...changed,taskId:T.uuid(),rev:0,query,version,session,rounds:1,ms:250000,results:[result],
  cached:0,origin:start,status:'interrupted',stopReason:'unload',createdAt:clock};
const item=T.capture(run,'1.3.0','abc',clock);
class Shelf{
  constructor(){this.entries=new Map();this.limit=Number.MAX_SAFE_INTEGER;}
  setItem(k,x){ if(x.length>this.limit) throw new Error('Quota');this.entries.set(k,x); }
  getItem(k){return this.entries.get(k)??null;}
  removeItem(k){this.entries.delete(k);}
}
async function test(){
  assert(T.valid(item));
  const v2=clone(item);
  v2.spec=require('../web/spec.js').capture(query.filter,query.party);
  v2.queryKey=T.key(v2.query,v2.spec);
  assert(T.valid(v2));
  for (const change of [
    spec=>spec.root.children[0].slots.value.all=['arcane_scroll'],
    spec=>spec.root.children[0].slots.value.none=['arcane_scroll'],
    spec=>spec.root.children[0].mode='bonus',
    spec=>spec.scenarios[0].picks[0]='silken_tress',
    spec=>spec.party.ascension=1
  ]) {
    const t=clone(v2);
    change(t.spec);
    t.queryKey=T.key(t.query,t.spec);
    assert(!T.valid(t),'stale cursor with changed spec');
  }
  assert.deepEqual(T.hydrate(item,service).base,{ms:0,found:0,cached:0,scanned:0});
  assert.equal(T.hydrate(item,service).next,'000000000000');
  assert.equal(T.key(query),T.key({...query,party:{picks:[''],players:['Silent'],ascension:0,version}}));
  for(const change of [{limit:2},{budget:99},{fresh:true},{filter:{kind:'not'}}])
    assert.notEqual(T.key(query),T.key({...query,...change}));
  for(const f of [
    t=>t.cursor.next='ZZZZZZZZZZZZ',t=>t.cursor.found=2,t=>t.cursor.scanned=-1,
    t=>t.results[0].seed='1234567890OI',t=>t.results.push(t.results[0]),t=>t.results[0].version='1',
    t=>t.round.found=7,t=>t.round.start='000000000000',t=>t.round.elapsed=1e6,t=>t.round.slices=-1,
    t=>t.query.filter.children[0].act=20,t=>t.query.party.ascension=-1,t=>t.queryKey='XXX',
    t=>t.results[0].players[0].offer=null,t=>t.results[0].acts[0].bosses=1,t=>t.version='x',
    t=>t.schema=2,t=>t.taskId='s',t=>t.updatedAt=-1,t=>t.results[0].players[0].hero='Fool'
  ]){const t=clone(item);f(t);assert(!T.valid(t),String(f));}
  const local=new Shelf(), tab=new Shelf(), opts={session:tab,local,clock:()=>clock};
  const store=T.store(opts);
  assert.deepEqual(store.save(item),{session:0,recent:0});
  assert.deepEqual(store.current(),item);
  assert(store.available(item,'reload',true));
  assert(!store.available(item,'back_forward',true));
  assert(!store.available(item,'reload',false));
  assert(!store.available({...item,status:'stopped'},'reload',true));
  assert(store.markAuto());
  assert(!store.available(item,'reload',true));
  clock+=21000;
  assert(store.available(item,'reload',true));
  clock+=40000;
  assert(!store.available(item,'reload',true));
  for(const left of [20,-100,3e9]){
    const s=search.create(query,service,true,{autoMsLeft:left});
    assert.equal(s.autoMs,Math.max(0,Math.min(600000,left)));
  }
  const restored=T.hydrate(item,service).session;
  let time=1, requested;
  await search.execute(query,restored,{signal:new AbortController().signal,now:()=>time,update(){},
    request:async q=>{
      requested=q; time+=350001;
      const row={start:q.start,version,found:0,scanned:100,next:search.advance(q.start,100),results:[],done:true};
      return new Response(JSON.stringify(row)+'\n');
    }});
  assert.equal(requested.start,item.cursor.next); assert.equal(requested.limit,2);
  assert.equal(restored.elapsed,600001);assert.equal(restored.reason,'timeout');assert.equal(restored.scanned,102);
  const single=T.hydrate(item,null).session;
  await search.execute(query,single,{signal:new AbortController().signal,now:()=>1,update(){},
    request:async q=>{
      assert.equal(q.budget,98);
      return new Response(JSON.stringify({start:q.start,version,found:0,scanned:98,next:search.advance(q.start,98),results:[],done:true})+'\n');
    }});
  assert.equal(single.scanned,100);
  tab.limit=JSON.stringify(item).length-1;
  assert.equal(store.save(item).session,1);
  assert.deepEqual(JSON.parse(tab.getItem(T.currentKey)).results,[{seed:start}]);
  tab.limit=tab.getItem(T.currentKey).length-1;
  assert.equal(store.save(item).session,2);
  assert.equal(JSON.parse(tab.getItem(T.currentKey)).results.length,0);
  tab.limit=0; assert.equal(store.save(item).session,-1); assert(!store.current());
  tab.limit=Infinity; tab.setItem(T.currentKey,'{}..');
  assert(!store.current()); assert(store.damaged()); assert(!tab.getItem(T.currentKey));
  for(let i=0;i<5;++i) store.save({...item,taskId:T.uuid()});
  assert.equal(store.list().length,3);
  store.remove(store.current().taskId);
  assert(!store.current());assert.equal(store.list().length,2);
  const other=T.store({...opts,session:new Shelf()});
  try{
    const results=await Promise.all([store,other].map(s=>s.acquire(item.taskId,()=>{})));
    assert.equal(results.filter(Boolean).length,1);
    const loser=results[0]?other:store;
    assert(loser.busy(item.taskId));
    clock+=12001;
    assert(!loser.busy(item.taskId));
    assert(await loser.acquire(item.taskId,()=>{}));
  } finally {store.release();other.release();}
  console.log('Task storage passed: resume, timing, carry, query, malformed data, quota, expiry, cross-tab ownership');
}
test().catch(e=>{console.error(e);process.exitCode=1;});
