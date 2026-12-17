'use strict';
// Render controls against the active catalog. We retain edited items when
// a seat changes, and validate them again before accepting a search.
const SpireDrill=(()=>{
  const E=SpireEffects,V=SpireSpec;
  const enabled=()=>S.version==='0.115.0' && cat.spec_schema===2 && !!cat.effects;
  const actKey=n=>E.key(n.value)==='DARV'?'DARV'+n.act:E.key(n.value);
  const label=(rule,n)=>[n.value==='neows_bones' && rule.parent?name(rule.parent):'',
    E.pins[rule.field][0]].filter(Boolean).join(' · ');
  const sourceLabel=s=>({'*':'默认原牌','STRIKE_*':'打击','DEFEND_*':'防御'})[s]||name(s);
  const note=text=>h('p',{class:'hint',text});
  function select(cls,title,value,items,apply) {
    return h('select',{class:cls,'aria-label':title,value:String(value),onchange:e=>apply(e.target.value)},
      items.map(([v,label])=>h('option',{value:String(v),text:label})));
  }
  const valid=(id,pool)=>pool.some(x=>E.key(x)===E.key(id));
  function pool(n,r) {
    if(!enabled()) return [];
    const c=cat.effects.choices;
    let ids=c[E.pins[r.field][1]]||[];
    if(r.field==='offer') ids=(c[actKey(n)]||[]).filter(id=>!n.deep?.excluded?.includes(id));
    if(r.field==='detail') ids=ids.filter(id=>heroes().some(k=>E.key(k)===E.key(id))===(actKey(n)==='OROBAS'));
    if(r.field==='direct') ids=ids.filter(id=>valid(id,openings()));
    if(r.field==='capsule') {
      const v=choices({...leaf('capsule',''),who:n.who},false);
      ids=ids.filter(id=>valid(id,v));
    }
    if(r.field==='transform' || r.parent==='arcane_scroll'||r.parent==='hefty_tablet'||r.parent==='lost_coffer') {
      const v=choiceGroups({...leaf('card',''),who:n.who},false);
      const cards=(['arcane_scroll','hefty_tablet'].includes(r.parent)?v.slice(-1):v).flatMap(g=>g.items);
      ids=ids.filter(id=>valid(id,cards));
    }
    return [...ids].sort(byName);
  }
  function check(n) {
    if(n.order) {
      if(!enabled()) return '当前版本不支持事件相对顺位。';
      if(n.order.rel==='effectiveK') {
        if(n.order.k>KINDS.eventstatic.max(n,S.party)) return '指定顺位超过当前幕的有效长度。';
      } else if(!choices(n,false).includes(n.order.b)) return '第二个事件不在此幕或队伍的候选中。';
    }
    if(n.deep) {
      if(!enabled()) return '请切换到 0.115.0 使用下钻条件。';
      for(const r of n.deep.rules) {
        if(!V.flat(r).length) return '请为「'+label(r,n)+'」选择目标。';
        const list=pool(n,r);
        const bad=V.flat(r).find(id=>!valid(id,list));
        if(bad) return name(bad)+' 不在「'+label(r,n)+'」的候选中。';
      }
      const denied=n.deep.excluded||[], eligible=cat.effects.gates[E.key(n.value)]||[];
      if(denied.some(id=>!eligible.includes(id))||denied.includes('ARCHAIC_TOOTH')&&denied.includes('TOUCH_OF_OROBAS'))
        return '先古候选资格冲突，不能排空整栏。';
    }
    if(n.kind==='outcome') {
      const b=V.actions[n.source];
      if(n.sources?.some(id=>!['STRIKE_*','DEFEND_*'].includes(id)&&!valid(id,cat.effects?.choices.eventSources||[]))) return '这张原牌不能选择。';
      if(b && V.values(n).all.length>b.count) return '这个分支最多产生 '+b.count+' 个结果。';
    }
    return '';
  }
  function summary(n) {
    const o=n.order;
    if(o) return (n.kind==='eventstatic'?'有效':'原始')+(o.rel==='effectiveK'?'第 '+o.k+' 位':
      (o.rel==='before'?'顺位早于 ':'顺位紧接着是 ')+name(o.b));
    if(n.kind==='outcome') return V.actions[n.source]?.label||'';
    return (n.deep?.rules||[]).map(r=>{
      const suffix=r.src?' · '+sourceLabel(r.src):r.group && r.group!=='any'?' · 第 '+r.group+' 组':'';
      return label(r,n)+suffix+' · '+(SpireEditor.valueSummary(r)||'未选目标');
    }).join(' / ');
  }
  function eventOrder(n) {
    const o=n.order, effective=n.kind==='eventstatic';
    const choicesB=choices({...n,from:1,to:1},false).filter(id=>id!==n.value);
    const rels=[['','指定位置范围'],['before','早于另一事件'],['immediately','紧接着是另一事件']];
    if(effective) rels.push(['effectiveK','指定有效顺位']);
    const rel=select('relation','事件顺序',o?.rel||'',rels,v=>{
      if (!v) delete n.order;
      else {
        n.order=v==='effectiveK'?{rel:v,k:o?.k||1}:{rel:v,b:o?.b||choicesB[0]};
        n.from=n.to=1;
      }
      changed();
    });
    const second=o?.rel==='effectiveK'?
      h('input',{type:'number',value:o.k,min:1,max:KINDS[n.kind].max(n,S.party),'aria-label':'有效顺位',
        onchange:e=>{o.k=int(e.target.value,1);changed();}}):
      o?select('second-event','另一事件',o.b,choicesB.map(id=>[id,name(id)]),v=>{o.b=v;changed();}):null;
    return h('div',{class:'drill-order'},rel,second);
  }
  function ancientControls(n) {
    const d=n.deep,range=[1,2,3].map(i=>[i,'第 '+i+' 栏']);
    const gates=cat.effects.gates[E.key(n.value)]||[];
    const controls=h('div',{class:'drill-opts'},
      select('slot-start','先古起始栏',d.from??1,range,v=>{d.from=+v;d.to=Math.max(+v,d.to??3);changed();}),
      '至',select('slot-end','先古结束栏',d.to??3,range,v=>{d.to=+v;d.from=Math.min(+v,d.from??1);changed();}));
    return [controls,gates.length?h('div',{class:'gate-checks'},note('默认保留全部候选。按到达先古时的牌组，勾选失去资格的单件遗物。'),
      gates.map(id=>h('label',{},h('input',{type:'checkbox',checked:d.excluded?.includes(id),onchange:e=>{
        d.excluded=[...(d.excluded||[]).filter(k=>k!==id),...(e.target.checked?[id]:[])];changed();
      }}),'排除 '+name(id)))):null];
  }
  function pin(n,r,index) {
    const d=n.deep, values=pool(n,r), title=label(r,n);
    const remove=()=>{
      d.rules.splice(index,1);
      if(r.field==='cape') delete d.g;
      if(!d.rules.length) {
        delete n.deep;
        if(n.kind==='ancient') {n.who=0;delete n.scope;delete n.min;}
      }
      changed();
    };
    const controls=[];
    if(r.field==='transform') {
      const src=['*','STRIKE_*','DEFEND_*'];
      if(r.parent==='new_leaf') src.push(...cat.effects.choices.source.filter(x=>!x.startsWith('STRIKE_')&&!x.startsWith('DEFEND_')));
      controls.push(select('transform-src','原牌',r.src||'*',src.map(v=>[v,sourceLabel(v)]),v=>{r.src=v;changed();}));
    }
    if(r.parent==='kaleidoscope') controls.push(select('group-number','选牌组',r.group??'any',
      [['any','任一组'],[1,'第一组'],[2,'第二组']],v=>{r.group=v==='any'?v:+v;changed();}));
    if(r.field==='cape') controls.push(h('label',{},'生成流 G 已推进',h('input',{type:'number',min:0,max:cat.effects.max_g,
      'aria-label':'生成流 G 已推进步数',value:d.g??'',placeholder:'按开局',onchange:e=>{
        if(e.target.value==='') delete d.g;else d.g=Number(e.target.value);changed();
      }}),'步'),note('将选择瓦库第二栏的披风。留空按开局领取推算，沿途任何额外非战斗生成都可能改变双诅咒。'));
    return h('div',{class:'drill-pin',dataset:{field:r.field}},
      h('div',{class:'drill-pin-title'},h('b',{text:title}),h('button',{class:'text','aria-label':'移除'+title,text:'移除',onclick:remove})),
      controls.length?h('div',{class:'drill-opts'},controls):null,
      h('button',{class:'pin-target','aria-label':'选择'+title,onclick:()=>SpireEditor.multiPicker(r,false,'all',{label:title,items:values})},
        h('span',{text:SpireEditor.valueSummary(r)||'选择目标'}),h('small',{text:'必选 ≤ '+E.max(r)+' ▾'})));
  }
  function eventSources(n,b) {
    const data=cat.effects.choices.eventSources;
    const ids=['STRIKE_*','DEFEND_*',...data.slice().sort(byName)];
    const sources=n.sources||Array(b.count).fill('STRIKE_*');
    return h('div',{class:'drill-box'},h('strong',{text:'变牌 · 按实际选择顺序'}),
      sources.map((value,i)=>h('label',{class:'origin-select'},'原牌 '+(i+1),
        select('event-src','原牌 '+(i+1),value,ids.map(x=>[x,sourceLabel(x)]),v=>{
          n.sources=[...sources];n.sources[i]=v;changed();
        }))),
      h('label',{class:'origin-select'},'无色解锁',
        select('colorless','无色解锁',n.colorless??5,[0,1,2,3,4,5].map(i=>[i,i+' / 5 组']),v=>{n.colorless=+v;changed();})),
      note('目标池按原牌决定。非本职业的牌按该职业全解锁推算。到达事件时需持有并可选中这些原牌。'));
  }
  function controls(n) {
    if(!enabled()) return [];
    const single=V.flat(n).length===1 && V.values(n).all.length===1;
    if(['eventstatic','event'].includes(n.kind)) return single?[eventOrder(n)]:[];
    if(n.kind==='outcome') {
      const a=V.actions[n.source];
      if(a?.stream==='stateful') return [h('p',{class:'state-note',text:'结果受沿途奖励或已领取的遗物影响。只能加分，路线状态未知时记 0 分。'})];
      const transform=a?.stream==='E' && a.slot==='cards' && !n.source.startsWith('TrashHeap.');
      return [transform?eventSources(n,a):null,
        note((a?.stream==='fixed'?'分支结果固定。':n.source==='MorphicGrove.GROUP'?'多人共享抽签，失去当前全部金币。':'按个人事件流计算。')+
        '仍需实际进入该事件并选对应分支，问号房不保证触发。')];
    }
    if(!single||n.drill||n.scope==='cover'||['large_capsule','small_capsule'].includes(n.value)) return [];
    const opts=E.options(n).filter(o=>!o.parent||openings().includes(o.parent));
    if(!opts.length && !n.deep) return [];
    const d=n.deep;
    const available=opts.filter(o=>{
      const used=(d?.rules||[]).filter(r=>r.field===o.field && r.parent===o.parent).length;
      return used<(['leafy_poultice','kaleidoscope'].includes(o.parent)?2:1);
    });
    const selector=select('drill-type','下钻条件','',[
      ['',d?'继续添加条件…':'选择下钻条件…'],
      ...available.map((o,i)=>[String(i),label(o,n)])],v=>{
        if(v==='') return;
        const option=available[Number(v)], rule={...option,value:''};
        const other=d?.rules.find(r=>r.parent===rule.parent && r.field===rule.field);
        if(rule.field==='transform') rule.src=other?.src==='STRIKE_*'?'DEFEND_*':'STRIKE_*';
        if(rule.parent==='kaleidoscope') rule.group=other?.group===1?2:1;
        if(!n.deep) n.deep={on:n.value,rules:[]};
        n.deep.rules.push(rule);
        changed();
      });
    return [h('div',{class:'drill-box'},h('div',{class:'drill-heading'},h('strong',{text:'下钻 · '+name(n.value)}),
      d?h('small',{text:'同席位满足下列条件'}):null),
      n.value==='neows_bones'?note('先抽两件不同遗物，按展示顺序依次结算，再附带一次随机诅咒。可继续指定扭蛋、选牌或变牌结果。'):null,
      d&&n.kind==='ancient'?ancientControls(n):null,
      d?.rules.map((r,i)=>pin(n,r,i)),available.length?selector:null)];
  }
  function scenarios(items) {
    const root=S.tree, alternatives=root.alternatives||[];
    if(!enabled()&&!alternatives.length) return null;
    const add=h('button',{class:'text add-scenario',text:'＋ 添加备选领取方案',disabled:!enabled()||alternatives.length>=3,onclick:()=>{
      root.alternatives=[...alternatives,[...S.party.picks]];changed();
    }});
    return h('div',{class:'scenarios'},alternatives.map((row,j)=>
      h('div',{class:'scenario'},h('div',{class:'drill-pin-title'},h('b',{text:'备选方案 '+(j+2)}),
        h('button',{class:'text',text:'移除',onclick:()=>{root.alternatives.splice(j,1);changed();}})),
        S.party.players.map((_,i)=>h('label',{class:'pick'},h('span',{text:seatName(i)}),
          select('alt-pick','方案 '+(j+2)+' P'+(i+1),row[i]||'',[['','不指定'],...items.map(k=>[k,openingName(k)])],
            v=>{row[i]=v;changed();}))))),
      add,alternatives.length?note('每颗种子尝试所有方案，保留满足必选条件且得分最高的一套。同分取靠前方案。'):null);
  }
  const names=ids=>(ids||[]).map(name).join('、');
  const number=(row)=>row.effective?'有效第 '+row.effective+' 位 · 原始第 '+row.raw+' 位':'本局跳过 · 原始第 '+row.raw+' 位';
  const ancientLine=row=>row.offer.options.map((x,i)=>(i+1)+' '+name(x)+
    (row.offer.details[i]?'（'+name(row.offer.details[i])+'）':'')).join(' / ')+
    (row.cape?' · G 已推进 '+row.g+' 步时领取披风，得到 '+names(row.cape.curses):'');
  function openingLines(out,final=[]) {
    const bones=out.root==='NEOWS_BONES', lines=[];
    out.steps.forEach((s,i)=>{
      const parts=[];
      if(s.relics?.length) parts.push('开出 '+names(s.relics));
      if(s.groups?.length) s.groups.forEach((g,j)=>parts.push((s.groups.length>1?'第 '+(j+1)+' 组':'可选')+' '+names(g.cards)));
      if(s.transforms?.length) parts.push(s.transforms.map(([from,to])=>name(from)+' → '+name(to)).join('、'));
      if(s.potions?.length) parts.push('药水 '+names(s.potions));
      if(s.changes?.length && !s.transforms?.length && !s.groups?.length)
        parts.push(s.changes.map(x=>x.startsWith('-')?'移除 '+name(x.slice(1)):'加入 '+name(x.slice(1))).join('、'));
      if (bones || parts.length) lines.push([(bones?(i+1)+' '+name(s.id):''),...parts].filter(Boolean).join(' · '));
    });
    if(out.curses?.length) lines.push('最后附带 '+names(out.curses));
    if(bones && final.length) lines.push('结算后留下 '+names(final));
    return lines;
  }
  function proofs(row,ctx) {
    if(!row.explain) return [];
    return (row.explain.witnesses||[]).map(({path,seat,result:r})=>{
      const optional=(ctx.bonuses||[]).find(b=>b.path===path||path.startsWith(b.path+'.'));
      const req=row.explain.gated.filter(x=>x.path===path && x.seat===seat).flatMap(x=>x.requires);
      const text=s=>s.replace(/[A-Za-z_][A-Za-z0-9_]+/g,id=>({'STRIKE_':'打击','DEFEND_':'防御'})[id]||name(id));
      const notes=req.map(text), tags=seat?['P'+seat]:[];
      let body='',act=r.act||0,events=[];
      if(r.kind==='opening') {
        const chosen=E.key(row.players[seat-1]?.pick)===E.key(r.opening.root);
        tags.push(chosen?'领取':'预览');
        body=[name(r.opening.root),...openingLines(r.opening,r.final_curses)].join('。');
        if(!chosen) notes.push('此项只核对开出内容，后续奖励按所选领取方案计算。');
      }
      if(r.kind==='ancient') {
        tags.push(name(r.offer.ancient));
        body=ancientLine(r);
        if(r.take) notes.push('选择 '+name(r.take)+'。');
        if(r.excluded?.length) notes.push('排除 '+names(r.excluded)+' 后推算。');
      }
      if(r.kind==='path') {
        tags.push('总层 '+r.from+'–'+r.to);
        const same=row.route?.request && row.route.request.golden===r.request.golden &&
          row.route.request.juzu_from===r.request.juzu_from && row.route.request.path.join('/')===r.request.path.join('/');
        const lines=SpirePath.text(same?row.route.steps:[],r.request);
        body='从左往右按列 0–6，依次走 '+r.request.path.join(' / ');
        if(r.first_shop_after!=null)notes.push('开局连续打 '+r.first_shop_after+' 场普通战后直接进首店。');
        if(r.request.golden)notes.push('第二幕进图前需持有黄金罗盘。');
        if(r.request.juzu_from)notes.push('总层 '+r.request.juzu_from+' 起至少一人持有佛珠手链。');
        return {act,path,tag:tags.join(' · '),body,note:notes.join(' '),events,optional,route:lines};
      }
      if(r.kind==='eventorder') {
        tags.push(r.basis==='raw'?'原始顺序':'有效顺序');
        const line=v=>name(v.event)+'（'+number(v)+'）';
        body=line(r.a)+(r.b?(r.rel==='before'?' 早于 ':' 紧接着是 ')+line(r.b):'');
        events=[r.a.event,...(r.b?[r.b.event]:[])];
      }
      if(r.kind==='outcome') {
        const branch=V.actions[r.event+'.'+r.branch];
        tags.push('事件分支');
        body=(branch?.label||name(r.event))+'（'+r.branch+'） · '+number(r)+' → '+names(r.items);
        if(r.transforms?.length) {
          body=(branch?.label||name(r.event))+'（'+r.branch+'） · '+number(r)+' · '+
            r.transforms.map(([a,b])=>name(a)+' → '+name(b)).join('、');
          if(r.colorless!=null) notes.push('无色牌解锁 '+r.colorless+' / 5 组。');
        }
        events=[r.event];
      }
      return {act,path,tag:tags.join(' · '),body,note:[...new Set(notes)].join(' '),events,optional};
    });
  }
  function proofList(list) {
    return h('div',{class:'proof-list'},list.map(p=>h('div',{},
      h('b',{text:(p.optional?'加分 · ':'')+p.tag}),h('p',{text:p.body}),p.note?note(p.note):null)));
  }
  function explain(row,ctx) {
    if(row.matched===false) return h('div',{class:'empty',text:'本种子未满足必选条件。下钻页仍可查看各项的默认预览。'});
    const list=proofs(row,ctx);
    return h('section',{class:'draws'},h('h3',{text:'方案 '+row.scenario+' · 必选条件通过'}),
      note('这里只列出实际命中的分支。备选方案按加分择优，同分取靠前方案。'),
      proofList(list),
      (row.explain.classic||[]).map(({path,rule,excluded})=>note('条件 '+path+' · '+(excluded?'排除 ':'')+describeFilter(rule,false,ctx.party))),
      Object.entries(row.explain.seats).map(([path,seats])=>note('条件 '+path+' · '+seats.map(i=>'P'+i).join('、'))),
      row.explain.unknown.length?note('未知加分项 '+row.explain.unknown.join('、')+'，本次未计分。'):null);
  }
  function panel(row,ctx) {
    const list=proofs(row,ctx);
    const box=(title,lines,foot,highlight=false)=>h('section',{class:'effect-box'+(highlight?' selected':'')},
      h('b',{text:title}),lines.map(s=>h('p',{text:s})),foot?note(foot):null);
    return h('div',{class:'draws'},
      list.length?[h('h3',{text:'本次命中的条件'}),proofList(list)]:null,
      h('h3',{text:'分席位预览'}),
      note('每个开局选项独立预览。默认选首个可选项，先古保留全部候选。若上方命中说明指定了其他原牌、排除项或生成流步数，请按命中说明复现。'),
      row.players.map(({hero,effects:e,pick},i)=>h('details',{class:'draw-seat',open:i===0},
        h('summary',{},'P'+(i+1)+' · '+name(hero),h('small',{text:pick?'领取 '+name(pick):'未指定领取'})),
        h('h4',{text:'开局 · 三选一'}),
        e.opening.map(out=>{
          const lines=openingLines(out,e.bone_curses), chosen=E.key(pick)===E.key(out.root);
          return box((chosen?'已选 · ':'')+name(out.root),lines.length?lines:['此项没有额外的随机掉落可展示。'],
            '消耗次数 · 奖励 '+(out.delta.Rewards||0)+' / 变牌 '+(out.delta.Transformations||0)+' / 非战斗生成 '+(out.delta.NonCombatGeneration||0),chosen);
        }),
        h('h4',{text:'先古 · 第二、三幕'}),
        e.ancients.map(a=>box('第 '+a.act+' 幕 · '+name(a.offer.ancient),[ancientLine(a)],
          a.gates.length?'进入该幕时，'+names(a.gates)+' 需要满足各自的牌组或遗物前提。':a.cape?'沿途额外生成会改变双诅咒。':'')),
        h('details',{class:'branch-list'},h('summary',{},'第一幕 · 事件分支',h('small',{text:e.events.length+' 个可预测结果'})),
          note('按有效队列排列。问号房可能跳过事件，动态结果未知的分支不列入本表。'),
          e.events.map(b=>box(V.actions[b.event+'.'+b.branch]?.label||name(b.event),
            [number(b)+' · '+names(b.items)],b.branch+(b.event==='MorphicGrove'?' · 共享抽签，按两张本职业打击预览。':'')))))));
  }
  return {enabled,check,summary,controls,scenarios,proofs,panel,explain};
})();
