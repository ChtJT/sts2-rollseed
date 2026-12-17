'use strict';
// The UI and share format can represent more than a v1 search. Unsupported
// mandatory fields must never disappear while compiling or importing a query.
const SpireSpec = (() => {
  const cards = {
    opening:'neow', capsule:'capsule', card:'combat', potion:'combat', gold:'combat',
    shopcard:'shop', shoprelic:'shop', shoppotion:'shop', shop:'shop', relic:'relicBag',
    map:'map', ancient:'ancient', boss:'boss', event:'event', eventstatic:'event',
    outcome:'eventOutcome', chest:'chest', elite:'elite', enemy:'enemy'
  };
  const groups = ['all','any','not','players'];
  const personal = new Set(['opening','capsule','card','potion','gold','shopcard','shoprelic','shoppotion','shop','relic','outcome']);
  const E=typeof module!=='undefined' && module.exports?require('./effects.js'):SpireEffects;
  const P=typeof module!=='undefined' && module.exports?require('./path.js'):SpirePath;
  const actions=E.actions;
  const buckets=['all','any','none'];
  const group=(kind,children,min=1)=>({kind,children,min});
  const object=x=>!!x && typeof x==='object' && !Array.isArray(x);
  const count=(v,min,max)=>Number.isSafeInteger(v) && min<=v && v<=max;
  const id=x=>typeof x==='string' && /^[A-Za-z0-9_.]{1,96}$/.test(x);
  const need=(ok,msg='条件格式不正确，请检查分享码。')=>{ if (!ok) throw new Error(msg); };
  const fields=(x,list)=>need(object(x) && Object.keys(x).every(k=>list.includes(k)),
    '存在无法识别的选项，需要新版引擎。');
  const evidence=n=>n.kind==='path'?'gated':E.evidence(n);
  const values=n=>n.values || {all:n.value?[n.value]:[],any:[],none:[]};
  const flat=n=>buckets.flatMap(k=>values(n)[k]);
  function selection(n,bucket,value,remove=false) {
    need(buckets.includes(bucket) && id(value));
    const next={};
    for (const k of buckets) next[k]=values(n)[k].filter(x=>x!==value);
    if (!remove) next[bucket].push(value);
    n.values=next;
    n.value=flat(n)[0]||'';
    if (next.all.length===1 && !next.none.length && !next.any.length) delete n.values;
  }
  function encodeSeat(n) {
    if (n.scope==='atLeast') return {mode:n.scope,k:n.min};
    if (n.scope==='cover' || n.scope==='same') return {mode:n.scope,...(n.scope==='cover' && n.distinct?{distinct:true}:{})};
    if (n.who>0) return {mode:'seat',list:[n.who]};
    return {mode:n.who===-1?'all':'any'};
  }
  function encodeNode(n) {
    const base={mode:n.mode||'must',weight:n.weight??1};
    if (groups.includes(n.kind)) {
      const g={...base,op:n.kind==='players'?'seats':n.kind,children:n.children.map(encodeNode)};
      if (n.kind==='players') g.seats={mode:'atLeast',k:n.min};
      return g;
    }
    if(n.kind==='path') return {card:'path',...JSON.parse(JSON.stringify(n.route)),...base};
    const slot=values(n);
    const a={...base,card:cards[n.kind],kind:n.kind,who:encodeSeat(n),act:n.act??1,
      slots:{value:{all:[...slot.all],any:[...slot.any],none:[...slot.none]}},
      position:{from:n.from??1,to:n.to??1},evidence:evidence(n)};
    if (n.kind==='event' || n.kind==='eventstatic') a.position.basis=n.kind==='event'?'raw':'effective';
    if (n.kind==='relic') a.tier=n.tier;
    if (n.max_price || n.on_sale) a.slots.price={...(n.max_price?{max:n.max_price}:{}),...(n.on_sale?{sale:true}:{})};
    if (n.kind==='outcome') {
      [a.event,a.branch]=(n.source||'').split('.');
      if(n.sources) a.sources=n.sources.slice();
      if(n.colorless!=null) a.colorless=n.colorless;
    }
    if(n.take) a.take=true;
    if (n.drill) a.children=[encodeNode(n.drill)];
    return E.encode(n,a);
  }
  function capture(tree,party) {
    const {picks,...team}=party;
    return {schema:2,party:JSON.parse(JSON.stringify(team)),scenarios:[picks||team.players.map(()=>''),...(tree.alternatives||[])].map(arr=>({picks:[...arr]})),
      root:encodeNode(tree),rank:{by:'bonus',tiebreak:'seed'}};
  }

  function restore(spec,version) {
    fields(spec,['schema','party','scenarios','root','rank']);
    need(spec.schema===2,'仅支持 SL2 分享码。');
    const p=spec.party;
    fields(p,['version','players','ascension','card_unlocks','shop_after']);
    need(id(p.version) && (!version || p.version===version),'规则版本不符，请先切换游戏版本。');
    need(Array.isArray(p.players) && count(p.players.length,1,4) && p.players.every(id) && count(p.ascension,0,10));
    const size=p.players.length;
    if (Object.hasOwn(p,'shop_after')) need(count(p.shop_after,0,3));
    if (Object.hasOwn(p,'card_unlocks')) need(Array.isArray(p.card_unlocks) && p.card_unlocks.length===size && p.card_unlocks.every(n=>count(n,0,3)));
    const beta=p.version==='0.115.0';
    need(Array.isArray(spec.scenarios) && count(spec.scenarios.length,1,beta?4:1),'此版本不支持该数量的领取方案。');
    const scenes=spec.scenarios.map(s=>{
      fields(s,['picks']);
      need(Array.isArray(s.picks) && s.picks.length===size && s.picks.every(x=>x===''||id(x)));
      need(beta||!s.picks.includes('neows_bones'),'骨骰领取仅支持 0.115.0。');
      return s.picks.slice();
    });
    need(new Set(scenes.map(p=>p.join('/'))).size===scenes.length,'各套领取方案不能完全相同。');
    const [picks,...alternatives]=scenes;
    fields(spec.rank,['by','tiebreak']);
    need(spec.rank.by==='bonus' && spec.rank.tiebreak==='seed');
    let nodes=0,items=0,paths=0;
    function decode(x,depth=0,bound=false) {
      need(object(x) && depth<=10 && ++nodes<=100,'条件最多 100 项、10 层。');
      const mode=x.mode??'must',weight=x.weight??1;
      need(['must','bonus'].includes(mode) && count(weight,1,5));
      const base={...(mode==='bonus'?{mode}:{}),...(weight!==1?{weight}:{})};
      if (Object.hasOwn(x,'op')) {
        fields(x,['op','children','mode','weight','seats']);
        need(['all','any','not','seats'].includes(x.op) && Array.isArray(x.children) && count(x.children.length,1,99));
        need(x.op!=='not' || x.children.length===1);
        const seats=x.op==='seats';
        if (seats) {
          fields(x.seats,['mode','k']);
          need(!bound && ['atLeast','same'].includes(x.seats.mode) &&
            (x.seats.mode==='same' ? (x.seats.k??1)===1 : count(x.seats.k,1,size)),'同一人组合的席位条件无效。');
        } else need(!Object.hasOwn(x,'seats'));
        return {...group(seats?'players':x.op,x.children.map(c=>decode(c,depth+1,bound||seats)),seats?x.seats.k??1:1),...base};
      }
      if(x.card==='path') {
        need(!bound&&beta&&++paths===1,'v0.115.0 的路线条件适用于全队。请把所有房间目标合在一张卡内。');
        const route={...x};
        for(const k of ['mode','weight','card'])delete route[k];
        P.validate(route,p);
        return {kind:'path',value:'Route',route:JSON.parse(JSON.stringify(route)),act:1,from:1,to:1,tier:'Common',who:0,...base};
      }
      const raw=x;
      const {x:baseCard,deep,order}=E.unpack(x,p.version,(n,v)=>{
        nodes+=n;items+=v;
        need(nodes<=100 && items<=100 && depth+(x.slots?.value?.all?.[0]==='neows_bones'?2:n)<=10,
          '下钻后条件最多 100 项、10 层。');
      });
      x=baseCard;
      fields(x,['card','kind','who','act','mode','weight','slots','position','evidence','tier','event','branch','children','sources','colorless','take']);
      const kind=x.kind;
      need(typeof kind==='string');
      need(Object.hasOwn(cards,kind) && x.card===cards[kind] && count(x.act,1,3),'该下钻条件需要新版引擎。');
      need(x.act===1 || ['ancient','boss','event','eventstatic','chest','elite','enemy'].includes(kind),
        '这个条件只能按开局或第一幕计算。');
      need(x.evidence===evidence(x),'证据等级与当前条件不一致。');
      if (kind==='outcome') {
        need((mode==='bonus' || !E.stateful(x)) && beta && id(x.event) && id(x.branch) && Object.hasOwn(actions,x.event+'.'+x.branch),
          '依赖路线状态的事件结果只可作为加分项。');
      } else need(!Object.hasOwn(x,'branch') && !Object.hasOwn(x,'event'));
      if ('sources' in x || 'colorless' in x) {
        const b=actions[x.event+'.'+x.branch];
        need(kind==='outcome' && b?.stream==='E' && b.slot==='cards' && x.event!=='TrashHeap');
        if('sources' in x) need(Array.isArray(x.sources) && x.sources.length===b.count &&
          x.sources.every(k=>id(k)||k==='STRIKE_*'||k==='DEFEND_*'),'变牌按顺序选择每张原牌。');
        if('colorless' in x) need(count(x.colorless,0,5));
      }
      const w=x.who;
      fields(w,['mode','list','k','distinct']);
      need(['any','all','seat','atLeast','same','cover'].includes(w.mode) &&
        (!bound && (personal.has(kind)||deep) || w.mode==='any') &&
        (!Object.hasOwn(w,'distinct') || w.distinct===false || beta && w.mode==='cover' && w.distinct===true) &&
        (!(deep||kind==='outcome') || w.mode!=='cover'),'此条件无法使用当前席位范围。');
      if (w.mode==='seat') need(Array.isArray(w.list) && w.list.length===1 && count(w.list[0],1,size));
      else need(!Object.hasOwn(w,'list'));
      if (w.mode==='atLeast') need(count(w.k,1,size));
      else need(!Object.hasOwn(w,'k'));
      fields(x.position,['from','to','basis']);
      const {from,to,basis}=x.position;
      need(count(from,1,10000) && count(to,from,10000));
      if (['opening','capsule','ancient','boss','map','chest','outcome'].includes(kind)) need(to===1);
      if (['card','gold','potion','shoprelic','shoppotion'].includes(kind)) need(to<=3);
      if (kind==='shopcard') need(to<=7);
      if (kind==='elite') need(to<=15);
      need(basis===(kind==='event'?'raw':kind==='eventstatic'?'effective':undefined),'事件顺位口径不一致。');
      if (kind==='relic') need(['Common','Uncommon','Rare'].includes(x.tier));
      else need(!Object.hasOwn(x,'tier'));
      fields(x.slots,['value','price']);
      const slot=x.slots.value;
      fields(slot,buckets);
      for (const k of buckets) {
        need(Array.isArray(slot[k]) && slot[k].every(id));
        items+=slot[k].length;
      }
      const picked=buckets.flatMap(k=>slot[k]);
      need(picked.length && items<=100 && new Set(picked).size===picked.length,
        '每张卡至少选一个目标，不能把同一目标放在多个选项中。目标总数最多 100。');
      const node={kind,value:picked[0],act:x.act,tier:x.tier||'Common',from,to,...base,
        who:w.mode==='all'?-1:w.mode==='seat'?w.list[0]:0};
      if ('take' in x) {
        need(beta && x.take===true && kind==='opening' && picked.length===1 && slot.all.length===1 &&
          w.mode!=='cover' && scenes.some(s=>s.includes(node.value)),'请在至少一套方案中指定领取该开局遗物。');
        node.take=true;
      }
      if (kind==='outcome') {
        node.source=x.event+'.'+x.branch;
        if(x.sources) node.sources=x.sources.slice();
        if(x.colorless!=null) node.colorless=x.colorless;
      }
      if (w.mode==='atLeast') node.min=w.k;
      if (w.distinct) {
        need(slot.all.length<=size && !slot.any.length && !slot.none.length && !x.children,
          '跨人互补指定不同玩家时，只能选择不超过队伍人数的必选目标。');
        node.distinct=true;
      }
      if (['atLeast','cover','same'].includes(w.mode)) node.scope=w.mode;
      if (slot.all.length!==1 || picked.length!==1) node.values={all:slot.all.slice(),any:slot.any.slice(),none:slot.none.slice()};
      if (Object.hasOwn(x.slots,'price')) {
        const price=x.slots.price;
        fields(price,['max','sale']);
        need(['shopcard','shoprelic','shoppotion'].includes(kind));
        if ('max' in price) {need(count(price.max,1,999));node.max_price=price.max;}
        if ('sale' in price) {need(kind==='shopcard' && price.sale===true);node.on_sale=true;}
      }
      if (Object.hasOwn(x,'children')) {
        need(kind==='opening' && x.children?.length===1 && Array.isArray(x.children) &&
          slot.all.length===1 && ['large_capsule','small_capsule'].includes(slot.all[0]),'只有指定扭蛋可下钻遗物，其他子项需要新版引擎。');
        node.drill=decode(x.children[0],depth+1,true);
        need(node.drill.kind==='capsule' && !node.drill.mode,'扭蛋子项须跟随开局卡的席位与必选设置。');
      }
      if (deep) node.deep=deep;
      if (order) node.order=order;
      if (deep||order) need(E.same(encodeNode(node),raw),'条件含有无法保留的参数，请核对下钻内容。');
      return node;
    }
    const root=decode(spec.root);
    const tree=groups.includes(root.kind)?root:group('all',[root]);
    if (alternatives.length) tree.alternatives=alternatives;
    return {party:{...p,players:[...p.players],picks:[...picks]},tree};
  }

  function buildCard(n,size,bound) {
    const sets=values(n), personalCard=personal.has(n.kind);
    const cover=n.scope==='cover';
    const bind=personalCard && !bound && !cover &&
      (n.scope==='atLeast' || n.scope==='same' || (n.who<=0 && (flat(n).length>1 || sets.none.length || n.drill)));
    need(!cover || !n.drill,'扭蛋下钻需要绑定同一人，不能跨人互补。');
    function target(value) {
      const l={kind:n.kind,value,who:bound||bind||cover?0:n.who,act:n.act,from:n.from,to:n.to,tier:n.tier};
      if (n.on_sale) l.on_sale=true;
      if (n.max_price) l.max_price=n.max_price;
      return l;
    }
    const list=sets.all.map(target);
    if (sets.any.length) list.push(group('any',sets.any.map(target)));
    for (const x of sets.none) list.push(group('not',[target(x)]));
    if (n.drill) {
      const sub=buildCard({...n.drill,who:n.who},size,bound||bind);
      list.push(sub);
    }
    if (bind) return group('players',list,n.scope==='atLeast'?n.min:n.who===-1?size:1);
    return list.length===1 ? list[0] : group('all',list);
  }

  // The legacy projection is used for local previews and old TaskRecords.
  // Only the server evaluates advanced conditions, including under NOT.
  function compile(spec,version) {
    const {tree,party}=restore(spec,version);
    const bonuses=[];
    let advanced=spec.scenarios.length>1;
    function visit(n,bound=false,allowBonus=true,path='1') {
      const bonus=n.mode==='bonus';
      need(!bonus || allowBonus,'加分项请放在「全部满足」中，或将整个组合改为加分。');
      let rule;
      if (groups.includes(n.kind)) {
        const parts=n.children.map((c,i)=>visit(c,bound||n.kind==='players',
          allowBonus && !bonus && n.kind==='all',path+'.'+(i+1))).filter(Boolean);
        if (!parts.length) return null;
        rule=group(n.kind,parts,n.min);
      } else if (n.kind==='outcome' || n.kind==='path' || n.order || n.deep || n.distinct || n.take) {
        advanced=true;
        rule=null;
      } else rule=buildCard(n,party.players.length,bound);
      if (bonus) {bonuses.push({path,weight:n.weight||1,node:n,rule});return null;}
      return rule;
    }
    const must=visit(tree);
    // Every supported run starts on one of these two maps. Keep an explicit
    // predicate so a bonus-only search can sample the ordinary v1 stream.
    const filter=must||group('any',['Overgrowth','Underdocks'].map(value=>({
      kind:'map',who:0,value,act:1,from:1,to:1,tier:'Common'
    })));
    let emitted=0;
    function check(n,d=0) {
      need(++emitted<=100 && d<=10,'展开后的条件超过 100 项或 10 层，请拆分目标。');
      if (n.children) n.children.forEach(c=>check(c,d+1));
    }
    check(filter);
    const hasMust=n=>n.mode!=='bonus' && (!n.children || n.children.some(hasMust));
    return {filter,bonuses,advanced,bonusOnly:!hasMust(tree),tree,party};
  }

  const guaranteed=tree=>{
    const rows=[];
    function visit(n,scope=null) {
      if (n.kind==='all') n.children.forEach(c=>visit(c,scope));
      else if (n.kind==='players') {
        const local={};
        n.children.forEach(c=>visit(c,local));
      } else if (!n.children) rows.push({n,scope});
    }
    visit(tree);
    return rows;
  };

  // Mirror the guaranteed constraints in the v1 checker. A repeated enemy
  // or gold amount can satisfy disjoint windows. A unique ID cannot.
  function slotsFit(rows) {
    const windows=new Map();
    for(const n of rows) {
      const old=windows.get(n.value);
      if (!old) windows.set(n.value,[n.from,n.to]);
      else if (!['gold','enemy','elite'].includes(n.kind)) {
        old[0]=Math.max(n.from,old[0]);
        old[1]=Math.min(n.to,old[1]);
      }
    }
    const used=new Set();
    for (const [a,b] of [...windows.values()].sort((x,y)=>x[1]-y[1])) {
      let i=a;
      while (used.has(i)) i++;
      if (i>b) return false;
      used.add(i);
    }
    return true;
  }
  const costly=new Set(['cursed_pearl','dowsing_rod','hefty_tablet','large_capsule','leafy_poultice',
    'neows_bones','neows_sacrifice','precarious_shears','silken_tress','silver_crucible']);
  const exclusive=[
    ['nutritious_oyster','stone_humidifier'],['neows_talisman','pomander'],
    ['cursed_pearl','golden_pearl'],['hefty_tablet','arcane_scroll'],['leafy_poultice','new_leaf'],
    ['neows_sacrifice','phial_holster'],['neows_sacrifice','lost_coffer'],
    ['precarious_shears','precise_scissors'],['large_capsule','lava_rock','small_capsule']
  ];
  function fitsFirstMap(n,id,pool) {
    if (n.act!==1) return true;
    if (n.kind==='map') return id===n.value;
    if (n.kind==='boss' || n.kind==='elite') return pool[n.kind]?.includes(n.value)??true;
    if (n.kind==='eventstatic' || n.kind==='event')
      return !pool.events || n.from<pool.events.length && pool.events.includes(n.value);
    if (n.kind==='enemy' && pool.weak && pool.normal)
      return (n.from<=3 && pool.weak.includes(n.value)) || (n.to>3 && pool.normal.includes(n.value));
    return true;
  }

  // Check only contradictions that are independent of unknown route state.
  function conflict(filter,party,cat) {
    const forced=guaranteed(filter);
    const uniq=xs=>[...new Set(xs)];
    const targets=(kind,a)=>uniq(forced.filter(({n})=>n.kind===kind && n.act===a).map(({n})=>n.value));
    if (targets('map',1).length>1) return '第一幕只能有一张地图。';
    const maps=cat?.data?.maps;
    const first=cat?.data?.acts?.[0]||['Overgrowth','Underdocks'];
    if (first.length && first.every(id=>maps?.[id]) && !first.some(id=>forced.every(({n})=>fitsFirstMap(n,id,maps[id]))))
      return '第一幕地图与所选首领、事件或遭遇无法同时出现。';
    for(let a=1;a<=3;a++){
      if (targets('boss',a).length>(a===3 && party.ascension===10?2:1)) return '第 '+a+' 幕的首领条件互斥。';
      if (targets('ancient',a).length>1) return '同一幕只能出现一位先古。';
      if (targets('chest',a).length>party.players.length) return '同一幕宝箱的不同遗物数不能超过队伍人数。';
      for (const v of targets('eventstatic',a)) {
        const r=cat?.data?.event_rules?.[v];
        if (r && (r.solo && party.players.length>1 || r.acts?.length && !r.acts.includes(a) ||
            a===3 && r.blocked_by && targets('ancient',a).includes(r.blocked_by))) return '所选先古、幕数或人数会跳过这个事件。';
      }
    }
    if (targets('ancient',2).includes('Darv') && targets('ancient',3).includes('Darv')) return '第二幕和第三幕不能同时出现达弗。';
    const scopes=uniq([null,...forced.map(x=>x.scope)]);
    for (const scope of scopes) {
      const rows=forced.filter(x=>x.scope===scope).map(x=>x.n);
      for (let i=0;i<(scope?1:party.players.length);i++) {
        const seat=rows.filter(n=>scope || party.players.length===1 || n.who===i+1 || n.who===-1 || !personal.has(n.kind));
        const opening=uniq([...seat.filter(n=>n.kind==='opening').map(n=>n.value),scope?'':party.picks[i]].filter(Boolean));
        const costs=opening.filter(v=>costly.has(v)).length;
        if (costs>1 || opening.length-costs>2 || exclusive.some(set=>set.filter(v=>opening.includes(v)).length>1))
          return '同一席位的涅奥选项互斥，或超过两个正面和一个代价选项。';
        if (uniq(seat.filter(n=>n.kind==='capsule').map(n=>n.value)).length>(opening.includes('small_capsule')?1:2)) {
          return '扭蛋的遗物数超过可用槽位，小型最多一件，巨大最多两件。';
        }
        if (uniq(seat.filter(n=>n.on_sale).map(n=>n.value)).length>1) return '同一席位的首店最多一张打折卡。';
        const slots=new Map(),ranges=new Map();
        for (const n of seat) {
          if (!['shop','shoprelic','shoppotion','shopcard','gold','relic','event','eventstatic','enemy','elite'].includes(n.kind)) continue;
          const index=[n.kind,n.act,n.tier].join('/');
          if (!ranges.has(index)) ranges.set(index,[]);
          ranges.get(index).push(n);
          if (n.from!==n.to) continue;
          const key=[n.kind,n.act,n.tier,n.from].join('/');
          if (slots.has(key) && slots.get(key)!==n.value) return '同一位置指定了多个不同目标，请扩大范围或改用「任一」。';
          slots.set(key,n.value);
        }
        for (const group of ranges.values()) if (!slotsFit(group))
          return '位置范围无法容纳所有必选目标，请扩大范围或改用「任一」。';
        for (let pos=1;pos<=3;pos++) {
          const drops=uniq(seat.filter(n=>n.kind==='potion' && n.from===pos && n.to===pos).map(n=>n.value));
          if (drops.length>1 && (drops.includes('no') || drops.filter(x=>x!=='yes').length>1))
            return '同一场普通战的药水条件互相冲突。';
        }
        for (const item of seat.filter(n=>n.kind==='shoprelic' && n.from===3))
          if (seat.some(n=>n.kind==='shop' && (n.to===1 && n.value!==item.value || n.from>1 && n.value===item.value)))
            return '首店第三栏与商店专属遗物序列的第一项必须相同。';
      }
    }
    return '';
  }

  // Count only known witnesses. A compact hit intentionally omits detailed
  // rewards and queues. NOT of an unobserved outcome is still unknown.
  function tri(n,row,match,bound) {
    if (!n || row.seedOnly || !row.players?.length) return null;
    const atLeast=(xs,k)=>{
      const yes=xs.filter(x=>x===true).length;
      return yes>=k?true:yes+xs.filter(x=>x==null).length<k?false:null;
    };
    const seats=row.players.map((_,i)=>i);
    if (n.kind==='players') return atLeast(seats.map(i=>atLeast(n.children.map(c=>tri(c,row,match,i)),n.children.length)),n.min);
    if (n.children) {
      const list=n.children.map(c=>tri(c,row,match,bound));
      if (n.kind==='not') return list[0]==null?null:!list[0];
      return atLeast(list,n.kind==='any'?1:list.length);
    }
    const test=i=>{
      const p=row.players[i],a=row.acts?.[n.act-1];
      const data={
        opening:p?.offer,capsule:p?.capsule,card:p?.fights,potion:p?.fights,gold:p?.fights,
        shopcard:p?.merchant?.cards,shoprelic:p?.merchant?.relics,shoppotion:p?.merchant?.potions,
        shop:p?.bags?.Shop,relic:p?.bags?.[n.tier],map:row.acts?.[0]?.map,boss:a?.bosses,
        ancient:a?.ancient,elite:a?.elites,enemy:a?.enemies,event:a?.events,eventstatic:a?.events,
        chest:row.chests?.[n.act-1]
      }[n.kind];
      if (data==null) return null;
      return !!match(n,row,i);
    };
    if (!personal.has(n.kind)) return test(0);
    if (bound!=null) return test(bound);
    if (n.who>0) return test(n.who-1);
    return atLeast(seats.map(test),n.who===-1?seats.length:1);
  }
  function score(rules,row,match) {
    const out={score:0,bonusHits:[],unknown:[],misses:[]};
    for (const [i,bonus] of rules.entries()) {
      const exact=(data,key,k)=>data[key]?.includes(k)?true:data.unknown?.includes(k)?null:false;
      const ok=row.bonus?exact(row.bonus,'hits',i):row.explain?exact(row.explain,'bonusHits',bonus.path):
        tri(bonus.rule,row,match);
      if (ok===true) {out.score+=bonus.weight;out.bonusHits.push(bonus);}
      else (ok===false?out.misses:out.unknown).push(bonus);
    }
    return out;
  }

  const maxBytes=65536;
  async function transform(input,Stream) {
    const reader=new Blob([input]).stream().pipeThrough(new Stream('deflate')).getReader();
    const pieces=[];
    let len=0;
    try {
      for (;;) {
        const {value,done}=await reader.read();
        if (done) break;
        len+=value.length;
        if (len>maxBytes) {await reader.cancel();throw new Error('分享码展开后超过 64 KiB。');}
        pieces.push(value);
      }
    } finally {reader.releaseLock();}
    const bytes=new Uint8Array(len);
    let i=0;
    for (const p of pieces) {bytes.set(p,i);i+=p.length;}
    return bytes;
  }
  async function share(spec) {
    compile(spec);
    let bytes=new TextEncoder().encode(JSON.stringify(spec));
    need(bytes.length<=maxBytes,'条件过多，请拆分成两个分享码。');
    if (typeof CompressionStream!=='undefined') bytes=await transform(bytes,CompressionStream);
    let s='';
    for (const b of bytes) s+=String.fromCharCode(b);
    return 'SL2.'+btoa(s).replaceAll('+','-').replaceAll('/','_').replace(/=+$/,'');
  }
  async function unshare(text,version) {
    const s=text.trim();
    need(s.length<=Math.ceil(maxBytes*4/3)+4 && /^SL2\.[A-Za-z0-9_-]+$/.test(s),'请输入完整的 SL2 分享码。');
    const raw=atob(s.slice(4).replaceAll('-','+').replaceAll('_','/'));
    let bytes=Uint8Array.from(raw,c=>c.charCodeAt(0));
    if (bytes[0]!==123) {
      need(typeof DecompressionStream!=='undefined','浏览器不支持此压缩格式，请使用较新版本。');
      bytes=await transform(bytes,DecompressionStream);
    }
    const spec=JSON.parse(new TextDecoder('utf-8',{fatal:true}).decode(bytes));
    compile(spec,version);
    return spec;
  }
  return {effects:E,actions,buckets,values,flat,evidence,selection,capture,restore,compile,conflict,tri,score,share,unshare};
})();
if (typeof module!=='undefined' && module.exports) module.exports=SpireSpec;
