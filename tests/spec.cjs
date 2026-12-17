'use strict';
const assert=require('node:assert/strict');
const {deflateSync}=require('node:zlib');
const V=require('../web/spec.js');
const {leaf,group,serialize,evaluate}=require('../web/app.js');
const tasks=require('../web/search.js').tasks;
const fs=require('node:fs');
const path=require('node:path');
const party={version:'0.115.0',players:['Ironclad','Silent','Defect'],ascension:0,picks:['','','']};
const rules={data:{event_rules:require('../data/events115.json')}};
const all=(...kids)=>group('all',kids);
const any=(...kids)=>group('any',kids);
const not=n=>group('not',[n]);
const open=(id,who=0)=>leaf('opening',id,{who});
const sets=(a=[],b=[],c=[])=>({all:a,any:b,none:c});
const spec=tree=>V.capture(tree,party);
const example=JSON.parse(fs.readFileSync(path.join(__dirname,'../docs/spec-v2.md'),'utf8').split('```json')[1].split('```')[0]);
assert.deepEqual(V.compile(example,'0.115.0').filter,serialize(all(group('players',[
  open('silken_tress'),any(open('lost_coffer'),open('phial_holster')),not(open('large_capsule'))
]))));
const compile=tree=>V.compile(spec(tree),party.version);
const tree=all(open('silken_tress',-1),any(open('large_capsule',2),leaf('eventstatic','UnrestSite',{from:4,to:4})),
  group('players',[leaf('shopcard','TrueGrit',{to:7,max_price:25,on_sale:true}),not(leaf('potion','yes'))],2),
  not(leaf('relic','X',{tier:'Rare',from:2,to:5})));
assert.deepEqual(compile(tree).filter,serialize(tree));
assert.deepEqual(V.capture(compile(tree).tree,party),spec(tree));
const rule=open('A');
V.selection(rule,'any','B');V.selection(rule,'any','C');V.selection(rule,'none','D');
assert.deepEqual(rule.values,sets(['A'],['B','C'],['D']));
const compiled=compile(all(rule));
const expected=all(group('players',[open('A'),any(open('B'),open('C')),not(open('D'))]));
assert.deepEqual(compiled.filter,serialize(expected));
const row=offers=>({compact:true,players:offers.map(offer=>({offer})),acts:[{map:'Overgrowth'}]});
const separate=row([['A'],['B','C'],['A','D']]);
const together=row([['D'],['A','C'],['A','B']]);
assert(!evaluate(compiled.filter,separate).ok);
assert(evaluate(compiled.filter,together).ok);
assert(evaluate(compile(all({...rule,scope:'atLeast',min:2})).filter,together).ok);
assert(!evaluate(compile(all({...rule,who:-1})).filter,together).ok);
assert(evaluate(compile(all({...rule,scope:'cover',values:sets(['A','B'])})).filter,separate).ok);
const capsule={...open('large_capsule'),drill:leaf('capsule','Horn',{values:sets(['Horn','Piece'])})};
const capQuery=compile(all(capsule));
assert.deepEqual(capQuery.filter.children[0].kind,'players');
const eggs=row([['large_capsule'],['small_capsule'],[]]);
eggs.players[1].capsule=['Horn','Piece'];
assert(!evaluate(capQuery.filter,eggs).ok);
eggs.players[0].capsule=eggs.players[1].capsule;
assert(evaluate(capQuery.filter,eggs).ok);
const conflict=nodes=>V.conflict(compile(nodes).filter,party,rules);
assert(conflict(all({...capsule,value:'small_capsule'})));
assert(conflict(all(leaf('ancient','Tanx',{act:3}),leaf('eventstatic','ShrineOfTheWarlord',{act:3}))));
assert(conflict(all(leaf('ancient','Darv',{act:2}),leaf('ancient','Darv',{act:3}))));
assert(!conflict(any(leaf('ancient','Tanx',{act:3}),leaf('eventstatic','ShrineOfTheWarlord',{act:3}))));
assert(conflict(all(...['a','b','c','d'].map(id=>leaf('chest',id)))));
assert(!conflict(all(...['a','b','c','d'].map(id=>({...leaf('chest',id),mode:'bonus'})))));
assert(conflict(all(open('lava_rock',1),open('small_capsule',1))));
assert(conflict(all(open('hefty_tablet',-1),open('arcane_scroll',2))));
assert(conflict(all(open('hefty_tablet',1),open('large_capsule',1))));
assert(!conflict(all(open('hefty_tablet'),open('arcane_scroll'))));
assert(!conflict(any(open('hefty_tablet',2),open('arcane_scroll',2))));
assert(conflict(all(leaf('potion','no',{who:1}),leaf('potion','yes',{who:1}))));
assert(!conflict(all(leaf('potion','yes',{who:1}),leaf('potion','Fire',{who:1}))));
assert(conflict(all(leaf('shoprelic','Shovel',{from:3,to:3,who:1}),leaf('shop','A',{who:1}))));
assert(!conflict(all(leaf('shoprelic','Shovel',{from:3,to:3,who:1}),leaf('shop','A',{who:2}))));
assert(conflict(all(...['a','b','c'].map(id=>leaf('eventstatic',id,{to:2})))));
assert(!conflict(all(leaf('elite','A'),leaf('elite','A',{from:2,to:2}))));
assert(conflict(all(leaf('event','A'),leaf('event','A',{from:2,to:2}))));
assert(!conflict(all(leaf('event','A',{from:2,to:2}),leaf('eventstatic','A'))));
const maps={data:{maps:{Overgrowth:{boss:['A']},Underdocks:{boss:['B']}}}};
const incompatible=all(leaf('map','Overgrowth'),leaf('boss','B'));
assert(V.conflict(compile(incompatible).filter,party,maps));
assert(!V.conflict(compile(any(...incompatible.children)).filter,party,maps));
const b={...open('A',2),mode:'bonus',weight:3};
const stateful={...leaf('outcome','PotionA'),mode:'bonus',source:'WhisperingHollow.GOLD',weight:4};
const unknown={...not(leaf('shoprelic','A',{to:3})),mode:'bonus',weight:5};
const rated=compile(all(open('A'),b,stateful,unknown));
assert.deepEqual(rated.filter,serialize(all(open('A'))));
assert(compile(all(b)).bonusOnly);
const test=(n,r,i)=>r.players[i].offer.includes(n.value);
assert.equal(V.score(rated.bonuses,together,test).score,3);
assert.equal(V.score(rated.bonuses,together,test).unknown.length,2);
assert.equal(V.score(rated.bonuses,separate,test).score,0);
assert.equal(V.tri(not(leaf('event','X')),together,test),null);
assert.equal(V.tri(any(open('A'),leaf('event','X')),together,test),true);
assert.equal(V.tri(all(open('other'),leaf('event','X')),together,test),false);
assert.equal(V.tri(group('players',[open('A'),leaf('card','X')],3),together,test),false);
assert.equal(V.tri(group('players',[open('A'),leaf('card','X')],2),together,test),null);
assert.throws(()=>compile(all({...stateful,mode:'must'})),/加分/);
assert.throws(()=>compile(any(open('A'),b)),/加分/);
assert.throws(()=>compile(all({...rule,values:sets(['A'],['A'])})));
assert.throws(()=>compile(all({...open('A'),values:sets(Array.from({length:101},(_,i)=>'R'+i))})));
for(const mutate of [
  x=>x.schema=1, x=>x.scenarios.push({picks:[]}), x=>x.root.children[0].who.distinct=true,
  x=>x.root.children[0].evidence='reserved',x=>x.root.children[0].slots.value.multiset=true,
  x=>x.root.children[0].who={mode:'seat',list:[4]},x=>x.root.children[0].floor={from:2},
  x=>x.root.children[0].card='__proto__',x=>x.root.children[0].kind='toString',
  x=>x.root.children[0].act=2,x=>x.root.children[0].position.to=2,
  x=>x.scenarios.push({picks:[...x.scenarios[0].picks]}),
  x=>x.root.children[0].slots.value.none=['<script>'],x=>x.root.children[0].weight=9,
  x=>x.party.players=Array(8).fill('Silent'),x=>x.scenarios[0].picks.push('abc')
]) {
  const value=spec(tree);mutate(value);assert.throws(()=>V.compile(value));
}
(async()=>{
  const original=spec(all(open('A'),capsule,b,stateful));
  const code=await V.share(original);
  assert.match(code,/^SL2\.[\w-]+$/);
  assert.deepEqual(await V.unshare(code,party.version),original);
  await assert.rejects(V.unshare(code,'0.111.1'),/版本/);
  const text='SL2.'+Buffer.from(JSON.stringify(original)).toString('base64url');
  assert.deepEqual(await V.unshare(text,party.version),original);
  await assert.rejects(V.unshare('SL2.'+deflateSync(Buffer.alloc(70000)).toString('base64url')),/64 KiB/);
  for (const value of ['SL1.a','SL2.','SL2.!!!!','SL2.'+'a'.repeat(96000)]) await assert.rejects(V.unshare(value));
  assert.notEqual(tasks.key({party,filter:compiled.filter},original),tasks.key({party,filter:compiled.filter}));
  console.log('Spec v2 passed: legacy equivalence, tri-state slots, bound seats, capsules, conflicts, scoring and bounded sharing');
})().catch(e=>{console.error(e);process.exitCode=1;});
