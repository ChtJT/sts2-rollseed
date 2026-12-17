'use strict';
// Route predicates use 1-based floors and 0-based columns. Keep the
// compact share format separate from graph rendering and cursor storage.
const SpirePath=(()=>{
  const kinds={Monster:'普通战',Elite:'精英',Shop:'商店',Unknown:'问号',Event:'事件',Treasure:'宝箱',
    RestSite:'休息处',Ancient:'先古',Boss:'首领'};
  const keys={monster:'Monster',elite:'Elite',shop:'Shop',unknown:'Unknown',event:'Event',treasure:'Treasure',
    rest:'RestSite',ancient:'Ancient',boss:'Boss'};
  const outcomes=['Event','Monster','Shop','Treasure'];
  const check=(ok,msg='路线条件格式无效。')=>{if(!ok) throw Error(msg)};
  const object=o=>o!=null&&typeof o==='object'&&!Array.isArray(o);
  const shape=(o,fields)=>check(object(o)&&Object.keys(o).every(k=>fields.includes(k)));
  const num=(x,min,max)=>Number.isSafeInteger(x)&&min<=x&&x<=max;
  const defaults=act=>({...(act?{act}:{}),floor:{basis:act?'act':'total',from:1,to:10},counts:{elite:{min:1}}});
  const dims=(party,golden)=>{
    const d=party.players.length>1?1:0;
    return [17-d,(golden?18:16)-d,15-d+(party.ascension===10?1:0)];
  };
  const bounds=(cfg,p)=>{
    const f=cfg.floor||{},lens=dims(p,cfg.golden),n=lens.reduce((x,y)=>x+y,0);
    const act=(f.basis??(cfg.act?'act':'total'))==='act'?(cfg.act??1):0;
    const base=act?lens.slice(0,act-1).reduce((x,y)=>x+y,0):0;
    const len=act?lens[act-1]:n;
    return {act,base,len,n,lens,from:f.from??1,to:f.to??len};
  };
  function validate(c,p) {
    shape(c,['act','floor','counts','order','unknown','golden','juzu_from','prefix','first_shop_after']);
    check(p.version==='0.115.0','路线图仅在 v0.115.0 有实测数据。');
    if('golden' in c) check(typeof c.golden==='boolean');
    if('act' in c) check(num(c.act,1,3));
    if('floor' in c){
      shape(c.floor,['basis','from','to']);
      if('basis' in c.floor) check(['act','total'].includes(c.floor.basis)&&!(c.act&&c.floor.basis==='total'));
    }
    const {from,to,base,len,n,lens}=bounds(c,p);
    if('juzu_from' in c) check(num(c.juzu_from,1,n),'请填写佛珠手链生效时的总层数 1–'+n+'。');
    check(num(from,1,len)&&num(to,from,len),'楼层范围需在 1–'+len+' 之间。');
    const size=to-from+1;
    if('order' in c) check(Array.isArray(c.order)&&c.order.length<=size&&c.order.every(x=>typeof x==='string'&&Object.hasOwn(kinds,x)),'房间顺序超出范围或含未知类型。');
    let least=0;
    if('counts' in c) {
      shape(c.counts,Object.keys(keys));
      for(const [name,v] of Object.entries(c.counts)) {
        shape(v,['min','max']);
        const lower=v.min??0,upper=v.max??size;
        check(num(lower,0,size)&&num(upper,lower,size)&&(lower>0||upper<size),kinds[keys[name]]+'数量应在 0–'+size+' 之间且有实际限制。');
        check((c.order||[]).filter(x=>x===keys[name]).length<=upper,'房间先后顺序与数量上限冲突。');
        if(name!=='unknown') least+=lower;
      }
      check(least<=size,'房间数量超过可用楼层。');
    }
    if('unknown' in c) {
      shape(c.unknown,['resolve','min']);
      const k=c.unknown.min??1,room=c.unknown.resolve;
      check(outcomes.includes(room)&&num(k,1,size),'请核对问号落点及次数。');
      for(const [name,v] of Object.entries(c.counts||{})) {
        if(name==='unknown'||keys[name]===room) check((v.max??size)>=k,'问号落点次数与房间数量上限冲突。');
      }
    }
    if('prefix' in c) {
      check(Array.isArray(c.prefix)&&c.prefix.length<=3&&c.prefix.every((s,i)=>typeof s==='string'&&/^3[0-6]{0,17}$/.test(s)&&
        s.length<=lens[i]&&(i===c.prefix.length-1||s.length===lens[i]))&&c.prefix.join('').length<=base+to,
        '开局路径应以 3 开头，每格输入列号 0–6，前一幕需完整走到首领。');
    }
    if('first_shop_after' in c) {
      const k=c.first_shop_after;
      check(num(k,1,3)&&k===(p.shop_after??1)&&num(k+2,base+from,base+to),'请核对队伍的首店前普通战数和楼层范围。第一层战斗不可跳过。');
    }
    check(Object.keys(c.counts||{}).length||c.unknown||c.order?.length||c.prefix?.length||c.first_shop_after,
      '请添加房间数量、问号落点、先后顺序或路线前缀。');
    return c;
  }
  function describe(c) {
    if(!c)return '设置路线';
    const f=c.floor||{},scope=c.act||f.basis==='act'?'第 '+(c.act||1)+' 幕':'总层';
    const parts=[scope+' '+(f.from||1)+'–'+(f.to||'末层')];
    for(const [k,v] of Object.entries(c.counts||{})) {
      const span=v.min===v.max?'＝'+v.min:[v.min!=null?'≥'+v.min:'',v.max!=null?'≤'+v.max:''].join(' ');
      parts.push(kinds[keys[k]]+span.trim());
    }
    if(c.unknown) parts.push('问号转'+kinds[c.unknown.resolve]+' ≥'+(c.unknown.min||1));
    if(c.order?.length)parts.push(c.order.map(x=>kinds[x]).join(' → '));
    if(c.first_shop_after!=null)parts.push('连打 '+c.first_shop_after+' 场后进首店');
    if(c.prefix?.length)parts.push('起步 '+c.prefix.join(' / '));
    if(c.golden)parts.push('第二幕黄金罗盘');
    if(c.juzu_from)parts.push('总层 '+c.juzu_from+' 起持佛珠手链');
    return parts.join(' · ');
  }
  // The server supplies the original team rolls. Math.fround is needed
  // after each addition, including comparisons on the exact upper bound.
  const F=Math.fround,initial=[.1,-1,.02,.03].map(F),types=['Monster','Elite','Treasure','Shop'];
  function roll(u,odds,ban,juzu,golden){
    let total=0,room='Event';
    const next=odds.map((v,i)=>{
      const t=types[i];
      if(golden||juzu&&i<2||ban.includes(t))return v;
      if(v>0&&room==='Event') {
        total=F(total+v);
        if(u<=total)room=t;
      }
      return room===t?initial[i]:F(v+initial[i]);
    });
    return {room,odds:next};
  }
  function graph(data) {
    check(data?.maps?.length===3&&Array.isArray(data.rolls)&&data.rolls.length===51&&
      data.rolls.every(u=>Number.isFinite(u)&&u>=0&&u<=1),'未收到完整地图，请重试。');
    const maps=data.maps.map(m=>new Map(m.points.map(point=>[point[0]*10+point[1],point])));
    const spot=(a,r,x)=>maps[a-1]?.get(r*10+x);
    function enter(prev,act,row,col,req){
      const p=spot(act,row,col);
      check(p,'不存在的路线坐标。');
      const point=p[2],tf=(prev?.tf||0)+1;
      let ban=null,u=null,room=point==='Ancient'?'Event':point;
      let odds=row===0?initial:prev.odds,ctr=prev?.ctr||0;
      const juzu=!!req.juzu_from&&tf>=req.juzu_from,golden=!!req.golden&&act===2;
      check(!golden===!(act===2&&data.maps[1].kind==='GoldenPathActMap'),'请按所选罗盘状态重新生成地图。');
      if(point==='Unknown'){
        ban=prev?.room==='Shop'||p[3].length&&p[3].every(x=>spot(act,row+1,x)[2]==='Shop')?['Shop']:[];
        u=F(data.rolls[ctr++]);
        check(Number.isFinite(u)&&u>=0&&u<=1,'问号房抽签信息不完整。');
        ({room,odds}=roll(u,odds,ban,juzu,golden));
      }
      return {act,row,col,point,room,af:row+1,tf,ctr,u,ban,odds};
    }
    function after(prev,req){
      if(!prev)return [enter(null,1,0,3,req)];
      const {act,row,col}=prev,exits=spot(act,row,col)[3];
      if(!exits.length)return act<3?[enter(prev,act+1,0,3,req)]:[];
      return exits.map(x=>enter(prev,act,row+1,x,req));
    }
    function replay(req) {
      check(Array.isArray(req.path)&&req.path.length<=3&&req.golden===(data.maps[1].kind==='GoldenPathActMap'),
        '请按所选的罗盘状态重新读取三幕地图。');
      const floors=data.maps.reduce((n,m)=>n+m.points.at(-1)[0]+1,0);
      check(req.juzu_from==null||num(req.juzu_from,1,floors),'请核对佛珠手链生效时的总层数。');
      let next=after(null,req);
      const steps=[];
      for(const [i,path] of req.path.entries()) {
        check(/^3[0-6]{0,17}$/.test(path),'每幕从列 3 出发，只填列号 0–6。');
        for (const digit of path){
          const s=next.find(v=>v.act===i+1&&v.col===Number(digit));
          check(s,'第 '+(i+1)+' 幕第 '+(steps.filter(v=>v.act===i+1).length+1)+' 层没有相连的出口。');
          steps.push(s);
          next=after(s,req);
        }
      }
      return {steps,next};
    }
    return {replay,spot};
  }
  function text(steps,req){
    const lines=['每幕从先古格走起，列号从左往右 0–6。'];
    if(req.golden)lines.push('第二幕需在进图前获得黄金罗盘。');
    if(req.juzu_from)lines.push('总层 '+req.juzu_from+' 起，队伍中至少一人持有佛珠手链。');
    for(const [i,path] of req.path.entries()){
      const row=steps.filter(s=>s.act===i+1);
      lines.push('第 '+(i+1)+' 幕 · '+path);
      if(row.length)lines.push(row.map(s=>'F'+s.af+' 列'+s.col+' '+(s.point==='Unknown'?'？→'+kinds[s.room]:kinds[s.point])).join('，'));
      for(const s of row)if(s.ban?.includes('Shop'))lines.push('总层 '+s.tf+' 的问号禁出商店，该项概率保持不变。');
    }
    lines.push('问号房落到事件后还会检查候选队列与全员状态，无法保证这一层出现指定事件。');
    return lines;
  }
  return {defaults,kinds,keys,outcomes,bounds,dims,validate,describe,graph,text,roll};
})();
if(typeof module!=='undefined')module.exports=SpirePath;
