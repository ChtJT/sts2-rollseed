'use strict';
const assert=require('node:assert/strict');
const V=require('../web/spec.js');
const {leaf,group}=require('../web/app.js');
const {tasks}=require('../web/search.js');
const {spawnSync}=require('node:child_process');
const {resolve}=require('node:path');
const party={version:'0.115.0',players:['Ironclad'],ascension:0,picks:['']};
const trio={...party,players:['Ironclad','Silent','Silent'],picks:['','','']};
const all=(...items)=>group('all',items);
const pin=(field,value,parent)=>({field,value,...(parent?{parent}:{})});
const deep=(kind,on,act,rules,config={})=>leaf(kind,on,{act,deep:{on,rules,...config}});
const opening=(id,...rules)=>deep('opening',id,1,rules);
const bones=opening('neows_bones',pin('direct','LOST_COFFER'),pin('attachedCurse','SHAME'));
const nested=opening('neows_bones',pin('direct','LARGE_CAPSULE'),pin('capsule','KUSARIGAMA','large_capsule'));
const claim=leaf('opening','neows_bones',{mode:'bonus',weight:5,take:true});
const scene=V.capture({...all(bones,claim),alternatives:[['neows_bones']]},party);
const cape=V.capture(all(deep('ancient','Vakuu',3,[{field:'cape',value:'GUILTY',
  values:{all:['GUILTY','SHAME'],any:[],none:[]}}],{g:0,from:2,to:2})),party);
const events=V.capture(all(leaf('eventstatic','WoodCarvings',{order:{rel:'immediately',b:'UnrestSite'}}),
  leaf('eventstatic','UnrestSite',{order:{rel:'effectiveK',k:4}})),trio);
const transform=V.capture(all(leaf('outcome','FlameBarrier',{source:'MorphicGrove.GROUP',
  sources:['STRIKE_*','DEFEND_*'],colorless:5})),party);
const cases=[
  [scene,'R93J1P8CQA34'],
  [V.capture(all(nested),party),'PR0BE98'],
  [V.capture(all(opening('lost_coffer',pin('group','HAVOC','lost_coffer'))),party),'CX79FHSKHB1L'],
  [V.capture(all(opening('leafy_poultice',{...pin('transform','CASCADE','leafy_poultice'),src:'DEFEND_*'})),party),'V1131TEST1'],
  [cape,'C1EV0052'],[events,'CX79FHSKHB1L']
];
module.exports={party,trio,scene,cape,events,transform,cases};
if(require.main===module) (async()=>{
  const exe=resolve(process.argv[2]||'target/release/spirelens');
  const inspect=(spec,seed)=>{
    const r=spawnSync(exe,['inspect','-'],{input:JSON.stringify({spec,seed}),encoding:'utf8'});
    assert.equal(r.status,0,r.stderr);
    return JSON.parse(r.stdout);
  };
  for(const [spec,seed] of [...cases,[transform,'CX79FHSKHB1L']]){
    assert.deepEqual(await V.unshare(await V.share(spec)),spec);
    const parsed=V.restore(spec);
    assert.deepEqual(V.capture(parsed.tree,parsed.party),spec);
    const compiled=V.compile(spec);
    assert(compiled.advanced);
    assert(!compiled.bonusOnly);
    const row=inspect(spec,seed);
    assert(row.players[0].effects);
    if(spec===transform) continue;
    assert(row.matched,seed);
    assert(row.explain.witnesses.length>0);
    assert.equal(row.scenario,spec===scene?2:1);
    assert.equal(row.score,spec===scene?5:0);
    assert.equal(V.score(compiled.bonuses,row,()=>false).score,row.score);
    assert.notEqual(tasks.key({party:parsed.party,filter:compiled.filter},spec),tasks.key({party:parsed.party,filter:compiled.filter}));
  }
  for (const [spec,mutate] of [
    [scene,s=>s.party.version='0.113.1'],[scene,s=>s.scenarios[1].picks=['']],
    [scene,s=>s.root.children[0].children[0].surprise=1],
    [scene,s=>s.root.children[0].children[0].slots.direct.all.push('<svg>')],
    [scene,s=>s.root.children[0].children[0].children=[{card:'neowBones'}]],
    [events,s=>s.root.children[0].basis='unknown'],
    [events,s=>s.root.children[0].b=s.root.children[0].a],
    [cape,s=>s.root.children[0].children[0].g=1025],
    [cape,s=>s.root.children[0].position.from=3],
    [cape,s=>s.root.children[0].take='OTHER'],
    [transform,s=>s.root.children[0].sources.pop()],
    [transform,s=>s.root.children[0].colorless=-1]
  ]) {const x=structuredClone(spec);mutate(x);assert.throws(()=>V.compile(x));}
  console.log('Phase B passed: share/restore/CLI parity for pick scenarios, nested drops, transforms, ancient effects, ordering and invalid inputs');
})().catch(e=>{console.error(e);process.exitCode=1;});
