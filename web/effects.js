'use strict';
// The protocol is usable without a DOM (restored tasks, old shares and Node
// tests). Identifiers are canonicalized for display only. Never send a label.
const SpireEffects=(()=>{
  const descriptors={
    'MorphicGrove.GROUP':['变形灵林谷 · 两张变牌','cards','E',2],
    'AromaOfChaos.LET_GO':['混沌芳香 · 放手变牌','cards','E',1],
    'WhisperingHollow.HUG':['低语空谷 · 拥抱变牌','cards','E',1],
    'TrashHeap.DIVE_IN':['垃圾堆 · 跳进去捡遗物','relics','E',1],
    'TrashHeap.GRAB':['垃圾堆 · 拿取卡牌','cards','E',1],
    'WoodCarvings.BIRD':['木雕 · 鸟形雕刻','cards','fixed',1],
    'WoodCarvings.TORUS':['木雕 · 圆环雕刻','cards','fixed',1],
    'WoodCarvings.SNAKE':['木雕 · 蛇形雕刻','enchant','fixed',1],
    'UnrestSite.REST':['无休之处 · 休息','cards','fixed',1],
    'ByrdonisNest.TAKE':['多尼斯异鸟巢 · 拿取鸟蛋','cards','fixed',1],
    'DrowningBeacon.BOTTLE':['淹水灯塔 · 装瓶','potions','fixed',1],
    'DrowningBeacon.CLIMB':['淹水灯塔 · 攀登','relics','fixed',1],
    'LuminousChoir.REACH_INTO_THE_FLESH':['冷光合唱团 · 伸手取牌','cards','fixed',1],
    'RoomFullOfCheese.SEARCH':['满屋芝士 · 寻找遗物','relics','fixed',1],
    'SunkenStatue.GRAB_SWORD':['沉没雕像 · 拿取宝剑','relics','fixed',1],
    'TeaMaster.BONE_TEA':['茶艺大师 · 骨茶','relics','fixed',1],
    'TeaMaster.EMBER_TEA':['茶艺大师 · 余烬茶','relics','fixed',1],
    'TeaMaster.TEA_OF_DISCOURTESY':['茶艺大师 · 失礼茶','relics','fixed',1],
    'TheLegendsWereTrue.NAB_THE_MAP':['传说是真的 · 取走地图','cards','fixed',1],
    'WaterfallOfObviousSecrets.BE_NICE':['明显有秘密的瀑布 · 友善回应','cards','fixed',1],
    'Wellspring.BATHE':['泉水 · 沐浴','cards','fixed',1],
    'WuppyInTrouble.BE_CAUTIOUS':['落难瓦皮 · 谨慎行事','relics','fixed',1],
    'WuppyInTrouble.HELP_IMMEDIATELY':['落难瓦皮 · 立刻帮助','relics','fixed',1],
    'WhisperingHollow.GOLD':['低语空谷 · GOLD 药水','potions','stateful',2],
    'BrainLeech.SHARE_KNOWLEDGE':['脑蛭 · SHARE_KNOWLEDGE 选牌','cards','stateful',5],
    'BrainLeech.RIP':['脑蛭 · RIP 选牌','cards','stateful',3],
    'UnrestSite.KILL':['无休之处 · KILL 遗物','relics','stateful',1],
    'LuminousChoir.OFFER_TRIBUTE':['冷光合唱团 · 进献','relics','stateful',1],
    'RoomFullOfCheese.GORGE':['满屋芝士 · 大吃一顿','cards','stateful',8],
    'TheFutureOfPotions.POTION':['药水的未来？ · 选择药水','cards','stateful',3],
    'TheLegendsWereTrue.SLOWLY_FIND_AN_EXIT':['传说是真的 · 慢慢离开','potions','stateful',1],
    'ThisOrThat.ORNATE':['这个还是那个？ · 华丽选项','relics','stateful',1],
    'WaterfallOfObviousSecrets.NEGOTIATE':['明显有秘密的瀑布 · 协商','cards','stateful',1],
    'WaterfallOfObviousSecrets.BEAT_UP':['明显有秘密的瀑布 · 战斗','relics','stateful',1],
    'Wellspring.BOTTLE':['泉水 · 装瓶','potions','stateful',1],
    'WuppyInTrouble.IGNORE':['落难瓦皮 · 忽略','potions','stateful',1]
  };
  const actions=Object.fromEntries(Object.entries(descriptors).map(([id,[label,slot,stream,count]])=>
    [id,{label,slot,stream,count,pool:({cards:'card',potions:'potion',relics:'capsule'})[slot]}]));
  const key=x=>String(x||'').split('.')[0].replaceAll('_','').toUpperCase();
  const stateful=n=>n.kind==='outcome' && actions[n.source||n.event+'.'+n.branch]?.stream==='stateful';
  const gates=(kind,deep,order,source,value)=>{
    if (kind==='outcome') return actions[source]?.stream==='stateful'?'stateful':'gated';
    if (kind==='eventstatic'||order) return 'gated';
    if (kind==='ancient' && deep && (!['DARV','VAKUU'].includes(key(value)) ||
      deep.rules?.some(x=>x.field==='cape'))) return 'gated';
    return 'exact';
  };
  const evidence=n=>gates(n.kind,n.deep,n.order,n.source||n.event+'.'+n.branch,n.value);
  const pins={
    direct:['直接抽到的两件遗物','direct','neowBones','direct'],
    attachedCurse:['最后附带的诅咒','attachedCurse','neowBones','attachedCurse'],
    finalCurses:['结算后实际留下的诅咒','finalCurses','neowBones','finalCurses'],
    capsule:['扭蛋内的遗物','relics','capsule','relics'],
    group:['同组选牌','cards','cardGroup','contains'],
    transform:['变牌结果','cards','transform','dst'],
    potions:['获得药水','potions','potionGain','potions'],
    added:['直接入牌组','cards','cardGain','cards'],
    offer:['三选一中的遗物','offer','ancient','offer'],
    detail:['附属角色或卡牌','detail','ancient','detail'],
    cape:['披风带来的两张诅咒','attachedCurse','ancientEffect','curses']
  };
  const origins={
    small_capsule:['capsule'],large_capsule:['capsule'],
    lost_coffer:['group','potions'],hefty_tablet:['group'],lead_paperweight:['group'],
    kaleidoscope:['group'],massive_scroll:['group'],new_leaf:['transform'],leafy_poultice:['transform'],
    phial_holster:['potions'],neows_sacrifice:['potions'],scroll_boxes:['added'],arcane_scroll:['added']
  };
  function options(n) {
    if (n.kind==='ancient' && n.act>=2) return ['offer',...(['DARV','OROBAS'].includes(key(n.value))?['detail']:[]),
      ...(key(n.value)==='VAKUU'?['cape']:[])].map(field=>({field}));
    if (n.kind!=='opening') return [];
    const bone=n.value==='neows_bones';
    const ids=bone?Object.keys(origins):Object.hasOwn(origins,n.value)?[n.value]:[];
    return [...(bone?['direct','attachedCurse','finalCurses'].map(field=>({field})):[]),
      ...ids.flatMap(parent=>origins[parent].map(field=>({field,parent})))];
  }
  function max(rule) {
    const {field,parent}=rule;
    if (field==='group') return parent==='lead_paperweight'?2:3;
    if (field==='capsule') return parent==='large_capsule'?2:1;
    if (field==='potions') return parent==='phial_holster'?2:1;
    if (field==='added') return parent==='scroll_boxes'?3:1;
    return ({direct:2,attachedCurse:1,finalCurses:3,offer:3,detail:1,cape:2,transform:1})[field];
  }
  const need=(v,message='下钻条件不完整或包含未知参数。')=>{if(!v) throw Error(message);};
  const integer=(x,a,b)=>Number.isSafeInteger(x) && x>=a && x<=b;
  const identifier=x=>typeof x==='string' && /^[A-Za-z0-9_.]{1,96}$/.test(x);
  const set=x=>x.values?{all:[...x.values.all],any:[...x.values.any],none:[...x.values.none]}:
    {all:x.value?[x.value]:[],any:[],none:[]};
  const one=v=>v?.all?.length===1 && v.any?.length===0 && v.none?.length===0;
  const buckets=['all','any','none'];
  function encode(n,a) {
    const v=a.slots.value;
    if (n.order) {
      need(['event','eventstatic'].includes(n.kind) && one(v) && !n.deep && !n.drill,
        '先为相对顺序指定唯一的起点事件。');
      const o=n.order;
      need(['before','immediately','effectiveK'].includes(o.rel));
      const at=o.rel==='effectiveK';
      need(at?n.kind==='eventstatic'&&integer(o.k,1,100):identifier(o.b)&&o.b!==n.value,
        '请选择另一件事件或有效顺位。');
      return {mode:a.mode,weight:a.weight,card:'eventOrder',kind:'eventorder',act:n.act,a:n.value,
        rel:o.rel,basis:n.kind==='event'?'raw':'effective',...(at?{k:o.k}:{b:o.b}),evidence:'gated'};
    }
    if (!n.deep) return a;
    const d=n.deep;
    need(one(v) && !n.drill && d.on===n.value && n.scope!=='cover',
      '下钻前请仅保留一个必选来源，并将子项绑定到同一位玩家。');
    need(Array.isArray(d.rules) && d.rules.length>=1 && d.rules.length<=100);
    const choices=options(n);
    const opening=n.kind==='opening', bone=n.value==='neows_bones', used=new Set();
    const wrapper={card:'neowBones',slots:{}}, children=[];
    if (!opening) {
      const from=d.from??1,to=d.to??3;
      need(integer(from,1,3) && integer(to,from,3),'先古选项栏位应为 1 到 3。');
      a.position={from,to};
      if (d.excluded?.length) {
        need(Array.isArray(d.excluded) && d.excluded.length<=2 && d.excluded.every(identifier));
        a.excluded=[...d.excluded];
      }
    }
    for (const r of d.rules) {
      const {field:f,parent}=r;
      need(choices.some(o=>o.field===f && o.parent===parent),'下钻目标与来源不匹配。');
      const [, ,card,slot]=pins[f], value=set(r);
      const tag=[parent,f,f==='group'?r.group??'any':f==='transform'&&parent==='leafy_poultice'?r.src??'*':''].join('/');
      need(!used.has(tag),'同一来源的目标请放在同一行。');
      used.add(tag);
      need(value.all.length<=max(r),'「'+pins[f][0]+'」无法同时提供这么多项。');
      if (!opening) {
        if (f==='cape') {
          need(a.position.from<=2 && a.position.to>=2,'披风需要包含第二栏。');
          a.take='DISTINGUISHED_CAPE';
          if (d.g!=null) need(integer(d.g,0,1024),'非战斗生成流 G 的偏移应为 0 到 1024。');
          children.push({card,slots:{[slot]:value},...(d.g!=null?{g:d.g}:{})});
        } else {
          need(f!=='offer' || value.all.length<=a.position.to-a.position.from+1,'所选栏位放不下这些遗物。');
          a.slots[slot]=value;
        }
      } else if (card==='neowBones') wrapper.slots[slot]=value;
      else if (f==='transform') {
        const src=r.src??'*';
        need(['*','STRIKE_*','DEFEND_*'].includes(src)||identifier(src));
        children.push({card,parent,pairs:[{src,dst:value}]});
      } else {
        if(f==='group') need(['any',1,2].includes(r.group??'any') && (r.group!==2||parent==='kaleidoscope'));
        children.push({card,parent,slots:{[slot]:value},...(f==='group'?{group:r.group??'any'}:{})});
      }
    }
    if (bone) {
      if (children.length) wrapper.children=children;
      a.children=[wrapper];
    } else if (children.length) a.children=children;
    return a;
  }
  // Share codes produced here are lossless. Compare a canonical round trip
  // for advanced cards to reject unknown fields, including nested ones.
  function same(a,b) {
    if(a===b) return true;
    if(!a||!b||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b)) return false;
    const keys=Object.keys(a);
    return keys.length===Object.keys(b).length && keys.every(k=>Object.hasOwn(b,k) && same(a[k],b[k]));
  }
  function unpack(raw,version,add) {
    const spec=raw.card==='eventOrder'||raw.card==='ancient' &&
      (raw.slots?.offer||raw.slots?.detail||raw.take||raw.children||raw.excluded) ||
      raw.card==='neow' && raw.children && !(raw.children?.length===1 && raw.children[0]?.kind==='capsule');
    if (!spec) return {x:raw};
    need(version==='0.115.0','这些下钻规则仅在 0.115.0 上验证。');
    if (raw.card==='eventOrder') {
      const kind=raw.basis==='raw'?'event':'eventstatic';
      need(identifier(raw.a));
      const order={rel:raw.rel,...(raw.rel==='effectiveK'?{k:raw.k}:{b:raw.b})};
      const x={card:'event',kind,mode:raw.mode,weight:raw.weight,act:raw.act,who:{mode:'any'},
        position:{from:1,to:1,basis:raw.basis},slots:{value:set({value:raw.a})},evidence:kind==='event'?'exact':'gated'};
      add(0,raw.b?1:0);
      return {x,order};
    }
    const x={...raw,slots:{value:raw.slots?.value},position:{from:1,to:1},evidence:'exact'};
    need(one(x.slots.value));
    const d={on:x.slots.value.all[0],rules:[]};
    delete x.children;delete x.excluded;
    if(raw.card==='ancient') delete x.take;
    function read(field,parent,s,extra={}) {
      need(s && buckets.every(k=>Array.isArray(s[k]) && s[k].length<=100 && s[k].every(identifier)));
      const ids=buckets.flatMap(k=>s[k]);
      need(ids.length && new Set(ids).size===ids.length,'每个下钻项至少选择一个目标，且不能重复。');
      add(1,ids.length);
      d.rules.push({field,...(parent?{parent}:{}),value:ids[0],...(!one(s)?{values:s}:{}),...extra});
    }
    const children=raw.children||[];
    need(Array.isArray(children) && children.length<=100);
    if (raw.card==='ancient') {
      d.from=raw.position?.from;d.to=raw.position?.to;
      if(raw.excluded) d.excluded=raw.excluded;
      for (const f of ['offer','detail']) if(raw.slots?.[f]) read(f,null,raw.slots[f]);
      for (const child of children) {
        read('cape',null,child.slots?.curses);
        if (child.g!=null) d.g=child.g;
      }
    } else {
      let rest=children;
      if (d.on==='neows_bones') {
        const wrapper=children[0];
        need(wrapper?.card==='neowBones');
        for(const f of ['direct','attachedCurse','finalCurses']) if(wrapper.slots?.[f]) read(f,null,wrapper.slots[f]);
        rest=wrapper.children||[];
        need(Array.isArray(rest) && rest.length<=100);
        add(1,0);
      }
      for(const c of rest) {
        const f=Object.keys(pins).find(f=>pins[f][2]===c.card && f!=='cape' && f!=='offer' && f!=='detail');
        need(f && identifier(c.parent));
        if(f==='transform') read(f,c.parent,c.pairs?.[0]?.dst,{src:c.pairs?.[0]?.src});
        else read(f,c.parent,c.slots?.[pins[f][3]],f==='group'?{group:c.group}:{});
      }
    }
    return {x,deep:d};
  }
  return {actions,key,evidence,stateful,pins,options,max,encode,unpack,same};
})();
if (typeof module!=='undefined' && module.exports) module.exports=SpireEffects;
