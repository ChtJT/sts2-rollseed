'use strict';
// 塔镜 SpireLens 前端：原生 JS，无内联脚本或样式（CSP: default-src 'self'）。

/* ───────── 基础工具 ───────── */
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
function h(tag, props, ...kids) {
  const el = document.createElement(tag);
  let value;
  for (const [k, v] of Object.entries(props || {})) {
    if (v == null || v === false) continue;
    if (k === 'class') el.className = v;
    else if (k === 'text') el.textContent = v;
    else if (k === 'value') value = v;
    else if (k === 'dataset') Object.assign(el.dataset, v);
    else if (k.startsWith('on') && typeof v === 'function') el.addEventListener(k.slice(2), v);
    else if (v === true) el.setAttribute(k, '');
    else el.setAttribute(k, v);
  }
  for (const c of kids.flat(Infinity)) if (c != null && c !== false) el.append(c instanceof Node ? c : String(c));
  if (value !== undefined) el.value = value;
  return el;
}
const fmt = n => Number(n || 0).toLocaleString('zh-CN');
const wan = n => n >= 10000 && n % 10000 === 0 ? `${n / 10000} 万` : fmt(n);
const clamp = (n, lo, hi) => Math.min(hi, Math.max(lo, n));
const int = (v, d) => { const n = parseInt(v, 10); return Number.isFinite(n) ? n : d; };
const store = {
  get(k, d) { try { const v = localStorage.getItem('spirelens.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem('spirelens.' + k, JSON.stringify(v)); } catch { toast('浏览器存储已满或不可用。', true); } }
};
const clone = o => JSON.parse(JSON.stringify(o));

/* ───────── 常量 ───────── */
const HEROES = { Ironclad: '铁甲战士', Silent: '静默猎手', Defect: '故障机器人', Regent: '储君', Necrobinder: '亡灵契约师', Fool: '愚者' };
const BRANCH = { public: '主线', 'public-beta': 'Beta' };
// 版本切换功能上线前的旧收藏、草稿只可能来自该主线版本，仅用于迁移旧数据。
const LEGACY_VERSION = '0.111.1';
const TIER = { Common: '普通', Uncommon: '罕见', Rare: '稀有', Shop: '商店' };
const ALPHABET = '0123456789ABCDEFGHJKLMNPQRSTUVWXYZ';
const EXAMPLE = 'CX79FHSKHB1L';
const GROUPS = {
  all: { label: '全部满足', tip: '组内每一项都要成立' },
  any: { label: '任一满足', tip: '组内至少一项成立' },
  not: { label: '排除', tip: '组内唯一一项不能成立' },
  players: { label: '同一人满足', tip: '同一位玩家满足组内全部条件，按人数计数' }
};
// max(rule, party) 给出位置上限；1 表示无需位置。
const KINDS = {
  opening: { label: '开局遗物', personal: true, max: () => 1 },
  capsule: { label: '开局扭蛋内容', personal: true, max: () => 1 },
  card: { label: '战斗卡牌奖励', personal: true, max: () => 3, unit: '场战斗' },
  potion: { label: '战斗药水掉落', personal: true, max: () => 3, unit: '场战斗' },
  gold: { label: '战斗金币奖励', personal: true, max: () => 3, unit: '场战斗' },
  shopcard: { label: '首店卡牌', personal: true, market: 'cards', max: () => 7, unit: '栏' },
  shoprelic: { label: '首店遗物', personal: true, market: 'relics', max: () => 3, unit: '栏' },
  shoppotion: { label: '首店药水', personal: true, market: 'potions', max: () => 3, unit: '栏' },
  shop: { label: '商店第 3 栏遗物', personal: true, max: r => bagLength('Shop', r), unit: '位（序列）' },
  relic: { label: '遗物袋顺序', personal: true, tier: true, max: r => bagLength(r.tier, r), unit: '位' },
  path: {label:'连通路线',max:()=>1},
  map: { label: '第一幕地图', max: () => 1 },
  boss: { label: '首领', act: true, max: () => 1 },
  ancient: { label: '先古之民', act: true, max: () => 1 },
  eventstatic: { label: '事件候选', act: true, max: candidateMax, unit: '位' },
  event: { label: '原始事件队列（高级）', act: true, max: r => eventMax(r.act), unit: '位' },
  outcome: { label: '事件分支结果', personal: true, max: () => 1 },
  elite: { label: '精英战', act: true, max: r => limit('elite', r.act, null) ?? 15, unit: '场' },
  enemy: { label: '普通战', act: true, max: (r, p) => limit('enemy', r.act, p) ?? (p.players.length > 1 ? [14, 13, 12] : [15, 14, 13])[r.act - 1], unit: '场' },
  chest: { label: '宝箱遗物', act: true, max: () => 1 }
};
const PERSONAL = Object.keys(KINDS).filter(k => KINDS[k].personal);
const NOTES = [
  ['解锁进度', '默认全部内容已解锁、各幕已发现。角色卡牌解锁设置会调整对应席位的普通战和首店角色卡池。'],
  ['普通战', '只预测开局后前三场连续普通战的奖励。卡牌展示次序、附魔与升级状态不参与核对。'],
  ['宝箱', '宝箱遗物未扣除其他途径额外领取的遗物。'],
  ['多人', '候选出现不代表能同时领取。领取顺序、投票与共享变牌均未模拟。']
];

/* ───────── 状态 ───────── */
let cat = null;
const meta = { versions: [], detected: null, branch: '' }; // 来自运行塔镜服务的那台电脑
const S = {
  page: 'search',
  version: '',
  savedFilter: false,
  party: { players: ['Ironclad', 'Silent', 'Silent'], ascension: 0, picks: ['', '', ''] },
  tree: null, plan: null,
  settings: { limit: 10, budget: 100000, workers: 0, start: '', auto: null },
  code: EXAMPLE,
  run: null,        // 当前或上一次搜索
  inspected: null,  // 单种分析结果
  switching: false,
  inspecting: false
};
let controller = null;

const leaf = (kind, value, extra) => ({ kind, value, who: 0, act: 1, from: 1, to: 1, tier: 'Common', ...extra });
const group = (kind, children, min = 1) => ({ kind, children, min });
const defaultTree = () => group('all', [leaf('opening', 'silken_tress', { who: -1 })]);

/* ───────── 名称与数据 ───────── */
let aliases=Object.create(null);
function name(id) {
  if (id == null || id === '') return '—';
  if (id === 'yes') return '掉落药水';
  if (id === 'no') return '不掉药水';
  const code=String(id);
  if(code.endsWith('+')) return name(code.slice(0,-1))+'+';
  const base = code.split('.')[0];
  if (HEROES[base]) return cat?.names?.[base] || HEROES[base];
  return cat?.names?.[base] || cat?.names?.[id] || aliases[base.replaceAll('_','').toUpperCase()] || base;
}
const seatName = (i, party = S.party) => `P${i + 1} ${name(party.players[i])}`;
const multi = (p = S.party) => p.players.length > 1;
function heroes() {
  const listed = Array.isArray(cat.roster) ? cat.roster : Object.keys(HEROES).concat(Object.keys(cat.data.roster).filter(k => !HEROES[k]));
  return uniq(listed).filter(k => Object.hasOwn(cat.data.roster, k));
}
const openings = (p = S.party) => (multi(p) ? cat.multi : cat.solo).slice();
function openingTag(id,version = S.version) {
  if (version !== '0.115.0') return '';
  if (id === 'massive_scroll') return '仅多人';
  return id === 'silver_crucible' || id === 'winged_boots' ? '仅单人' : '';
}
function openingName(id, version) {
  return [name(id), openingTag(id,version)].filter(Boolean).join(' · ');
}
const uniq = a => [...new Set(a)];
// 遗物袋长度按版本数据计算；未指定席位时取队伍中最短的袋子，保证每位玩家都有该位置。
function bagLength(tier, r) {
  const seats = r && r.who > 0 ? [S.party.players[r.who - 1]] : S.party.players;
  const lens = seats.map(x => cat.data.roster[x]?.bags?.[tier]?.length || 0);
  return Math.max(1, Math.min(...lens));
}
function regions(act) {
  const names = Array.isArray(cat?.data?.acts?.[act - 1]) ? cat.data.acts[act - 1] : act === 1 ? ['Overgrowth', 'Underdocks'] : act === 2 ? ['Hive'] : ['Glory'];
  return names.filter(m => cat?.data?.maps?.[m]);
}
// 事件队列首项被先古房间占用，长度 = 本幕最长事件池 − 1（0.111.1 为 30/27/24）。
function eventMax(act) {
  const fixed = limit('event', act, null);
  if (fixed != null) return fixed;
  const lens = regions(act).map(m => cat.data.maps[m].events?.length || 0);
  return Math.max(1, Math.max(0, ...lens) - 1);
}
function eventStatus(id, act, count, rules, ancient) {
  const rule = rules?.[id];
  if (!rule) return { blocked:false, tag:'', note:'' };
  const tag = [rule.acts?.length && '仅第 ' + rule.acts.join('、') + ' 幕', rule.solo && '仅单人',
    rule.blocked_by && '先古为' + name(rule.blocked_by) + '时跳过'].filter(Boolean).join(' · ');
  const blocked = !!(rule.acts?.length && !rule.acts.includes(act) || rule.solo && count > 1 || ancient && rule.blocked_by === ancient);
  return { blocked, tag, note:rule.note || '' };
}
function eventRows(items, act, count, rules, ancient) {
  let rank = 0;
  return items.map((id, i) => {
    const status = eventStatus(id, act, count, rules, ancient);
    return { id, ...status, raw:i+1, rank:status.blocked ? 0 : ++rank };
  });
}
function runRules(run) {
  return run.version === cat?.version ? cat?.data?.event_rules : null;
}
function runEvents(run, i) {
  return eventRows(run.acts[i].events, i+1, run.players.length, runRules(run), run.acts[i].ancient);
}
function candidateScope(r) {
  // A restriction under Any or Not must not narrow other pickers.
  let required = false, map, ancient;
  function visit(n) {
    if (!n || n.mode==='bonus') return;
    if (n === r) required = true;
    const requiredValue=n.values?n.values.all?.[0]:n.value;
    if (requiredValue && n.kind === 'map' && r.act === 1) map = requiredValue;
    if (requiredValue && n.kind === 'ancient' && n.act === r.act) ancient = requiredValue;
    if (n.kind === 'all') n.children.forEach(visit);
  }
  visit(S.tree);
  return required ? {map, ancient} : {};
}
function candidatePools(r, party) {
  if (!cat.data.event_rules) return [];
  const {map,ancient}=candidateScope(r);
  return regions(r.act).filter(m=>!map || m===map).map(m => {
    const raw = cat.data.maps[m].events;
    const items = raw.filter(id => !eventStatus(id, r.act, party.players.length, cat.data.event_rules, ancient).blocked);
    return {items, max:Math.min(raw.length - 1, items.length)};
  });
}
function candidateMax(r, party) {
  return Math.max(1, ...candidatePools(r,party).map(a=>a.max), cat.data.event_rules ? 0 : eventMax(r.act));
}
function eventHint(n, count, rules, ancient) {
  if (!rules || !['event','eventstatic'].includes(n.kind)) return '';
  const status = eventStatus(n.value,n.act,count,rules,ancient);
  if (status.blocked) return status.tag + '，本局会跳过';
  return [status.tag, status.note].filter(Boolean).join(' · ');
}
// 服务端可选提供 limits 覆盖：{event:[..], elite:[..], enemy:{solo:[..],multi:[..]}}
function limit(kind, act, party) {
  const l = cat?.limits?.[kind];
  if (!l) return null;
  const arr = Array.isArray(l) ? l : party ? l[party.players.length > 1 ? 'multi' : 'solo'] : null;
  const v = Array.isArray(arr) ? arr[act - 1] : null;
  return Number.isInteger(v) && v > 0 ? v : null;
}
const kindSupported = k => !Array.isArray(cat?.kinds) || cat.kinds.includes(k);
const collator = new Intl.Collator('zh-CN');
const byName = (a, b) => collator.compare(name(a), name(b));

function merchantChoices(rule, bound) {
  const merchant = cat.data.merchant;
  if (!merchant) return [];
  const p = S.party;
  const groups = new Map();
  const slots = p.players.map((hero, i) => ({ hero, i })).filter(({ i }) => bound || rule.who <= 0 || rule.who === i + 1);
  const overlaps = (start, end) => rule.from <= end && rule.to >= start;
  function add(label, values) {
    if (!groups.has(label)) groups.set(label, new Map());
    const ids = groups.get(label);
    for (const id of new Set(values)) ids.set(id, (ids.get(id) || 0) + 1);
  }
  for (const { hero, i } of slots) {
    const deck = cat.data.roster[hero];
    if (!deck) continue;
    if (rule.kind === 'shopcard') {
      const pool = ['Common', 'Uncommon', 'Rare'].flatMap(t =>
        t === 'Rare' && p.shop_after === 0 && p.ascension >= 7 ? [] : allowedCards(p, i, t));
      for (const [a, b, type, title] of [[1,2,'Attack','攻击'],[3,4,'Skill','技能'],[5,5,'Power','能力']])
        if (overlaps(a,b)) add(title, pool.filter(id => merchant.types[id] === type));
      const neutral = multi(p) ? merchant.multi : merchant.solo;
      if (!rule.on_sale && overlaps(6,6)) add('罕见无色', neutral.Uncommon);
      if (!rule.on_sale && overlaps(7,7)) add('稀有无色', neutral.Rare);
    } else if (rule.kind === 'shoprelic') {
      if (overlaps(1,2)) for (const t of ['Common', 'Uncommon', 'Rare'])
        add(TIER[t] + '遗物', deck.bags[t].filter(id => !merchant.excluded.includes(id)));
      if (overlaps(3,3)) add('商店遗物', deck.bags.Shop);
    } else for (const [t, items] of Object.entries(deck.potions)) add(TIER[t] + '药水', items);
  }
  return Array.from(groups, ([label, counts]) => ({
    label, items: [...counts].filter(([, n]) => bound || rule.who !== -1 || n === slots.length).map(([id]) => id).sort(byName)
  }));
}

// 返回 [{label, items:[id]}]
function choiceGroups(rule, bound) {
  if(rule.kind==='path')return !bound&&cat.route_maps?[{label:'连通路线',items:['Route']}]:[];
  if (rule.kind==='outcome') {
    const action=SpireSpec.actions[rule.source];
    if (!action || S.version!=='0.115.0') return [];
    const branch=cat.effects?.branches?.find(v=>v.event+'.'+v.branch===rule.source);
    if (branch?.items.length) return [{label:action.label,items:[...branch.items].sort(byName)}];
    if (branch?.stream==='E' && rule.sources?.some(v=>!['STRIKE_*','DEFEND_*'].includes(v))) {
      return [{label:'各来源牌池 · 按原牌所属池核对',items:[...cat.effects.choices.eventTargets].sort(byName)}];
    }
    if (!action.pool) return [];
    return choiceGroups({...rule,kind:action.pool},bound).filter(g=>g.label!=='是否掉落');
  }
  if (!kindSupported(rule.kind)) return [];
  if (KINDS[rule.kind].market) return merchantChoices(rule, bound);
  const p = S.party;
  const seats = p.players.filter((_, i) => bound || rule.who <= 0 || rule.who === i + 1);
  const decks = uniq(seats).map(x => cat.data.roster[x]).filter(Boolean);
  const maps = regions(rule.act).map(m => cat.data.maps[m]).filter(Boolean);
  const flat = (label, items) => [{ label, items: uniq(items).sort(byName) }];
  const byRarity = (pool, label) => ['Common', 'Uncommon', 'Rare'].map(t => {
    const allowed = decks.map(d => d[pool]?.[t] || []);
    const all = uniq(allowed.flat());
    const items = rule.who === -1 && !bound ? all.filter(id => allowed.every(row => row.includes(id))) : all;
    return { label: TIER[t] + label, items: items.sort(byName) };
  });
  switch (rule.kind) {
    case 'opening': return flat('开局遗物', openings());
    case 'capsule': return cat.detailed_rewards ? byRarity('bags', '遗物') : [];
    case 'card': return ['Common', 'Uncommon', 'Rare'].map(t => {
      const bySeat = p.players.map((_, i) => allowedCards(p, i, t));
      const pool = rule.who > 0 && !bound ? (bySeat[rule.who - 1] || []) : bySeat.flat();
      const ids = rule.who === -1 && !bound ? pool.filter(card => bySeat.every(row => row.includes(card))) : pool;
      return { label: TIER[t] + '卡牌', items: uniq(ids).sort(byName) };
    });
    case 'relic': return flat(TIER[rule.tier] + '遗物', decks.flatMap(d => d.bags[rule.tier] || []));
    case 'shop': return flat('商店遗物', decks.flatMap(d => d.bags.Shop || []));
    case 'potion': return [{ label: '是否掉落', items: ['yes', 'no'] }, ...byRarity('potions', '药水')];
    case 'gold': {
      if (!cat.detailed_rewards) return [];
      const [min, max] = p.ascension >= 3 ? [7, 15] : [10, 20];
      return [{ label: '单场金币数', items: Array.from({ length: max - min + 1 }, (_, i) => String(min + i)) }];
    }
    case 'map': return [{ label: '第一幕', items: regions(1) }];
    case 'boss': return flat('首领', maps.flatMap(m => m.boss));
    case 'ancient': return [{ label: '先古之民', items: (cat.ancients?.[rule.act - 1] || []).slice() }];
    case 'eventstatic': return flat('按幕数和人数筛选', candidatePools(rule,p).flatMap(pool => pool.max >= rule.from ? pool.items : []));
    case 'event': return flat('原始事件队列', maps.flatMap(m => m.events));
    case 'elite': return flat('精英', maps.flatMap(m => m.elite));
    case 'enemy': return [{ label: '弱敌（开头几场）', items: uniq(maps.flatMap(m => m.weak)).sort(byName) }, { label: '普通敌人', items: uniq(maps.flatMap(m => m.normal)).sort(byName) }];
    case 'chest': {
      const late = rule.act === 3 ? new Set(cat.data.late) : new Set();
      return ['Common', 'Uncommon', 'Rare'].map(t => ({ label: TIER[t] + '遗物', items: (cat.data.shared[t] || []).filter(x => !late.has(x)).sort(byName) }));
    }
  }
  return [];
}
const choices = (rule, bound) => choiceGroups(rule, bound).flatMap(g => g.items);
// 该版本是否有这类条件的数据（任一幕有候选即可）。
function kindAvailable(kind, rule, bound) {
  if(kind==='path')return !bound&&!!cat.route_maps;
  if (kind==='outcome') return !bound && SpireDrill.enabled();
  if (kind === 'eventstatic') return kindSupported(kind) && !!cat.data.event_rules;
  if (KINDS[kind].market) return !!cat.data.merchant;
  const acts = KINDS[kind].act ? [1, 2, 3] : [1];
  return acts.some(act => choices({ ...rule, kind, act, who: 0, tier: rule.tier || 'Common' }, bound).length > 0);
}

/* ───────── 条件树：校验、序列化、描述 ───────── */
function normalizeLeaf(r, bound) {
  const k = KINDS[r.kind];
  if (!k.market) delete r.max_price;
  if (r.kind !== 'shopcard') delete r.on_sale;
  if (!k.act) r.act = 1;
  if (!k.tier) r.tier = 'Common';
  if (!k.personal && !r.deep || bound) { r.who = 0; delete r.scope; delete r.distinct; }
  r.who = clamp(r.who, -1, S.party.players.length);
  const max = k.max(r, S.party);
  if (max <= 1) { r.from = 1; r.to = 1; }
}
function walk(node, fn, depth = 0, bound = false, parent = null) {
  if (!node) return;
  fn(node, depth, bound, parent);
  if (node.children) for (const c of node.children) walk(c, fn, depth + 1, bound || node.kind === 'players', node);
  if (node.drill) walk(node.drill,fn,depth+1,true,node);
}
function countNodes(node) { let n = 0; walk(node, () => n++); return n; }
function issues(root) {
  const out = new Map();
  const seats = S.party.players.length;
  const add = (n, m) => { if (!out.has(n)) out.set(n, m); };
  walk(root, (n, depth, bound) => {
    if (depth > 10) add(n, '条件不能超过 10 层。');
    if (GROUPS[n.kind]) {
      if (!n.children.length) add(n, '请在组内添加条件。');
      if (n.kind === 'not' && n.children.length !== 1) add(n, '排除组只能包含一个条件或组合。');
      if (n.kind === 'players') {
        if (bound) add(n, '“同一人满足”不能嵌套。');
        if (n.min < 1 || n.min > seats) add(n, `人数应在 1–${seats} 之间。`);
      }
      return;
    }
    const k = KINDS[n.kind];
    if(n.kind==='path'){
      if(!kindAvailable(n.kind,n,bound))add(n,'连通路线仅用于 v0.115.0 的全队条件。');
      else try{SpirePath.validate(n.route,partyBody());}catch(e){add(n,e.message);}
      return;
    }
    if (bound && !k.personal) { add(n, '“同一人满足”组内只能放个人条件。'); return; }
    if (n.kind === 'eventstatic' && !kindAvailable(n.kind,n,bound)) {
      add(n, '当前版本没有事件前提数据。请切换版本，或手动改查原始事件队列。');
      return;
    }
    if (n.who > seats) add(n, '对应的席位已不在队伍中。');
    const max = k.max(n, S.party);
    if (n.from < 1 || n.to > max || n.from > n.to) add(n, `位置范围应在 1–${max} 之间。`);
    const list = choices(n, bound);
    const reason=SpireDrill.check(n);
    if (reason) add(n,reason);
    const missing=SpireSpec.flat(n).find(v=>!list.includes(v));
    if (!SpireSpec.flat(n).length) add(n,'请选择至少一个目标。');
    if (missing && n.value!==missing) add(n,'「'+name(missing)+'」不在当前版本、席位或范围的候选中。');
    if (n.kind === 'eventstatic' && !list.includes(n.value)) {
      const status = eventStatus(n.value,n.act,seats,cat.data.event_rules,candidateScope(n).ancient);
      add(n, status.blocked ? name(n.value) + ' ' + status.tag + '，请调整筛选条件。' : '该事件不在指定区域或位置内，请检查地图、幕数和起始位置。');
      return;
    }
    if (n.kind === 'shopcard' && cat.data.merchant && n.on_sale && n.from >= 6)
      add(n, '打折卡只会出现在第 1–5 栏。请修改范围或取消「只看打折卡」。');
    else if (!list.length && kindAvailable(n.kind, n, bound))
      add(n, '所选玩家在这个范围内没有共同的候选项。请调整席位或位置。');
    else if (!list.length) add(n, `当前版本 ${S.version} 没有该类条件的数据，已禁用。`);
    else if (!list.includes(n.value)) add(n, '当前条件下无法选择此目标。请检查版本、队伍、位置和筛选范围。');
  });
  if (countNodes(root) > 100) add(root, '条件不能超过 100 项。');
  return out;
}
function serialize(n) {
  if (GROUPS[n.kind]) return { kind: n.kind, children: n.children.map(serialize), min: n.kind === 'players' ? n.min : 1 };
  const result = { kind: n.kind, value: n.value, who: n.who, act: n.act, from: n.from, to: n.to, tier: n.tier };
  if (KINDS[n.kind].market && n.max_price) result.max_price = n.max_price;
  if (n.kind === 'shopcard' && n.on_sale) result.on_sale = true;
  return result;
}
function rangeText(r, party = S.party) {
  const k = KINDS[r.kind];
  if (k.max(r, party) <= 1) return '';
  const span = r.from === r.to ? `第 ${r.from}` : `第 ${r.from}–${r.to}`;
  return span + ' ' + (k.unit || '位');
}
function whoText(r, bound, party = S.party) {
  if (!KINDS[r.kind].personal && !r.deep) return '';
  if (bound) return '该玩家';
  if (r.scope==='atLeast') return '至少 '+r.min+' 人';
  if (r.scope==='cover') return '跨人互补';
  if (r.scope==='same') return '同一玩家';
  return r.who === 0 ? '任一玩家' : r.who === -1 ? '每位玩家' : seatName(r.who - 1, party);
}
function describe(n, bound = false, party = S.party) {
  if(n.kind==='path')return SpirePath.describe(n.route);
  if (GROUPS[n.kind]) {
    if (n.kind === 'players') return `至少 ${n.min} 人各自同时满足以下 ${n.children.length} 项`;
    if (n.kind === 'not') return '以下条件不成立';
    return `${GROUPS[n.kind].label}以下 ${n.children.length} 项`;
  }
  const who = whoText(n, bound, party), v = name(n.value), act = `第 ${n.act} 幕`, range = rangeText(n,party);
  if (n.values) return [who,KINDS[n.kind].label,range,SpireEditor.valueSummary(n)].filter(Boolean).join(' · ');
  if (n.kind==='outcome') return who+' · '+(SpireSpec.actions[n.source]?.label||'依赖路线状态')+' · '+v;
  if (KINDS[n.kind].market) {
    const cost = n.max_price ? '，不超过 ' + n.max_price + ' 金币' : '';
    return who + '的' + KINDS[n.kind].label + range + '有' + (n.on_sale ? '打折的' : '') + '「' + v + '」' + cost;
  }
  switch (n.kind) {
    case 'opening': return `${who}的涅奥开局可选「${v}」`;
    case 'capsule': return `${who}的开局扭蛋能开出「${v}」。要计算领取后的奖励，请指定领取扭蛋。`;
    case 'card': return `${who}在${range}的卡牌奖励中见到「${v}」`;
    case 'potion': return `${who}在${range}中至少一场${n.value === 'yes' ? '掉落药水' : n.value === 'no' ? '不掉药水' : '掉落「' + v + '」'}`;
    case 'gold': return `${who}在${range}中至少一场获得 ${v} 金币`;
    case 'shop': return `${who}的商店第 3 栏遗物序列${range}含「${v}」`;
    case 'relic': return `${who}的${TIER[n.tier]}遗物袋${range}含「${v}」`;
    case 'map': return `第一幕为「${v}」`;
    case 'boss': return `${act}首领为「${v}」`;
    case 'ancient': return `${act}先古之民为「${v}」`;
    case 'eventstatic': return `${act}事件候选${range}含「${v}」`;
    case 'event': return `${act}原始事件队列${range}含「${v}」`;
    case 'elite': return `${act}${range}精英战含「${v}」`;
    case 'enemy': return `${act}${range}普通战含「${v}」`;
    case 'chest': return `${act}宝箱遗物含「${v}」`;
  }
  return n.kind;
}

/* ───────── 本地判定（用于命中解释） ───────── */
function seatMatch(r, s, i) {
  const p = s.players[i], a = s.acts?.[r.act - 1];
  const market = KINDS[r.kind].market;
  if (market) {
    const slot = (p.merchant?.[market] || []).findIndex((item, j) => j + 1 >= r.from && j + 1 <= r.to &&
      item.id === r.value && (!r.on_sale || item.sale) && (!r.max_price || item.cost <= r.max_price));
    return slot + 1;
  }
  // 精英、普通战可重复出现：从起点开始查找，取范围内第一次出现。
  const inRange = arr => { const k = (arr || []).indexOf(r.value, r.from - 1); return k >= 0 && k < r.to ? k + 1 : 0; };
  const fights = () => {
    for (let k = r.from - 1; k < r.to; k++) {
      const f = p.fights?.[k];
      if (!f) continue;
      if (r.kind === 'card' && (f.cards.includes(r.value) || f.extra_cards?.includes(r.value))) return k + 1;
      if (r.kind === 'gold' && f.gold === Number(r.value)) return k + 1;
      if (r.kind === 'potion' && (r.value === 'yes' ? f.potion : r.value === 'no' ? !f.potion : f.potion_id === r.value)) return k + 1;
    }
    return 0;
  };
  switch (r.kind) {
    case 'opening': return p.offer.includes(r.value) ? 1 : 0;
    case 'capsule': return p.capsule?.includes(r.value) ? 1 : 0;
    case 'card': case 'potion': case 'gold': return fights();
    case 'shop': return inRange(p.bags?.Shop);
    case 'relic': return inRange(p.bags?.[r.tier]);
    case 'map': return s.acts[0].map === r.value ? 1 : 0;
    case 'boss': return a.bosses.includes(r.value) ? 1 : 0;
    case 'ancient': return a.ancient === r.value ? 1 : 0;
    case 'event': return inRange(a.events);
    case 'eventstatic': return runRules(s) ? inRange(runEvents(s,r.act-1).filter(x=>x.rank).map(x=>x.id)) : 0;
    case 'elite': return inRange(a.elites);
    case 'enemy': return inRange(a.enemies);
    case 'chest': return (s.chests?.[r.act - 1] || []).includes(r.value) ? 1 : 0;
  }
  return 0;
}
// 返回 {ok, seats:[匹配席位], pos, children:[...]}
function evaluate(n, s, seat = -1, bound = false) {
  const seats = s.players.length;
  if (GROUPS[n.kind]) {
    if (n.kind === 'players') {
      const per = [...Array(seats).keys()].map(i => n.children.map(c => evaluate(c, s, i, true)));
      const hit = per.map((r, i) => r.every(x => x.ok) ? i : -1).filter(i => i >= 0);
      return { ok: hit.length >= n.min, seats: hit, per };
    }
    const children = n.children.map(c => evaluate(c, s, seat, bound));
    const ok = n.kind === 'all' ? children.every(c => c.ok) : n.kind === 'any' ? children.some(c => c.ok) : !children[0]?.ok;
    return { ok, children, seats: [] };
  }
  if (!KINDS[n.kind].personal) { const pos = seatMatch(n, s, 0); return { ok: !!pos, pos, seats: [] }; }
  if (bound) { if (seat < 0) return { ok: false, seats: [] }; const pos = seatMatch(n, s, seat); return { ok: !!pos, pos, seats: pos ? [seat] : [] }; }
  const list = [...Array(seats).keys()].filter(i => n.who <= 0 || n.who === i + 1);
  const hits = list.filter(i => seatMatch(n, s, i));
  const ok = n.who === -1 ? hits.length === seats : hits.length > 0;
  return { ok, seats: hits, pos: hits.length === 1 ? seatMatch(n, s, hits[0]) : 0 };
}
// The same ID can appear in a shop, on another seat or after the requested
// encounter. Use the actual query scope for each highlighted result.
function highlights(root, run) {
  const byId = new Map();
  let groupIndex = 0;
  function collect(rule, seats = null, excluded = false) {
    if (!rule) return;
    if (rule.children) {
      if (rule.kind === 'players') seats = run.compact ? run.groups?.[groupIndex++] || [] : evaluateSafe(rule, run)?.seats || [];
      for (const child of rule.children) collect(child, seats, excluded !== (rule.kind === 'not'));
    } else if (!excluded) {
      if (!byId.has(rule.value)) byId.set(rule.value, []);
      byId.get(rule.value).push({ rule, seats });
    }
  }
  collect(root);
  // index is the zero-based player or act. Positions in the UI start at 1.
  return (kind, id, index, position = 1, tier) => (byId.get(id) || []).some(({ rule, seats }) => {
    if (rule.kind !== kind || position < rule.from || position > rule.to) return false;
    if (kind === 'relic' && rule.tier !== tier) return false;
    if (!KINDS[kind].personal) return index + 1 === rule.act;
    if (seats ? !seats.includes(index) : rule.who > 0 && rule.who !== index + 1) return false;
    return !KINDS[kind].market || seatMatch(rule, run, index) === position;
  });
}

/* ───────── API ───────── */
const POST = { 'X-SpireLens': '1', 'Content-Type': 'application/json' };
async function apiError(res) {
  let msg = `请求失败（${res.status}）`;
  try { const j = await res.json(); if (j?.error) msg = j.error; } catch { /* 非 JSON */ }
  if (res.status === 409 && msg.startsWith('请求失败')) msg = '已有搜索在进行，请稍后再试。';
  if (res.status === 429 && msg.startsWith('请求失败')) msg = '当前请求过多，请稍后再试。';
  if ([502, 503, 504].includes(res.status) && msg.startsWith('请求失败')) msg = '计算服务暂时不可用，请稍后再试。';
  return Object.assign(new Error(msg), {status:res.status, retryAfterMs:SpireSearch.retryAfter(res.headers.get('Retry-After'))});
}
async function post(url, body, signal) {
  const res = await fetch(url, { method: 'POST', headers: POST, body: JSON.stringify(body), signal });
  if (!res.ok) throw await apiError(res);
  return res;
}
function normalizeSeed(text, exact) {
  const s = String(text || '').trim().toUpperCase().replace(/O/g, '0').replace(/I/g, '1');
  if (!s.length && exact) return '';
  if (s.length < 1 || s.length > 12 || [...s].some(c => !ALPHABET.includes(c))) throw new Error('种子需为 1–12 位英文字母或数字。');
  if (exact && s.length !== 12) throw new Error('批量搜索起点需为 12 位种子，短种子请使用单种分析。');
  return s;
}
function levels(p) { return p.players.map((_, i) => p.card_unlocks?.[i] ?? 3); }
function unlockLabel(p) {
  return p.card_unlocks?.some(n => n < 3) ? '角色卡组数 ' + levels(p).map((n,i) => 'P' + (i+1) + ' ' + n + '/3').join('、') : '全解锁';
}
function setUnlocks(p, groups) {
  if (groups.some(n => n !== 3)) p.card_unlocks = groups;
  else delete p.card_unlocks;
}
function unlockChooser(p, onchange, details) {
  return p.players.map((hero, i) => {
    const n = levels(p)[i];
    const change = e => {
      const v = levels(p);
      v[i] = Number(e.target.value);
      setUnlocks(p, v);
      onchange();
    };
    const groups = cat.data.card_unlocks?.[hero];
    return h('div', { class: 'pack' },
      h('label', { class: 'pick' }, h('span', { text: seatName(i, p) }),
        h('select', { value: String(n), onchange: change },
          ['初始卡池', '已解锁 1 组', '已解锁 2 组', '全解锁（3 组）'].map((text,k) => h('option', { value: String(k), text })))),
      details && groups ? h('small', { class: 'packlist' }, groups.map((cards,j) => h('span', { class: n > j ? 'unlocked' : '',
        text: '第 ' + (j+1) + ' 组 · ' + cards.map(name).join('、') }))) : null);
  });
}
function allowedCards(p, seat, tier) {
  const id = p.players[seat], deck = cat.data.roster[id];
  const pool = (multi(p) ? deck.multi : deck.solo)[tier] || [];
  const n = p.card_unlocks?.[seat] ?? 3;
  if (n === 3) return pool;
  const hidden = cat.data.card_unlocks[id].slice(n).flat();
  return pool.filter(x => !hidden.includes(x));
}
function partyBody(p = S.party) {
  const out = { version: p.version || S.version, players: p.players.slice(), ascension: p.ascension, picks: (p.picks || p.players.map(() => '')).slice() };
  setUnlocks(out, levels(p));
  if (p.shop_after != null && p.shop_after !== 1) out.shop_after = p.shop_after;
  return out;
}
function validUnlocks(p, v) {
  if (p.shop_after != null && (!versionInfo(v).merchant || !Number.isInteger(p.shop_after) || p.shop_after < 0 || p.shop_after > 3)) return false;
  return p.card_unlocks == null || (versionInfo(v).card_unlocks && Array.isArray(p.card_unlocks) &&
    p.card_unlocks.length === p.players.length && p.card_unlocks.every(x => Number.isInteger(x) && x >= 0 && x <= 3));
}
/* ───────── 提示、复制、弹窗 ───────── */
let toastTimer;
function toast(msg, bad) {
  const t = $('#toast');
  t.textContent = msg; t.hidden = false; t.classList.toggle('bad', !!bad);
  t.classList.remove('show'); void t.offsetWidth; t.classList.add('show');
  clearTimeout(toastTimer); toastTimer = setTimeout(() => { t.classList.remove('show'); t.hidden = true; }, 2600);
}
async function copy(text, label = '已复制') {
  try { await navigator.clipboard.writeText(text); }
  catch {
    const ta = h('textarea', { class: 'offscreen', readonly: true }); ta.value = text;
    (document.querySelector('dialog[open]') || document.body).append(ta); ta.select();
    let ok = false;
    try { ok = document.execCommand('copy'); } catch {}
    ta.remove();
    if (!ok) return toast('复制失败，请手动选择文字。', true);
  }
  toast(label);
}
function modal(title, content, wide) {
  const d = $('#modal');
  $('#dialogTitle').textContent = title;
  $('#body').replaceChildren(content);
  d.classList.toggle('wide', !!wide);
  if (!d.open) d.showModal();
  $('#body').scrollTop = 0;
  return d;
}
const closeModal = () => { const d = $('#modal'); if (d.open) d.close(); };

/* ───────── 队伍面板 ───────── */
function renderParty() {
  const p = S.party, n = p.players.length;
  $('#size').replaceChildren(...[1, 2, 3, 4].map(k => h('button', { class: k === n ? 'on' : '', 'aria-pressed': String(k === n), text: `${k} 人`, onclick: () => setSize(k) })));
  $('#party').replaceChildren(...p.players.map((hero, i) => h('div', { class: 'seat' },
    h('span', { class: 'badge', text: `P${i + 1}` }),
    h('div', { class: 'heroes', role: 'radiogroup', 'aria-label': `P${i + 1} 角色` }, heroes().map(x => h('button', {
      class: 'hero' + (x === hero ? ' on' : ''), dataset: { hero: x }, role: 'radio', 'aria-checked': String(x === hero), title: name(x), text: name(x),
      onclick: () => {
        if (p.players[i] === x) return;
        const v = levels(p); v[i] = 3; setUnlocks(p, v);
        p.players[i] = x; changed(true);
      }
    })))
  )));
  const partial = !!p.card_unlocks?.some(n => n < 3);
  $('#partyModel').textContent = partial ? '原版 · 自定义卡池' : '原版 · 全解锁';
  $('#unlocks').hidden = !cat.data.card_unlocks;
  $('#unlocksText').textContent = partial ? '已调整' : '全解锁';
  $('#cardGroups').replaceChildren(...(cat.data.card_unlocks ? unlockChooser(p, () => changed(true), true) : []));
  const opts = openings().filter(x => x !== 'neows_bones'||SpireDrill.enabled()).sort(byName);
  $('#choices').replaceChildren(...p.players.map((_, i) => h('label', { class: 'pick' }, h('span', { text: seatName(i) }),
    h('select', { value: opts.includes(p.picks[i]) ? p.picks[i] : '', onchange: e => { p.picks[i] = e.target.value; changed(); } },
      h('option', { value: '', text: '不指定' }), opts.map(x => h('option', { value: x, text: openingName(x) }))))));
  p.picks = p.picks.map(x => opts.includes(x) ? x : '');
  const extra=SpireDrill.scenarios(opts);
  if(extra) $('#choices').append(extra);
  const chosen = p.picks.filter(Boolean).length;
  $('#capsuleNote').hidden = cat.detailed_rewards || !p.picks.some(pick => ['small_capsule', 'large_capsule'].includes(pick));
  $('#picksText').textContent = S.tree.alternatives?.length?(S.tree.alternatives.length+1)+' 套方案':chosen ? `已指定 ${chosen} 席` : '可选';
  $('#merchantTiming').hidden = !cat.data.merchant;
  $('#shopAfter').value = String(p.shop_after ?? 1);
  $('#merchantText').textContent = p.shop_after === 0 ? '初始状态' : '普通战 ' + (p.shop_after ?? 1) + ' 场后';
  $('#level').value = String(p.ascension);
}
function setSize(k) {
  const p = S.party;
  while (p.players.length < k) p.players.push(p.players[p.players.length - 1] || 'Ironclad');
  p.players.length = k;
  setUnlocks(p, levels(p));
  p.picks = p.players.map((_, i) => p.picks[i] || '');
  if(S.tree.alternatives) S.tree.alternatives=S.tree.alternatives.map(a=>p.players.map((_,i)=>a[i]||''));
  walk(S.tree, n => { if (n.kind === 'players' || n.scope==='atLeast') n.min = clamp(n.min, 1, k); if (n.who > k) n.who = 0; });
  changed(true);
}

/* ───────── 条件树编辑器 ───────── */
let problems = new Map();
function renderTree() {
  const checked=SpireEditor.validate(S.tree);
  problems=checked.problems;
  S.plan=checked.plan;
  SpireEditor.render();
}
function renderNode(n, parent, bound, depth) {
  return GROUPS[n.kind] ? renderGroup(n, parent, bound, depth) : renderLeaf(n, parent, bound);
}
function remove(n, parent) {
  if (parent.drill===n) delete parent.drill;
  else {
    parent.children.splice(parent.children.indexOf(n),1);
    if ($('#conditions').dataset.view==='timeline') SpireEditor.prune(parent);
  }
  changed();
}
function newLeaf(bound) {
  const r = leaf('opening', '', { who: 0 });
  r.value = choices(r, bound).includes('silken_tress') ? 'silken_tress' : choices(r, bound)[0];
  return r;
}
function renderGroup(n, parent, bound, depth) {
  const full = countNodes(S.tree) >= 100 || depth >= 10;
  const canAdd = !(n.kind === 'not' && n.children.length >= 1) && !full;
  const kinds = Object.keys(GROUPS).filter(k => k !== 'players' || !bound || n.kind === 'players');
  const err = problems.get(n);
  const add = (node) => { n.children.push(node); changed(); };
  return h('div', { class: `group g-${n.kind}` + (parent ? '' : ' root') + (err ? ' invalid' : '') },
    h('div', { class: 'ghead' },
      h('select', { class: 'gkind', 'aria-label': '组合方式', title: GROUPS[n.kind].tip, value: n.kind, onchange: e => {
        n.kind = e.target.value;
        if (n.kind === 'players') { n.min = clamp(n.min || 1, 1, S.party.players.length); walk(n, (c) => { if (!GROUPS[c.kind]) {c.who = 0;delete c.scope;} }); }
        if (n.kind === 'not' && n.children.length > 1) { const inner = group('all', n.children); n.children = [inner]; }
        changed();
      } }, kinds.map(k => h('option', { value: k, text: GROUPS[k].label }))),
      n.kind === 'players' ? h('label', { class: 'min' }, '至少', h('input', { type: 'number', min: 1, max: S.party.players.length, value: n.min, inputmode: 'numeric', onchange: e => { n.min = clamp(int(e.target.value, 1), 1, S.party.players.length); changed(); } }), '人') : null,
      h('span', { class: 'gdesc', text: describe(n, bound) }),
      parent ? SpireEditor.modeControl(n) : null,
      parent ? h('button', { class: 'icon ghost', title: '删除整组', 'aria-label': '删除整组', text: '×', onclick: () => remove(n, parent) }) : null
    ),
    err ? h('p', { class: 'err', text: err }) : null,
    h('div', { class: 'children' }, n.children.map(c => renderNode(c, n, bound || n.kind === 'players', depth + 1)),
      !n.children.length ? h('p', { class: 'empty', text: '组内暂无条件。' }) : null),
    canAdd ? h('div', { class: 'gadd' },
      h('button', { class: 'text', text: '＋ 条件', onclick: () => add(newLeaf(bound || n.kind === 'players')) }),
      h('button', { class: 'text', text: '＋ 任一组', onclick: () => add(group('any', [newLeaf(bound || n.kind === 'players')])) }),
      h('button', { class: 'text', text: '＋ 排除', onclick: () => add(group('not', [newLeaf(bound || n.kind === 'players')])) }),
      !bound && n.kind !== 'players' && S.party.players.length > 1 ? h('button', { class: 'text', text: '＋ 同一人', onclick: () => add(group('players', [newLeaf(true)])) }) : null
    ) : null
  );
}
function renderLeaf(n, parent, bound) {
  const k = KINDS[n.kind];
  const err = problems.get(n);
  const max = k.max(n, S.party);
  const seats = S.party.players.length;
  const child=parent?.drill===n;
  const kinds = Object.keys(KINDS).filter(x => (!bound || KINDS[x].personal) && (x!=='outcome' || n.kind===x || SpireEditor.canBonus(n)));
  const kindOption = x => { const ok = kindAvailable(x, n, bound); return h('option', { value: x, disabled: !ok && x !== n.kind, text: KINDS[x].label + (ok ? '' : '（此版本无数据）') }); };
  const set = (patch, reset) => {
    const wasEvent = ['event','eventstatic'].includes(n.kind);
    if (patch.kind && patch.kind!==n.kind) {
      if (!(wasEvent && ['event','eventstatic'].includes(patch.kind))) delete n.values;
      delete n.route;
      if(patch.kind==='path') n.route=SpirePath.defaults(1);
      delete n.source;delete n.take;delete n.distinct;delete n.sources;delete n.colorless;
      if (patch.kind==='outcome') {n.mode='bonus';n.source='WhisperingHollow.GOLD';}
    }
    Object.assign(n, patch);
    if (reset) {
      n.from = 1;
      n.to = KINDS[n.kind].market ? KINDS[n.kind].max() : ['card', 'potion', 'gold'].includes(n.kind) ? 3 : 1;
    }
    normalizeLeaf(n, bound);
    if (reset && n.kind === 'card' && n.who === -1 && !choices(n, bound).length) n.who = 0;
    const list = choices(n, bound);
    const preserve = wasEvent && ['event','eventstatic'].includes(n.kind);
    if (!n.values && !preserve && !list.includes(n.value)) n.value = (n.kind === 'opening' && list.includes('silken_tress')) ? 'silken_tress' : (n.kind === 'map' && list.includes('Overgrowth') ? 'Overgrowth' : list[0] || '');
    changed();
  };
  const fields = [
    child ? h('b',{text:'扭蛋内的遗物'}) : h('select', { class: 'kind', 'aria-label': '条件类型', value: n.kind,
      disabled:!!(n.drill||n.deep||n.order), title:n.drill||n.deep||n.order?'请先移除下钻或相对顺序再更改类型':null, onchange: e => set({ kind: e.target.value }, true) },
      h('optgroup', { label: '个人条件' }, kinds.filter(x => KINDS[x].personal).map(kindOption)),
      bound ? null : h('optgroup', { label: '全队条件' }, kinds.filter(x => !KINDS[x].personal).map(kindOption))),
    (k.personal||n.deep) && !bound && seats > 1 ? SpireEditor.seatControl(n,set) : null,
    n.kind==='outcome' ? SpireEditor.branchControl(n,set) : null,
    k.act ? h('select', { class: 'act', 'aria-label': '幕', disabled:!!(n.deep||n.order), value: String(n.act), onchange: e => set({ act: int(e.target.value, 1) }, true) },
      [1, 2, 3].map(a => { const ok = a === n.act || choices({ ...n, act: a, from:1 }, bound).length > 0; return h('option', { value: String(a), disabled: !ok, text: `第 ${a} 幕` + (ok ? '' : '（无数据）') }); })) : null,
    k.tier ? h('select', { class: 'tier', 'aria-label': '稀有度', value: n.tier, onchange: e => set({ tier: e.target.value }, true) },
      ['Common', 'Uncommon', 'Rare'].map(t => h('option', { value: t, text: TIER[t] }))) : null,
    n.kind==='path'?null:h('button', { class: 'value' + (choices(n, bound).includes(n.value) ? '' : ' bad'), title:n.deep||n.order?'请先移除下钻或相对顺序再更改目标':'选择目标', disabled:!!(n.deep||n.order), onclick: () => n.values?SpireEditor.multiPicker(n,bound,'all'):openPicker(n, bound) },
      h('span', { text: n.values ? SpireSpec.flat(n).length+' 个目标' : name(n.value) }), h('i', { 'aria-hidden': 'true', text: '▾' })),
    max > 1 && !n.order ? h('span', { class: 'range' }, '第',
      h('input', { type: 'number', min: 1, max, value: n.from, 'aria-label': '起始位置', inputmode: 'numeric', onchange: e => { n.from = clamp(int(e.target.value, 1), 1, max); if (n.to < n.from) n.to = n.from; changed(); } }),
      '–',
      h('input', { type: 'number', min: 1, max, value: n.to, 'aria-label': '结束位置', inputmode: 'numeric', onchange: e => { n.to = clamp(int(e.target.value, 1), 1, max); if (n.from > n.to) n.from = n.to; changed(); } }),
      h('small', { text: `/ ${max}` })) : null
  ];
  return h('div', { class: 'leaf' + (k.personal ? ' personal' : ' team') + (err ? ' invalid' : '') },
    child ? null : SpireEditor.toolbar(n,parent),
    h('div', { class: 'fields' }, fields,
      h('button', { class: 'icon ghost del', title: '删除条件', 'aria-label': '删除条件', text: '×', onclick: () => remove(n, parent) })),
    k.market && cat.data.merchant ? h('div', { class: 'price-filter' },
      h('label', {}, '最高标价', h('input', { type: 'number', inputmode: 'numeric', min: 1, max: 999,
        value: n.max_price ?? '', placeholder: '不限', 'aria-label': '最高标价',
        onchange: e => { n.max_price = e.target.value ? clamp(int(e.target.value, 1), 1, 999) : null; changed(); } }), '金币'),
      n.kind === 'shopcard' ? h('label', {}, h('input', { type: 'checkbox', checked: !!n.on_sale,
        onchange: e => { n.on_sale = e.target.checked; changed(); } }), '只看打折卡') : null) : null,
    n.kind==='path'?SpireMap.controls(n):SpireEditor.targetControls(n,bound),
    h('p', { class: 'desc', text: describe(n, bound) }),
    !err && ['event','eventstatic'].includes(n.kind) ? h('p', { class: 'event-hint', text:
      [eventHint(n, seats, cat.data.event_rules,candidateScope(n).ancient), n.kind === 'eventstatic' ? '按区域、幕数、人数和先古筛选。进房时仍会检查队伍状态。' : '按原始顺序计数，包含可能被跳过的事件。'].filter(Boolean).join(' · ') }) : null,
    n.kind==='path'?null:SpireEditor.extras(n,bound),
    err ? h('p', { class: 'err', text: err }) : null);
}
function openPicker(n, bound) {
  const groups = choiceGroups(n, bound);
  const input = h('input', { type: 'search', class: 'filter', placeholder: '搜索中文名或 ID', autocomplete: 'off', spellcheck: 'false' });
  const list = h('div', { class: 'pickerlist' });
  const draw = () => {
    const q = input.value.trim().toLowerCase();
    const parts = groups.map(g => {
      const items = g.items.filter(x => !q || name(x).toLowerCase().includes(q) || x.toLowerCase().includes(q));
      if (!items.length) return null;
      return h('section', {}, h('h4', { text: `${g.label} · ${items.length}` }), h('div', { class: 'chips' }, items.map(x => {
        const tag = n.kind === 'opening' ? openingTag(x) : eventHint({...n,value:x}, S.party.players.length, cat.data.event_rules);
        return h('button', {
          class: 'chip' + (x === n.value ? ' on' : ''), title: x, onclick: () => {
            if (n.drill && !['large_capsule','small_capsule'].includes(x))
              return toast('请先移除扭蛋子项，再更换开局选项。',true);
            n.value = x; closeModal(); changed();
          }
        }, name(x), tag ? h('small',{text:tag}) : null);
      })));
    }).filter(Boolean);
    let reason = '没有匹配的选项。';
    if (!parts.length && q && n.kind === 'eventstatic') {
      const other = uniq(regions(n.act).flatMap(m => cat.data.maps[m].events)).find(id => name(id).toLowerCase().includes(q) || id.toLowerCase().includes(q));
      if (other) {
        const info = eventStatus(other,n.act,S.party.players.length,cat.data.event_rules,candidateScope(n).ancient);
        reason = name(other) + (info.blocked ? ' ' + info.tag + '。' : ' 不在所选地图或位置内。');
      }
    }
    list.replaceChildren(...(parts.length ? parts : [h('p', { class: 'empty', text: reason })]));
  };
  input.addEventListener('input', draw);
  draw();
  modal(`选择${KINDS[n.kind].label}`, h('div', { class: 'picker' }, input, list));
  setTimeout(() => input.focus(), 30);
}

/* ───────── 状态变化与持久化 ───────── */
function sameQuery(run) {
  if (!run || !S.plan || SpireTasks.canonical(run.query.party)!==SpireTasks.canonical(partyBody()) ||
      SpireTasks.canonical(run.query.filter)!==SpireTasks.canonical(S.plan.filter)) return false;
  const previous=run.spec||SpireSpec.capture(run.query.filter,run.query.party);
  return SpireTasks.canonical(previous)===SpireTasks.canonical(S.plan.spec);
}
function changed(partyChanged) {
  cancelCountdown(true);
  S.party.version = S.version;
  if (partyChanged) walk(S.tree, (n, d, bound) => { if (!GROUPS[n.kind]) normalizeLeaf(n, bound); });
  renderParty();
  renderTree();
  if (S.run && !sameQuery(S.run) && !controller) {
    if (!SpireEditor.rerank(S.run)) S.run=null;
    if (S.page === 'search') renderOutput();
  }
  if (S.inspected && (JSON.stringify(partyBody(S.inspected.party)) !== JSON.stringify(partyBody()) ||
      S.inspected.spec && !SpireEffects.same(S.inspected.spec,S.plan?.spec))) S.inspected = null;
  updateActions();
  saveDraft();
  if (S.page === 'inspect' && !S.inspecting) renderOutput();
}
// 草稿按版本分别保存：{ version, byVersion: { [版本]: { party, tree } }, settings, code }
function draftStore() {
  const d = store.get('draft', null) || {};
  const byVersion = d.byVersion && typeof d.byVersion === 'object' ? d.byVersion : {};
  if (d.party && !d.byVersion) byVersion[LEGACY_VERSION] = { party: d.party, tree: d.tree }; // 旧格式迁移
  return { ...d, byVersion };
}
function saveDraft() {
  if (!S.version) return;
  const d = draftStore();
  d.byVersion[S.version] = { party: { ...S.party, version: S.version }, tree: S.tree, spec:S.plan?.spec };
  store.set('draft', { version: S.version, byVersion: d.byVersion, settings: S.settings, code: S.code });
}
function sanitizeParty(p) {
  if (!p || !Array.isArray(p.players) || p.players.length < 1 || p.players.length > 4) return null;
  if (!p.players.every(x => typeof x === 'string' && Object.hasOwn(cat.data.roster, x))) return null;
  if (!validUnlocks(p, S.version)) return null;
  return partyBody({ ...p, version: S.version, ascension: clamp(int(p.ascension, 0), 0, 10), picks: p.players.map((_, i) => p.picks?.[i] || '') });
}
function restoreDraft(version) {
  const v = draftStore().byVersion[version];
  if (!v) return false;
  const party = sanitizeParty(v.party);
  if (party) S.party = party;
  if (v.spec && party) {
    try {
      const parsed=SpireSpec.restore(v.spec,version);
      if (SpireTasks.canonical(parsed.party)===SpireTasks.canonical(party)) {
        S.tree=parsed.tree;
        return true;
      }
    } catch { /* An unfinished draft may be editable but not executable. */ }
  }
  if (SpireEditor.safeDraft(v.tree)) S.tree = v.tree;
  return !!party;
}
function loadDraft() {
  try {
    const d = draftStore();
    if (d.settings) Object.assign(S.settings, d.settings);
    if (d.code) S.code = d.code;
    restoreDraft(S.version);
  } catch { /* 忽略损坏的草稿 */ }
}

/* ───────── 刷新恢复 ───────── */
let tasks=null, recovering=false, pendingTimer=0, taskChannel=null;
const autoBudget=run=>run?.session.autoMs && run.session.autoMs-run.session.elapsed;
function isCurrent(t) {
  return t && t.app===cat.server_version && meta.versions.some(v=>v.version===t.version &&
    !unavailable(v) && String(v.build||'')===String(t.build||''));
}
function compatible(t) {
  if (!isCurrent(t) || t.version!==S.version) return false;
  const {party,filter,limit,budget,workers,compact}=t.query;
  const before={party:S.party,tree:S.tree};
  try {
    const p=sanitizeParty(party);
    if (!p || SpireTasks.canonical(p)!==SpireTasks.canonical(party) ||
        !Object.hasOwn(GROUPS,filter.kind) || compact!==!!(cat.service && cat.compact_search) ||
        limit>(cat.service?.max_results||200) || budget>(cat.service?.max_budget||100000000) ||
        workers>(cat.service?0:cat.workers||1) || (t.round.autoMs && !cat.service?.auto_ms)) return false;
    S.party=p; S.tree=t.spec?SpireSpec.restore(t.spec,S.version).tree:filter;
    if (p.picks.some(id=>id && !openings(p).includes(id))) return false;
    walk(filter,n=>{
      if (!Object.hasOwn(KINDS,n.kind) && !Object.hasOwn(GROUPS,n.kind)) throw new Error();
    });
    const checked=SpireEditor.validate(S.tree);
    return !checked.problems.size && SpireTasks.canonical(checked.plan.filter)===SpireTasks.canonical(filter);
  } catch { return false; }
  finally { Object.assign(S,before); }
}
function checkDraft(t) {
  const {limit,budget,workers,auto}=S.settings;
  return sameQuery(t) && workers===t.query.workers && !!auto===!!t.round.autoMs &&
    SpireTasks.key({...t.query,party:partyBody(),filter:S.plan.filter,limit,budget},t.spec)===t.queryKey;
}
function readTask(t) {
  const run=SpireTasks.hydrate(t,cat.service);
  run.spec ||= SpireSpec.capture(run.tree,run.party);
  const compiled=SpireSpec.compile(run.spec,t.version);
  run.advanced=compiled.advanced;
  run.bonuses=compiled.bonuses;
  run.bonusOnly=compiled.bonusOnly;
  if (run.status==='interrupted' && (run.session.found===t.query.limit ||
      (!run.session.autoMs && run.session.scanned>=run.session.budget))) run.status='done';
  run.busy=tasks.busy(t.taskId);
  return run;
}
function checkpoint(run,force=false) {
  if (!tasks || run.lost || !run.origin || !run.next || run.detached) return;
  if (!force && performance.now()-run.written<2000) return;
  run.written=performance.now();
  const storage=tasks.save(SpireTasks.capture(run,cat.server_version,versionInfo(run.version).build||''));
  run.storageHint=storage.session<0 ? (storage.recent<0 ? '浏览器存储不可用，刷新会丢失进度。' :
    '无法保存标签页状态。刷新后请从最近搜索载入。') : storage.session===2 ?
    '存储空间不足，仅保存断点和计数。请及时复制种子。' : storage.session===1 ?
    '存储空间不足，仅保存种子和断点。恢复后可重新读取详情。' : storage.recent<0 ?
    '仅在此标签页保存，关闭页面将无法恢复。' : '';
}
function forgetTask(id) {
  if (controller || tasks.busy(id)) return;
  if (S.run?.taskId===id) { cancelCountdown(); S.run=null; }
  tasks.remove(id);
  if (S.page==='saved') renderLibrary(); else renderOutput();
  updateActions();
}
function restoreBanner(run) {
  const panel=h('div',{class:'restore',id:'restore',role:'status',hidden:true});
  if (!run.restored || run.dismissed || run.status==='running' ||
      (run.status==='done' && !run.trimmed && !run.busy)) return panel;
  const line=h('div',{class:'row'});
  const text=run.busy?'另一个标签页正在执行这次搜索。':run.countdown?
    run.countdown+' 秒后从 '+run.next+' 继续。':run.session.autoMs && autoBudget(run)<5000 ?
    '本轮时间已用完。':run.status==='done'?'已恢复上次结果。':run.status==='error'?'上次搜索遇到错误。':
    run.status==='interrupted'?'上次搜索因页面关闭或刷新中断。':run.stopReason==='estimate'?
    '预计用时超过 10 分钟，已暂停。':'上次搜索已停止。';
  panel.hidden=false;
  panel.append(h('div',{},h('b',{text:'已恢复 '+fmt(run.results.length)+' 个种子'}),h('span',{text:text})));
  if (run.trimmed) panel.append(h('small',{text:run.results.length<run.found?
    '只保留了部分种子，累计扫描和命中数已保留。':'部分详情需重新分析。'}));
  if (run.busy) {
    line.append(h('button',{text:'另存为新搜索',onclick:()=>startSearch(true,false,'fork')}));
  } else if (run.status!=='done') {
    line.append(h('button',{class:'primary',id:'restoreContinue',text:run.countdown?'立即继续':
      run.session.autoMs && autoBudget(run)<5000?'开始新一轮':'从断点继续',onclick:()=>startSearch(true)}));
  }
  line.append(h('button',{id:'restoreCancel',text:run.countdown?'取消':'只看结果',onclick:()=>{
    if (run.countdown) cancelCountdown(true);
    else { run.dismissed=true; panel.hidden=true; }
  }}));
  if (!run.busy && !run.countdown) line.append(h('button',{class:'text',text:'丢弃',onclick:()=>forgetTask(run.taskId)}));
  panel.append(line);
  return panel;
}
function cancelCountdown(persist=false) {
  clearTimeout(pendingTimer);
  const r=S.run;
  if (!r?.countdown) return;
  r.countdown=0;
  if (persist) {
    r.status='stopped'; r.stopReason='user';
    // Cancelling a pending resume only modifies this tab. Another tab
    // may have claimed the checkpoint in the meantime.
    if (!tasks.busy(r.taskId) && !(tasks.latest(r.taskId)?.rev>r.rev)) checkpoint(r,true);
  }
  $('#restore')?.replaceWith(restoreBanner(r));
  updateProgress();
}
function scheduleTask(t) {
  const r=S.run;
  if (r?.status!=='interrupted' || S.page!=='search' || !S.settings.auto ||
      autoBudget(r)<5000 || !tasks.available(t,performance.getEntriesByType('navigation')[0]?.type,!document.hidden)) return;
  r.countdown=2;
  const step=()=>{
    if (!r.countdown || r!==S.run || S.page!=='search' || controller || document.hidden ||
        !checkDraft(t) || tasks.busy(t.taskId)) return cancelCountdown(true);
    $('#restore')?.replaceWith(restoreBanner(r));
    pendingTimer=setTimeout(()=>{
      if (r.countdown===1) {
        if (document.hidden || S.run!==r || !checkDraft(t) || tasks.busy(t.taskId)) return cancelCountdown(true);
        startSearch(true,false,'auto');
      } else { r.countdown--; step(); }
    },r.countdown===2 ? 1000 : 1260+Math.random()*280);
  };
  step();
}
async function loadTask(record,resume=false) {
  if (!tasks || controller || recovering) return;
  const t=SpireTasks.newer(record,tasks.latest(record.taskId));
  if (t.version!==S.version && !await switchVersion(t.version,{quiet:true})) return;
  if (!compatible(t)) return toast('这次搜索的版本或条件已不可用，请重新筛选。',true);
  cancelCountdown();
  S.party=clone(t.query.party); S.tree=t.spec?SpireSpec.restore(t.spec,S.version).tree:clone(t.query.filter);
  S.run=readTask(t);
  $('#limit').value=t.query.limit; $('#budget').value=t.query.budget;
  $('#workers').value=t.query.workers; $('#start').value='';
  $('#autoSearch').checked=!!t.round.autoMs;
  readSettings(); changed(false); setPage('search');
  if (!S.run.busy) tasks.save(t);
  if (resume && !S.run.busy) startSearch(true);
  else revealOutput();
}
function recentTasks() {
  const list=h('aside',{class:'recent',hidden:true});
  if (!tasks) return list;
  const all=tasks.list().filter(t=>S.page==='saved'||t.taskId!==S.run?.taskId);
  if (!all.length) return list;
  list.hidden=false;
  list.append(h('h3',{text:'最近搜索'}),h('small',{text:'仅保存在这个浏览器，最多保留 3 次。'}));
  for (const t of all) {
    const same=t.version===S.version;
    const usable=same?compatible(t):isCurrent(t);
    const active=tasks.busy(t.taskId), {party,filter}=t.query;
    const ago=Math.max(0,Math.floor((Date.now()-t.updatedAt)/60000));
    const when=ago<1?'刚刚':ago<60?ago+' 分钟前':new Date(t.updatedAt).toLocaleDateString('zh-CN');
    let n=filter;
    while(n.children) n=n.children[0];
    const label=!usable?'该版本或条件已不可用':active?'另一标签页进行中':!same?'规则版本不同':
      !sameQuery(t)?'条件与当前不同':t.status==='done'?'已完成':'可从断点继续';
    list.append(h('article',{},
      h('div',{},h('b',{text:'v'+t.version+' · '+party.players.map(name).join(' / ')+' · 进阶 '+party.ascension}),
        h('small',{text:(KINDS[n.kind]?.label||'条件')+' · '+name(n.value)+' · 命中 '+fmt(t.cursor.found)+' / 已扫 '+fmt(t.cursor.scanned)}),
        h('small',{text:label+' · '+when})),
      h('div',{class:'row'},
        usable?h('button',{text:same?'载入结果':'切换并恢复',onclick:()=>loadTask(t)}):null,
        usable && same && t.status!=='done'?h('button',{disabled:active,text:'继续',onclick:()=>loadTask(t,true)}):null,
        h('button',{class:'text',disabled:active,text:'删除',onclick:()=>forgetTask(t.taskId)}))));
  }
  return list;
}
function taskChanged() {
  if (!tasks || controller || recovering) return;
  const run=S.run;
  if (run && (run.restored || tasks.busy(run.taskId))) {
    run.busy=tasks.busy(run.taskId);
    if (run.busy) cancelCountdown();
    $('#restore')?.replaceWith(restoreBanner(run));
    updateActions();
  }
  const list=$(S.page==='saved'?'#library .recent':'#output .recent');
  if (list && !list.contains(document.activeElement)) list.replaceWith(recentTasks());
}
function setupTasks() {
  if (location.hash==='#norestore' || store.get('flags',{})?.restore===false) return;
  let local,session,locks;
  try { local=localStorage; } catch {}
  try { session=sessionStorage; } catch {}
  try { locks=navigator.locks; } catch {}
  try {
    taskChannel=new BroadcastChannel('spirelens.tasks');
    taskChannel.onmessage=taskChanged;
  } catch {}
  tasks=SpireTasks.store({local,session,locks,notify:id=>taskChannel?.postMessage(id)});
  window.addEventListener('storage',e=>{
    if (e.key===SpireTasks.listKey || e.key?.startsWith(SpireTasks.prefix)) taskChanged();
  });
  window.addEventListener('pageshow',e=>{
    if (e.persisted) {
      cancelCountdown();
      if (S.run?.detached) { S.run.detached=false; S.run.restored=true; S.run.status='interrupted'; }
      if (S.page==='search') renderOutput();
      taskChanged();
    }
  });
  document.addEventListener('visibilitychange',()=>{
    if (!document.hidden) return taskChanged();
    cancelCountdown(true);
    if (controller && S.run) { SpireSearch.tick(S.run.session); S.run.refresh?.([],true); }
  });
  for (const event of ['input','change','click']) $('#controls').addEventListener(event,()=>cancelCountdown(true),true);
  // A killed tab may miss both the unload and the storage event.
  setInterval(()=>{
    if (!document.hidden && (S.run?.busy || $('.recent button:disabled'))) taskChanged();
  },5000);
}
function restoreTab() {
  if (!tasks) return;
  const t=tasks.current();
  if (tasks.damaged()) toast('旧断点无效，已清除。',true);
  if (!t) return;
  if (!isCurrent(t) || (t.version===S.version && !compatible(t))) {
    tasks.clear();
    toast('上次搜索使用的版本或条件已失效，请重新筛选。',true);
    return;
  }
  if (t.version!==S.version || !checkDraft(t)) return;
  S.run=readTask(t);
  if (S.page==='search') renderOutput();
  updateActions();
  scheduleTask(t);
}
/* ───────── 搜索 ───────── */
function readSettings() {
  const st = S.settings;
  st.limit = clamp(int($('#limit').value, 10), 1, cat.service?.max_results || 200);
  st.budget = clamp(int($('#budget').value, 100000), 1, cat.service?.max_budget || 100000000);
  st.workers = cat.service ? 0 : clamp(int($('#workers').value, 0), 0, cat.workers || 1);
  st.start = $('#start').value.trim();
  st.auto = !!cat.service?.auto_ms && $('#autoSearch').checked;
  $('#limit').value = st.limit; $('#budget').value = st.budget;
  const mode = cat.service ? '服务端计算' : st.workers ? st.workers + ' 线程' : '自动线程';
  $('#settingsText').textContent = st.auto ? `${st.limit} 个 · 自动续搜 · 最多 10 分钟` : `${st.limit} 个 · 扫描 ${wan(st.budget)} · ${mode}`;
  if (cat.service?.auto_ms) {
    const {slice_cpu_ms, slice_wall_ms} = cat.service;
    $('#serviceLimits').textContent = `每段最多扫描 ${wan(st.budget)} 颗，计算预算为 ${slice_cpu_ms/1000} 个 CPU 秒，最长约 ${slice_wall_ms/1000} 秒。` +
      (st.auto ? '按实测速率粗估下一颗的等待时间，预计超过 10 分钟时暂停并保留断点。' : '只搜一段，结束后可从断点继续。') +
      (cat.seed_cache ? '相同查询可共享命中的种子。指定起点或继续搜索将直接扫描，结果仍可加入共享池。' : '');
  }
  saveDraft();
}
function blocking() {
  if (problems.size) return [...problems.values()][0];
  return '';
}
async function startSearch(resume, fresh = false, mode = '') {
  if (controller || recovering || S.switching || S.inspecting) return;
  cancelCountdown();
  if (resume && !sameQuery(S.run)) return toast('条件或队伍已改变，请重新开始筛选。', true);
  readSettings();
  const bad = blocking();
  if (bad) { toast(bad, true); return; }
  let start = '';
  try { start = resume ? S.run.next : fresh ? '' : normalizeSeed(S.settings.start, true); }
  catch (e) { toast(e.message, true); return; }
  const query = { party: partyBody(), filter: clone(S.plan.filter), start, limit: S.settings.limit, budget: S.settings.budget, workers: S.settings.workers };
  if (cat.service && cat.compact_search) query.compact = true;
  if (fresh && cat.seed_cache) query.fresh = true;
  let prev = resume ? S.run : null;
  const id=prev && mode!=='fork'?prev.taskId:SpireTasks.uuid();
  recovering=true;
  updateActions();
  let acquired=false;
  try {
    if (tasks) {
      acquired=await tasks.acquire(id,()=>{
        if (S.run?.taskId===id) { S.run.lost=true; stopSearch(); }
      },mode==='auto');
      if (!acquired) {
        if (prev) { prev.busy=true; prev.restored=true; renderOutput(); }
        return toast('另一个标签页正在执行这次搜索。',true);
      }
      const latest=prev && tasks.latest(id);
      if (latest && latest.rev>prev.rev) {
        if (!compatible(latest) || !sameQuery(latest)) return toast('另一标签页已更新条件，请重新载入。',true);
        prev=S.run=readTask(latest);
        renderOutput();
        if (latest.status==='done' || mode==='auto') return toast('已载入另一标签页保存的进度。');
      }
      if (mode==='auto' && (document.hidden || S.page!=='search' || !tasks.markAuto())) return;
      if (!prev) tasks.clear();
    }
    const continuing=prev && prev.restored && ['interrupted','stopped'].includes(prev.status) &&
      prev.session.found<prev.session.limit && (prev.session.autoMs ? autoBudget(prev)>=5000 :
        prev.session.scanned<prev.session.budget) && !['timeout','estimate','cpu_slice','wall_slice'].includes(prev.stopReason) &&
      query.limit===prev.query.limit && query.budget===prev.query.budget && S.settings.auto===!!prev.session.autoMs;
    if (prev) {
      query.start=prev.next;
      if (prev.query.fresh && cat.seed_cache) query.fresh=true;
    }
    recovering=false;
    await scanFrom(query,prev,id,continuing);
  } finally {
    recovering=false;
    if (acquired) tasks.release();
    updateActions();
  }
}
async function scanFrom(query,prev,id,continuing) {
  const start=query.start;
  S.run = {
    taskId:id, createdAt:prev?.createdAt||Date.now(), rev:prev?.rev||0,
    query, version: S.version, tree: query.filter, party: clone(S.party),
    spec:clone(S.plan.spec),advanced:S.plan.advanced,bonuses:clone(S.plan.bonuses),bonusOnly:S.plan.bonusOnly,
    results: prev ? prev.results : [], base: continuing?prev.base:prev ? { scanned: prev.scanned, found: prev.found, cached:prev.cached, ms: prev.ms } : { scanned: 0, found: 0, cached:0, ms: 0 },
    cached: prev?.cached || 0,
    origin: prev ? prev.origin : '', start, next: start, scanned: prev ? prev.scanned : 0, found: prev ? prev.found : 0, ms: prev ? prev.ms : 0,
    session: continuing?prev.session:SpireSearch.create(query, cat.service, S.settings.auto),
    status: 'running', message: '', rounds: continuing ? prev.rounds : prev ? prev.rounds + 1 : 1
  };
  const run = S.run, ses = run.session;
  const active = new AbortController();
  const known=new Set(run.results.map(r=>r.seed));
  controller = active;
  renderOutput(); updateActions();
  revealOutput();
  const refresh = run.refresh = (rows = [], force=false) => {
    if (run.detached) return;
    run.origin ||= ses.start;
    run.next = ses.next;
    run.scanned = run.base.scanned + ses.scanned;
    run.found = run.base.found + ses.found;
    run.cached = run.base.cached + ses.cached;
    run.ms = run.base.ms + ses.elapsed;
    if (rows.length) {
      const list = $('#results');
      for (const r of rows) {
        if (known.has(r.seed)) continue;
        known.add(r.seed);
        run.results.push(r);
        if (list && !run.bonuses.length) list.append(resultCard(r, run));
      }
      if (list && run.bonuses.length) SpireEditor.drawRanking(run);
      $('#noResults')?.remove();
    }
    checkpoint(run,force || !!rows.length || run.status!=='running');
    updateProgress();
  };
  const timer = ses.autoMs && setTimeout(() => {
    ses.reason = 'timeout';
    if (ses.scanned && ses.found === ses.cached) ses.tier = 'gpu_reserved';
    active.abort();
  }, Math.max(0,ses.autoMs-ses.elapsed));
  const ticker = setInterval(() => { SpireSearch.tick(ses); refresh(); }, 1000);
  try {
    // Keep the projection in the local TaskRecord for v1 compatibility.
    // Never send both representations or silently retry a rejected spec.
    const request=useSpec(run)?{...query,spec:run.spec,bonuses:run.bonuses}:query;
    await SpireSearch.execute(request, ses, {
      signal:active.signal, request:(body,signal)=>{
        if(!body.spec) return post('/api/search',body,signal);
        const {party,filter,bonuses,...wire}=body;
        return post('/api/search',wire,signal);
      },update:refresh
    });
    run.status = ['limit','budget'].includes(ses.reason) ? 'done' : 'stopped';
  } catch (e) {
    if (run.detached) return;
    if (e.name === 'AbortError') {
      run.status = 'stopped';
      run.stopReason=ses.reason||'user';
      run.message = run.next ? '已停止，可从断点继续搜索。' : '已停止。';
    } else {
      run.status = ses.scanned ? 'stopped' : 'error';
      run.message = e.message || '搜索失败。';
      if (!ses.scanned && !prev && !ses.start) run.next = '';
    }
  } finally {
    clearTimeout(timer);
    clearInterval(ticker);
    controller = null;
    delete run.refresh;
    if (run.detached) return;
    SpireSearch.tick(ses);
    ses.waiting = '';
    const reasons = {
      estimate: '粗估下一颗要等 10 分钟以上。',
      timeout: run.next ? '本轮已用满 10 分钟，可从断点继续。' : '连接超时，未收到搜索进度。',
      cpu_slice: '本段计算预算已用完，可从断点继续。',
      wall_slice: '本段已到时间上限，可从断点继续。'
    };
    if (reasons[ses.reason]) run.message = reasons[ses.reason];
    if ($('#noResults')) $('#noResults').textContent = run.status === 'error' ? '请求未完成，请检查上方提示。' :
      '本次扫描范围内没有命中。可放宽条件或继续搜索。';
    refresh(); updateActions();
    if (run.status === 'done') toast(run.found ? '搜索完成，共找到 ' + run.found + ' 个种子。' : '搜索完成，未找到符合条件的种子。');
    else if (run.status === 'error') toast(run.message, true);
  }
}
function etaText(ms) {
  if (ms < 1000) return '不到 1 秒';
  if (ms < 60000) return '约 ' + Math.ceil(ms/1000) + ' 秒';
  if (ms < 3600000) return '约 ' + Math.ceil(ms/60000) + ' 分钟';
  if (ms < 86400000) return '约 ' + Math.ceil(ms/3600000) + ' 小时';
  if (ms < 30 * 86400000) return '约 ' + Math.ceil(ms/86400000) + ' 天';
  return '超过 30 天';
}
function stopSearch() { controller?.abort(); }
function leavingPage() {
  cancelCountdown(true);
  const r=S.run;
  if (!controller || !r || r.detached) return;
  SpireSearch.tick(r.session);
  r.status='interrupted'; r.stopReason='unload';
  r.refresh?.([],true);
  r.detached=true;
  stopSearch();
  tasks?.release();
}

/* ───────── 输出区 ───────── */
function renderOutput() {
  const out = $('#output');
  if (S.page === 'inspect') return out.replaceChildren(inspectView());
  const run = S.run;
  if (!run) return out.replaceChildren(recentTasks(),emptyState());
  const list = h('div', { id: 'results', class: 'results' }, SpireEditor.sorted(run).map(r => resultCard(r, run)));
  out.replaceChildren(restoreBanner(run),progressPanel(run), list);
  if (!run.results.length) out.append(h('p', { id: 'noResults', class: 'empty', text: run.status === 'running' ? '正在扫描，命中的种子会实时出现在这里。' : run.found ? '存储空间不足，未保留之前的种子列表。可从断点继续搜索。' : '本次扫描范围内没有命中。可放宽条件或继续搜索。' }));
  updateProgress();
}
function emptyState() {
  return h('div', { class: 'empty-state' },
    h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '为你的队伍找一颗种子' }),
    h('p', { text: '选好队伍与条件后点击「开始筛选」。每个结果都能展开查看各席奖励和命中原因。' }),
    h('div', { class: 'row' },
      h('button', { text: '载入三人示例', onclick: () => applyPreset(builtinPresets()[0]) }),
      h('button', { text: `分析示例种子 ${EXAMPLE}`, onclick: runExample })),
    notesList(true));
}
function notesList(compact) {
  return h('ul', { class: 'notes' + (compact ? ' compact' : '') }, notes().map(([t, d]) => h('li', {}, h('b', { text: t }), h('span', { text: d }))));
}
function progressPanel(run) {
  return h('div', { class: 'progress', id: 'progress' },
    h('div', { class: 'ptop' },
      h('div', {}, h('strong', { id: 'pStatus' }), h('small', { id: 'pMsg' })),
      h('div', { class: 'row' },
        h('button', { id: 'pStop', class: 'danger', text: '停止', onclick: stopSearch }),
        h('button', { id: 'pFresh', class: 'text', text:'换一批新扫', title:'从随机起点重新扫描，跳过种子池', onclick:()=>startSearch(false,true) }),
        h('button', { id: 'pCopy', class: 'text', text: '复制全部种子', onclick: () => copy(SpireEditor.sorted(run).map(r => r.seed).join('\n'), `已复制 ${run.results.length} 个种子`) }))),
    run.bonuses?.length ? h('p',{class:'hint',text: '在已返回的种子中按加分排序。同分按种子码排列，未知项暂计 0 分。'}) : null,
    h('div', { class: 'bar' }, h('i', { id: 'pBar' })),
    h('dl', { class: 'stats' },
      stat('已扫描', 'pScanned'), stat('命中', 'pFound'), stat('速度', 'pSpeed'), stat('用时', 'pTime'), stat('起点', 'pStart'), stat('断点', 'pNext')),
    h('p', { id: 'pEstimate', hidden:true }),
    h('p', { id: 'pCache', class:'hint', hidden:true }),
    h('p', { id:'pStorage', class:'hint', hidden:true }),
    h('p', { id: 'tierNotice', role:'status', hidden:true }));
}
const stat = (t, id) => h('div', {}, h('dt', { text: t }), h('dd', { id }));
function updateProgress() {
  SpireEditor.difficulty();
  const run = S.run;
  if (!run || !$('#progress')) return;
  const ses = run.session;
  const ratio = Math.max(ses.autoMs ? ses.elapsed / ses.autoMs : ses.scanned / ses.budget, ses.found / ses.limit);
  $('#pBar').style.setProperty('width', `${clamp(ratio * 100, run.status === 'running' ? 1.5 : 0, 100)}%`);
  $('#progress').dataset.status = run.status;
  const label = { running: '正在搜索…', done: '搜索完成', interrupted:'已中断', stopped: '已暂停', error: '搜索失败' }[run.status];
  $('#pStatus').textContent = label + (run.rounds > 1 ? ` · 第 ${run.rounds} 轮` : '');
  const range = ses.autoMs ? `自动续搜 · 第 ${Math.max(1,ses.slices)} 段` : `上限 ${wan(ses.budget)}`;
  $('#pMsg').textContent = ses.waiting || run.message || (run.status === 'running' ? `本轮目标 ${ses.limit} 个 · ${range}` : '');
  const estimate = $('#pEstimate'), notice = $('#tierNotice');
  estimate.hidden = !ses.autoMs || (run.status !== 'running' && ses.tier !== 'gpu_reserved');
  if (!estimate.hidden) {
    const remaining = Math.max(0, Math.ceil((ses.autoMs-ses.elapsed)/1000));
    const next = ses.eta == null ? '正在测量搜索速度' : '粗估下一颗需要' + etaText(ses.eta);
    estimate.textContent = run.status === 'running'
      ? next + ' · 本轮剩余 ' + Math.floor(remaining/60) + ' 分 ' + remaining%60 + ' 秒'
      : next;
  }
  notice.hidden = ses.tier !== 'gpu_reserved';
  if (!notice.hidden) notice.textContent = 'GPU 加速为预留功能，当前未接入。' + (run.next ? '断点已保留。' : '') +
    '可扩大位置范围、减少必须同时满足的条件，或手动继续 CPU 搜索。';
  $('#pScanned').textContent = fmt(run.scanned);
  $('#pFound').textContent = fmt(run.found);
  $('#pSpeed').textContent = run.ms > 0 ? `${fmt(Math.round(run.scanned / run.ms * 1000))}/秒` : '—';
  $('#pTime').textContent = run.ms < 1000 ? run.ms + ' 毫秒' : run.ms < 60000 ? (run.ms / 1000).toFixed(1) + ' 秒' :
    Math.floor(run.ms/60000) + ' 分 ' + Math.floor(run.ms/1000 % 60) + ' 秒';
  $('#pStart').textContent = run.origin || run.start || '—';
  $('#pNext').textContent = run.next || '—';
  $('#pStop').hidden = run.status !== 'running';
  $('#pFresh').hidden = !cat.seed_cache || run.status === 'running' || !run.results.length;
  const cacheNote=$('#pCache');
  cacheNote.hidden = !run.cached;
  cacheNote.textContent = run.cached ? `种子池复用 ${run.cached} 个，本次扫描新找到 ${run.found-run.cached} 个。复用结果已按当前条件复核，不计入扫描量。` : '';
  $('#pCopy').hidden = !run.results.length;
  $('#pStorage').hidden=!run.storageHint;
  $('#pStorage').textContent=run.storageHint||'';
}
function updateActions() {
  const go = $('#go'), resume = $('#resume');
  const running = !!controller || recovering;
  for (const el of $$('#controls article, #presets')) el.inert = running || S.inspecting || S.switching;
  for (const el of $$('#nav button')) el.disabled = running || S.inspecting || S.switching;
  $('#version').disabled = running || S.inspecting || S.switching;
  $('#verline button')?.toggleAttribute('disabled', running || S.inspecting || S.switching);
  if (S.page === 'search') {
    go.disabled = recovering || S.switching || (!running && problems.size > 0);
    go.textContent = running ? '停止搜索' : problems.size ? '请修正 ' + problems.size + ' 项条件' : '开始筛选';
    go.classList.toggle('danger', running);
    go.classList.toggle('primary', !running);
    resume.hidden = running || !sameQuery(S.run) || !S.run.next || S.run.busy;
    if (S.run?.next) resume.textContent = `从 ${S.run.next} 继续`;
  } else {
    go.textContent = S.inspecting ? '分析中…' : '分析种子';
    go.classList.remove('danger'); go.classList.add('primary');
    go.disabled = S.inspecting || S.switching;
    resume.hidden = true;
  }
}

/* ───────── 结果卡片 ───────── */
function useSpec(ctx) {
  return !!(ctx?.spec && SpireDrill.enabled() && ctx.spec.party.version===S.version &&
    (ctx.advanced || ctx.bonuses?.length || ctx.spec.scenarios.length>1 || ctx.spec.scenarios[0].picks.includes('neows_bones')));
}
function resultCard(r, ctx) {
  if (r.seedOnly) return h('article',{class:'result'},h('div',{class:'rhead'},
    h('button',{class:'seed',text:r.seed,title:'复制种子',onclick:()=>copy(r.seed)}),
    h('small',{text:'详情需重新分析'}),
    h('div',{class:'row'},h('button',{class:'go-route',text:'怎么走',onclick:()=>openDetail(r,ctx,'route')}),
      h('button',{class:'text',text:'详情',onclick:()=>openDetail(r,ctx)}))));
  const match = highlights(ctx.bonusOnly?null:ctx.tree, r);
  const acts = r.acts || [];
  const ev = r.compact || r.scenario ? { ok: true } : evaluateSafe(ctx.tree, r);
  const hint = routeSummary(r,ctx);
  return h('article', { class: 'result' },
    h('div', { class: 'rhead' },
      h('button', { class: 'seed', title: '复制种子', text: r.seed, onclick: () => copy(r.seed, `已复制 ${r.seed}`) }),
      h('span', { class: 'tag' + (ev?.ok === false ? ' warn' : ''), text: ctx.bonusOnly?'候选 · 仅加分':
        ev ? (ev.ok ? ctx.bonuses?.length?'必选条件命中':'条件全部命中' : '本地解释未命中') : '' }),
      h('div', { class: 'row' },
        saveButton(r, ctx.party, ctx.tree,ctx.spec),
        h('button', { class: 'go-route', text: '怎么走', onclick: () => openDetail(r, ctx, 'route') }),
        h('button', { class: 'text', text: '详情', onclick: () => openDetail(r, ctx) }))),
    ctx.spec?.scenarios.length>1 && r.scenario?h('small',{class:'scenario-label',text:'方案 '+r.scenario+' · '+r.players.map((p,i)=>'P'+(i+1)+' '+(p.pick?name(p.pick):'不指定')).join(' / ')}):null,
    SpireEditor.scoreLine(ctx,r),
    hint ? h('p', {class:'event-hint route-summary', text:hint}) : null,
    h('div', { class: 'acts' }, acts.map((a, i) => h('div', {},
      h('small', { class: match('map', a.map, i) ? 'hit' : '', text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
      h('span', {}, mark(a.bosses.map(name).join(' / '), a.bosses.some(b => match('boss', b, i)))),
      i ? h('em', {}, mark(name(a.ancient), match('ancient', a.ancient, i))) : null))),
    h('div', { class: 'seats' }, r.players.map((p, i) => h('div', { class: 'seatline' },
      h('span', { class: 'badge', text: `P${i + 1}` }), h('b', { text: name(p.hero) }),
      openingList(p, i, match, false, r.version)))));
}
function openingList(p, i, match, full, version) {
  const eggs = p.capsule || [];
  const badge = (type, id, label, cls = '') => h('span', {
    class: 'relic' + cls + (match(type, id, i) ? ' hit' : ''), text: label
  });
  const picks = p.offer.map((o, k) => badge('opening', o, openingName(o,version) + (p.pick === o ? ' ✓' : ''),
    (k === 2 ? ' cost' : '') + (p.pick === o ? ' picked' : '')));
  const chosen = ['small_capsule', 'large_capsule'].includes(p.pick);
  const extras = eggs.length && (full || chosen || eggs.some(x => match('capsule', x, i))) ?
    h('span', { class: 'capsule-list' }, h('small', { text: chosen ? '扭蛋开出' : '扭蛋预览' }),
      eggs.map(x => badge('capsule', x, name(x)))) : null;
  return h('span', { class: 'offer' }, picks, extras);
}
const mark = (text, hit) => h('span', { class: hit ? 'hit' : '', text });
function evaluateSafe(tree, r) { if (!tree) return null; try { return evaluate(tree, r); } catch { return null; } }
function savedKey(seed, party) { return seed + '|' + JSON.stringify(partyBody(party)); }
function saveButton(r, party, tree,spec) {
  const btn = h('button', { class: 'icon star', 'aria-label': '收藏' });
  const sync = () => { const on = !!savedList().find(x => x.key === savedKey(r.seed, party)); btn.classList.toggle('on', on); btn.textContent = on ? '★' : '☆'; btn.title = on ? '取消收藏' : '收藏'; };
  btn.addEventListener('click', () => { toggleSaved(r, party, tree,spec); sync(); });
  sync();
  return btn;
}

/* ───────── 详情 ───────── */
let lastTab = 'overview';
const expanded = new WeakMap();
async function openDetail(r, ctx, initialTab) {
  const title = `种子 ${r.seed}`;
  const needsMap = !r.route && r.explain?.witnesses?.some(w=>w.result?.kind==='path');
  if ((!r.compact && !needsMap && (!SpireDrill.enabled()||r.players?.[0]?.effects)) || expanded.has(r)) return modal(title, detailView(expanded.get(r) || r, ctx, initialTab), true);
  const pending = h('div', { class: 'empty', text: '正在读取完整奖励和路线…' });
  const dialog = modal(title, pending, true);
  const request = new AbortController();
  const cancel = () => request.abort();
  dialog.addEventListener('close', cancel, { once: true });
  try {
    const party = partyBody(ctx.party);
    const body=useSpec(ctx)?{seed:r.seed,spec:ctx.spec}:
      {seed:r.seed,party,...(SpireDrill.enabled()?{details:true}:{})};
    const response = await post('/api/inspect', body, request.signal);
    const full = await response.json();
    if (!dialog.open || !pending.isConnected) return;
    if (full.compact || full.seed !== r.seed || full.version !== r.version || full.version !== party.version ||
        full.players?.length !== party.players.length || full.players.some((p, i) => p.hero !== party.players[i])) {
      throw new Error('详情与原种子、队伍或版本不一致，请重新分析。');
    }
    if(body.spec && (!full.matched || r.scenario && (full.scenario!==r.scenario || full.score!==r.score) ||
         !SpireSearch.assessment(full,body.spec,ctx.bonuses||[]))) throw Error('命中方案或加分解释不一致，请重新筛选。');
    const content = detailView(full, ctx, initialTab);
    expanded.set(r, full);
    if (ctx===S.run && ctx.bonuses?.length) SpireEditor.drawRanking(ctx);
    modal(title, content, true);
  } catch (e) {
    if (e.name !== 'AbortError' && dialog.open && pending.isConnected) {
      pending.replaceChildren(h('p', { text: e.message || '读取详情失败。' }),
        h('button', { text: '重试', onclick: () => openDetail(r, ctx, initialTab) }));
    }
  } finally {
    dialog.removeEventListener('close', cancel);
  }
}
function shareText(r, party) {
  const lines = [
    `塔镜 SpireLens`,
    `规则版本：${versionText(party.version)}`,
    `种子：${r.seed}`,
    `队伍：${party.players.map((x, i) => `P${i + 1} ${name(x)}`).join(' / ')} · 进阶 ${party.ascension}`
  ];
  if (party.picks.some(Boolean)) lines.push(`开局领取：${party.picks.map((x, i) => `P${i + 1} ${x ? name(x) : '未指定'}`).join(' / ')}`);
  if (r.players[0]?.merchant) lines.push('首店按进店前连续 ' + r.players[0].merchant.after + ' 场普通战计算');
  lines.push(`第一幕：${name(r.acts[0].map)} · 首领 ${r.acts.map(a => a.bosses.map(name).join('+')).join(' → ')}`);
  r.players.forEach((p, i) => lines.push(`P${i + 1} 开局：${p.offer.map(name).join('、')}`));
  r.players.forEach((p, i) => {
    if (p.capsule?.length) lines.push('P' + (i + 1) + ' 扭蛋候选 · ' + p.capsule.map(name).join('、'));
  });
  lines.push(unlockLabel(party) + '。其余内容按全解锁、全地图已发现计算，事件可能跳过。');
  return lines.join('\n');
}
const routes = typeof module !== 'undefined' && module.exports ? require('./route.js') : SpireRoute;
function describeFilter(n,bound,party) {
  if (!n.children) return describe(n,bound,party);
  const label = n.kind==='players' ? '至少 ' + n.min + ' 人各自满足' : GROUPS[n.kind].label;
  return label + '（' + n.children.map(c=>describeFilter(c,bound || n.kind==='players',party)).join('、') + '）';
}
function routeSummary(r,ctx) {
  if(ctx.advanced && ctx.spec && typeof SpireDrill!=='undefined') {
    const lines=[];
    function collect(n,prefix=''){
      if(n.mode==='bonus')prefix+='加分 · ';
      if(n.kind==='not')prefix+='排除 · ';
      if(n.kind==='any')prefix+='可选 · ';
      if(n.kind==='path')lines.push(prefix+SpirePath.describe(n.route));
      else {
        const s=SpireDrill.summary(n);
        if(s)lines.push(prefix+(n.kind==='outcome'?s:name(n.value)+' · '+s));
      }
      n.children?.forEach(c=>collect(c,prefix));
      if(n.drill)collect(n.drill,prefix);
    }
    collect(SpireSpec.restore(ctx.spec).tree);
    if(lines.length) return '查询条件 · '+lines.slice(0,2).join(' / ')+(lines.length>2?' …':'')+'。展开「怎么走」核对实际命中与前提。';
  }
  return ctx.bonusOnly?'':routes.summary(r,ctx.tree,ctx.party,{name,eventHint,runRules});
}
function routePlan(r,ctx) {
  const spec=typeof module!=='undefined' && module.exports ? require('./spec.js') : SpireSpec;
  const optional=ctx.bonuses?.length?spec.score(ctx.bonuses,r,seatMatch).bonusHits:[];
  const party=r.scenario?{...ctx.party,picks:r.players.map(p=>p.pick)}:ctx.party;
  const proofs=r.explain && typeof SpireDrill!=='undefined'?SpireDrill.proofs(r,ctx):[];
  return routes.plan(r,party,ctx.tree,{name,openingName,runRules,runEvents,versionText,unlockLabel,
    proofs,verified:!!ctx.advanced,sceneCount:ctx.spec?.scenarios?.length,
    tier:TIER,describeFilter,evaluateSafe,seatMatch},optional,ctx.bonusOnly);
}
function routeTab(plan) {
  return h('div',{class:'route'},
    h('div',{class:'route-intro'},
      h('div',{},h('h3',{text:'怎么走 · 防歪约束'}),h('p',{class:'hint',text:plan.note})),
      h('button',{class:'primary copy-route',text:'复制路线（带约束）',onclick:()=>copy(routes.text(plan),'已复制路线和约束')})),
    plan.checks.length?h('details',{class:'route-checks'},
      h('summary',{},'全队防歪清单',h('small',{text:'按所选分支核对 · 仅本次查看有效'})),
      plan.checks.map(check=>h('label',{},h('input',{type:'checkbox'}),h('span',{text:check})))):null,
    h('ol',{class:'itinerary'},plan.groups.map(group=>h('li',{},
      h('h4',{text:group.label}),
      h('dl',{},group.items.map(x=>h('div',{},
        h('dt',{text:x.tag}),h('dd',{},x.body,x.note ? h('small',{text:x.note}) : null))))))));
}
function detailView(r, ctx, initialTab) {
  const party = ctx.party, tree = ctx.tree;
  const ver = party.version || S.version;
  const foreign = ver !== S.version;
  const match = highlights(ctx.bonusOnly?null:tree, r);
  let guide,atlas;
  const tabs = [
    ['overview', '概览', () => overviewTab(r, match)],
    ...(foreign ? [] : [['route', '怎么走', () => guide??=routeTab(routePlan(r,ctx))]]),
    ...(!foreign&&cat.route_maps?[['atlas','路线图',()=>atlas??=SpireMap.panel(r,ctx)]]:[]),
    ...(r.players.every(p=>p.effects)?[['effects','下钻',()=>SpireDrill.panel(r,ctx)]]:[]),
    ...(r.players.every(p => p.merchant) ? [['merchant', '首店库存', () => merchantView(r, match)]] : []),
    ...r.players.map((p, i) => [`p${i}`, `P${i + 1} ${name(p.hero)}`, () => playerTab(r, i, match)]),
    ['map', '地图与战斗', () => mapTab(r, match)],
    ['why', '命中解释', () => r.matched===false || (r.explain&&ctx.advanced)?SpireDrill.explain(r,ctx):ctx.bonusOnly?h('p',{class:'hint',text:'本次没有必选条件。候选种子按上方加分项排序，未知项暂计 0 分。'}):whyTab(r, tree)]
  ];
  const panel = h('div', { class: 'tabpanel' });
  const current = tabs.find(t => t[0] === (initialTab || lastTab)) || tabs[0];
  const bar = h('div', { class: 'tabs', role: 'tablist' }, tabs.map(([key, label, fn]) => h('button', {
    role: 'tab', class: key === current[0] ? 'on' : '', 'aria-selected': String(key === current[0]), dataset: { key }, text: label,
    onclick: e => { lastTab = key; $$('button', bar).forEach(b => { b.classList.toggle('on', b === e.currentTarget); b.setAttribute('aria-selected', String(b === e.currentTarget)); }); panel.replaceChildren(fn()); }
  })));
  panel.append(current[2]());
  return h('div', { class: 'detail' },
    h('div', { class: 'dhead' },
      h('div', {}, h('div', { class: 'seed big', text: r.seed }),
        h('small', { text: `${party.players.map(name).join(' · ')} · 进阶 ${party.ascension} · ${unlockLabel(party)}` }),
        h('small', { class: 'vertag' + (versionInfo(ver).branch === 'public' ? '' : ' beta'), text: versionText(ver) })),
      h('div', { class: 'row' },
        saveButton(r, party, tree,ctx.spec),
        h('button', { text: '复制种子', onclick: () => copy(r.seed) }),
        h('button', { text: '复制分享文本', onclick: () => copy(shareText(r, r.scenario?{...party,picks:r.players.map(p=>p.pick)}:party), '已复制分享文本') }),
        h('button', { class: 'text', text: '复制 JSON', onclick: () => { const v = versionInfo(ver); copy(JSON.stringify({ version: v.version, branch: v.branch || '', build: v.build || '', party: partyBody(party), filter: tree ? serialize(tree) : null, spec:ctx.spec, result: r }, null, 2), '已复制 JSON'); } }))),
    r.matched===false?h('p',{class:'warn',text:'这颗种子未满足必选条件。以下按默认方案预览。'}):null,
    ctx.spec?.scenarios?.length>1 && r.scenario?h('p',{class:'scenario-label',text:'方案 '+r.scenario+' · '+r.players.map((p,i)=>'P'+(i+1)+' '+(p.pick?name(p.pick):'不指定')).join(' / ')}):null,
    foreign || r.matched===false ? null : SpireEditor.scoreLine(ctx,r,true),
    foreign ? h('p', { class: 'err', text: `该结果属于 ${versionText(ver)}，当前载入的是 ${S.version}。名称按当前数据显示，可能有出入；命中解释已停用。` }) : null,
    bar, panel);
}
function list(items, match, kind, index, tier) {
  return h('ol', { class: 'seq' }, items.map((x, k) => h('li', { class: match(kind, x, index, k + 1, tier) ? 'hit' : '', title: x }, h('span', { text: name(x) }))));
}
function eventPreview(r, i, match) {
  const candidates = !!runRules(r);
  const top = runEvents(r,i).filter(x => x.rank).slice(0,5);
  return [h('dt',{text:candidates ? '候选前 5' : '原始前 5'}), h('dd',{},top.map(x => {
    const hit = match('event',x.id,i,x.raw) || (candidates && match('eventstatic',x.id,i,x.rank));
    return h('span',{class:'pill' + (hit ? ' hit' : ''), text:name(x.id) + (x.note ? ' *' : ''),title:x.note || null});
  })), candidates && top.some(x=>x.note) ? [h('dt',{text:'*'}),h('dd',{text:'有额外前提，详见地图与战斗。'})] : null];
}
function overviewTab(r, match) {
  return h('div', { class: 'grid' },
    r.acts.map((a, i) => h('section', { class: 'card' },
      h('h4', { class: match('map', a.map, i) ? 'hit' : '', text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
      h('dl', { class: 'kv' },
        h('dt', { text: '首领' }), h('dd', {}, a.bosses.map((b, k) => h('span', { class: 'pill' + (match('boss', b, i) ? ' hit' : ''), text: (a.bosses.length > 1 ? (k ? '第二首领 ' : '第一首领 ') : '') + name(b) }))),
        h('dt', { text: '先古' }), h('dd', {}, h('span', { class: 'pill' + (match('ancient', a.ancient, i) ? ' hit' : ''), text: name(a.ancient) })),
        h('dt', { text: '宝箱' }), h('dd', {}, (r.chests?.[i] || []).map(c => h('span', { class: 'pill' + (match('chest', c, i) ? ' hit' : ''), text: name(c) }))),
        eventPreview(r,i,match)))),
    h('section', { class: 'card span' }, h('h4', { text: '开局三选一' }),
      r.players.map((p, i) => h('div', { class: 'seatline' }, h('span', { class: 'badge', text: `P${i + 1}` }), h('b', { text: name(p.hero) }),
        openingList(p, i, match, true,r.version)))));
}
function merchantView(r, match) {
  const after = r.players[0].merchant.after;
  const section = (i, kind, title, entries) => h('section', { class: 'shelf' },
    h('h5', { text: title }), h('ol', {}, entries.map((item, j) =>
      h('li', { class: (match(kind, item.id, i, j + 1) ? 'hit ' : '') + (item.sale ? 'sale' : '') },
        h('small', { text: String(j + 1) }), h('span', { title: item.id, text: name(item.id) }),
        item.sale ? h('em', { text: '打折' }) : j >= 5 ? h('em', { text: '无色' }) : null,
        h('b', { text: item.cost + ' 金' })))));
  return h('div', { class: 'stock' },
    h('h4', { text: '第一幕首家普通商店 · ' + (after ? '连续 ' + after + ' 场普通战后' : '初始状态') }),
    h('p', { class: 'hint', text: '标价计入商店本身的打折卡。未计其他折扣、补货或进店前的额外抽取。可在队伍下方的「第一家商店」调整进店时机。' }),
    h('div', { class: 'grid' }, r.players.map((p, i) =>
      h('article', { class: 'card' },
        h('h4', {}, h('span', { class: 'badge', text: 'P' + (i + 1) }), ' ' + name(p.hero),
          h('small', { text: '删牌 ' + p.merchant.removal + ' 金' })),
        section(i, 'shopcard', '卡牌', p.merchant.cards),
        section(i, 'shoprelic', '遗物', p.merchant.relics),
        section(i, 'shoppotion', '药水', p.merchant.potions)))));
}
function battleView(f, index, i, match) {
  const bundle = (cards, label) => h('div', { class: 'cards' },
    label ? h('small', { text: label }) : null,
    cards.map(c => h('span', { class: 'cardname' + (match('card', c, i, index + 1) ? ' hit' : ''), text: name(c) })));
  const drop = f.potion ? f.potion_id ? name(f.potion_id) : '掉落药水' : '无药水';
  const hit = match('potion', f.potion_id, i, index + 1) || match('potion', f.potion ? 'yes' : 'no', i, index + 1);
  return h('div', { class: 'fight' },
    h('div', { class: 'row loot' }, h('small', { text: '第 ' + (index + 1) + ' 场' }),
      f.gold != null ? h('span', { class: 'coins' + (match('gold', String(f.gold), i, index + 1) ? ' hit' : ''), text: f.gold + ' 金币' }) : null,
      h('span', { class: 'potion' + (f.potion ? ' yes' : '') + (hit ? ' hit' : ''), text: drop })),
    bundle(f.cards, f.extra_cards ? '第一组' : ''),
    f.extra_cards ? bundle(f.extra_cards, '转经轮') : null);
}
function playerTab(r, i, match) {
  const p = r.players[i];
  const chosen = ['small_capsule', 'large_capsule'].includes(p.pick);
  const bag = (t, n) => h('details', { class: 'card', open: t !== 'Rare' }, h('summary', { text: `${TIER[t]}遗物袋 · 共 ${p.bags?.[t]?.length || 0}` }),
    list((p.bags?.[t] || []).slice(0, n), match, 'relic', i, t), (p.bags?.[t]?.length || 0) > n ? h('button', { class: 'text', text: '显示全部', onclick: e => { e.currentTarget.parentElement.querySelector('ol').replaceWith(list(p.bags[t], match, 'relic', i, t)); e.currentTarget.remove(); } }) : null);
  return h('div', { class: 'grid' },
    h('section', { class: 'card' }, h('h4', { text: '开局三选一' }),
      h('div', { class: 'offer col' }, p.offer.map((o, k) => h('span', { class: 'relic' + (k === 2 ? ' cost' : '') + (match('opening', o, i) ? ' hit' : '') + (p.pick === o ? ' picked' : ''), text: `${openingName(o,r.version)}${k === 2 ? ' · 代价' : ''}${p.pick === o ? ' · 已领取' : ''}` }))),
      p.capsule?.length ? h('p', { class: 'capsule-list' }, h('small', { text: chosen ? '扭蛋开出' : '扭蛋预览' }),
        p.capsule.map(id => h('span', { class: 'relic' + (match('capsule', id, i) ? ' hit' : ''), text: name(id) }))) : null,
      chosen ? h('p', { class: 'hint', text: p.capsule?.length ? '战斗奖励已计入扭蛋效果。下方展示初始遗物袋。' :
        '此版本仅计算扭蛋占用的随机数。实际开出的遗物可能改变卡牌与药水。' }) : !p.pick ?
        h('p', { class: 'hint', text: '未指定领取，战斗奖励按开局未消耗奖励随机数计算。' }) : null),
    h('section', { class: 'card' }, h('h4', { text: '前三场普通战奖励' }),
      (p.fights || []).map((f, k) => battleView(f, k, i, match))),
    h('section', { class: 'card' }, h('h4', { text: '商店第 3 栏遗物序列' }), list((p.bags?.Shop || []).slice(0, 8), match, 'shop', i),
      h('details', {}, h('summary', { text: `全部 ${p.bags?.Shop?.length || 0} 项` }), list(p.bags?.Shop || [], match, 'shop', i))),
    bag('Common', 8), bag('Uncommon', 8), bag('Rare', 8));
}
function eventQueue(r, i, match) {
  const items = r.acts[i].events;
  if (!runRules(r)) return h('details', {}, h('summary', { text: `原始事件队列 ${items.length} 个` }), list(items,match,'event',i),
    h('p',{class:'hint', text:'原始队列未筛选触发前提，实际遇到的事件可能跳位。'}));
  const rows = runEvents(r,i);
  const selected = rows.filter(x=>x.rank).length;
  return h('details', {class:'event-queue'},
    h('summary', {text:`事件候选 ${selected} 个 · 原始 ${items.length} 个`}),
    h('p', {class:'hint',text:'候选按区域、幕数、人数和本局先古筛选。队伍状态、当前楼层等仍可能使事件跳过，顺序不对应问号房编号。'}),
    h('ol',{},rows.map(x=>{
      const hit = match('event',x.id,i,x.raw) || (x.rank && match('eventstatic',x.id,i,x.rank));
      const note = [x.tag,x.note].filter(Boolean).join(' · ');
      return h('li',{class:(hit ? 'hit ' : '') + (x.rank ? '' : 'skipped')},
        h('small',{text:(x.rank ? '候选 ' + x.rank : '跳过') + ' · 原 ' + x.raw}),
        h('span',{},name(x.id),note ? h('small',{text:note}) : null));
    })));
}
function mapTab(r, match) {
  return h('div', { class: 'grid' }, r.acts.map((a, i) => h('section', { class: 'card' },
    h('h4', { class: match('map', a.map, i) ? 'hit' : '', text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
    h('details', { open: true }, h('summary', { text: `普通战 ${a.enemies.length} 场` }), list(a.enemies, match, 'enemy', i)),
    h('details', {}, h('summary', { text: `精英战 ${a.elites.length} 场` }), list(a.elites, match, 'elite', i)),
    eventQueue(r,i,match))));
}
function whyTab(r, tree) {
  const res = evaluateSafe(tree, r);
  if (!res) return h('p', { class: 'empty', text: tree ? '无法解释：当前条件与该结果的队伍不一致。' : '该结果与当前版本不同，命中解释已停用。请切换到对应版本后重新分析。' });
  const node = (n, e, bound) => {
    const seat = i => seatName(i, { players: r.players.map(p => p.hero) });
    const seats = !bound && e.seats?.length ? ` · ${e.seats.map(seat).join('、')}` : '';
    let pos = e.pos && KINDS[n.kind]?.max(n, { players: r.players }) > 1 ? ` · 位于第 ${e.pos} ${KINDS[n.kind].unit || '位'}` : '';
    if (e.pos && n.kind === 'eventstatic') pos += ' · 原始第 ' + (r.acts[n.act-1].events.indexOf(n.value)+1) + ' 位';
    const note = eventHint(n,r.players.length,runRules(r),r.acts[n.act-1]?.ancient);
    if (note) pos += ' · ' + note;
    return h('li', { class: e.ok ? 'ok' : 'no' },
      h('span', { class: 'mark', text: e.ok ? '✓' : '✗' }),
      h('span', { text: describe(n, bound) }), h('small', { text: seats + pos }),
      e.per ? e.per.map((row, i) => h('details', { open: e.seats.includes(i) || !e.ok },
        h('summary', { text: seat(i) + ' · ' + row.filter(v => v.ok).length + '/' + n.children.length + ' 项命中' }),
        h('ul', {}, n.children.map((c, j) => node(c, row[j], true))))) :
        n.children ? h('ul', {}, n.children.map((c, j) => node(c, e.children[j], bound))) : null);
  };
  return h('div', {},
    h('p', { class: 'verdict ' + (res.ok ? 'ok' : 'no'), text: res.ok ? '该种子满足当前全部条件。' : '该种子不满足当前条件（以下为逐条结果）。' }),
    h('ul', { class: 'why' }, node(tree, res, false)),
    h('p', { class: 'hint', text: '浏览器根据返回结果逐项复算。展开各席位可查看同一玩家满足了哪些条件。' }));
}

function openHistory() {
  const file = h('input', { type: 'file', accept: '.run,.json', id: 'historyFile' });
  const status = h('div', { 'aria-live': 'polite', class: 'comparison' });
  const error = e => status.replaceChildren(h('p', { class: 'err', text: e.message || '无法读取这局历史记录。' }));
  const render = async (run, button) => {
    button.disabled = file.disabled = true;
    for (const select of $$('select', status)) select.disabled = true;
    try {
      const { rows, skipped, selected } = await SpireHistory.compare(run, async body => (await post('/api/inspect', body)).json());
      const ok = rows.filter(row => row.ok);
      const diff = rows.filter(row => !row.ok);
      const lookup = new Map(Object.entries(cat.names).map(([id, cn]) => [SpireHistory.key(id), cn]));
      const display = entries => entries.map(s => s === 'yes' || s === 'no' ? name(s) : lookup.get(SpireHistory.key(s)) || s).join(' · ');
      const line = row => h('div', { class: 'compared' + (row.ok ? '' : ' diff') },
        h('strong', { text: (row.ok ? '✓ ' : '△ ') + row.title }),
        h('div', {}, h('span', { text: (row.ok ? '' : '记录中为 ') + display(row.actual) }),
          row.positions ? h('small', { text: '对应候选位置 ' + row.positions.map(n => n || '未找到').join('、') })
            : !row.ok ? h('small', { text: '预测为 ' + display(row.expected) }) : null));
      const adjust = () => {
        const edit = h('section', { class: 'card' }, h('h4', { text: '调整角色卡牌的解锁组数' }),
          h('p', { class: 'hint', text: '调整后会按新的假设重新计算。历史记录不能证明当时的解锁进度。' }),
          unlockChooser(run.party, () => {}, false));
        const again = h('button', { class:'primary', text:'重新核对', onclick: () => render(run, again) });
        edit.append(again); status.replaceChildren(edit);
      };
      const load = async () => {
        if (selected.version !== S.version && !await switchVersion(selected.version, { quiet: true })) return;
        S.party = selected; S.code = run.seed; $('#code').value = run.seed;
        closeModal(); changed(true); setPage('inspect'); inspect();
      };
      status.replaceChildren(h('div', {},
        h('div', { class: 'row between' }, h('h3', { text: run.seed + ' · v' + selected.version }), versionInfo(selected.version).card_unlocks ? h('button', { text: '调整卡牌进度', onclick: adjust }) : null, h('button', { text: '用此队伍分析', onclick: load })),
        h('p', { class: 'summary', text: ok.length + ' 项一致 · ' + diff.length + ' 项差异 · ' + skipped.length + ' 项跳过' }),
        h('p', { class: 'hint', text: '核对前提为' + unlockLabel(selected) + '。商店只核对第 3 栏遗物。事件只比较相对次序，宝箱与卡牌忽略顺序。战斗奖励只比较开局后连续普通战，最多三场。记录中的金币可能含额外收入。' }),
        diff.length ? h('section', { class: 'card' }, h('h4', { text: '需要复核' }), diff.map(line),
          h('p', { class: 'hint', text: '解锁进度、额外抽取和路线都可能影响预测。历史记录无法还原所有前提。' })) : null,
        ok.length ? h('details', { class: 'card', open: !diff.length }, h('summary', { text: '一致的项目（' + ok.length + '）' }), ok.map(line)) : null,
        skipped.length ? h('details', { class: 'card' }, h('summary', { text: '跳过的项目' }), skipped.map(t => h('p', { text: t }))) : null));
    } catch (e) { error(e); }
    finally { file.disabled = false; }
  };
  file.addEventListener('change', async () => {
    const selected = file.files[0];
    if (!selected) return;
    file.value = '';
    try {
      if (selected.size > 8 * 1024 * 1024) throw new Error('单局文件不得超过 8 MB。');
      const run = SpireHistory.parse(await selected.text());
      const info = meta.versions.find(v => v.version === run.party.version);
      if (unavailable(info)) throw new Error('这局使用 v' + run.party.version + '，暂无对应规则。已停止核对。');
      const inputs = info.card_unlocks ? h('details', { class: 'card' }, h('summary', { text: '按角色卡牌解锁进度核对' }),
        h('p', { class: 'hint', text: '记录未包含完整解锁进度。默认全解锁，也可按当时的卡组数量指定。' }),
        unlockChooser(run.party, () => {}, false)) : null;
      const check = h('button', { class: 'primary', text: '核对这局', onclick: () => render(run, check) });
      status.replaceChildren(h('h3', { text: run.seed + ' · ' + info.label + ' v' + run.party.version }),
        h('p', { text: run.party.players.map(name).join(' · ') + '，进阶 ' + run.party.ascension }),
        ...(inputs ? [inputs] : []),
        h('p', { class: 'hint', text: '点击核对后，仅将版本、种子、角色顺序、进阶、指定的卡牌进度和可模拟的开局领取交给塔镜服务计算。' }), check);
    } catch (e) { error(e); }
  });
  modal('实战核对', h('div', { class: 'source' },
    h('p', { text: '选择 Steam 存档的 history 目录里的一局 .run 文件。支持标准模式和 1–4 人队伍。' }),
    h('p', { class: 'hint', text: '原文件和玩家身份只在浏览器中读取。点击核对后，种子、版本、角色顺序、进阶、卡牌组数及可模拟的开局领取会发送到' + (cat.service ? '当前站点的计算服务器。' : '运行塔镜的电脑。') }),
    h('label', { class: 'filepick' }, '选择 .run 文件', file), status), true);
}

/* ───────── 单种分析 ───────── */
async function inspect(noFilter=false) {
  if (controller || S.inspecting || S.switching) return;
  let seed;
  try { seed = normalizeSeed($('#code').value); } catch (e) { toast(e.message, true); return; }
  $('#code').value = seed; S.code = seed; saveDraft();
  S.inspecting = true; updateActions();
  $('#output').replaceChildren(h('div', { class: 'loading' }, h('i'), '正在分析 ', seed, ' …'));
  revealOutput();
  try {
    const res = await post('/api/inspect', !noFilter && useSpec(S.plan)?{seed,spec:S.plan.spec}:
      { seed, party: partyBody(),...(SpireDrill.enabled()?{details:true}:{}) });
    const result = await res.json();
    if (result?.version !== S.version) throw new Error(`服务端返回的是 ${result.version} 的结果，与当前 ${S.version} 不符，已拒绝显示。`);
    S.inspected = { result, party: clone(S.party), noFilter, spec:!noFilter && S.plan?.spec };
  } catch (e) {
    S.inspected = { error: e.message, party: clone(S.party), noFilter };
  } finally {
    S.inspecting = false; updateActions(); renderOutput();
  }
}
function inspectView() {
  const it = S.inspected;
  if (!it) return h('div', { class: 'empty-state' }, h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '输入种子码，查看整局预测' }),
    h('p', { text: '会展示每幕首领、先古、事件与战斗队列，以及每位玩家的开局选项、前三场奖励和遗物袋顺序。' }),
    h('div', { class: 'row' }, h('button', { text: `试试 ${EXAMPLE}（铁甲 · 静默 · 静默，v${S.version}）`, onclick: runExample })));
  if (it.error) return h('div', { class: 'error-state' }, h('h3', { text: '无法分析该种子' }), h('p', { text: it.error }), h('button', { text: '重试', onclick: () => inspect(it.noFilter) }));
  return h('div', { class: 'panel' }, detailView(it.result, it.noFilter ? { party:it.party,tree:null } : { party: it.party,
    tree: S.plan?.filter, advanced:S.plan?.advanced, spec:S.plan?.spec, bonuses:S.plan?.bonuses, bonusOnly:S.plan?.bonusOnly }));
}

/* ───────── 收藏 ───────── */
// 旧收藏没有版本字段：补上迁移版本，并让 key 包含版本。
const savedList = () => store.get('saved', []).map(x => {
  if (x.party && !x.party.version) { const party = { ...x.party, version: x.version || LEGACY_VERSION }; return { ...x, party, version: party.version, key: savedKey(x.seed, party) }; }
  return { ...x, version: x.version || x.party?.version };
});
function toggleSaved(r, party, tree,spec) {
  const all = savedList(), key = savedKey(r.seed, party);
  const k = all.findIndex(x => x.key === key);
  if (k >= 0) { all.splice(k, 1); toast('已取消收藏'); }
  else {
    if (all.length >= 300) { toast('收藏夹最多 300 条，请先清理。', true); return; }
    const body = partyBody(party);
    all.unshift({ key, seed: r.seed, party: body, result: r, filter:tree ? serialize(tree) : null, spec, note: '', time: Date.now(), version: body.version, build: versionInfo(body.version).build || '' });
    toast('已加入收藏夹');
  }
  store.set('saved', all); updateSavedCount();
  if (S.page === 'saved') renderLibrary();
}
function updateSavedCount() { const n = savedList().length; $('#savedCount').textContent = n ? String(n) : ''; }
function renderLibrary() {
  const every = savedList();
  const all = S.savedFilter ? every.filter(x => x.version === S.version) : every;
  const lib = $('#library');
  const head = h('div', { class: 'libhead' },
    h('p', { text: every.length ? `共 ${every.length} 条${S.savedFilter ? `，当前版本 ${S.version} 有 ${all.length} 条` : ''}，保存在本机浏览器中。` : '' }),
    h('div', { class: 'row' },
      every.length ? h('button', { class: S.savedFilter ? 'on' : '', 'aria-pressed': String(S.savedFilter), text: S.savedFilter ? '显示全部版本' : '只看当前版本', onclick: () => { S.savedFilter = !S.savedFilter; renderLibrary(); } }) : null,
      all.length ? h('button', { text: '复制全部种子', onclick: () => copy(all.map(x => x.seed).join('\n')) }) : null,
      all.length ? h('button', { text: '导出', onclick: () => copy(JSON.stringify(all.map(({ result, ...x }) => x)), '已复制收藏 JSON') }) : null,
      h('button', { text: '导入', onclick: importSaved })));
  if (!all.length) return lib.replaceChildren(head,recentTasks(), h('div', { class: 'empty-state' }, h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '收藏夹还是空的' }), h('p', { text: '在搜索结果或单种分析里点 ☆ 即可收藏，可添加备注、随时复查。' })));
  lib.replaceChildren(head,recentTasks(), h('div', { class: 'library' }, all.map(item => {
    const party = { ...item.party, version: item.version, picks: item.party.picks || item.party.players.map(() => '') };
    const same = item.version === S.version;
    return h('article', { class: 'result saved' },
      h('div', { class: 'rhead' },
        h('button', { class: 'seed', text: item.seed, title: '复制种子', onclick: () => copy(item.seed) }),
        h('span', { class: 'tag', text: `${party.players.map(name).join(' · ')} · 进阶 ${party.ascension} · ${unlockLabel(party)}` }),
        h('span', { class: 'vertag' + (versionInfo(item.version).branch === 'public' ? '' : ' beta'), title: '收藏时使用的规则版本', text: versionText(item.version) }),
        h('div', { class: 'row' },
          item.result ? h('button', { class: 'text', text: '详情', onclick: () => openDetail(item.result, SpireEditor.savedContext(item,party,same)) }) : null,
          h('button', { class: 'text', text: same ? '重新分析' : `切换到 ${item.version} 并分析`, onclick: async () => {
            if (!same && !await switchVersion(item.version, { quiet: true })) return;
            const p = sanitizeParty(party);
            if (!p) return toast(`收藏中的角色在 ${S.version} 中不可用。`, true);
            const context=SpireEditor.savedContext(item,p,true);
            if (context.spec) S.tree=SpireSpec.restore(context.spec,p.version).tree;
            S.party = p; S.code = item.seed; $('#code').value = item.seed; changed(true); setPage('inspect'); inspect(!context.spec);
          } }),
          h('button', { class: 'icon ghost', 'aria-label': '删除', title: '删除', text: '×', onclick: () => {
            store.set('saved', savedList().filter(x => x.key !== item.key)); updateSavedCount(); renderLibrary(); toast('已删除');
          } }))),
      !same ? h('p', { class: 'err', text: `该收藏属于 ${versionText(item.version)}，当前为 ${S.version}。详情按收藏版本显示，重新分析会先切换版本。` }) : null,
      item.result ? h('div', { class: 'seats' }, item.result.players.map((p, i) => h('div', { class: 'seatline' }, h('span', { class: 'badge', text: `P${i + 1}` }), h('b', { text: name(p.hero) }),
        h('span', { class: 'offer' }, p.offer.map((o, k) => h('span', { class: 'relic' + (k === 2 ? ' cost' : ''), text: name(o) })))))) : null,
      h('input', { class: 'note', placeholder: '添加备注…', value: item.note || '', maxlength: 200, onchange: e => {
        const list = savedList(); const x = list.find(y => y.key === item.key); if (x) { x.note = e.target.value; store.set('saved', list); toast('备注已保存'); }
      } }),
      h('small', { class: 'time', text: new Date(item.time).toLocaleString('zh-CN') }));
  })));
}
function importSaved() {
  const ta = h('textarea', { class: 'paste', placeholder: '粘贴导出的收藏 JSON', rows: 8 });
  modal('导入收藏', h('div', { class: 'form' }, ta, h('div', { class: 'row end' }, h('button', { class: 'primary', text: '导入', onclick: () => {
    try {
      const items = JSON.parse(ta.value);
      if (!Array.isArray(items)) throw new Error();
      const all = savedList(); let added = 0;
      for (const x of items) {
        if (all.length >= 300) break;
        const seed = normalizeSeed(x.seed);
        const players = x.party?.players;
        const version = String(x.party?.version || x.version || LEGACY_VERSION);
        const same = version === S.version;
        if (!meta.versions.some(v => v.version === version) && !same) continue;
        if (!Array.isArray(players) || !players.length || players.length > 4 || !players.every(p => typeof p === 'string' && /^[A-Za-z]+$/.test(p) && (!same || Object.hasOwn(cat.data.roster, p)))) continue;
        const party = { version, players, ascension: clamp(int(x.party.ascension, 0), 0, 10), picks: players.map((_, i) => String(x.party.picks?.[i] || '')) };
        if (!validUnlocks(x.party, version)) continue;
        if (x.party.shop_after != null) party.shop_after = x.party.shop_after;
        setUnlocks(party, levels(x.party));
        if (party.picks.some(x => x === 'neows_bones' && party.version!=='0.115.0' || (same && x && !openings(party).includes(x)))) continue;
        const key = savedKey(seed, party);
        if (all.some(y => y.key === key)) continue;
        const context=SpireEditor.savedContext(x,party,true);
        if ((x.spec || x.filter) && !context.spec) continue;
        all.push({ key, seed, party, filter:context.tree, spec:context.spec, note: String(x.note || '').slice(0, 200), time: x.time || Date.now(), version, build: String(x.build || versionInfo(version).build || '') });
        added++;
      }
      store.set('saved', all.slice(0, 300)); updateSavedCount(); renderLibrary(); closeModal();
      toast(`已导入 ${added} 条，可点“重新分析”查看详情。`);
    } catch { toast('无法识别的收藏数据。', true); }
  } }))));
}

/* ───────── 预设 ───────── */
// 内置示例按当前版本生成。
function builtinPresets() {
  const hiveBoss = cat.data.maps.Hive?.boss?.[0] || '';
  return [
    { name: '示例：三人全员可选华美发束', note: `对应示例种子 ${EXAMPLE}`, builtin: true,
      party: { players: ['Ironclad', 'Silent', 'Silent'], ascension: 0, picks: ['', '', ''] },
      tree: group('all', [leaf('opening', 'silken_tress', { who: -1 })]) },
    ...(cat.detailed_rewards ? [{
      name: '巨大扭蛋开出转经轮', note: '愚者进阶 3，领取后首战获得 12 金币。示例种子 C0100000006V', builtin: true,
      party: { players: ['Fool'], ascension: 3, picks: ['large_capsule'] },
      tree: group('all', [leaf('capsule', 'PrayerWheel'), leaf('gold', '12')])
    }] : []),
    ...(cat.route_maps ? [{
      name:'前 10 层双精英与商店', seed:'000000000002', builtin:true,
      note:'沿同一条路先到商店再遇精英，还要有一个问号开出事件。示例种子 000000000002',
      party:{ players:['Ironclad'], ascension:1, picks:[''] },
      tree:group('all',[leaf('path','Route',{route:{floor:{basis:'total',from:1,to:10},
        counts:{elite:{min:2},shop:{min:1}},unknown:{resolve:'Event'},order:['Shop','Elite']}})])
    }] : []),
    ...(cat.data.merchant ? [{
      name: '铁甲首店打折坚毅', note: '首战后进店，坚毅不超过 25 金币。示例种子 ' + EXAMPLE, builtin: true,
      party: { players: ['Ironclad', 'Silent', 'Silent'], ascension: 0, picks: ['', '', ''] },
      tree: group('all', [leaf('shopcard', 'TrueGrit', { who: 1, to: 7, on_sale: true, max_price: 25 })])
    }] : []),
    { name: '双人：第一幕暗港，P2 可选金珍珠', builtin: true,
      party: { players: ['Ironclad', 'Silent'], ascension: 0, picks: ['', ''] },
      tree: group('all', [leaf('map', 'Underdocks'), leaf('opening', 'golden_pearl', { who: 2 })]) },
    { name: '同一人：华美发束且首战掉药水', note: '同一位玩家同时满足两项', builtin: true,
      party: { players: ['Ironclad', 'Silent'], ascension: 0, picks: ['', ''] },
      tree: group('all', [group('players', [leaf('opening', 'silken_tress'), leaf('potion', 'yes')], 1)]) },
    { name: '至少两人可选华美发束，排除第二幕首领', note: hiveBoss ? `排除 ${name(hiveBoss)}` : '', builtin: true,
      party: { players: ['Ironclad', 'Silent', 'Defect'], ascension: 0, picks: ['', '', ''] },
      tree: group('all', [group('players', [leaf('opening', 'silken_tress')], 2), group('not', [leaf('boss', hiveBoss, { act: 2 })])]) }
  ].map(p => ({ ...p, version: S.version }));
}
async function runExample(p) {
  const selected=p?.builtin?p:builtinPresets()[0];
  if (!await applyPreset(selected, true)) return;
  closeModal();
  S.code = selected.seed||EXAMPLE; $('#code').value = S.code; saveDraft();
  setPage('inspect'); inspect();
}
async function applyPreset(p, quiet) {
  const want = p.version || p.party?.version || LEGACY_VERSION;
  if (want !== S.version && !await switchVersion(want, { quiet: true })) return false;
  if (p.builtin) p = builtinPresets().find(x => x.name === p.name) || p;
  const party = sanitizeParty(p.party);
  if (!party) { toast(`预设中的角色在 ${S.version} 中不可用。`, true); return false; }
  if (p.spec) {
    try { SpireEditor.install(p.spec); }
    catch (e) {toast(e.message,true);return false;}
  } else {
    if (!SpireEditor.safeDraft(p.tree)) {toast('预设条件无效。',true);return false;}
    S.party = party;
    S.tree = clone(p.tree);
  }
  changed(true);
  if (!quiet) { closeModal(); toast(`已载入「${p.name}」· ${versionText(S.version)}`); }
  return true;
}
function openPresets() {
  const mine = store.get('presets', []);
  const row = (p, i) => h('div', { class: 'preset' },
    h('div', {}, h('b', {}, p.name, h('span', { class: 'vertag' + (versionInfo(p.version || LEGACY_VERSION).branch === 'public' ? '' : ' beta'), text: versionText(p.version || LEGACY_VERSION) })),
      h('small', { text: [p.party.players.map(name).join(' · '), `进阶 ${p.party.ascension}`, `${countNodes(p.tree)} 项条件`, p.note, (p.version || LEGACY_VERSION) !== S.version ? '载入时会切换版本' : ''].filter(Boolean).join(' · ') })),
    h('div', { class: 'row' },
      h('button', { text: '载入', onclick: () => applyPreset(p) }),
      p.builtin && p.seed ? h('button', {text:'分析示例',onclick:()=>runExample(p)}) : null,
      p.builtin ? null : h('button', { class: 'icon ghost', 'aria-label': '删除预设', title: '删除', text: '×', onclick: () => {
        const list = store.get('presets', []); list.splice(i, 1); store.set('presets', list); openPresets(); toast('已删除预设');
      } })));
  modal('预设', h('div', { class: 'presets' },
    h('h4', { text: '我的预设' }),
    mine.length ? mine.map(row) : h('p', { class: 'empty', text: '还没有保存的预设。设置好队伍和条件后点击「保存预设」。' }),
    h('h4', { text: '内置示例' }), builtinPresets().map(row)));
}
function savePreset() {
  if (problems.size) return toast('请先修正标红的条件。', true);
  const input = h('input', { placeholder: '例如：双人发束 + 暗港', maxlength: 40, value: '' });
  const save = () => {
    const nameText = input.value.trim() || `预设 ${new Date().toLocaleString('zh-CN')}`;
    const list = store.get('presets', []).filter(x => !(x.name === nameText && (x.version || LEGACY_VERSION) === S.version));
    list.unshift({ name: nameText, version: S.version, party: partyBody(), tree: S.plan.filter, spec:S.plan.spec, time: Date.now() });
    store.set('presets', list.slice(0, 50)); closeModal(); toast('预设已保存');
  };
  input.addEventListener('keydown', e => { if (e.key === 'Enter') save(); });
  modal('保存预设', h('div', { class: 'form' },
    h('label', {}, '名称', input),
    h('p', { class: 'hint', text: `${versionText(S.version)} · ${S.party.players.map(name).join(' · ')} · 进阶 ${S.party.ascension} · ${countNodes(S.tree)} 项条件。同版本同名预设会被覆盖。` }),
    h('div', { class: 'row end' }, h('button', { class: 'primary', text: '保存', onclick: save }))));
  setTimeout(() => input.focus(), 30);
}

/* ───────── 帮助 ───────── */
function openHelp() {
  modal('使用说明', h('div', { class: 'help' },
    h('h4', { text: '筛选种子' }),
    h('ol', {},
      h('li', { text: '按时间轴展开各幕，点卡片选择目标。逻辑视图可组合任一、排除或同一人满足。两个视图共用一份条件。' }),
      h('li', { text: '必须项都要出现，任一项至少出现一项，排除项都不能出现。加分只改变已返回种子的排序。0.115.0 由服务端按最优领取方案评分。依赖路线状态的事件仅能加分，状态未知时计 0 分。' }),
      h('li', { text: '选择人数与每个席位的角色。多人模式下席位顺序会影响结果，请与大厅顺序一致。' }),
      h('li', { text: '在条件树中组合条件：全部满足 = AND，任一满足 = OR，排除 = NOT（只放一项）。' }),
      h('li', { text: '“同一人满足”要求同一位玩家同时满足组内全部个人条件，并可设定“至少 N 人”。组内条件不再选择席位。' }),
      h('li', { text: '个人条件可指定任一人、全员或某个席位；地图、首领、事件等全队条件对整局生效。' }),
      h('li', { text: '可从断点继续搜索。更改队伍或条件后需重新搜索。' })),
    ...(cat.service?.auto_ms ? [h('h4', { text:'在线自动续搜' }),
      h('p', {text:'每轮最多 10 分钟。找到目标数量、预计下一颗超过 10 分钟或达到时间上限时结束本轮。可随时停止，保留本页即可从断点继续。断线与限流会自动重试最多 4 次。'}),
      h('p', {text:'首颗耗时按卡池、席位和条件组合的概率粗估，命中后改用本轮实测。条件可能相关，实际等待时间会有差异。关闭自动续搜可只扫描一段。'})] : []),
    h('h4', { text: '位置范围' }),
    h('p', { text: '“第 a–b”包含首尾。战斗奖励指前 3 场普通战。首店条件按商品栏位查，卡牌 1–2 为攻击、3–4 为技能、5 为能力、6–7 为无色。商店第 3 栏遗物按实际访问次数查。遗物袋、事件、精英和普通战分别按对应队列中的位置查。' }),
    h('h4', { text: '规则版本' }),
    h('p', { text: '点击顶部版本号切换主线或 Beta。草稿、预设、收藏和续搜按版本区分。通过 SSH 访问时，可导入自己电脑的版本文件。' }),
    h('h4', { text: '计算前提' }), notesList(),
    h('h4',{text:'刷新和断点'}), h('p',{text:'刷新可恢复种子和已确认的断点。自动续搜中断后，60 秒内刷新可在倒计时后继续同一轮。关闭页面后不会在后台代跑。收藏夹中可载入或删除最近 3 次搜索。'}),
    h('h4', { text: '隐私' }), h('p', { text: (cat.service ? '筛选和分析请求会发送到当前站点的服务器。' : '计算在运行塔镜的电脑上完成。通过 SSH 预览时，查询会交给开发机。') + '断点、预设与收藏只保存在当前浏览器。' })));
}

/* ───────── 规则版本 ───────── */
const unavailable = v => !v || v.available === false || v.supported === false || v.disabled === true || v.data === false;
const branchName = b => BRANCH[b] || b || '未知分支';
function versionInfo(v) {
  return meta.versions.find(x => x.version === v) || (v === cat?.version ? { version: v, branch: cat.branch || meta.branch, build: cat.build || '', label: '' } : { version: v || '?', branch: '', build: '', label: '' });
}
function versionText(v) {
  const i = versionInfo(v);
  return [i.label || branchName(i.branch), 'v' + i.version, i.build && `构建 ${i.build}`].filter(Boolean).join(' · ');
}
function notes() {
  const details = cat.detailed_rewards ?
    '支持扭蛋内容、药水名称及金币。查看扭蛋候选不会改变奖励，指定领取后才会计算它的效果。' :
    '此版本支持药水是否掉落。扭蛋开出的额外遗物效果尚未模拟，领取后的奖励可能有偏差。';
  const shop = '第三栏遗物按实际访问次数预测，包含问号房开出的商店。' + (cat.data.merchant ?
    '首店库存按进店前连续 0–3 场普通战计算，不计额外折扣和补货。' : '此版本未提供首店其他商品和价格。');
  const events = cat.data.event_rules ?
    '事件候选按区域、幕数、人数和先古筛选。原始队列保留全部位置。进房时的金币、生命等仍会改变顺序。' :
    '仅展示原始抽取顺序，不保证对应第几个问号房间。';
  const pool = cat.seed_cache ? [['种子池','留空起点可复用相同条件下的命中。选择「换一批新扫」会从随机起点直接扫描。搜索命中的种子号可供相同查询复用，单种分析不加入种子池。']] : [];
  const maps = cat.route_maps ? [['路线图','每幕先古计第 1 层，列号从左到右为 0–6。路线条件须在同一条相连路径上成立。问号可以预测房型，具体事件还要核对全队状态。黄金罗盘和佛珠手链按所填条件计算。']] : [];
  return [['规则版本', `${versionText(S.version)}。不同版本的结果不能互相套用。`], ['开局与奖励', details], ['商店', shop], ['事件队列',events], ...maps, ...pool, ...NOTES];
}
async function fetchCatalog(version) {
  const res = await fetch(version ? `/api/catalog?version=${encodeURIComponent(version)}` : '/api/catalog');
  if (!res.ok) throw await apiError(res);
  const c = await res.json();
  if (!c || typeof c.version !== 'string') throw new Error('目录缺少版本号。');
  if (version && c.version !== version) throw new Error(`服务端返回了 ${c.version} 的数据，与请求的 ${version} 不符，已拒绝套用。`);
  if (c.data && !c.data.roster && c.roster && !Array.isArray(c.roster)) c.data.roster = c.roster;
  if (!c.data?.roster || !c.data.maps || !c.names || !Array.isArray(c.solo) || !Array.isArray(c.multi)) throw new Error(`${c.version} 的目录数据不完整。`);
  return c;
}
function applyCatalog(c) {
  cat = c;
  aliases=Object.fromEntries(Object.entries(c.names||{}).map(([k,v])=>[k.replaceAll('_','').toUpperCase(),v]));
  if (Array.isArray(c.versions) && c.versions.length) meta.versions = c.versions;
  if ('detected' in c) meta.detected = c.detected || null;
  if (c.branch) meta.branch = c.branch;
  S.version = c.version;
}
async function switchVersion(v, opts = {}) {
  cancelCountdown(true);
  if (S.switching) return false;
  if (v === S.version) return true;
  if (controller || S.inspecting) { toast('请先停止当前搜索或分析，再切换版本。', true); return false; }
  const info = meta.versions.find(x => x.version === v);
  if (!info) { toast(`服务端不提供 ${v} 的规则数据。`, true); return false; }
  if (unavailable(info)) { toast(`${versionText(v)} 的数据尚未就绪，暂不可用。`, true); return false; }
  S.switching = true; updateActions();
  const btn = $('#version'); btn.classList.add('busy');
  let next;
  try { next = await fetchCatalog(v); }
  catch (e) { toast(`无法载入 ${v}：${e.message}`, true); return false; }
  finally { S.switching = false; updateActions(); btn.classList.remove('busy'); }
  saveDraft(); // 先保存旧版本的草稿
  const carry = { party: clone(S.party), tree: clone(S.tree) };
  const from = S.version;
  applyCatalog(next);
  store.set('version', S.version);
  let carried = false;
  const adjusted = [];
  if (!restoreDraft(S.version)) {
    // 新版本没有草稿：沿用当前设置，但不可用的角色换成首个可用角色，不可用的条件标红。
    const hs = heroes();
    const players = carry.party.players.map((x,i) => {
      if (Object.hasOwn(cat.data.roster, x)) return x;
      adjusted.push('P' + (i+1) + ' 的' + name(x) + '不可用，已改为' + name(hs[0]));
      return hs[0];
    });
    S.party = { version: S.version, players, ascension: carry.party.ascension, picks: players.map((_, i) => carry.party.picks?.[i] || '') };
    if (carry.party.card_unlocks) {
      if (cat.data.card_unlocks) S.party.card_unlocks = [...carry.party.card_unlocks];
      else adjusted.push('该版本按全解锁计算');
    }
    if (carry.party.shop_after != null) {
      if (cat.data.merchant) S.party.shop_after = carry.party.shop_after;
      else adjusted.push('该版本暂不提供首店库存');
    }
    S.tree = carry.tree; carried = true;
  }
  S.run = null; S.inspected = null; lastTab = 'overview';
  renderVersion();
  changed(true);
  setPage(S.page);
  if ($('#modal').open && $('#dialogTitle').textContent === '规则版本') openVersions();
  if (!opts.quiet) {
    const bad = problems.size;
    if (bad) adjusted.push(bad + ' 项条件已标红');
    const note = adjusted.length ? adjusted.join('。') : carried ? '已沿用当前条件' : '已恢复该版本的草稿';
    toast('从 v' + from + ' 切换到 v' + S.version + '。' + note, adjusted.length > 0);
  }
  return true;
}
function renderVersion() {
  const i = versionInfo(S.version);
  const beta = i.branch !== 'public';
  const btn = $('#version');
  btn.classList.toggle('beta', beta);
  $('#verNum').textContent = S.version;
  $('#verTag').textContent = i.label || branchName(i.branch);
  btn.title = `规则版本：${versionText(S.version)}（点击切换）`;
  const d = meta.local || meta.detected;
  const mismatch = d && !matchVersion(d) ? '未匹配安装版本 ' + (d.version || d.build || '') + '，当前为手动预览' : d?.version && d.version !== S.version ? '检测到 v' + d.version : '';
  $('#verline').replaceChildren(
    h('span', { class: 'dot' + (beta ? ' beta' : '') }),
    h('span', { text: `当前规则 · ${versionText(S.version)}` }),
    ...(cat.service ? [h('span', { class: 'tag', text: '服务端计算' })] : []),
    ...(!cat.data.merchant ? [h('span', {class:'warn',text:'此版本缺少实测，首店全库存、具体药水、金币与卡牌解锁暂未开放。'})] :
      cat.service && !d ? [h('span', {class:'hint', text:'请核对游戏版本，主线与 Beta 的结果不同。'})] : []),
    ...(mismatch ? [h('span', { class: 'warn', text: ` · ${mismatch}` })] : []),
    h('button', { class: 'text', text: '切换版本', onclick: openVersions }));
}
function matchVersion(found) {
  if (found.matched === null) return null;
  const num = String(found.version || '').trim().replace(/^v/, '');
  if (!num && !found.build) return null;
  const info = meta.versions.find(v => !unavailable(v) && (!num || num === v.version) &&
    (!found.build || String(v.build) === String(found.build)));
  return info ? { info, how: found.build ? '构建号' : '版本号' } : null;
}
// 仅在浏览器内解析，不上传任何内容。
function parseInstall(text, filename = '') {
  const t = String(text || '').replace(/^﻿/, '').trim();
  const out = { source: '', version: '', build: '', branch: '' };
  if (!t) throw new Error('内容为空。');
  if (t.startsWith('{')) {
    let j;
    try { j = JSON.parse(t); } catch { throw new Error('JSON 格式无法解析。'); }
    const find = (o, keys, depth = 0) => {
      if (!o || typeof o !== 'object' || depth > 4) return '';
      for (const [k, v] of Object.entries(o)) if (keys.includes(k.toLowerCase()) && (typeof v === 'string' || typeof v === 'number')) return String(v);
      for (const v of Object.values(o)) { const r = find(v, keys, depth + 1); if (r) return r; }
      return '';
    };
    out.source = 'release_info.json';
    out.version = find(j, ['version', 'gameversion', 'game_version']).trim().replace(/^v/, '');
    out.build = (find(j, ['buildid', 'build_id', 'build', 'steambuildid']).match(/^\d+$/) || [''])[0];
    const branch = find(j, ['branch', 'betakey', 'beta']);
    out.branch = Object.hasOwn(BRANCH, branch) ? branch : '';
  } else if (/"AppState"/i.test(t) || /\.acf$/i.test(filename)) {
    out.source = 'appmanifest_2868840.acf';
    const appid = /"appid"\s+"(\d+)"/i.exec(t)?.[1];
    if (!appid) throw new Error('清单缺少应用编号。');
    if (appid !== '2868840') throw new Error(`这是应用 ${appid} 的清单，不是《杀戮尖塔 2》（2868840）。`);
    out.build = /"buildid"\s+"(\d+)"/i.exec(t)?.[1] || '';
    const betas = [...t.matchAll(/"BetaKey"\s+"([^"]*)"/gi)].map(m => m[1]); // 最后一个通常是 MountedConfig（实际安装）
    out.branch = betas.length ? betas[betas.length - 1] || 'public' : 'public';
  } else throw new Error('无法识别，请选择 release_info.json 或 appmanifest_2868840.acf。');
  if (out.version && !/^[a-zA-Z0-9.+-]{1,32}$/.test(out.version)) throw new Error('无法识别该版本号。');
  if (!out.version && !out.build) throw new Error('文件中没有找到版本号或构建号。');
  return out;
}
function openVersions() {
  const d = meta.local || meta.detected;
  const dm = d ? matchVersion(d) : null;
  const result = h('div', { class: 'importresult', 'aria-live': 'polite' });
  const showFound = found => {
    const m = matchVersion(found);
    const facts = [found.source, found.version && `版本 ${found.version}`, found.build && `构建 ${found.build}`, found.branch && `分支 ${found.branch}`].filter(Boolean).join(' · ');
    result.replaceChildren(h('p', { class: 'facts', text: `读取到：${facts}` }),
      m ? h('div', { class: 'row' }, h('span', { class: 'ok', text: `匹配 ${versionText(m.info.version)}（按${m.how}）` }),
        m.info.version === S.version ? h('span', { class: 'tag', text: '已是当前版本' }) :
          h('button', { class: 'primary', disabled: unavailable(m.info), text: unavailable(m.info) ? '数据未就绪' : '切换到此版本', onclick: () => switchVersion(m.info.version) }))
        : h('p', { class: 'err', text: '游戏版本或构建号未匹配。请检查是否已更新，当前计算规则保持不变。' }));
  };
  const fail = e => result.replaceChildren(h('p', { class: 'err', text: e.message || String(e) }));
  const file = h('input', { type: 'file', accept: '.json,.acf,application/json,text/plain', onchange: async e => {
    const f = e.target.files?.[0]; if (!f) return;
    if (f.size > 1024 * 1024) return fail(new Error('文件过大，不像版本文件。'));
    try { showFound(parseInstall(await f.text(), f.name)); } catch (err) { fail(err); }
    e.target.value = '';
  } });
  const paste = h('textarea', { class: 'paste', rows: 4, placeholder: '或粘贴文件内容（例如在 SSH 终端中 cat 出的内容）', spellcheck: 'false' });
  const option = v => {
    const off = unavailable(v), on = v.version === S.version;
    const tags = [on && '当前', d && dm?.info.version === v.version && '已检测'].filter(Boolean);
    return h('button', { class: 'vopt' + (on ? ' on' : '') + (v.branch === 'public' ? '' : ' beta'), disabled: off || controller || S.inspecting ? true : false, 'aria-pressed': String(on),
      onclick: () => { if (!on) switchVersion(v.version); } },
      h('span', { class: 'vmain' }, h('b', { text: v.version }), h('span', { text: v.label || '' })),
      h('small', { text: [branchName(v.branch), v.build ? `构建 ${v.build}` : '', off ? '数据未就绪' : ''].filter(Boolean).join(' · ') }),
      tags.length ? h('span', { class: 'vtags' }, tags.map(t => h('em', { text: t }))) : null);
  };
  modal('规则版本', h('div', { class: 'versions' },
    h('p', { class: 'hint first', text: '选择用于计算的游戏版本。不同版本的角色、遗物池、事件与随机规则不同，结果不能跨版本套用。选择会保存在本机浏览器。' }),
    h('div', { class: 'vlist' }, meta.versions.length ? meta.versions.map(option) : h('p', { class: 'empty', text: '服务端没有提供版本列表。' })),
    h('section', { class: 'card source' },
      h('h4', { text: meta.local ? '预览脚本检测到的本机版本' : cat.service ? '服务端计算' : '运行塔镜的电脑' }),
      d ? h('p', {}, `检测到 ${[d.version, d.branch && branchName(d.branch), d.build && '构建 ' + d.build].filter(Boolean).join(' · ')}`,
        dm ? (dm.info.version === S.version ? h('span', { class: 'tag', text: '与当前一致' }) : h('button', { class: 'text', text: `切换到 ${dm.info.version}`, onclick: () => switchVersion(dm.info.version) })) : h('span', { class: 'warn', text: ' · 不在支持列表中' }))
        : h('p', { text: cat.service ? '在线模式不会自动读取游戏安装。' : '服务端没有检测到游戏安装。' }),
      h('p', { class: 'hint', text: meta.local ? '仅从启动预览的电脑读取版本标记，通过 SSH 在开发机上计算。' : cat.service ? '用下方文件匹配自己电脑上的版本，或直接选择上面的规则。' : '通过 SSH 转发时，自动检测针对远程开发机。可用下方文件匹配自己电脑上的游戏。' })),
    h('section', { class: 'card source' },
      h('h4', { text: '用安装文件匹配版本' }),
      h('p', { class: 'hint', text: '文件只在本浏览器中读取，不会上传。Steam 清单位于 Steam 库的 steamapps/appmanifest_2868840.acf；release_info.json 位于游戏安装目录。' }),
      h('label', { class: 'filepick' }, h('span', { text: '选择文件…' }), file),
      paste,
      h('div', { class: 'row end' }, h('button', { text: '解析粘贴内容', onclick: () => { try { showFound(parseInstall(paste.value)); } catch (err) { fail(err); } } })),
      result)));
}

/* ───────── 页面切换 ───────── */
const PAGES = {
  search: ['筛选种子', '设置队伍和目标，寻找同一局内满足条件的种子。'],
  inspect: ['单种分析', '输入已知种子，查看整局预测并逐条检查当前条件。'],
  saved: ['收藏夹', '收藏的种子与备注，保存在本机浏览器。']
};
function setPage(page) {
  if (page!==S.page) cancelCountdown(true);
  S.page = page;
  $$('#nav button').forEach(b => { const on = b.dataset.page === page; b.classList.toggle('on', on); b.setAttribute('aria-current', on ? 'page' : 'false'); });
  $('#title').textContent = PAGES[page][0];
  $('#subtitle').textContent = PAGES[page][1];
  $('#workspace').hidden = page === 'saved';
  $('#library').hidden = page !== 'saved';
  $('#presets').hidden = page === 'saved';
  $('#settings').hidden = page !== 'search';
  $('#single').hidden = page !== 'inspect';
  document.body.dataset.page = page;
  if (page==='inspect') $('#teamShell').open=true;
  if (page === 'saved') renderLibrary(); else renderOutput();
  updateActions();
  history.replaceState(null, '', '#' + page);
}

/* ───────── 初始化 ───────── */
function revealOutput() {
  if (getComputedStyle($('#controls')).position === 'static') {
    $('#output').scrollIntoView({block:'start'});
  }
}

// The sticky column starts below the title and gains space as it scrolls
// out of view. Keep the action buttons outside the editable scroll area.
function fitControls() {
  const controls = $('#controls');
  let pending = false;
  function fit() {
    pending = false;
    if ($('#workspace').hidden || getComputedStyle(controls).position !== 'sticky') return;
    const inset = Math.ceil(controls.getBoundingClientRect().top) + 16;
    controls.style.setProperty('--pane-inset', inset + 'px');
  }
  function schedule() {
    if (!pending) { pending = true; requestAnimationFrame(fit); }
  }
  window.addEventListener('scroll', schedule, {passive:true});
  window.addEventListener('resize', schedule);
  const observer = new ResizeObserver(schedule);
  for (const el of $$('header, .title')) observer.observe(el);
  schedule();
}
function bind() {
  SpireEditor.bind();
  fitControls();
  $$('#nav button').forEach(b => b.addEventListener('click', () => setPage(b.dataset.page)));
  $('#level').replaceChildren(...Array.from({ length: 11 }, (_, i) => h('option', { value: String(i), text: i ? `进阶 ${i}` : '无进阶' })));
  $('#level').addEventListener('change', e => { S.party.ascension = int(e.target.value, 0); changed(); });
  $('#shopAfter').addEventListener('change', e => { S.party.shop_after = int(e.target.value, 1); changed(); });
  $('#workers').replaceChildren(h('option', { value: '0', text: `自动（${cat.workers}）` }), ...Array.from({ length: cat.workers || 1 }, (_, i) => h('option', { value: String(i + 1), text: `${i + 1} 线程` })));
  $('#limit').value = S.settings.limit; $('#budget').value = S.settings.budget; $('#workers').value = String(clamp(S.settings.workers, 0, cat.workers || 1)); $('#start').value = S.settings.start || '';
  if (cat.service) {
    const limits = cat.service;
    $('#limit').max = String(limits.max_results);
    $('#budget').max = String(limits.max_budget);
    $('#workers').replaceChildren(h('option', { value: '0', text: '服务端分配' }));
    $('#workers').disabled = true;
    if (limits.auto_ms) {
      $('#autoRow').hidden = false;
      $('#autoSearch').checked = S.settings.auto !== false;
      $('#budgetLabel').textContent = '每段扫描上限';
      if (S.settings.auto == null && S.settings.budget === 100000) $('#budget').value = limits.max_budget;
    }
    $('#serviceLimits').textContent = `每次最多扫描 ${wan(limits.max_budget)} 颗，返回 ${limits.max_results} 条结果。达到上限后可继续搜索。`;
    $('#serviceLimits').hidden = false;
  }
  ['limit', 'budget', 'workers', 'start', 'autoSearch'].forEach(id => $('#' + id).addEventListener('change', readSettings));
  $('#code').value = S.code;
  $('#code').addEventListener('keydown', e => { if (e.key === 'Enter') inspect(); });
  $('#code').addEventListener('change', e => { S.code = e.target.value.trim().toUpperCase(); saveDraft(); });
  $('#start').addEventListener('keydown', e => { if (e.key === 'Enter' && !controller) startSearch(false); });
  $('#go').addEventListener('click', () => {
    if (S.page === 'inspect') return inspect();
    if (controller) stopSearch(); else startSearch(false);
  });
  $('#resume').addEventListener('click', () => startSearch(true));
  $('#reset').addEventListener('click', () => { S.tree = defaultTree(); changed(true); toast('条件已重置'); });
  $('#loadPreset').addEventListener('click', openPresets);
  $('#savePreset').addEventListener('click', savePreset);
  $('#help').addEventListener('click', openHelp);
  $('#assume').addEventListener('click', () => modal('计算前提', notesList()));
  $('#close').addEventListener('click', closeModal);
  $('#modal').addEventListener('click', e => { if (e.target === e.currentTarget) closeModal(); });
  window.addEventListener('pagehide', leavingPage);
  $('#version').addEventListener('click', openVersions);
  $('#checkHistory').addEventListener('click', openHistory);
  readSettings();
}
async function boot() {
  try {
    const first = await fetchCatalog('');
    applyCatalog(first);
    // The preview script passes only a semantic version and build via the
    // browser fragment. Fragments are never sent to the HTTP server.
    const fragment = new URLSearchParams(location.hash.slice(1));
    const preview = fragment.get('game');
    const build = fragment.get('build');
    if (/^\d+\.\d+\.\d+$/.test(preview) && (!build || /^\d+$/.test(build))) {
      meta.local = { version: preview, build };
      try { sessionStorage.setItem('spirelens.preview', JSON.stringify(meta.local)); } catch { /* optional */ }
    } else if (!meta.detected) {
      try { meta.local = JSON.parse(sessionStorage.getItem('spirelens.preview') || 'null'); } catch { /* optional */ }
    }
    const marker = meta.local || meta.detected;
    const installed = marker && matchVersion(marker)?.info.version;
    const changedInstall = installed && store.get('lastInstall', '') !== installed;
    const want = (preview || changedInstall) && installed ? installed : store.get('version', null);
    if (installed) store.set('lastInstall', installed);
    if (typeof want === 'string' && want !== first.version) {
      const info = meta.versions.find(v => v.version === want);
      try {
        if (!info || unavailable(info)) throw new Error('服务端未提供该版本');
        applyCatalog(await fetchCatalog(want));
      } catch (err) { setTimeout(() => toast(`无法载入上次使用的 ${want}（${err.message}），已改用 ${first.version}。`, true), 300); }
    }
  } catch (e) {
    $('#workspace').replaceChildren(h('div', { class: 'error-state' }, h('h3', { text: '无法连接本地服务' }),
      h('p', { text: `${e.message || e} · 请确认塔镜程序仍在运行，然后刷新页面。` }), h('button', { text: '重新加载', onclick: () => location.reload() })));
    return;
  }
  store.set('version', S.version);
  S.tree = defaultTree();
  S.party.version = S.version;
  loadDraft();
  setupTasks();
  bind();
  renderVersion();
  changed(true);
  updateSavedCount();
  const hash = location.hash.slice(1);
  setPage(Object.hasOwn(PAGES,hash) ? hash : 'search');
  restoreTab();
}
if (typeof module !== 'undefined' && module.exports) {
  module.exports = { leaf, group, evaluate, highlights, serialize, normalizeSeed, parseInstall, eventRows, applyCatalog, routePlan, routeSummary };
} else {
  boot();
}
