'use strict';
// A guide is a view of one inspected result. Its order is local to each
// sequence (normal fights, visits, events). There is no map-path simulator.
const SpireRoute = (() => {
  const capsules = new Set(['small_capsule','large_capsule']);
  const rewardPicks = new Set(['arcane_scroll','hefty_tablet','scroll_boxes','lead_paperweight',
    'massive_scroll','lost_coffer','kaleidoscope', ...capsules]);
  const markets = { shopcard:['cards','卡牌'], shoprelic:['relics','遗物'], shoppotion:['potions','药水'] };
  const fights = new Set(['card','gold','potion']);
  const isEvent = n => n.kind === 'event' || n.kind === 'eventstatic';
  const seat = i => 'P' + (i + 1);
  const title = s => '「' + s + '」';

  // Compact results do not prove which disjunct matched. Only summarize
  // unconditional requirements until the full inventory/queues are available.
  function summary(run, tree, party, {name, eventHint, runRules}) {
    const lines = new Set();
    let alternative = false;
    function visit(n) {
      if (!n || n.kind === 'not') return;
      if (n.kind === 'any') { alternative = true; return; }
      if (n.children) { n.children.forEach(visit); return; }
      if (isEvent(n)) {
        const hint = eventHint(n,run.players.length,runRules(run),run.acts[n.act-1]?.ancient);
        lines.add('第 ' + n.act + ' 幕 ' + title(name(n.value)) + ' · ' + (hint || '事件顺位不等于问号房次序'));
      } else if (markets[n.kind]) {
        lines.add('首店按进店前连续 ' + (party.shop_after ?? 1) + ' 场普通战计算，提前留足金币');
      } else if (fights.has(n.kind)) {
        lines.add('连续普通战按实际场次计，开局领取会影响奖励');
      } else if (n.kind === 'shop') {
        lines.add('按进店次数找第 3 栏遗物，问号房开的商店也算');
      } else if (n.kind === 'chest' || n.kind === 'relic') {
        lines.add('避免额外领取遗物，保留遗物袋顺序');
      } else if (n.kind === 'capsule' || (n.kind === 'opening' && rewardPicks.has(n.value))) {
        lines.add('请核对开局领取，预览选项不会改变战斗奖励');
      }
    }
    visit(tree);
    const items = [...lines];
    return items.length ? items.slice(0,2).join('。') + (items.length > 2 ? '。另有 ' + (items.length-2) + ' 条提醒' : '') :
      alternative ? '展开「怎么走」查看命中的分支和所需条件' : '';
  }

  // Read the evaluator's actual witnesses. Do not promote an excluded term
  // or a personal match on an unrelated seat to a route instruction.
  function witnesses(tree, run, {evaluateSafe,seatMatch,verified},bonusPath) {
    if (verified && run.explain?.classic) {
      const {classic,bonusHits,alternatives}=run.explain;
      const hits=[],exclusions=[];
      for (const {path,seat,excluded,rule:n} of classic) {
        if (bonusHits.find(p=>path===p||path.startsWith(p+'.'))!==bonusPath) continue;
        const i=seat==null?-1:seat-1;
        if (excluded) exclusions.push({node:n,boundSeat:i<0?undefined:i});
        else hits.push({n,i,pos:seatMatch(n,run,Math.max(0,i))});
      }
      return {hits,exclusions,alternatives,ok:run.matched!==false};
    }
    const result = evaluateSafe(tree,run);
    const hits = [], exclusions = [];
    let alternatives = false;
    function visit(n, match, boundSeat) {
      if (!match?.ok) return;
      if (n.kind === 'not') {
        if (n.children[0]?.kind === 'not') {
          visit(n.children[0].children[0],match.children[0].children[0],boundSeat);
        } else exclusions.push({node:n.children[0],boundSeat});
      } else if (n.kind === 'players') {
        for (const i of match.seats) n.children.forEach((child,j)=>visit(child,match.per[i][j],i));
      } else if (n.children) {
        if (n.kind === 'any') alternatives = true;
        n.children.forEach((child,i)=>visit(child,match.children[i],boundSeat));
      } else if (match.seats.length) {
        for (const i of match.seats) hits.push({n,i,pos:seatMatch(n,run,i)});
      } else hits.push({n,i:-1,pos:match.pos});
    }
    visit(tree,result);
    return {hits, exclusions, alternatives, ok:!!result?.ok};
  }

  // An estimate for ONE purchase, never a reason to discard a seed. Only
  // count direct, specified opening income and the fights before this visit.
  function wallet(run,party,i,after,price) {
    const p=run.players[i],pick=p.pick||party.picks?.[i];
    const direct={silken_tress:0,golden_pearl:249,cursed_pearl:432};
    const known=Object.hasOwn(direct,pick);
    if (known && run.version!=='0.115.0' || pick==='neows_bones') return '';
    const start=known?direct[pick]:99;
    let earned=0;
    for(let j=0;j<after;j++) {
      const gold=p.fights?.[j]?.gold;
      if (!Number.isSafeInteger(gold)) return '';
      earned+=gold;
    }
    const balance=start+earned;
    return '开局 '+start+' 金 + 普通战 '+earned+' 金，预计有 '+balance+' 金。'+
      (balance>=price?'单买这件够用。':'单买还差 '+(price-balance)+' 金。');
  }

  function plan(run, party, tree, tools, bonuses=[], bonusOnly=false) {
    const {name,openingName,runRules,runEvents,versionText,unlockLabel,tier,describeFilter} = tools;
    const predicted=bonusOnly?{hits:[],exclusions:[],ok:true}:witnesses(tree,run,tools);
    const ok=run.matched??(run.explain?true:predicted.ok);
    const {hits,exclusions,alternatives}=ok?predicted:{hits:[],exclusions:[]};
    const proofs=tools.proofs||[], required=proofs.filter(p=>!p.optional);
    const grouped = [], seen = new Set(), checks=new Set();
    const heading = run.seed + ' · ' + versionText(run.version);
    const lobby = party.players.map((id,i)=>seat(i) + ' ' + name(id)).join(' / ') +
      ' · 进阶 ' + party.ascension + ' · ' + unlockLabel(party);
    function section(label) {
      const items = [];
      grouped.push({label,items});
      return (order,tag,body,note='') => {
        const key = [label,tag,body,note].join('\n');
        if (!seen.has(key)) { items.push({order,tag,body,note}); seen.add(key); }
      };
    }
    const setup = section('开局前核对');
    setup(0,'建房','按上方席位顺序进房。其余内容按全解锁、全地图已发现计算。');
    if(tools.sceneCount>1 && run.scenario) setup(0,'领取方案','使用第 '+run.scenario+' 套方案，本次加分 '+run.score+'。');
    if (ok) checks.add('全队核对版本、席位顺序、进阶和卡牌解锁进度');
    if (bonusOnly) setup(1,'加分','本次没有必选条件。下方仅列出已确认的加分项和本局概况。');
    if (!ok) setup(1,'注意',tree ? '这颗种子未满足整组条件，只列出本局概况。' : '未提供原筛选条件，只列出本局概况。');
    if (alternatives) setup(2,'任选','已列出「任一满足」中命中的选项，同组满足一项即可。');
    for (const {node,boundSeat} of exclusions) {
      setup(3,'排除', (boundSeat == null ? '' : seat(boundSeat) + ' · ') + describeFilter(node,boundSeat != null,party));
    }
    const opening = section('涅奥开局');
    const noPick = [];
    run.players.forEach((p,i)=>{
      const who = seat(i), picked = p.pick || party.picks?.[i];
      const opts = hits.filter(x=>x.i===i && x.n.kind==='opening').map(x=>x.n.value);
      const eggs = hits.filter(x=>x.i===i && x.n.kind==='capsule').map(x=>x.n.value);
      const choices = [...new Set(opts)];
      if (picked) {
        if (ok) checks.add(who+' 领取'+title(openingName(picked,run.version)));
        const contents = capsules.has(picked) && p.capsule?.length ? '，开出' + p.capsule.map(name).join('、') : '';
        opening(i,who,'领取' + title(openingName(picked,run.version)) + contents,
          capsules.has(picked) ? '扭蛋会消耗奖励顺序和遗物袋，下方遗物袋仍按初始顺序列出。' :
          rewardPicks.has(picked) ? '已按本次领取调整战斗奖励，换选项后请重新分析。' : '');
      } else noPick.push(who);
      const others = choices.filter(x=>x!==picked);
      if (others.length) opening(i,who,'可选' + others.map(x=>title(openingName(x,run.version))).join('、'),
        others.some(x=>rewardPicks.has(x)) ? '这里只核对出现。若要领取，请先指定该选项再核对奖励。' : '这里只核对选项是否出现。');
      if (eggs.length && !capsules.has(picked)) {
        const egg = p.offer.find(id=>capsules.has(id));
        opening(i,who,(egg ? name(egg) : '扭蛋') + '可开出' + [...new Set(eggs)].map(name).join('、'),
          '当前仅预览。实际领取会改变奖励和遗物袋顺序，请改为指定领取后再核对。');
      }
    });
    for (const p of required.filter(p=>!p.act && !p.route)) opening(10,p.tag,p.body,p.note);
    for (const p of required.filter(p=>p.route)) {
      const add=section('同一路线 · '+p.tag);
      add(0,'列号',p.body,p.note);
      for(const [i,line] of p.route.slice(1).entries())add(1+i,'',line);
      checks.add('按命中路线核对每一格，改变岔路后重新计算问号房。');
    }
    if (noPick.length) opening(100,'未指定',noPick.join('、') + ' 按未消耗开局奖励次数计算。若领取扭蛋、卷轴等影响奖励的选项，请先指定领取再核对。');

    const bagTargets = hits.filter(({n})=>n.kind==='relic');
    const later = hits.filter(({n})=>n.kind==='shop');
    const hasFights = hits.some(({n})=>fights.has(n.kind));
    const firstShop = hits.some(({n})=>markets[n.kind]);
    const after = run.players[0]?.merchant?.after ?? party.shop_after ?? 1;
    if (noPick.length && (firstShop || hasFights)) checks.add(noPick.join('、')+' 未指定领取，避免改变开局奖励顺序');
    if (hasFights || firstShop) checks.add('按普通战场次计数，途中避免精英战和额外奖励');
    if (firstShop) checks.add('打完 '+after+' 场普通战进首店，进店前核对每人金币');
    if (bagTargets.length || later.length || firstShop || hits.some(x=>x.n.kind==='chest')) {
      checks.add('核对遗物袋顺序，避免提前领取目标遗物');
    }
    for (let a=0; a<run.acts.length; ++a) {
      const act = run.acts[a];
      const nodes = hits.filter(({n})=>(n.act || 1)===a+1);
      const add = section('第 ' + (a+1) + ' 幕 · ' + name(act.map));
      if (act.ancient) add(0,'先古',name(act.ancient));
      if (!a && (hasFights || firstShop)) {
        add(1,'普通战','按实际普通战场次计数，包含问号房开的普通战。期间避免插入精英战或额外奖励。');
      }
      if (!a && firstShop) {
        add(10*after+5,'首店',after ? '连续打完 ' + after + ' 场普通战后，进入第一家普通商店。' :
          '按 0 场普通战的开局库存计算，地图未必能直接进店。',
          '问号房开的商店也计入。进店前留足金币，避免额外消耗遗物袋。按单件估算，未指定领取时按 99 金起算。未计其他收支、遗物额外效果、额外折扣和补货。');
      }
      const wantedEvents = new Map();
      for(const p of required.filter(p=>p.act===a+1)) {
        add(p.events.length?300:1,p.tag,p.body,p.note);
        for(const id of p.events) wantedEvents.set(id,true);
        if(p.note && !p.events.length) checks.add(p.tag+' · '+p.note);
      }
      for (const {n,i,pos} of nodes) {
        const id = n.value, obj = title(name(id)), p = run.players[i];
        if (fights.has(n.kind)) {
          const f = p.fights[pos-1];
          const prize = n.kind === 'gold' ? '获得 ' + id + ' 金' :
            n.kind === 'card' ? '可选' + obj + (f.extra_cards?.includes(id) && !f.cards.includes(id) ? '（转经轮额外一组）' : '') :
            id === 'no' ? '不掉药水' : f.potion_id ? '掉落' + title(name(f.potion_id)) : '掉落药水';
          add(10*pos,seat(i),'第 ' + pos + ' 场普通战 · ' + prize);
        } else if (markets[n.kind]) {
          const [shelf,category] = markets[n.kind];
          const item = p.merchant[shelf][pos-1];
          add(10*after+6,seat(i),'首店' + category + '第 ' + pos + ' 栏 · ' + obj + (item.sale ? ' 打折' : '') + ' ' + item.cost + ' 金',
            wallet(run,party,i,after,item.cost));
        } else if (isEvent(n)) {
          wantedEvents.set(id,n);
        } else if (n.kind==='enemy') {
          add(10*pos-1,'普通战','第 ' + pos + ' 场 · ' + obj);
        } else if (n.kind==='elite') {
          add(200+pos,'精英战','第 ' + pos + ' 场 · ' + obj);
        } else if (n.kind==='chest') {
          add(500,'宝箱','标准宝箱候选含' + obj,'避免提前领取同一遗物或消耗遗物袋。多人投票和最终归属未模拟。');
        }
      }
      if (wantedEvents.size) {
        const rows = runEvents(run,a);
        const known = !!runRules(run);
        add(300,'问号房','问号房也可能开出战斗或商店。事件按候选顺序推进，进房时不满足前提会跳过。' +
          (multi(run) && known ? '标有全员或每人的条件须全员同时满足，任一队友不达标就会跳过。' : ''));
        let earlyGold = false;
        for (const row of rows) {
          if (!wantedEvents.has(row.id)) continue;
          const rank = (known ? row.blocked ? '本局跳过 · ' : '有效第 ' + row.rank + ' 位 · ' : '') + '原始第 ' + row.raw + ' 位';
          const info = known ? [row.tag,row.note].filter(Boolean).join(' · ') : '本版本只提供原始队列，未核验触发门槛。';
          const prev = rows.filter(x=>x.raw<row.raw && x.rank && x.note);
          const conditions = row.blocked ? '仅命中原始队列，当前幕、人数或先古不允许触发。' : '';
          add(301+row.raw,'事件',name(row.id) + ' · ' + rank,[conditions,info].filter(Boolean).join(' '));
          if (row.blocked || !known) continue;
          if (row.note) checks.add('第 '+(a+1)+' 幕 '+name(row.id)+' · '+row.note);
          if (prev.length) checks.add('进问号房前核对'+title(name(row.id))+'前序事件，跳过会改变时机');
          if (prev.length) add(301+row.raw,'前序',prev.map(x=>name(x.id) + '（' + x.note + '）').join('、'),
            '进房时若跳过这些事件，目标可能提前出现。');
          if (!a && [...prev,row].some(x=>x.rank<=5 && /至少 1\d\d 金/.test(x.note))) earlyGold = true;
        }
        if (earlyGold) add(400,'金币','标准开局默认 99 金。首战前若没有额外收入，直接进问号房会跳过需要至少 100 金的事件。');
      }
      if (act.bosses?.length) add(600,'首领',act.bosses.map(name).join(' → '));
    }
    if (bagTargets.length || later.length) {
      const add = section('跨幕顺序');
      if (later.length) add(0,'商店','按实际访问次数计数，问号房开的商店也算。留足金币，避免提前获得目标或额外消耗遗物袋。');
      for (const {n,i,pos} of later) add(pos,seat(i),'第 ' + pos + ' 家商店 · 遗物第 3 栏 ' + title(name(n.value)));
      if (bagTargets.length) add(100,'遗物袋','按初始顺序计数。额外领取、扭蛋和其他来源都可能改变顺位，无法据此确定具体房间。');
      for (const {n,i,pos} of bagTargets) add(100+pos,seat(i),tier[n.tier] + '遗物袋第 ' + pos + ' 位 · ' + title(name(n.value)));
    }
    if (ok && bonuses.length) {
      const extra=section('可选加分 · 不影响必选结果');
      for(const p of proofs.filter(p=>p.optional)) extra(0,'+'+p.optional.weight+' · '+p.tag,p.body,[p.note,...(p.route||[])].filter(Boolean).join(' '));
      for (const bonus of bonuses) {
        if(!bonus.rule && !tools.verified) continue;
        const maybe=witnesses(bonus.rule,run,tools,bonus.path);
        if (!maybe.ok) continue;
        const notes=new Set();
        for (const {n,i,pos} of maybe.hits) {
          if (isEvent(n)) {
            const row=runEvents(run,n.act-1).find(x=>x.id===n.value);
            if (row) notes.add([name(n.value),row.blocked?'本局跳过':row.rank && runRules(run)?'有效第 '+row.rank+' 位':'',
              '原始第 '+row.raw+' 位',row.note].filter(Boolean).join(' · '));
          } else if (i>=0) notes.add(seat(i)+' '+name(n.value)+(pos && (fights.has(n.kind)||markets[n.kind])?
            '（第 '+pos+(fights.has(n.kind)?' 场':' 栏')+'）':''));
        }
        const label=tools.verified && run.explain?.classic ?
          [...maybe.hits.map(x=>describeFilter(x.n,false,party)),...maybe.exclusions.map(x=>'排除 '+describeFilter(x.node,false,party))].join('，')
          : bonus.rule && describeFilter(bonus.rule,false,party);
        if(label) extra(0,'+'+bonus.weight,label,[...notes].join('。'));
      }
    }
    for (const group of grouped) group.items.sort((l,r)=>l.order-r.order);
    const note = proofs.some(p=>p.route)?'房间按路线图复算。战斗奖励、首店、事件序列各自按条件计算，地图上的事件落点不能保证触发某一事件。':'按场次、进店次数和事件队列分别核对。不同队列之间没有固定先后，地图岔路需在游戏内选择。';
    return {heading,lobby,note,checks:[...checks],groups:grouped.filter(g=>g.items.length)};
  }
  const multi = r => r.players.length>1;
  function text(route) {
    return [route.heading,route.lobby,route.note,...route.groups.flatMap(g=>['','【'+g.label+'】',
      ...g.items.map(x=>'· ' + x.tag + '  ' + x.body + (x.note ? '  '+x.note : ''))]),
      ...(route.checks?.length?['','【全队防歪清单】',...route.checks.map(x=>'☐ '+x)]:[])].join('\n');
  }
  return {summary,plan,text};
})();
if (typeof module !== 'undefined') module.exports = SpireRoute;
