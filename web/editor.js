'use strict';
// Both views edit the same objects. Only SpireSpec builds a search predicate.
const SpireEditor=(()=>{
  const V=SpireSpec;
  const small=matchMedia('(max-width: 860px)');
  const views=['timeline','logic'];
  const buckets={all:'必须',any:'任一',none:'排除'};
  const labels={exact:'精确',gated:'有前提',stateful:'依赖路线',reserved:'未开放'};
  const stages=['涅奥开局','第一幕','第二幕','第三幕','跨幕与全局'];
  const short={path:'连通路线',opening:'开局遗物',capsule:'扭蛋内容',card:'战斗卡牌',gold:'金币',potion:'战斗药水',
    shopcard:'首店卡牌',shoprelic:'首店遗物',shoppotion:'首店药水',map:'地图',boss:'首领',
    ancient:'先古',eventstatic:'事件候选',event:'原始队列',elite:'精英',enemy:'普通战',chest:'宝箱',
    shop:'商店第 3 栏',relic:'遗物袋',outcome:'事件结果'};
  const stepsFor=n=>n.kind==='path'?(n.route.act||4):['opening','capsule'].includes(n.kind)?0:['relic','shop'].includes(n.kind)?4:n.act||1;
  const number=i=>String(i+2).padStart(2,'0');
  const openSteps=new Set([0,1]);
  let view='timeline',active=null,focusStep=0;
  const match=(a,b)=>SpireTasks.canonical(a)===SpireTasks.canonical(b);
  const tag=state=>h('span',{class:'proof '+state,text:labels[state]});
  const opts=entries=>entries.map(([value,label])=>h('option',{value,text:label}));
  const activeVersion=()=>SpireDrill.enabled();
  const selected=n=>V.values(n).all;

  // A draft may be incomplete (for instance an empty group between edits).
  // Executable records and share codes go through the stricter compiler.
  function safeDraft(root) {
    if(root?.alternatives && !(Array.isArray(root.alternatives) && root.alternatives.length<=3 &&
      root.alternatives.every(p=>Array.isArray(p) && p.length<=4 && p.every(x=>typeof x==='string')))) return false;
    let left=100;
    function check(n,d=0) {
      if (!n || typeof n.kind!=='string' || --left<0 || d>10) return false;
      if (Object.hasOwn(GROUPS,n.kind)) return !n.drill && Array.isArray(n.children) &&
        n.children.length<=100 && n.children.every(c=>check(c,d+1));
      return Object.hasOwn(KINDS,n.kind) && !n.children && typeof n.value==='string' &&
        (n.kind!=='path'||SpireMap.safe(n.route)) &&
        (!Object.hasOwn(n,'scope') || ['atLeast','same','cover'].includes(n.scope) && n.who===0) &&
        (n.kind!=='outcome' || typeof n.source==='string' && Object.hasOwn(V.actions,n.source) &&
          (!n.sources || Array.isArray(n.sources) && n.sources.length<=2 && n.sources.every(s=>typeof s==='string'))) &&
        [1,2,3].includes(n.act) && ['Common','Uncommon','Rare'].includes(n.tier) &&
        [n.from,n.to,n.who].every(Number.isSafeInteger) &&
        (!n.values || V.buckets.every(k=>Array.isArray(n.values[k]) && n.values[k].length<=100 &&
          n.values[k].every(x=>typeof x==='string'))) &&
        (!n.deep || ['opening','ancient'].includes(n.kind) && n.deep.on===n.value && Array.isArray(n.deep.rules) &&
          n.deep.rules.length<=100 && (!n.deep.excluded||Array.isArray(n.deep.excluded)) &&
          n.deep.rules.every(r=>r && typeof r.value==='string' && Object.hasOwn(V.effects.pins,r.field) &&
            (!r.values||V.buckets.every(k=>Array.isArray(r.values[k]) && r.values[k].length<=100 && r.values[k].every(x=>typeof x==='string'))))) &&
        (!n.order || ['eventstatic','event'].includes(n.kind) && ['before','immediately','effectiveK'].includes(n.order.rel)) &&
        (!n.drill || n.kind==='opening' && n.drill.kind==='capsule' && check(n.drill,d+1));
    }
    return root && Object.hasOwn(GROUPS,root.kind) && check(root);
  }
  function validate(tree) {
    const out=new Map();
    try {
      if (!safeDraft(tree)) throw Error('条件最多 100 项、10 层，请检查卡片格式。');
      for (const [k,v] of issues(tree)) out.set(k,v);
      if (out.size) return {problems:out,plan:null};
      const spec=V.capture(tree,partyBody());
      const plan=V.compile(spec,S.version);
      const conflict=plan.advanced?'':V.conflict(plan.filter,plan.party,cat);
      if (conflict) throw Error(conflict);
      if (spec.scenarios.some(s=>s.picks.some(x=>x && (x==='neows_bones'&&!activeVersion() || !openings(plan.party).includes(x))))) {
        throw Error('领取方案在当前队伍中不可用。');
      }
      return {problems:out,plan:{...plan,spec}};
    } catch(e) {
      out.set(tree,e.message||'条件无法转换，请核对目标。');
      return {problems:out,plan:null};
    }
  }

  function install(spec) {
    const decoded=V.compile(spec,S.version);
    const party=sanitizeParty(decoded.party);
    if (!party || !match(partyBody(decoded.party),party)) throw Error('分享码的角色或规则与当前版本不匹配。');
    const old={party:S.party,tree:S.tree};
    try {
      S.party=party; S.tree=decoded.tree;
      const checked=validate(S.tree);
      if (checked.problems.size) throw Error(checked.problems.values().next().value);
      if (!match(checked.plan.filter,decoded.filter)) throw Error('条件未通过一致性校验。');
    } catch(e) {Object.assign(S,old);throw e;}
    active=null;
    const first=rows()[0]?.n;
    if (first) revealStep(stepsFor(first));
  }
  function savedContext(item,party,same) {
    if (same) {
      try {
        const spec=item.spec || (safeDraft(item.filter)?V.capture(item.filter,party):null);
        if (spec) {
          const plan=V.compile(spec,party.version);
          if (match(plan.party,party) && (!item.filter || match(item.filter,plan.filter)))
            return {party,tree:plan.filter,spec,advanced:plan.advanced,bonuses:plan.bonuses,bonusOnly:plan.bonusOnly};
        }
      } catch { /* Keep the seed available without trusting malformed conditions. */ }
    }
    return {party,tree:null};
  }
  async function shareDialog() {
    const text=h('textarea',{rows:5,class:'paste',id:'shareCode',maxlength:87500,
      spellcheck:'false',autocomplete:'off',placeholder:'粘贴以 SL2. 开头的条件分享码'});
    const status=h('p',{class:'hint',role:'status'});
    const error=e=>{status.className='err';status.textContent=e.message||'分享码损坏，请检查内容。';};
    const read=h('button',{class:'primary',text:'载入条件',onclick:async()=>{
      const source=text.value;
      read.disabled=true;
      try {
        const spec=await V.unshare(source,S.version);
        if (!text.isConnected || !$('#modal').open || source!==text.value || controller || S.switching) return;
        install(spec);
        changed(true);closeModal();toast('已载入分享的队伍与筛选条件');
      } catch(e){error(e);} finally {read.disabled=false;}
    }});
    const write=h('button',{text:'复制当前分享码',disabled:!S.plan,onclick:async()=>{
      try {
        const code=await V.share(S.plan.spec);
        if (!text.isConnected || !$('#modal').open) return;
        text.value=code;text.select();
        await copy(code,'已复制条件分享码');
        status.className='hint';status.textContent='已生成，包含当前队伍和所有筛选条件。';
      } catch(e){error(e);}
    }});
    modal('条件分享码',h('div',{class:'form'},
      h('p',{text:'分享当前游戏版本、席位、领取方案与条件。种子、断点、备注和存档不会写入分享码。'}),
      h('label',{},'复制自己的条件，或粘贴队友的分享码',text),status,
      h('div',{class:'row end'},write,read)));
    status.textContent=S.plan?'载入同版本分享码会替换当前队伍与筛选条件。':'修正当前条件后可生成分享码，也可以直接粘贴别人的分享码。';
    text.focus();
  }

  function valueSummary(n) {
    const sets=V.values(n);
    return V.buckets.filter(k=>sets[k].length).map(k=>buckets[k]+' '+sets[k].map(name).join('、')).join(' · ');
  }
  function canBonus(n) {
    let allowed=false;
    function visit(a,ok) {
      if (a===n) allowed=ok;
      if (a.children) a.children.forEach(c=>visit(c,ok && a.kind==='all' && a.mode!=='bonus'));
    }
    visit(S.tree,true);
    return allowed;
  }
  function modeControl(n) {
    const locked=V.effects.stateful(n);
    if (!locked && !canBonus(n) && n.mode!=='bonus') return null;
    return h('div',{class:'mode-controls'},
      h('select',{class:'mode',value:n.mode||'must','aria-label':'必选或加分',disabled:locked,
        onchange:e=>{n.mode=e.target.value;changed();}},
        h('option',{value:'must',text:'必选',disabled:locked}),h('option',{value:'bonus',text:'加分'})),
      n.mode==='bonus'?h('select',{class:'weight',value:String(n.weight||1),'aria-label':'加分权重',
        onchange:e=>{n.weight=Number(e.target.value);changed();}},
        opts([1,2,3,4,5].map(i=>[String(i),'+'+i+' 分']))):null);
  }
  function seatControl(n,set) {
    const options=[['0','任一人'],['-1','全员'],...S.party.players.map((_,i)=>[String(i+1),seatName(i)]),
      ['atLeast','至少 K 人'],['same','同一人'],...(n.deep||n.drill||n.kind==='outcome'?[]:[['cover','跨人互补']])];
    return [h('select',{class:'who','aria-label':'玩家',value:n.scope||String(n.who),onchange:e=>{
      const v=e.target.value;
      if(v!=='cover') delete n.distinct;
      if (['atLeast','same','cover'].includes(v)) {
        n.scope=v;
        if (v==='atLeast') n.min=Math.min(S.party.players.length,n.min||2);
        set({who:0});
      } else {delete n.scope;delete n.min;set({who:Number(v)});}
    }},opts(options)),
      n.scope==='atLeast'?h('label',{class:'min'},'至少',h('input',{type:'number',min:1,max:S.party.players.length,
        value:n.min,'aria-label':'至少几人',onchange:e=>{n.min=clamp(int(e.target.value,1),1,S.party.players.length);changed();}}),'人'):null];
  }
  function branchControl(n,set) {
    return h('select',{class:'outcome-branch','aria-label':'事件分支',value:n.source,
      onchange:e=>{
        const was=V.effects.stateful(n);
        delete n.values;
        delete n.sources;delete n.colorless;
        n.source=e.target.value;
        if(V.effects.stateful(n)) n.mode='bonus';else if(was) delete n.mode;
        set({},true);
      }},
      opts(Object.entries(V.actions).map(([id,a])=>[id,a.label])));
  }
  function toolbar(n,parent) {
    const copyNode=()=>{
      const dup=clone(n);
      parent.children.splice(parent.children.indexOf(n)+1,0,dup);
      if (view==='timeline') active=dup;
      changed();
    };
    return h('div',{class:'card-tools'},tag(V.evidence(n)),modeControl(n),
      h('button',{class:'text',text:'复制',title:'复制条件卡',
        disabled:parent.kind==='not' || countNodes(S.tree)+countNodes(n)>100,onclick:copyNode}),
      h('button',{class:'text',text:'移到组',onclick:()=>move(n,parent)}));
  }
  function move(n,parent) {
    const list=h('div',{class:'move-list'});
    let i=0;
    walk(S.tree,(target,depth,bound)=>{
      if (!target.children || parent===target || target.kind==='not' && target.children.length) return;
      if ((bound || target.kind==='players') && (!KINDS[n.kind].personal || n.mode==='bonus')) return;
      list.append(h('button',{text:(!depth?'最外层':'第 '+(++i)+' 组')+' · '+describe(target),onclick:()=>{
        if (bound || target.kind==='players') {n.who=0;delete n.scope;}
        parent.children.splice(parent.children.indexOf(n),1);
        target.children.push(n);
        prune(parent);
        closeModal();changed();
      }}));
    });
    if (parent.kind!=='not' && countNodes(S.tree)<100) {
      for (const kind of ['any','not','all','players']) {
        if (kind==='players' && (!KINDS[n.kind].personal || parent.kind==='players' || n.mode==='bonus')) continue;
        if (n.mode==='bonus' && kind!=='all') continue;
        list.append(h('button',{text:'新建「'+GROUPS[kind].label+'」组',onclick:()=>{
          if(kind==='players'){n.who=0;delete n.scope;}
          parent.children.splice(parent.children.indexOf(n),1,group(kind,[n]));
          closeModal();changeView('logic');changed();
        }}));
      }
    }
    if (!list.childElementCount) list.append(h('p',{text:'没有合适的组，请在逻辑视图中创建一个。'}));
    modal('移动条件',list);
  }
  function prune(n) {
    if (!n || n===S.tree || n.children?.length!==0) return;
    let parent;
    walk(S.tree,(x,_d,_b,p)=>{if(x===n)parent=p;});
    if (parent) {parent.children.splice(parent.children.indexOf(n),1);prune(parent);}
  }

  function multiPicker(n,bound,bucket,custom=null) {
    const list=custom?[custom]:choiceGroups(n,bound), temp=clone(n);
    const input=h('input',{class:'filter',type:'search',placeholder:'搜索中文名或 ID',spellcheck:'false',autocomplete:'off'});
    const toggle=h('div',{class:'segments buckets',role:'group','aria-label':'目标规则'});
    const panel=h('div',{class:'pickerlist'});
    const line=h('div',{class:'chosen'});
    const done=h('button',{class:'primary',text:'完成',onclick:()=>{
      if ((n.deep||n.order) && (V.flat(temp).length!==1||V.values(temp).all[0]!==n.value))
        return toast('先移除下钻或相对顺序，再修改来源。',true);
      if (n.drill && !canDrill(temp)) return toast('请先移除扭蛋子项，再更换或排除父项。',true);
      n.value=temp.value;
      if (temp.values) n.values=temp.values;else delete n.values;
      closeModal();changed();
    }});
    function draw() {
      const sets=V.values(temp);
      const query=input.value.trim().toLowerCase();
      toggle.replaceChildren(...V.buckets.map(k=>h('button',{class:bucket===k?'on':'',dataset:{bucket:k},
        'aria-pressed':String(bucket===k),text:buckets[k]+' '+sets[k].length,
        onclick:()=>{bucket=k;draw();}})));
      line.replaceChildren(...V.buckets.flatMap(k=>sets[k].map(id=>h('button',{class:'pin '+k,
        'aria-label':'移除'+buckets[k]+name(id),text:buckets[k]+' '+name(id)+' ×',
        onclick:()=>{V.selection(temp,k,id,true);draw();}}))));
      const parts=[];
      for (const g of list) {
        const items=g.items.filter(id=>!query||id.toLowerCase().includes(query)||name(id).toLowerCase().includes(query));
        if (!items.length) continue;
        parts.push(h('section',{},h('h4',{text:g.label+' · '+items.length}),h('div',{class:'chips'},items.map(id=>{
          const present=V.buckets.find(k=>sets[k].includes(id));
          const note=custom?'':n.kind==='opening'?openingTag(id):eventHint({...n,value:id},S.party.players.length,cat.data.event_rules);
          return h('button',{title:id,class:'chip'+(present?' on '+present:''),'aria-pressed':String(!!present),onclick:()=>{
            V.selection(temp,bucket,id,bucket===present);draw();
          }},(present?buckets[present]+' · ':'')+name(id),note?h('small',{text:note}):null);
        }))));
      }
      panel.replaceChildren(...(parts.length?parts:[h('p',{class:'empty',text:'当前队伍、位置或版本没有这个目标。'})]));
      done.disabled=V.flat(temp).length===0;
    }
    draw();
    input.oninput=draw;
    modal('选择'+(custom?.label||KINDS[n.kind].label),h('div',{class:'picker multiple'},toggle,input,line,panel,
      h('div',{class:'row'},h('small',{text:'点击移动目标，再次点击取消。'}),done)));
    input.focus();
  }
  function targetControls(n,bound) {
    if (n.deep||n.order) return null;
    const set=V.values(n);
    return h('div',{class:'target-controls'},
      h('div',{class:'target-buttons'},V.buckets.map(k=>h('button',{class:'bucket '+k,
        dataset:{bucket:k},text:buckets[k]+(set[k].length?' '+set[k].length:' ＋'),onclick:()=>multiPicker(n,bound,k)}))),
      n.values?h('div',{class:'chosen'},V.buckets.flatMap(k=>set[k].map(id=>h('button',{
        class:'pin '+k,title:'移除'+name(id),text:buckets[k]+' '+name(id)+' ×',onclick:()=>{
          if (n.drill && selected(n).includes(id)) return toast('请先移除扭蛋子项。',true);
          V.selection(n,k,id,true);changed();
        }})))):null);
  }
  const canDrill=n=>n.kind==='opening' && selected(n).length===1 && ['large_capsule','small_capsule'].includes(selected(n)[0]);
  function extras(n,bound) {
    const items=[];
    const note=(text,kind='hint')=>items.push(h('p',{class:kind,text}));
    if (n.mode==='bonus') note('只在返回结果里按权重加分，不影响哪些种子通过。');
    if (n.scope==='cover') {
      note('不同玩家可分别命中目标。');
      if(activeVersion()) items.push(h('label',{class:'receive'},h('input',{type:'checkbox',checked:n.distinct,
        onchange:e=>{n.distinct=e.target.checked;changed();}}),'每个必选目标交给不同玩家'));
    }
    if (n.scope==='same') note('这张卡上的所有目标由同一人完成。跨卡绑定请在逻辑视图中创建同一人组。');
    items.push(...SpireDrill.controls(n));
    if (n.kind==='opening') {
      const pick=selected(n).length===1 && selected(n)[0];
      const positions=S.party.players.map((_,i)=>i).filter(i=>n.who===-1 || n.who===i+1 || S.party.players.length===1);
      if (pick && (pick!=='neows_bones'||activeVersion()) && !bound && n.mode!=='bonus') {
        const exact=positions.length && !n.scope;
        const checked=exact && positions.every(i=>S.party.picks[i]===pick);
        items.push(h('label',{class:'receive'},h('input',{type:'checkbox',checked:!!checked,disabled:!exact,
          onchange:e=>{for(const i of positions) S.party.picks[i]=e.target.checked?pick:'';changed(true);}}),
          '领取并推算后续',h('small',{text:!exact?'先指定席位或全员':'同步到队伍的领取设置'})));
      }
      if (activeVersion() && (n.take || pick && n.scope!=='cover' && (n.mode==='bonus'||S.tree.alternatives?.length))) {
        items.push(h('label',{class:'receive'},h('input',{type:'checkbox',checked:n.take,
          onchange:e=>{if(e.target.checked)n.take=true;else delete n.take;changed();}}),
          '要求本方案实际领取',h('small',{text:'在队伍中配置备选方案'})));
      }
      if (!activeVersion() && V.flat(n).includes('neows_bones')) {
        note('涅奥骨骰可查出现。实际领取、两件遗物与附带诅咒需要新版引擎。','reserved-note');
      }
      if (canDrill(n)) {
        const large=selected(n)[0]==='large_capsule';
        if (cat.detailed_rewards) {
          note((large?'巨大扭蛋最多开出两件不同遗物，顺序不限。':'小型扭蛋只开出一件遗物。')+
            '实际领取后，转经轮、白兽雕像和紫水晶茄子会改变战斗奖励。');
          if (!n.drill) items.push(h('button',{class:'text add-child',text:'＋ 指定扭蛋内的遗物',
            disabled:n.scope==='cover'||countNodes(S.tree)>=100,onclick:()=>{
              const child=leaf('capsule','');
              const ids=choices({...child,who:n.who},bound);
              child.value=ids.includes('PrayerWheel')?'PrayerWheel':ids[0]||'';
              n.drill=child;changed();
            }}));
        } else note('当前版本不支持预测扭蛋内容。','reserved-note');
      }
    }
    if (n.drill) items.push(h('div',{class:'child-card'},renderLeaf(n.drill,n,true)));
    if (KINDS[n.kind].market && cat.data.merchant) {
      items.push(h('label',{class:'time-select'},'首店前普通战',h('select',{value:String(S.party.shop_after??1),
        'aria-label':'首店前普通战',onchange:e=>{S.party.shop_after=Number(e.target.value);changed(true);}},
        opts([0,1,2,3].map(i=>[String(i),i+' 场']))),h('small',{text:'适用于所有首店条件'})));
    }
    if (['eventstatic','event'].includes(n.kind) && activeVersion()) {
      const targets=Object.keys(V.actions).filter(x=>V.flat(n).includes(x.split('.')[0]));
      if (n.act===1) for (const source of targets) {
        items.push(h('button',{class:'text more-outcome',text:'＋ '+V.actions[source].label+(V.actions[source].stream==='stateful'?' · 仅加分':' · 查结果'),
          onclick:()=>add('outcome',1,source)}));
      }
      note('顺位只表示候选队列中的先后。按总层数核对进房门槛，实际问号房可能跳过前序事件。');
    }
    return items;
  }

  function rows() {
    const list=[];
    let sequence=0;
    function visit(n,parent,bound,path,bonus=0) {
      if (!n.children) {list.push({n,parent,bound,path,bonus});return;}
      const label=n.kind==='all' && n.mode!=='bonus'?null:
        (n.kind==='players'?'同一人 ≥'+n.min:GROUPS[n.kind].label)+' #'+(++sequence)+(n.mode==='bonus'?' 加分':'');
      for (const c of n.children) visit(c,n,bound||n.kind==='players',label?[...path,label]:path,
        n.mode==='bonus'?(n.weight||1):bonus);
    }
    visit(S.tree,null,false,[]);
    return list;
  }
  function revealStep(step) {
    focusStep=step;
    if (small.matches) {openSteps.clear();$('#teamShell').open=false;}
    openSteps.add(step);
  }
  function add(kind,act,source) {
    if (countNodes(S.tree)>=99) return toast('条件最多 100 项。',true);
    const n=leaf(kind,'',{act:KINDS[kind].act?act:1});
    if (KINDS[kind].market) n.to=KINDS[kind].max();
    if (['card','potion','gold'].includes(kind)) n.to=3;
    if(kind==='path')n.route=SpirePath.defaults(act===4?0:act);
    if (kind==='outcome') {n.source=source||'WhisperingHollow.GOLD';if(V.effects.stateful(n)) n.mode='bonus';}
    const list=choices(n,false);
    n.value=kind==='opening' && list.includes('silken_tress')?'silken_tress':list[0]||'';
    if (!n.value) return toast('当前队伍或版本没有该项数据。',true);
    if (S.tree.kind!=='all') S.tree=group('all',[S.tree]);
    S.tree.children.push(n);
    active=n;
    revealStep(stepsFor(n));
    changed();
    scrollCard();
  }
  function scrollCard() {
    if (!small.matches) requestAnimationFrame(()=>$('.time-card.editing')?.scrollIntoView({block:'nearest'}));
  }
  function setActive(n) {
    active=n===active?null:n;
    if (active) revealStep(stepsFor(active));
    render();scrollCard();
  }
  function closeCard() {
    active=null;
    if ($('#mobileCard').open) $('#mobileCard').close();
    render();
  }
  function changeView(next) {
    active=null;view=next;store.set('view',view);
    if (next==='logic') $('#teamShell').open=true;
    else if (small.matches) $('#teamShell').open=false;
    render();
  }

  function stageChoices(i) {
    const event=cat.data.event_rules?'eventstatic':'event';
    return [
      ['opening','capsule'],
      ['map','path','boss',event,'enemy','elite','card','potion','gold','shopcard','shoprelic','shoppotion','chest'],
      ['ancient','path','boss',event,'enemy','elite','chest'],
      ['ancient','path','boss',event,'enemy','elite','chest'],
      ['path','shop','relic','outcome']
    ][i];
  }
  function card({n,parent,bound,path,bonus}) {
    const editing=active===n && !small.matches;
    const err=problems.get(n)||problems.get(n.drill);
    const sub=V.flat(n).map(name);
    const label=n.kind==='path'?SpirePath.describe(n.route):n.values?valueSummary(n):sub[0]||'选择目标';
    const parts=[...path,whoText(n,bound),short[n.kind],n.order?'':rangeText(n)];
    if (n.max_price) parts.push('≤ '+n.max_price+' 金');
    if (n.on_sale) parts.push('打折');
    const hint=n.kind==='eventstatic'||n.kind==='event'?eventHint(n,S.party.players.length,cat.data.event_rules,
      candidateScope(n).ancient):'';
    return h('div',{class:'time-card'+(editing?' editing':'')+(err?' invalid':''),dataset:{kind:n.kind}},
      h('div',{class:'time-card-head'},h('button',{class:'card-open','aria-expanded':String(editing),onclick:()=>setActive(n)},
        h('span',{class:'card-text'},h('small',{text:parts.filter(Boolean).join(' · ')}),
          h('strong',{text:label}),n.drill?h('small',{text:'↳ '+valueSummary(n.drill)}):null,
          SpireDrill.summary(n)?h('small',{text:'↳ '+SpireDrill.summary(n)}):null),
        h('span',{class:'mode-text'+(bonus || n.mode==='bonus'?' bonus':''),
          text:bonus?'整组 +'+bonus:n.mode==='bonus'?'加分 +'+(n.weight||1):'必选'}),
        tag(V.evidence(n)),h('span',{class:'arrow','aria-hidden':'true',text:editing?'⌃':'⌄'})),
        !editing?h('button',{class:'icon ghost remove-card','aria-label':'删除'+short[n.kind],text:'×',
          onclick:()=>{remove(n,parent);}}):null),
      !editing && (err||hint) ? h('p',{class:err?'err':'event-hint',text:err||hint}):null,
      editing?renderLeaf(n,parent,bound):null);
  }
  function stage(label,i,items) {
    const chips=stageChoices(i).map(kind=>{
      const existing=kind==='path'&&rows().find(x=>x.n.kind==='path');
      if(existing&&cat.route_maps)return h('button',{class:'add-kind',dataset:{edit:'path'},text:'编辑同一路线',onclick:()=>{revealStep(stepsFor(existing.n));setActive(existing.n);}});
      const ok=kindAvailable(kind,leaf(kind,'',{act:i||1}),false);
      return h('button',{class:'add-kind',disabled:!ok,dataset:{add:kind},text:'＋ '+short[kind],
        title:ok?'添加'+KINDS[kind].label:'此版本无数据',onclick:()=>add(kind,i)});
    });
    const desc=['','区域、战斗、事件与首店','先古、首领与事件','先古、首领与事件','商店顺序与遗物袋'];
    const reserved=['骨骰实领、变牌和选牌组',cat.route_maps?'精英与首领奖励':'指定楼层、精英与首领奖励','先古三选一与牌组要求','先古三选一与牌组要求','可交易件数与跨房间经济'];
    const section=h('details',{class:'stage',dataset:{stage:i},open:openSteps.has(i)},
      h('summary',{},h('b',{class:'step-index',text:number(i)}),h('strong',{text:label}),
        h('span',{class:'step-hint',text:items.length?items.length+' 张卡':desc[i]||'选项与扭蛋'}),
        items.some(x=>problems.has(x.n)||problems.has(x.n.drill))?h('b',{class:'alert-mark',text:'!'}):null),
      h('div',{class:'stage-content'},items.map(card),
        h('div',{class:'add-row'},chips),
        activeVersion() && [0,2,3].includes(i)?null:h('div',{class:'reserved'},tag('reserved'),h('span',{text:reserved[i]}))));
    section.addEventListener('toggle',()=>{
      if (!section.isConnected || section.open===openSteps.has(i)) return;
      if (section.open) {
        revealStep(i);
        if (small.matches) for (const other of $$('.stage[open]')) if (other!==section) other.open=false;
      } else {
        openSteps.delete(i);
        if (active && stepsFor(active)===i) active=null;
      }
    });
    return section;
  }
  function render() {
    const timeline=view==='timeline',list=rows();
    const dialog=$('#mobileCard');
    const current=list.find(x=>x.n===active);
    if (!current || !timeline) active=null;
    if (active && !openSteps.has(stepsFor(active))) revealStep(stepsFor(active));
    const p=S.party;
    const picks=p.picks.filter(Boolean).length;
    const shortHero={Ironclad:'铁甲',Silent:'静默',Defect:'故障',Regent:'储君',Necrobinder:'亡灵',Fool:'愚者'};
    const suffix=' · A'+p.ascension+(S.tree.alternatives?.length?' · '+(S.tree.alternatives.length+1)+' 套方案':picks?' · 已领 '+picks+' 席':'');
    $('#teamLine').textContent=p.players.map(id=>small.matches?shortHero[id]||name(id):name(id)).join(' / ')+suffix;
    $('#teamLine').title=p.players.map(id=>name(id)).join(' / ')+suffix+' · '+unlockLabel(p);
    $('#nodeCount').textContent=list.length+' 张卡'+(S.plan?.bonuses.length?' · '+S.plan.bonuses.length+' 项加分':'');
    const warn=$('#specError');
    warn.hidden=!problems.size;
    warn.textContent=problems.size?problems.values().next().value:'';
    $('#conditions').dataset.view=view;
    for (const key of views) {
      const el=$('#'+key+'View');
      el.classList.toggle('on',key===view);el.setAttribute('aria-pressed',String(key===view));
    }
    const tree=$('#tree');
    if (timeline) {
      const tips=[];
      if (S.tree.kind!=='all' || S.tree.children.some(x=>x.children))
        tips.push(h('p',{class:'hint',text:'按阶段排列，保留原有组合关系。新增卡片默认加入最外层的全部满足组。'}));
      if (S.plan?.bonusOnly) tips.push(h('p',{class:'event-hint',text:'当前没有必选条件。将在普通候选中按加分排序。'}));
      if (!list.length && S.tree.children.length)
        tips.push(h('button',{class:'text',text:'前往逻辑视图修正空组合',onclick:()=>changeView('logic')}));
      tree.replaceChildren(...tips,h('div',{class:'timeline'},stages.map((label,i)=>stage(label,i,list.filter(x=>stepsFor(x.n)===i)))));
    } else tree.replaceChildren(renderNode(S.tree,null,false,0));
    if (active && small.matches) {
      const {n,parent,bound}=current;
      $('#mobileCardTitle').textContent=stages[stepsFor(n)]+' › '+short[n.kind];
      $('#mobileForm').replaceChildren(renderLeaf(n,parent,bound));
      if (!dialog.open) {dialog.showModal();$('#mobileForm').scrollTop=0;}
    } else if (dialog.open) dialog.close();
    difficulty();
  }
  function difficulty() {
    const box=$('#difficulty');
    const estimate=S.run && S.plan && sameQuery(S.run)?S.run.session.estimated:0;
    const level=estimate?clamp(Math.ceil(Math.log10(estimate+1)),1,8):0;
    const status=estimate?'约 1 / '+wan(estimate):'搜索后估算';
    const hints=estimate?S.run.session.bottlenecks||[]:[];
    const token=JSON.stringify([status,hints,S.run?.taskId]);
    if (box.dataset.label===token) return;
    box.dataset.label=token;
    const rows=hints.flatMap(({path,without})=>{
      const n=path.split('.').slice(1).reduce((node,k)=>node?.children?.[+k-1],S.tree);
      if(!n||n.children||n.mode==='bonus'||!KINDS[n.kind]||without>=estimate)return [];
      const desc=[short[n.kind],valueSummary(n),SpireDrill.summary(n)].filter(Boolean).join(' · ');
      const tip=V.values(n).all.length>1?'将部分必选目标改为任一':n.order?'放宽事件顺序':
        n.deep?'减少下钻目标或改为加分':KINDS[n.kind].max(n,S.party)>n.to-n.from+1?'扩大位置范围':'移到全部满足组后改为加分';
      return [{desc,tip,without,factor:estimate/without}];
    });
    $('#relax').hidden=!rows.length;
    if(rows.length) {
      $('#relaxFactor').textContent='约 ×'+rows[0].factor.toLocaleString('zh-CN',{maximumFractionDigits:1});
      $('#relaxItems').replaceChildren(...rows.map(row=>h('div',{},h('b',{text:row.desc}),
        h('small',{text:'移除后约 '+wan(row.without)+' 颗 · 可尝试'+row.tip}))));
    }
    box.replaceChildren(h('span',{class:'meter','aria-hidden':'true'},
      Array.from({length:8},(_,i)=>h('i',{class:i<level?'on':''}))),h('small',{text:status}));
    box.title='所需种子数按必选条件粗估，实际结果受条件相关性影响。';
  }

  function rerank(run) {
    if (!S.plan || run.busy || run.detached || run.status==='running' ||
        !match(run.query.party,partyBody()) || !match(run.tree,S.plan.filter)) return false;
    if (useSpec(run) || useSpec(S.plan)) {
      // With multiple scenarios, changing weights may change the winning
      // scenario. A local rerank is sound only with identical single-scene checks.
      const flatten=spec=>JSON.stringify(spec,(key,val)=>key==='weight'?undefined:val);
      if (S.plan.spec.scenarios.length>1 || flatten(run.spec)!==flatten(S.plan.spec)) return false;
      for (const row of run.results) {
        for (const r of [row,expanded.get(row)]) {
          if (!r?.scenario) continue;
          r.score=V.score(S.plan.bonuses,r,seatMatch).score;
          if(r.explain) r.explain.score=r.score;
        }
      }
    }
    run.advanced=S.plan.advanced;
    run.spec=clone(S.plan.spec);
    run.bonuses=clone(S.plan.bonuses);
    run.bonusOnly=S.plan.bonusOnly;
    if (run.origin && run.next && tasks && !tasks.busy(run.taskId) && !(tasks.latest(run.taskId)?.rev>run.rev)) checkpoint(run,true);
    return true;
  }
  const points=(ctx,r)=>V.score(ctx.bonuses,expanded.get(r)||r,seatMatch);
  function sorted(ctx) {
    if (!ctx.bonuses?.length) return ctx.results;
    return ctx.results.map(row=>({row,score:points(ctx,row).score}))
      .sort((x,y)=>y.score-x.score || (x.row.seed<y.row.seed?-1:x.row.seed>y.row.seed?1:0)).map(x=>x.row);
  }
  function drawRanking(ctx) {
    const list=$('#results');
    if (list) list.replaceChildren(...sorted(ctx).map(r=>resultCard(r,ctx)));
  }
  function scoreLine(ctx,row,detail=false) {
    if (!ctx.bonuses?.length) return null;
    const result=points(ctx,row);
    const unresolved=result.unknown.length;
    const label=b=>GROUPS[b.node.kind]?describeFilter(b.node,false,ctx.party):describe(b.node,false,ctx.party);
    return h('div',{class:'scoreline',dataset:{score:result.score}},
      h('b',{text:'加分 +'+result.score}),h('span',{text:'命中 '+result.bonusHits.length+' / '+ctx.bonuses.length}),
      unresolved?h('span',{text:unresolved+' 项未知 · 暂计 0 分'}):null,
      detail?h('ul',{},result.bonusHits.map(b=>h('li',{text:'+'+b.weight+' · '+label(b)})),
        result.unknown.map(b=>h('li',{text:'未知 · '+label(b)})),
        result.misses.map(b=>h('li',{text:'未命中 · '+label(b)}))):null);
  }
  function bind() {
    const saved=store.get('view','timeline');
    if (views.includes(saved)) view=saved;
    if (small.matches) openSteps.delete(1);
    $('#teamShell').open=view==='logic';
    for(const key of views) $('#'+key+'View').onclick=()=>changeView(key);
    $('#shareSpec').onclick=shareDialog;
    $('#closeCard').onclick=closeCard;
    $('#finishCard').onclick=closeCard;
    $('#mobileCard').addEventListener('cancel',e=>{e.preventDefault();closeCard();});
    $('#teamShell').addEventListener('toggle',()=>{
      if (small.matches && $('#teamShell').open && view==='timeline') {
        openSteps.clear();
        for (const other of $$('.stage[open]')) other.open=false;
      }
    });
    small.addEventListener('change',()=>{
      // Shrinking a result/inspection page must not reopen a stale editor.
      if (small.matches && !$('#mobileCard').open && !document.activeElement?.closest('.time-card.editing')) active=null;
      if (small.matches && view==='timeline') revealStep(active?stepsFor(active):focusStep);
      if (S.tree) render();
    });
  }
  return {safeDraft,validate,install,revealStep,savedContext,canBonus,modeControl,seatControl,branchControl,toolbar,prune,
    valueSummary,multiPicker,targetControls,extras,rerank,sorted,drawRanking,scoreLine,difficulty,bind,render};
})();
