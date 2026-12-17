'use strict';
const SpireMap=(()=>{
  const P=SpirePath,K=P.kinds;
  const opts=items=>items.map(([value,text])=>h('option',{value:String(value),text}));
  function select(label,value,items,onchange,cls=''){
    return h('select',{class:cls,'aria-label':label,value:String(value),onchange:e=>onchange(e.target.value)},opts(items));
  }
  function num(label,value,max,fn,min=1,empty=''){
    return h('input',{type:'number',min,max,inputmode:'numeric',value:value??'',placeholder:empty,'aria-label':label,
      onchange:e=>fn(!e.target.value&&empty?null:clamp(int(e.target.value,min),min,max))});
  }
  function tick(label,on,fn,disabled=false){
    return h('label',{class:'path-tick'},h('input',{type:'checkbox',checked:on,disabled,onchange:e=>fn(e.target.checked)}),label);
  }
  function safe(c) {
    const obj=v=>v&&typeof v==='object'&&!Array.isArray(v);
    return obj(c)&&Object.keys(c).every(k=>['floor','act','order','counts','unknown','prefix','golden','juzu_from','first_shop_after'].includes(k))&&
      (c.act==null||[1,2,3].includes(c.act))&&(!c.floor||obj(c.floor))&&(!c.unknown||obj(c.unknown))&&
      (!c.counts||obj(c.counts)&&Object.entries(c.counts).every(([k,v])=>Object.hasOwn(P.keys,k)&&obj(v)))&&
      (!c.order||Array.isArray(c.order)&&c.order.length<=51&&c.order.every(t=>Object.hasOwn(K,t)))&&
      (!c.prefix||Array.isArray(c.prefix)&&c.prefix.length<=3&&c.prefix.every(s=>typeof s==='string'&&s.length<=18));
  }
  function controls(node) {
    const c=node.route,p=partyBody();
    const {act,from,to,len,n}=P.bounds(c,p),size=Math.max(1,to-from+1);
    const update=fn=>v=>{fn(v);changed()};
    const label=(str,obj)=>h('label',{class:'path-field'},h('span',{text:str}),obj);
    const del=(str,fn)=>h('button',{class:'text path-del','aria-label':'删除'+str,title:'删除'+str,text:'×',onclick:update(fn)});
    const rooms=Object.entries(P.keys).map(([id,t])=>[id,K[t]]);
    function setAct(v){
      const next=Number(v);
      if(next)c.act=next;else delete c.act;
      c.floor={basis:next?'act':'total',from,to};
      const b=P.bounds(c,p);
      c.floor.to=Math.min(to,b.len);c.floor.from=Math.min(c.floor.to,from);
      SpireEditor.revealStep(next||4);
    }
    function boundChange(a,b){c.floor={basis:act?'act':'total',from:a,to:b}}
    const counters=Object.entries(c.counts||{}).map(([key,r])=>{
      const name=K[P.keys[key]];
      return h('div',{class:'path-count',dataset:{room:key}},h('b',{text:name}),
        label('至少',num(name+'最少',r.min,size,update(v=>{if(v==null)delete r.min;else r.min=v}),0,'0')),
        label('至多',num(name+'最多',r.max,size,update(v=>{if(v==null)delete r.max;else r.max=v}),0,'不限')),
        del(name,()=>{delete c.counts[key];if(!Object.keys(c.counts).length)delete c.counts}));
    });
    const after=p.shop_after??1;
    return h('div',{class:'path-control'},
      h('div',{class:'path-fields'},select('楼层口径',act,[[1,'第一幕'],[2,'第二幕'],[3,'第三幕'],[0,'总层']],update(setAct),'path-act'),
        h('span',{class:'path-field'},'第',num('起始层',from,len,update(v=>boundChange(v,Math.max(to,v)))),'–',
          num('结束层',to,len,update(v=>boundChange(Math.min(v,from),v))),'层'),
        h('small',{text:'先古为第 1 层'})),
      h('div',{class:'path-block'},h('div',{class:'path-fields'},h('strong',{text:'同一路线的房间数量'}),
        select('添加房型','',[['','＋ 房间'],...rooms.filter(([id])=>!c.counts?.[id])],
          update(key=>{if(key)(c.counts??={})[key]={min:1}}),'path-add')),
        counters,h('small',{text:'普通战、事件等按实际落点计数。问号按地图图标计数。'})),
      h('div',{class:'path-fields'},label('问号开出',select('问号落点',c.unknown?.resolve||'',
        [['','不限'],...P.outcomes.map(t=>[t,K[t]])],update(v=>{if(v)c.unknown={resolve:v,min:c.unknown?.min||1};else delete c.unknown}),'path-resolve')),
        c.unknown?label('至少',num('问号落点最少',c.unknown.min??1,size,update(v=>c.unknown.min=v))):null,c.unknown?'次':null),
      h('div',{class:'path-block'},
        h('div',{class:'path-fields'},h('strong',{text:'依次经过'}),
          select('添加顺序节点','',[['','＋ 节点'],...Object.entries(K)],update(v=>{if(v&&(c.order?.length||0)<size)(c.order??=[]).push(v)}),'path-order')),
        c.order?.length?h('div',{class:'path-fields'},c.order.map((v,i)=>h('span',{class:'path-chip'},(i+1)+' '+K[v],
          del('第 '+(i+1)+' 个节点',()=>{c.order.splice(i,1);if(!c.order.length)delete c.order})))):null,
        h('small',{text:'允许中间经过其他房间。要限定首店时机，可单独勾选下方条件。'})),
      tick('开局连续 '+after+' 场普通战后直接进首店',c.first_shop_after!=null,update(on=>{
        if(on)c.first_shop_after=after;else delete c.first_shop_after}),after===0&&c.first_shop_after==null),
      h('div',{class:'path-fields'},
        tick('第二幕黄金罗盘',c.golden,update(on=>{if(on)c.golden=true;else delete c.golden})),
        label('佛珠手链生效总层',num('佛珠手链生效总层',c.juzu_from,n,update(v=>{if(v==null)delete c.juzu_from;else c.juzu_from=v}),1,'未持有'))),
      h('label',{class:'path-prefix'},'锁定已走路线（可选）',
        h('input',{type:'text',value:c.prefix?.join(' / ')||'',maxlength:63,placeholder:'从列 3 开始，如 34555，多幕用 / 分开',
          onchange:e=>{const v=e.target.value.trim();if(!v)delete c.prefix;else c.prefix=v.split('/').map(x=>x.trim());changed()}})),
      h('small',{text:'按所填遗物状态推算，不检查途中能否拿到该遗物。事件落点仍需检查前提。'}));
  }

  const icon={
    Ancient:'M0 -8 L7 5 L-7 5 Z M0 -3 V2 M-3 8 H3',
    Monster:'M-7 -8 L6 6 M3 6 L6 3 M7 -8 L-6 6 M-3 6 L-6 3',
    Elite:'M-7 -5 L-3 -3 L0 -8 L3 -3 L7 -5 L5 4 L0 8 L-5 4 Z M-3 0 L-1 2 M3 0 L1 2',
    Boss:'M-9 -6 L-4 0 L0 -8 L4 0 L9 -6 L6 5 H-6 Z M-5 8 H5',
    Shop:'M-7 -2 L-5 -7 H5 L7 -2 H-7 V5 H7 V-2 M-2 5 V1 H2 V5',
    RestSite:'M0 -9 C5 -4 1 -2 6 0 C9 10 -10 10 -6 0 L-3 -4 L-2 0 Z M-2 6 Q-3 3 0 1 Q3 3 2 6',
    Treasure:'M-7 -2 Q-7 -6 -3 -6 H3 Q7 -6 7 -2 V6 H-7 Z M-7 -1 H7 M0 -1 V2',
    Unknown:'M-5 -4 Q-5 -8 0 -8 Q5 -8 5 -4 Q5 -1 2 0 Q0 1 0 3 M0 7 V7.4',
    Event:'M0 -8 L3 -3 L8 0 L3 3 L0 8 L-3 3 L-8 0 L-3 -3 Z'
  };
  function svg(tag,props,...children) {
    const e=document.createElementNS('http://www.w3.org/2000/svg',tag);
    for(const [k,v] of Object.entries(props))if(v!=null)e.setAttribute(k,v);
    e.append(...children);return e;
  }
  const shortStep=s=>'F'+s.af+' · 列'+s.col+' · '+(s.point==='Unknown'?'问号 → '+K[s.room]:K[s.point]);
  function diagram(map,state,onChoose) {
    const last=map.points.at(-1)[0],height=last*45+80;
    const x=c=>52+c*57,y=r=>height-30-r*45;
    const current=state.steps.filter(s=>s.act===map.act);
    const options=state.next.filter(s=>s.act===map.act);
    const board=svg('svg',{class:'atlas-board',viewBox:'0 0 446 '+height,role:'group','aria-label':'第 '+map.act+' 幕地图，从下向上走'});
    for(let c=0;c<7;c++)board.append(svg('text',{x:x(c),y:19,class:'atlas-col'},String(c)));
    for(let r=0;r<=last;r++)board.append(svg('text',{x:16,y:y(r)+4,class:'atlas-floor'},String(r+1)));
    for(const [r,c,,exits] of map.points)for(const to of exits) {
      const chosen=current[r]?.col===c&&current[r+1]?.col===to;
      const available=current.at(-1)?.row===r&&current.at(-1).col===c;
      const half=y(r)-22.5;
      const d='M'+x(c)+' '+y(r)+' C'+x(c)+' '+half+' '+x(to)+' '+half+' '+x(to)+' '+y(r+1);
      board.append(svg('path',{d,class:'atlas-edge'+(chosen?' used':available?' live':'')}));
    }
    for(const [r,c,t] of map.points) {
      const chosen=current[r]?.col===c?current[r]:null;
      const option=options.find(s=>s.row===r&&s.col===c);
      const step=chosen||option;
      const label=step?shortStep(step):'F'+(r+1)+' · 列'+c+' · '+K[t];
      const g=svg('g',{transform:'translate('+x(c)+' '+y(r)+')',class:'atlas-node room-'+t+(chosen?' chosen':option?' possible':'')+
        (chosen&&state.steps.at(-1)===chosen?' here':''),role:step?'button':'img',tabindex:step?0:null,'data-spot':r+'-'+c,
        'aria-label':label+(chosen?'，回到此格':option?'，下一格':'')},
        svg('title',{},label),svg('circle',{r:22,class:'atlas-target'}),svg('circle',{r:15,class:'atlas-disc'}),
        svg('path',{d:icon[t==='Unknown'&&step?step.room:t],class:'atlas-symbol'}));
      if(t==='Unknown'&&step)g.append(svg('circle',{cx:12,cy:-12,r:7,class:'atlas-wild'}),svg('text',{x:12,y:-8,class:'atlas-mark'},'?'));
      if(step){
        g.addEventListener('click',()=>onChoose(step,!!chosen));
        g.addEventListener('keydown',e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();onChoose(step,!!chosen)}});
      }
      board.append(g);
    }
    return board;
  }

function panel(row,ctx){
    const root=h('section',{class:'atlas'});
    const loaded=new Map();
    const party=partyBody({...ctx.party,picks:row.players.map(p=>p.pick||'')});
    const q=row.explain?.witnesses?.find(w=>w.result?.kind==='path')?.result.request;
    const start={path:q?.path?.length?[...q.path]:['3'],juzu_from:q?.juzu_from??null,golden:!!q?.golden};
    const same=a=>JSON.stringify(a.path)===JSON.stringify(start.path)&&a.golden===start.golden&&a.juzu_from===start.juzu_from;
    let req=structuredClone(start),graph,act=start.path.length;
    if(row.route)loaded.set(row.route.request.golden,row.route);
    function choose(s,keep) {
      const path=req.path.slice(0,s.act);
      path[s.act-1]=(path[s.act-1]||'').slice(0,s.row)+s.col;
      req={...req,path};act=s.act;render();
      if(!keep)root.querySelector('.atlas-current')?.focus({preventScroll:true});
    }
    const inputHint=(s)=>{
      if(s.point!=='Unknown')return '';
      const reasons=[];
      if(req.golden&&s.act===2)reasons.push('黄金罗盘使本幕问号只出事件');
      if(req.juzu_from&&s.tf>=req.juzu_from)reasons.push('佛珠手链排除普通战和精英');
      if(s.ban?.includes('Shop'))reasons.push('上一步为商店，或所有出口都通向商店。本格商店概率冻结');
      return ['问号抽签 #'+s.ctr,...reasons].join(' · ');
    };
    const chooseAct=v=>{act=v;render()};
    function render() {
      const data=loaded.get(req.golden);
      if(!data)return load();
      graph=P.graph(data);
      const state=graph.replay(req),map=data.maps[act-1],last=state.steps.at(-1);
      const chosen=state.steps.filter(s=>s.act===act);
      const preview=act!==last.act;
      const modified=!same(req);
      const apply=path=>{
        const trial={...req,path};
        try {graph.replay(trial);req=trial;act=path.length;render()}
        catch(e){toast(e.message,true)}
      };
      const manual=h('input',{value:req.path.join(' / '),'aria-label':'列号路线',maxlength:63,autocomplete:'off',spellcheck:'false'});
      const commit=()=>apply(manual.value.split('/').map(v=>v.trim()));
      manual.addEventListener('keydown',e=>{if(e.key==='Enter'){e.preventDefault();commit()}});
      const back=()=>{
        const path=req.path.slice();
        path[path.length-1]=path.at(-1).slice(0,-1);
        if(!path.at(-1))path.pop();
        if(path.length)apply(path);
      };
      const routeText=()=>[row.seed+' · v'+row.version+' · 进阶 '+party.ascension,
        party.players.map((hero,i)=>'P'+(i+1)+' '+name(hero)+(party.picks[i]?' 领取 '+name(party.picks[i]):'')).join(' / '),
        unlockLabel(party),q&&!modified?'命中路线':'自选路线，沿途条件需重新核对。',...P.text(state.steps,req)].join('\n');
      const tabs=h('div',{class:'atlas-tabs'},[1,2,3].map(i=>h('button',{text:'第 '+i+' 幕',
        'aria-pressed':String(i===act),dataset:{act:i},onclick:()=>chooseAct(i)})));
      const board=h('div',{class:'atlas-chart'},
        h('div',{class:'atlas-heading'},tabs,h('small',{text:name(row.acts[act-1].map)})),
        h('div',{class:'atlas-legend'},Object.entries(K).map(([t,label])=>h('span',{},
          svg('svg',{viewBox:'-11 -11 22 22',class:'room-'+t,'aria-hidden':'true'},svg('path',{class:'atlas-symbol',d:icon[t]})),label))),
        diagram(map,state,choose),
        h('p',{class:'hint',text:'由下向上行走。每幕先古计第 1 层，列号从左到右 0–6。金色为已走路线，绿色为下一步。'}));
      const next=h('div',{class:'atlas-next'},h('div',{class:'atlas-heading'},h('b',{text:state.next.length?'下一步':'已到最后一格'}),
        preview?h('button',{class:'text',text:'返回当前幕',onclick:()=>chooseAct(last.act)}):null),
        state.next.map(s=>h('button',{class:'next-point',dataset:{col:s.col},onclick:()=>choose(s,false)},
          h('strong',{text:(s.row===0?'进入第 '+s.act+' 幕 · ':'')+shortStep(s)}),inputHint(s)?h('small',{text:inputHint(s)}):null)));
      const total=P.dims(party,req.golden).reduce((a,b)=>a+b,0);
      const special=h('div',{class:'atlas-settings'},
        tick('第二幕黄金罗盘',req.golden,on=>{
          req={...req,golden:on,path:req.path.slice(0,1)};act=1;
          if(req.juzu_from>P.dims(party,on).reduce((a,b)=>a+b,0))req.juzu_from=null;
          render();
        }),
        h('label',{class:'path-field'},'佛珠手链生效总层',num('地图佛珠手链生效总层',req.juzu_from,total,v=>{req={...req,juzu_from:v};render()},1,'未持有')),
        h('small',{text:'按填写的状态推算。切换罗盘会保留第一幕，清空后续路线。'}));
      const controls=h('div',{class:'atlas-buttons'},
        h('button',{text:'撤回一格',disabled:state.steps.length<=1,onclick:back}),
        h('button',{text:'从头走',onclick:()=>apply(['3'])}),
        h('button',{text:'恢复原路线',disabled:!modified,onclick:()=>{req=structuredClone(start);act=req.path.length;render()}}));
      const branch=h('div',{class:'atlas-side'},
        h('div',{class:'atlas-summary'},
          h('div',{class:'atlas-heading'},h('strong',{text:q&&!modified?'命中路线':'自选路线'}),
            h('b',{class:'atlas-total',text:'总层 '+last.tf+' / '+total})),
          h('p',{class:'atlas-current',role:'status',tabindex:'-1',text:'第 '+last.act+' 幕 · '+shortStep(last)}),
          inputHint(last)?h('small',{text:inputHint(last)}):null,
          h('p',{class:'hint',text:q&&modified?'路线已改变，不能沿用原条件的命中结论。可恢复原路线重新核对。':
            '问号落到事件时，队伍仍需满足对应事件的进房条件。'})),
        next,controls,
        h('div',{class:'atlas-code'},manual,h('button',{text:'回放',onclick:commit})),
        h('button',{class:'primary atlas-copy',text:'复制当前路线',onclick:()=>copy(routeText(),'已复制当前路线')}),
        special,
        h('details',{class:'atlas-trace',open:chosen.length>0},
          h('summary',{text:'第 '+act+' 幕记录 · '+chosen.length+' 格'}),
          chosen.length?chosen.map(s=>h('button',{class:'trace-step'+(s.point==='Unknown'?' mystery':''),onclick:()=>choose(s,true),
            title:'回到此格',text:shortStep(s)})):h('p',{class:'hint',text:'本幕尚未走到。请先从第一幕开始，或直接回放已知路线。'})));
      root.replaceChildren(board,branch);
    }
    async function load(){
      const dialog=$('#modal'),request=new AbortController(),cancel=()=>request.abort();
      dialog.addEventListener('close',cancel,{once:true});
      root.replaceChildren(h('div',{class:'empty',text:'正在读取三幕地图…'}));
      try{
        const reply=await post('/api/inspect',{seed:row.seed,party,route:{golden:req.golden}},request.signal);
        const item=await reply.json();
        if(request.signal.aborted)return;
        if(item.seed!==row.seed||item.version!==row.version||!item.route||item.route.request.golden!==req.golden)
          throw Error('地图与当前种子或版本不一致。');
        P.graph(item.route);
        loaded.set(req.golden,item.route);
        render();
      }catch(e){
        if(!request.signal.aborted)root.replaceChildren(h('div',{class:'empty'},h('p',{class:'err',text:e.message}),
          h('button',{text:'重试读取',onclick:load})));
      }finally{dialog.removeEventListener('close',cancel)}
    }
    render();return root;
  }
  return {safe,controls,panel};
})();
