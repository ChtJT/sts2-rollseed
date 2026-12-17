'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs');
const {spawnSync}=require('node:child_process');
const {resolve,join}=require('node:path');
const P=require('../web/path.js'), V=require('../web/spec.js');
const example=require('../examples/phase-c.json');
const full=V.restore(example.spec);
const spec=V.capture(full.tree,full.party);
function inspect(seed,party,route){
  const cli=resolve(process.argv[2]||'target/release/spirelens');
  const r=spawnSync(cli,['inspect','-'],{input:JSON.stringify({seed,party,route}),encoding:'utf8'});
  if(r.status!==0)throw Error(r.stderr);
  return JSON.parse(r.stdout).route;
}
function bits(n){
  const b=Buffer.alloc(4);
  b.writeFloatBE(n);
  return b.toString('hex');
}
function compare(actual,expected){
  const word=x=>({...x,u:x.u==null?null:bits(x.u),odds:x.odds.map(bits)});
  assert.deepEqual(actual.map(word),expected.map(word));
}
function carry(q,expected) {
  const team={version:'0.115.0',players:Array(q.players).fill('Ironclad'),ascension:q.asc};
  const req={path:q.path,golden:q.golden,juzu_from:q.juzu<0?null:1};
  const data=inspect(q.seed,team,req),g=P.graph(data);
  const state=g.replay(req);
  compare(state.steps,data.steps);compare(state.next,data.next);
  if(expected) {
    assert.equal(expected.length,state.steps.length);
    const path=[];
    for(const [i,s] of expected.entries()){
      if(!s.row)path.push('');
      path[s.act-1]+=s.col;
      const prefix=g.replay({...req,path});
      const x=prefix.steps.at(-1);
      assert.deepEqual({...x,u:x.u==null?null:bits(x.u),odds:x.odds.map(bits)},s);
      if(i+1<expected.length){
        const t=expected[i+1];
        const next=prefix.next.find(v=>v.act===t.act&&v.col===t.col);
        assert.deepEqual(next,state.steps[i+1]);
      }
    }
  }
  return {data,state,g,req};
}
module.exports={spec,example};
if(require.main===module)(async()=>{
  assert.deepEqual(await V.unshare(await V.share(spec)),spec);
  assert(V.compile(spec).advanced);
  assert.match(P.describe(full.tree.children[0].route),/精英≥2.*商店≥1.*问号转事件/);
  for(const p of [{counts:{shop:{min:12}}},{act:2},{unknown:{resolve:'Boss'}},{prefix:['35','3']},
    {juzu_from:0},{prefix:['3X']},{order:['Unknown','Gibberish']},{unknown:{resolve:'Shop',min:4},counts:{shop:{max:3}}}]){
    const q=structuredClone(spec);Object.assign(q.root.children[0],p);
    assert.throws(()=>V.restore(q));
  }
  const doubled=structuredClone(spec);doubled.root.children.push(doubled.root.children[0]);
  assert.throws(()=>V.restore(doubled));
  const out=carry({players:1,asc:0,seed:'MAP14',path:['3333'],golden:false,juzu:-1});
  assert.equal(out.state.steps.at(-1).room,'Shop');
  assert.equal(out.g.replay({...out.req,path:['3323']}).steps.at(-1).room,'Event');
  assert.throws(()=>out.g.replay({...out.req,path:['312340','3']}));
  const folder=process.env.PHASE_C_FIXTURES;
  if(folder){
    let n=0,m=0,k=0;
    const read=path=>fs.readFileSync(join(folder,path),'utf8').trim().split('\n').map(JSON.parse);
    for(const {input,expected} of read('vectors/routes.jsonl')){
      carry(input,expected.steps);
      n+=expected.steps.length;
      m+=expected.steps.filter(x=>x.point==='Unknown').length;
    }
    const unhex=h=>Buffer.from(h,'hex').readFloatBE();
    for(const {input,expected} of read('checks/unknown_edges.jsonl')){
      const u=Math.fround(Number(BigInt('0x'+input.word)>>11n)/2**53);
      const x=P.roll(u,input.odds.map(unhex),input.ban,false,false);
      assert.deepEqual([x.room,x.odds.map(bits)],[expected.room,expected.odds]);k++;
    }
    assert.deepEqual([n,m,k],[6816,2125,96]);
    console.log('Browser replay verified against '+n+' prefixes, '+m+' room rolls, '+k+' boundary cases');
  }
  console.log('Route schema, sharing, path traversal, connected branch previews and invalid inputs passed');
})().catch(e=>{console.error(e);process.exitCode=1});
