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
const HEROES = { Ironclad: '铁甲战士', Silent: '静默猎手', Defect: '故障机器人', Regent: '储君', Necrobinder: '亡灵契约师' };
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
  card: { label: '战斗卡牌奖励', personal: true, max: () => 3, unit: '场战斗' },
  potion: { label: '战斗药水掉落', personal: true, max: () => 3, unit: '场战斗' },
  shop: { label: '商店第 3 栏遗物', personal: true, max: () => 26, unit: '位（序列）' },
  relic: { label: '遗物袋顺序', personal: true, tier: true, max: r => bagLength(r.tier), unit: '位' },
  map: { label: '第一幕地图', max: () => 1 },
  boss: { label: '首领', act: true, max: () => 1 },
  ancient: { label: '先古之民', act: true, max: () => 1 },
  event: { label: '事件队列', act: true, max: r => [30, 27, 24][r.act - 1], unit: '位' },
  elite: { label: '精英战', act: true, max: () => 15, unit: '场' },
  enemy: { label: '普通战', act: true, max: (r, p) => (p.players.length > 1 ? [14, 13, 12] : [15, 14, 13])[r.act - 1], unit: '场' },
  chest: { label: '宝箱遗物', act: true, max: () => 1 }
};
const PERSONAL = Object.keys(KINDS).filter(k => KINDS[k].personal);
const NOTES = [
  ['单一版本', '仅模拟原版 0.111.1，其他版本结果不保证。'],
  ['全解锁', '假设全部角色、卡牌、遗物均已解锁，且全部地图已发现（第一幕可为密林或暗港）。'],
  ['事件队列', '事件按本幕抽取顺序给出，不保证对应第几个问号房间必出。'],
  ['普通战', '普通战序列假设连续进行、中途无其他因素干扰。'],
  ['宝箱', '宝箱遗物未扣除其他途径额外领取的遗物。'],
  ['商店', '只预测商店第 3 栏遗物的出现序列，不代表全店库存。'],
  ['多人', '候选出现不代表能同时领取；领取顺序、投票与共享变牌均未模拟。']
];

/* ───────── 状态 ───────── */
let cat = null;
const S = {
  page: 'search',
  party: { players: ['Ironclad', 'Silent', 'Silent'], ascension: 0, picks: ['', '', ''] },
  tree: null,
  settings: { limit: 10, budget: 100000, workers: 0, start: '' },
  code: EXAMPLE,
  run: null,        // 当前或上一次搜索
  inspected: null,  // 单种分析结果
  inspecting: false
};
let controller = null;

const leaf = (kind, value, extra) => ({ kind, value, who: 0, act: 1, from: 1, to: 1, tier: 'Common', ...extra });
const group = (kind, children, min = 1) => ({ kind, children, min });
const defaultTree = () => group('all', [leaf('opening', 'silken_tress', { who: -1 })]);

/* ───────── 名称与数据 ───────── */
function name(id) {
  if (id == null || id === '') return '—';
  if (id === 'yes') return '掉落药水';
  if (id === 'no') return '不掉药水';
  const base = String(id).split('.')[0];
  return HEROES[base] || cat?.names?.[base] || cat?.names?.[id] || base;
}
const seatName = (i, party = S.party) => `P${i + 1} ${name(party.players[i])}`;
const multi = (p = S.party) => p.players.length > 1;
const heroes = () => Object.keys(HEROES).filter(k => cat.data.roster[k]).concat(Object.keys(cat.data.roster).filter(k => !HEROES[k]));
const openings = (p = S.party) => (multi(p) ? cat.multi : cat.solo).slice();
function bagLength(tier) { return cat.data.roster[S.party.players[0]]?.bags?.[tier]?.length || 1; }
function regions(act) { return act === 1 ? ['Overgrowth', 'Underdocks'] : act === 2 ? ['Hive'] : ['Glory']; }
const uniq = a => [...new Set(a)];
const byName = (a, b) => name(a).localeCompare(name(b), 'zh-CN');

// 返回 [{label, items:[id]}]
function choiceGroups(rule, bound) {
  const p = S.party;
  const seats = p.players.filter((_, i) => bound || rule.who <= 0 || rule.who === i + 1);
  const decks = uniq(seats).map(x => cat.data.roster[x]).filter(Boolean);
  const maps = regions(rule.act).map(m => cat.data.maps[m]).filter(Boolean);
  const flat = (label, items) => [{ label, items: uniq(items).sort(byName) }];
  switch (rule.kind) {
    case 'opening': return flat('开局遗物', openings());
    case 'card': return ['Common', 'Uncommon', 'Rare'].map(t => ({ label: TIER[t] + '卡牌', items: uniq(decks.flatMap(d => (multi() ? d.multi : d.solo)[t] || [])).sort(byName) }));
    case 'relic': return flat(TIER[rule.tier] + '遗物', decks.flatMap(d => d.bags[rule.tier] || []));
    case 'shop': return flat('商店遗物', decks.flatMap(d => d.bags.Shop || []));
    case 'potion': return [{ label: '药水', items: ['yes', 'no'] }];
    case 'map': return [{ label: '第一幕', items: ['Overgrowth', 'Underdocks'] }];
    case 'boss': return flat('首领', maps.flatMap(m => m.boss));
    case 'ancient': return [{ label: '先古之民', items: cat.ancients[rule.act - 1].slice() }];
    case 'event': return flat('事件', maps.flatMap(m => m.events));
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

/* ───────── 条件树：校验、序列化、描述 ───────── */
function normalizeLeaf(r, bound) {
  const k = KINDS[r.kind];
  if (!k.act) r.act = 1;
  if (!k.tier) r.tier = 'Common';
  if (!k.personal || bound) r.who = 0;
  r.who = clamp(r.who, -1, S.party.players.length);
  const max = k.max(r, S.party);
  if (max <= 1) { r.from = 1; r.to = 1; }
}
function walk(node, fn, depth = 0, bound = false, parent = null) {
  if (!node) return;
  fn(node, depth, bound, parent);
  if (node.children) for (const c of node.children) walk(c, fn, depth + 1, bound || node.kind === 'players', node);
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
    if (bound && !k.personal) { add(n, '“同一人满足”组内只能放个人条件。'); return; }
    if (n.who > seats) add(n, '对应的席位已不在队伍中。');
    const max = k.max(n, S.party);
    if (n.from < 1 || n.to > max || n.from > n.to) add(n, `位置范围应在 1–${max} 之间。`);
    if (!choices(n, bound).includes(n.value)) add(n, '当前队伍或幕数不支持该选项，请重新选择。');
  });
  if (countNodes(root) > 100) add(root, '条件不能超过 100 项。');
  return out;
}
function serialize(n) {
  if (GROUPS[n.kind]) return { kind: n.kind, children: n.children.map(serialize), min: n.kind === 'players' ? n.min : 1 };
  return { kind: n.kind, value: n.value, who: n.who, act: n.act, from: n.from, to: n.to, tier: n.tier };
}
function rangeText(r) {
  const k = KINDS[r.kind];
  if (k.max(r, S.party) <= 1) return '';
  const span = r.from === r.to ? `第 ${r.from}` : `第 ${r.from}–${r.to}`;
  return span + ' ' + (k.unit || '位');
}
function whoText(r, bound) {
  if (!KINDS[r.kind].personal) return '';
  if (bound) return '该玩家';
  return r.who === 0 ? '任一玩家' : r.who === -1 ? '每位玩家' : seatName(r.who - 1);
}
function describe(n, bound = false) {
  if (GROUPS[n.kind]) {
    if (n.kind === 'players') return `至少 ${n.min} 人各自同时满足以下 ${n.children.length} 项`;
    if (n.kind === 'not') return '以下条件不成立';
    return `${GROUPS[n.kind].label}以下 ${n.children.length} 项`;
  }
  const who = whoText(n, bound), v = name(n.value), act = `第 ${n.act} 幕`, range = rangeText(n);
  switch (n.kind) {
    case 'opening': return `${who}的涅奥开局可选「${v}」`;
    case 'card': return `${who}在${range}的卡牌奖励中见到「${v}」`;
    case 'potion': return `${who}在${range}中${n.value === 'yes' ? '至少一场掉落药水' : '至少一场不掉药水'}`;
    case 'shop': return `${who}的商店第 3 栏遗物序列${range}含「${v}」`;
    case 'relic': return `${who}的${TIER[n.tier]}遗物袋${range}含「${v}」`;
    case 'map': return `第一幕为「${v}」`;
    case 'boss': return `${act}首领为「${v}」`;
    case 'ancient': return `${act}先古之民为「${v}」`;
    case 'event': return `${act}事件队列${range}含「${v}」`;
    case 'elite': return `${act}${range}精英战含「${v}」`;
    case 'enemy': return `${act}${range}普通战含「${v}」`;
    case 'chest': return `${act}宝箱遗物含「${v}」`;
  }
  return n.kind;
}

/* ───────── 本地判定（用于命中解释） ───────── */
function seatMatch(r, s, i) {
  const p = s.players[i], a = s.acts?.[r.act - 1];
  // 精英、普通战可重复出现：从起点开始查找，取范围内第一次出现。
  const inRange = arr => { const k = (arr || []).indexOf(r.value, r.from - 1); return k >= 0 && k < r.to ? k + 1 : 0; };
  const fights = () => { for (let k = r.from - 1; k < r.to; k++) { const f = p.fights?.[k]; if (!f) continue; if (r.kind === 'card' ? f.cards.includes(r.value) : f.potion === (r.value === 'yes')) return k + 1; } return 0; };
  switch (r.kind) {
    case 'opening': return p.offer.includes(r.value) ? 1 : 0;
    case 'card': case 'potion': return fights();
    case 'shop': return inRange(p.bags?.Shop);
    case 'relic': return inRange(p.bags?.[r.tier]);
    case 'map': return s.acts[0].map === r.value ? 1 : 0;
    case 'boss': return a.bosses.includes(r.value) ? 1 : 0;
    case 'ancient': return a.ancient === r.value ? 1 : 0;
    case 'event': return inRange(a.events);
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
      const children = n.children.map((c, j) => {
        const first = per.findIndex(r => r[j].ok);
        return { ...per[Math.max(first, 0)][j], ok: first >= 0, seats: per.map((r, i) => r[j].ok ? i : -1).filter(i => i >= 0) };
      });
      return { ok: hit.length >= n.min, seats: hit, children };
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
  return { ok, seats: hits };
}
function targetIds(root) { const ids = new Set(); if (root) walk(root, n => { if (n.value) ids.add(n.value); }); return ids; }

/* ───────── API ───────── */
const POST = { 'X-SpireLens': '1', 'Content-Type': 'application/json' };
async function apiError(res) {
  let msg = `请求失败（${res.status}）`;
  try { const j = await res.json(); if (j?.error) msg = j.error; } catch { /* 非 JSON */ }
  if (res.status === 409 && msg.startsWith('请求失败')) msg = '已有搜索在进行，请稍后再试。';
  return new Error(msg);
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
const partyBody = (p = S.party) => ({ players: p.players.slice(), ascension: p.ascension, picks: p.picks.slice() });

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
    document.body.append(ta); ta.select();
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
      onclick: () => { p.players[i] = x; changed(true); }
    })))
  )));
  const opts = openings().filter(x => x !== 'neows_bones').sort(byName);
  $('#choices').replaceChildren(...p.players.map((_, i) => h('label', { class: 'pick' }, h('span', { text: seatName(i) }),
    h('select', { value: opts.includes(p.picks[i]) ? p.picks[i] : '', onchange: e => { p.picks[i] = e.target.value; changed(); } },
      h('option', { value: '', text: '不指定' }), opts.map(x => h('option', { value: x, text: name(x) }))))));
  p.picks = p.picks.map(x => opts.includes(x) ? x : '');
  const chosen = p.picks.filter(Boolean).length;
  $('#picksText').textContent = chosen ? `已指定 ${chosen} 席` : '可选';
  $('#level').value = String(p.ascension);
}
function setSize(k) {
  const p = S.party;
  while (p.players.length < k) p.players.push(p.players[p.players.length - 1] || 'Ironclad');
  p.players.length = k;
  p.picks = p.players.map((_, i) => p.picks[i] || '');
  walk(S.tree, n => { if (n.kind === 'players') n.min = clamp(n.min, 1, k); if (n.who > k) n.who = 0; });
  changed(true);
}

/* ───────── 条件树编辑器 ───────── */
let problems = new Map();
function renderTree() {
  problems = issues(S.tree);
  let total = 0; walk(S.tree, n => { if (!n.children) total++; });
  $('#nodeCount').textContent = `${total} 项条件`;
  $('#tree').replaceChildren(renderNode(S.tree, null, false, 0));
}
function renderNode(n, parent, bound, depth) {
  return GROUPS[n.kind] ? renderGroup(n, parent, bound, depth) : renderLeaf(n, parent, bound);
}
function remove(n, parent) { parent.children.splice(parent.children.indexOf(n), 1); changed(); }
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
        if (n.kind === 'players') { n.min = clamp(n.min || 1, 1, S.party.players.length); walk(n, (c) => { if (!GROUPS[c.kind]) c.who = 0; }); }
        if (n.kind === 'not' && n.children.length > 1) { const inner = group('all', n.children); n.children = [inner]; }
        changed();
      } }, kinds.map(k => h('option', { value: k, text: GROUPS[k].label }))),
      n.kind === 'players' ? h('label', { class: 'min' }, '至少', h('input', { type: 'number', min: 1, max: S.party.players.length, value: n.min, inputmode: 'numeric', onchange: e => { n.min = clamp(int(e.target.value, 1), 1, S.party.players.length); changed(); } }), '人') : null,
      h('span', { class: 'gdesc', text: describe(n, bound) }),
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
  const kinds = Object.keys(KINDS).filter(x => !bound || KINDS[x].personal);
  const set = (patch, reset) => {
    Object.assign(n, patch);
    if (reset) { n.from = 1; n.to = n.kind === 'card' || n.kind === 'potion' ? 3 : 1; }
    normalizeLeaf(n, bound);
    const list = choices(n, bound);
    if (!list.includes(n.value)) n.value = (n.kind === 'opening' && list.includes('silken_tress')) ? 'silken_tress' : (n.kind === 'map' ? 'Overgrowth' : list[0] || '');
    changed();
  };
  const fields = [
    h('select', { class: 'kind', 'aria-label': '条件类型', value: n.kind, onchange: e => set({ kind: e.target.value }, true) },
      h('optgroup', { label: '个人条件' }, kinds.filter(x => KINDS[x].personal).map(x => h('option', { value: x, text: KINDS[x].label }))),
      bound ? null : h('optgroup', { label: '全队条件' }, kinds.filter(x => !KINDS[x].personal).map(x => h('option', { value: x, text: KINDS[x].label })))),
    k.personal && !bound && seats > 1 ? h('select', { class: 'who', 'aria-label': '玩家', value: String(n.who), onchange: e => set({ who: int(e.target.value, 0) }) },
      h('option', { value: '0', text: '任一人' }), h('option', { value: '-1', text: '全员' }),
      S.party.players.map((_, i) => h('option', { value: String(i + 1), text: seatName(i) }))) : null,
    k.act ? h('select', { class: 'act', 'aria-label': '幕', value: String(n.act), onchange: e => set({ act: int(e.target.value, 1) }, true) },
      [1, 2, 3].map(a => h('option', { value: String(a), text: `第 ${a} 幕` }))) : null,
    k.tier ? h('select', { class: 'tier', 'aria-label': '稀有度', value: n.tier, onchange: e => set({ tier: e.target.value }, true) },
      ['Common', 'Uncommon', 'Rare'].map(t => h('option', { value: t, text: TIER[t] }))) : null,
    h('button', { class: 'value' + (choices(n, bound).includes(n.value) ? '' : ' bad'), title: '选择目标', onclick: () => openPicker(n, bound) },
      h('span', { text: name(n.value) }), h('i', { 'aria-hidden': 'true', text: '▾' })),
    max > 1 ? h('span', { class: 'range' }, '第',
      h('input', { type: 'number', min: 1, max, value: n.from, 'aria-label': '起始位置', inputmode: 'numeric', onchange: e => { n.from = clamp(int(e.target.value, 1), 1, max); if (n.to < n.from) n.to = n.from; changed(); } }),
      '–',
      h('input', { type: 'number', min: 1, max, value: n.to, 'aria-label': '结束位置', inputmode: 'numeric', onchange: e => { n.to = clamp(int(e.target.value, 1), 1, max); if (n.from > n.to) n.from = n.to; changed(); } }),
      h('small', { text: `/ ${max}` })) : null
  ];
  return h('div', { class: 'leaf' + (k.personal ? ' personal' : ' team') + (err ? ' invalid' : '') },
    h('div', { class: 'fields' }, fields,
      h('button', { class: 'icon ghost del', title: '删除条件', 'aria-label': '删除条件', text: '×', onclick: () => remove(n, parent) })),
    h('p', { class: 'desc', text: describe(n, bound) }),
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
      return h('section', {}, h('h4', { text: `${g.label} · ${items.length}` }), h('div', { class: 'chips' }, items.map(x => h('button', {
        class: 'chip' + (x === n.value ? ' on' : ''), title: x, onclick: () => { n.value = x; closeModal(); changed(); }
      }, name(x)))));
    }).filter(Boolean);
    list.replaceChildren(...(parts.length ? parts : [h('p', { class: 'empty', text: '没有匹配的选项。' })]));
  };
  input.addEventListener('input', draw);
  draw();
  modal(`选择${KINDS[n.kind].label}`, h('div', { class: 'picker' }, input, list));
  setTimeout(() => input.focus(), 30);
}

/* ───────── 状态变化与持久化 ───────── */
function sameQuery(run) {
  return !!run && JSON.stringify(run.query.party) === JSON.stringify(partyBody())
    && JSON.stringify(run.query.filter) === JSON.stringify(serialize(S.tree));
}
function changed(partyChanged) {
  if (partyChanged) walk(S.tree, (n, d, bound) => { if (!GROUPS[n.kind]) normalizeLeaf(n, bound); });
  renderParty();
  renderTree();
  if (S.run && !sameQuery(S.run) && !controller) {
    S.run = null;
    if (S.page === 'search') renderOutput();
  }
  if (S.inspected && JSON.stringify(S.inspected.party) !== JSON.stringify(partyBody())) S.inspected = null;
  updateActions();
  saveDraft();
  if (S.page === 'inspect' && !S.inspecting) renderOutput();
}
function saveDraft() { store.set('draft', { party: S.party, tree: S.tree, settings: S.settings, code: S.code }); }
function loadDraft() {
  const d = store.get('draft', null);
  if (!d) return;
  try {
    if (d.party?.players?.length >= 1 && d.party.players.length <= 4 && d.party.players.every(x => cat.data.roster[x])) {
      S.party = { players: d.party.players, ascension: clamp(int(d.party.ascension, 0), 0, 10), picks: d.party.players.map((_, i) => d.party.picks?.[i] || '') };
    }
    if (d.tree && GROUPS[d.tree.kind]) S.tree = d.tree;
    if (d.settings) Object.assign(S.settings, d.settings);
    if (d.code) S.code = d.code;
  } catch { /* 忽略损坏的草稿 */ }
}

/* ───────── 搜索 ───────── */
function readSettings() {
  const st = S.settings;
  st.limit = clamp(int($('#limit').value, 10), 1, 200);
  st.budget = clamp(int($('#budget').value, 100000), 1, 100000000);
  st.workers = clamp(int($('#workers').value, 0), 0, cat.workers || 1);
  st.start = $('#start').value.trim();
  $('#limit').value = st.limit; $('#budget').value = st.budget;
  $('#settingsText').textContent = `${st.limit} 个 · 扫描 ${wan(st.budget)} · ${st.workers ? st.workers + ' 线程' : '自动线程'}`;
  saveDraft();
}
function blocking() {
  if (problems.size) return [...problems.values()][0];
  return '';
}
async function startSearch(resume) {
  if (controller) return;
  if (resume && !sameQuery(S.run)) return toast('条件或队伍已改变，请重新开始筛选。', true);
  readSettings();
  const bad = blocking();
  if (bad) { toast(bad, true); return; }
  let start = '';
  try { start = resume ? S.run.next : normalizeSeed(S.settings.start, true); }
  catch (e) { toast(e.message, true); return; }
  const query = { party: partyBody(), filter: serialize(S.tree), start, limit: S.settings.limit, budget: S.settings.budget, workers: S.settings.workers };
  const prev = resume ? S.run : null;
  S.run = {
    query, tree: clone(S.tree), party: clone(S.party),
    results: prev ? prev.results : [], base: prev ? { scanned: prev.scanned, found: prev.found, ms: prev.ms } : { scanned: 0, found: 0, ms: 0 },
    origin: prev ? prev.origin : '', start, next: start, scanned: prev ? prev.scanned : 0, found: prev ? prev.found : 0, ms: prev ? prev.ms : 0,
    session: { scanned: 0, budget: S.settings.budget, found: 0, limit: S.settings.limit },
    status: 'running', message: '', rounds: prev ? prev.rounds + 1 : 1
  };
  controller = new AbortController();
  renderOutput(); updateActions();
  const run = S.run;
  try {
    const res = await post('/api/search', query, controller.signal);
    const reader = res.body.getReader(), dec = new TextDecoder();
    let buf = '';
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      buf += dec.decode(value, { stream: true });
      let i;
      while ((i = buf.indexOf('\n')) >= 0) { const line = buf.slice(0, i).trim(); buf = buf.slice(i + 1); if (line) step(run, JSON.parse(line)); }
    }
    if (buf.trim()) step(run, JSON.parse(buf));
    if (run.status === 'running') { run.status = 'stopped'; run.message = '连接已结束，可从断点继续搜索。'; }
  } catch (e) {
    if (e.name === 'AbortError') { run.status = 'stopped'; run.message = '已停止，可从断点继续搜索。'; }
    else { run.status = run.session.scanned ? 'stopped' : 'error'; run.message = e.message || '搜索失败。'; if (!run.session.scanned) run.next = prev ? prev.next : ''; }
  } finally {
    controller = null;
    if ($('#noResults') && run.status !== 'running') $('#noResults').textContent = run.status === 'error' ? '请调整查询条件后重试。' : '本次扫描范围内没有命中。可放宽条件或继续搜索。';
    updateProgress(); updateActions();
    if (run.status === 'done') toast(run.found ? `搜索完成，共找到 ${run.found} 个种子。` : '搜索完成，未找到符合条件的种子。');
    else if (run.status === 'error') toast(run.message, true);
  }
}
function step(run, p) {
  if (p.error) throw new Error(p.error);
  if (!run.origin) run.origin = p.start;
  run.start = p.start; run.next = p.next;
  run.session.scanned = p.scanned; run.session.found = p.found;
  run.scanned = run.base.scanned + p.scanned; run.found = run.base.found + p.found; run.ms = run.base.ms + p.milliseconds;
  if (p.results?.length) {
    const list = $('#results');
    for (const r of p.results) { run.results.push(r); if (list && S.run === run && S.page === 'search') list.append(resultCard(r, run)); }
    $('#noResults')?.remove();
  }
  if (p.done) run.status = 'done';
  const msg = $('#noResults');
  if (msg && p.done) msg.textContent = '本次扫描范围内没有命中。可放宽条件或继续搜索。';
  updateProgress();
}
function stopSearch() { controller?.abort(); }

/* ───────── 输出区 ───────── */
function renderOutput() {
  const out = $('#output');
  if (S.page === 'inspect') return out.replaceChildren(inspectView());
  const run = S.run;
  if (!run) return out.replaceChildren(emptyState());
  const list = h('div', { id: 'results', class: 'results' }, run.results.map(r => resultCard(r, run)));
  out.replaceChildren(progressPanel(run), list,
    !run.results.length ? h('p', { id: 'noResults', class: 'empty', text: run.status === 'running' ? '正在扫描，命中的种子会实时出现在这里。' : '本次扫描范围内没有命中。可放宽条件或继续搜索。' }) : null);
  updateProgress();
}
function emptyState() {
  return h('div', { class: 'empty-state' },
    h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '为你的队伍找一颗种子' }),
    h('p', { text: '选好队伍与条件后点击「开始筛选」。每个结果都能展开查看各席奖励和命中原因。' }),
    h('div', { class: 'row' },
      h('button', { text: '载入三人示例', onclick: () => applyPreset(builtinPresets()[0]) }),
      h('button', { text: `分析示例种子 ${EXAMPLE}`, onclick: () => { applyPreset(builtinPresets()[0], true); S.code = EXAMPLE; $('#code').value = EXAMPLE; setPage('inspect'); inspect(); } })),
    notesList(true));
}
function notesList(compact) {
  return h('ul', { class: 'notes' + (compact ? ' compact' : '') }, NOTES.map(([t, d]) => h('li', {}, h('b', { text: t }), h('span', { text: d }))));
}
function progressPanel(run) {
  return h('div', { class: 'progress', id: 'progress' },
    h('div', { class: 'ptop' },
      h('div', {}, h('strong', { id: 'pStatus' }), h('small', { id: 'pMsg' })),
      h('div', { class: 'row' },
        h('button', { id: 'pStop', class: 'danger', text: '停止', onclick: stopSearch }),
        h('button', { id: 'pCopy', class: 'text', text: '复制全部种子', onclick: () => copy(run.results.map(r => r.seed).join('\n'), `已复制 ${run.results.length} 个种子`) }))),
    h('div', { class: 'bar' }, h('i', { id: 'pBar' })),
    h('dl', { class: 'stats' },
      stat('已扫描', 'pScanned'), stat('命中', 'pFound'), stat('速度', 'pSpeed'), stat('用时', 'pTime'), stat('起点', 'pStart'), stat('断点', 'pNext')));
}
const stat = (t, id) => h('div', {}, h('dt', { text: t }), h('dd', { id }));
function updateProgress() {
  const run = S.run;
  if (!run || !$('#progress')) return;
  const ses = run.session;
  const ratio = Math.max(ses.scanned / ses.budget, ses.found / ses.limit);
  $('#pBar').style.setProperty('width', `${clamp(ratio * 100, run.status === 'running' ? 1.5 : 0, 100)}%`);
  $('#progress').dataset.status = run.status;
  const label = { running: '正在搜索…', done: '搜索完成', stopped: '已暂停', error: '搜索失败' }[run.status];
  $('#pStatus').textContent = label + (run.rounds > 1 ? ` · 第 ${run.rounds} 轮` : '');
  $('#pMsg').textContent = run.message || (run.status === 'running' ? `本轮目标 ${ses.limit} 个 · 上限 ${wan(ses.budget)}` : '');
  $('#pScanned').textContent = fmt(run.scanned);
  $('#pFound').textContent = fmt(run.found);
  $('#pSpeed').textContent = run.ms > 0 ? `${fmt(Math.round(run.scanned / run.ms * 1000))}/秒` : '—';
  $('#pTime').textContent = run.ms < 1000 ? run.ms + ' 毫秒' : (run.ms / 1000).toFixed(1) + ' 秒';
  $('#pStart').textContent = run.origin || run.start || '—';
  $('#pNext').textContent = run.next || '—';
  $('#pStop').hidden = run.status !== 'running';
  $('#pCopy').hidden = !run.results.length;
}
function updateActions() {
  const go = $('#go'), resume = $('#resume');
  const running = !!controller;
  for (const el of $$('#controls article, #presets')) el.inert = running || S.inspecting;
  for (const el of $$('#nav button')) el.disabled = running || S.inspecting;
  if (S.page === 'search') {
    go.textContent = running ? '停止搜索' : '开始筛选';
    go.classList.toggle('danger', running);
    go.classList.toggle('primary', !running);
    resume.hidden = running || !sameQuery(S.run) || !S.run.next;
    if (S.run?.next) resume.textContent = `从 ${S.run.next} 继续`;
  } else {
    go.textContent = S.inspecting ? '分析中…' : '分析种子';
    go.classList.remove('danger'); go.classList.add('primary');
    go.disabled = S.inspecting;
    resume.hidden = true;
  }
  if (S.page === 'search') go.disabled = false;
}

/* ───────── 结果卡片 ───────── */
function resultCard(r, ctx) {
  const ids = targetIds(ctx.tree);
  const acts = r.acts || [];
  const ev = evaluateSafe(ctx.tree, r);
  return h('article', { class: 'result' },
    h('div', { class: 'rhead' },
      h('button', { class: 'seed', title: '复制种子', text: r.seed, onclick: () => copy(r.seed, `已复制 ${r.seed}`) }),
      h('span', { class: 'tag' + (ev?.ok === false ? ' warn' : ''), text: ev ? (ev.ok ? '条件全部命中' : '本地解释未命中') : '' }),
      h('div', { class: 'row' },
        saveButton(r, ctx.party),
        h('button', { class: 'text', text: '详情', onclick: () => openDetail(r, ctx) }))),
    h('div', { class: 'acts' }, acts.map((a, i) => h('div', {},
      h('small', { text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
      h('span', {}, mark(a.bosses.map(name).join(' / '), a.bosses.some(b => ids.has(b)))),
      i ? h('em', {}, mark(name(a.ancient), ids.has(a.ancient))) : null))),
    h('div', { class: 'seats' }, r.players.map((p, i) => h('div', { class: 'seatline' },
      h('span', { class: 'badge', text: `P${i + 1}` }), h('b', { text: name(p.hero) }),
      h('span', { class: 'offer' }, p.offer.map((o, k) => h('span', { class: 'relic' + (k === 2 ? ' cost' : '') + (ids.has(o) ? ' hit' : '') + (p.pick === o ? ' picked' : ''), title: k === 2 ? '代价选项' : '', text: name(o) })))))));
}
const mark = (text, hit) => h('span', { class: hit ? 'hit' : '', text });
function evaluateSafe(tree, r) { if (!tree) return null; try { return evaluate(tree, r); } catch { return null; } }
function savedKey(seed, party) { return seed + '|' + JSON.stringify(partyBody(party)); }
function saveButton(r, party) {
  const btn = h('button', { class: 'icon star', 'aria-label': '收藏' });
  const sync = () => { const on = !!savedList().find(x => x.key === savedKey(r.seed, party)); btn.classList.toggle('on', on); btn.textContent = on ? '★' : '☆'; btn.title = on ? '取消收藏' : '收藏'; };
  btn.addEventListener('click', () => { toggleSaved(r, party); sync(); });
  sync();
  return btn;
}

/* ───────── 详情 ───────── */
let lastTab = 'overview';
function openDetail(r, ctx) { modal(`种子 ${r.seed}`, detailView(r, ctx), true); }
function shareText(r, party) {
  const lines = [
    `塔镜 SpireLens · 游戏版本 ${cat.version}`,
    `种子：${r.seed}`,
    `队伍：${party.players.map((x, i) => `P${i + 1} ${name(x)}`).join(' / ')} · 进阶 ${party.ascension}`
  ];
  if (party.picks.some(Boolean)) lines.push(`开局领取：${party.picks.map((x, i) => `P${i + 1} ${x ? name(x) : '未指定'}`).join(' / ')}`);
  lines.push(`第一幕：${name(r.acts[0].map)} · 首领 ${r.acts.map(a => a.bosses.map(name).join('+')).join(' → ')}`);
  r.players.forEach((p, i) => lines.push(`P${i + 1} 开局：${p.offer.map(name).join('、')}`));
  lines.push('前提：原版全解锁、全地图已发现；事件队列不等于问号顺序。');
  return lines.join('\n');
}
function detailView(r, ctx) {
  const party = ctx.party, tree = ctx.tree;
  const ids = targetIds(tree);
  const tabs = [
    ['overview', '概览', () => overviewTab(r, ids)],
    ...r.players.map((p, i) => [`p${i}`, `P${i + 1} ${name(p.hero)}`, () => playerTab(r, i, ids)]),
    ['map', '地图与战斗', () => mapTab(r, ids)],
    ['why', '命中解释', () => whyTab(r, tree)]
  ];
  const panel = h('div', { class: 'tabpanel' });
  const current = tabs.find(t => t[0] === lastTab) || tabs[0];
  const bar = h('div', { class: 'tabs', role: 'tablist' }, tabs.map(([key, label, fn]) => h('button', {
    role: 'tab', class: key === current[0] ? 'on' : '', 'aria-selected': String(key === current[0]), dataset: { key }, text: label,
    onclick: e => { lastTab = key; $$('button', bar).forEach(b => { b.classList.toggle('on', b === e.currentTarget); b.setAttribute('aria-selected', String(b === e.currentTarget)); }); panel.replaceChildren(fn()); }
  })));
  panel.append(current[2]());
  return h('div', { class: 'detail' },
    h('div', { class: 'dhead' },
      h('div', {}, h('div', { class: 'seed big', text: r.seed }),
        h('small', { text: `${party.players.map(name).join(' · ')} · 进阶 ${party.ascension} · v${cat.version}` })),
      h('div', { class: 'row' },
        saveButton(r, party),
        h('button', { text: '复制种子', onclick: () => copy(r.seed) }),
        h('button', { text: '复制分享文本', onclick: () => copy(shareText(r, party), '已复制分享文本') }),
        h('button', { class: 'text', text: '复制 JSON', onclick: () => copy(JSON.stringify({ version: cat.version, party: partyBody(party), filter: serialize(tree), result: r }, null, 2), '已复制 JSON') }))),
    bar, panel);
}
function list(items, ids, opts = {}) {
  return h('ol', { class: 'seq' + (opts.cls ? ' ' + opts.cls : ''), start: opts.start || 1 }, items.map((x, k) => h('li', { class: ids.has(x) ? 'hit' : '', title: x }, h('span', { text: name(x) }), opts.tag?.(x, k))));
}
function overviewTab(r, ids) {
  return h('div', { class: 'grid' },
    r.acts.map((a, i) => h('section', { class: 'card' },
      h('h4', { text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
      h('dl', { class: 'kv' },
        h('dt', { text: '首领' }), h('dd', {}, a.bosses.map((b, k) => h('span', { class: 'pill' + (ids.has(b) ? ' hit' : ''), text: (a.bosses.length > 1 ? (k ? '第二首领 ' : '第一首领 ') : '') + name(b) }))),
        h('dt', { text: '先古' }), h('dd', {}, h('span', { class: 'pill' + (ids.has(a.ancient) ? ' hit' : ''), text: name(a.ancient) })),
        h('dt', { text: '宝箱' }), h('dd', {}, (r.chests?.[i] || []).map(c => h('span', { class: 'pill' + (ids.has(c) ? ' hit' : ''), text: name(c) }))),
        h('dt', { text: '事件前 5' }), h('dd', { text: a.events.slice(0, 5).map(name).join('、') })))),
    h('section', { class: 'card span' }, h('h4', { text: '开局三选一' }),
      r.players.map((p, i) => h('div', { class: 'seatline' }, h('span', { class: 'badge', text: `P${i + 1}` }), h('b', { text: name(p.hero) }),
        h('span', { class: 'offer' }, p.offer.map((o, k) => h('span', { class: 'relic' + (k === 2 ? ' cost' : '') + (ids.has(o) ? ' hit' : '') + (p.pick === o ? ' picked' : ''), text: name(o) + (p.pick === o ? ' ✓' : '') })))))));
}
function playerTab(r, i, ids) {
  const p = r.players[i];
  const bag = (t, n) => h('details', { class: 'card', open: t !== 'Rare' }, h('summary', { text: `${TIER[t]}遗物袋 · 共 ${p.bags?.[t]?.length || 0}` }),
    list((p.bags?.[t] || []).slice(0, n), ids), (p.bags?.[t]?.length || 0) > n ? h('button', { class: 'text', text: '显示全部', onclick: e => { e.currentTarget.parentElement.querySelector('ol').replaceWith(list(p.bags[t], ids)); e.currentTarget.remove(); } }) : null);
  return h('div', { class: 'grid' },
    h('section', { class: 'card' }, h('h4', { text: '开局三选一' }),
      h('div', { class: 'offer col' }, p.offer.map((o, k) => h('span', { class: 'relic' + (k === 2 ? ' cost' : '') + (ids.has(o) ? ' hit' : '') + (p.pick === o ? ' picked' : ''), text: `${name(o)}${k === 2 ? ' · 代价' : ''}${p.pick === o ? ' · 已领取' : ''}` }))),
      p.pick ? null : h('p', { class: 'hint', text: '未指定领取：战斗奖励按未领取消耗计算。' })),
    h('section', { class: 'card' }, h('h4', { text: '前三场普通战奖励' }),
      (p.fights || []).map((f, k) => h('div', { class: 'fight' }, h('small', { text: `第 ${k + 1} 场` }),
        h('span', { class: 'potion' + (f.potion ? ' yes' : ''), title: f.potion ? '掉落药水' : '无药水', text: f.potion ? '药水' : '—' }),
        h('span', { class: 'cards' }, f.cards.map(c => h('span', { class: 'cardname' + (ids.has(c) || ids.has(String(c).split('.')[0]) ? ' hit' : ''), text: name(c) })))))),
    h('section', { class: 'card' }, h('h4', { text: '商店第 3 栏遗物序列' }), list((p.bags?.Shop || []).slice(0, 8), ids),
      h('details', {}, h('summary', { text: `全部 ${p.bags?.Shop?.length || 0} 项` }), list(p.bags?.Shop || [], ids))),
    bag('Common', 8), bag('Uncommon', 8), bag('Rare', 8));
}
function mapTab(r, ids) {
  return h('div', { class: 'grid' }, r.acts.map((a, i) => h('section', { class: 'card' },
    h('h4', { text: `第 ${i + 1} 幕 · ${name(a.map)}` }),
    h('details', { open: true }, h('summary', { text: `普通战 ${a.enemies.length} 场` }), list(a.enemies, ids)),
    h('details', {}, h('summary', { text: `精英战 ${a.elites.length} 场` }), list(a.elites, ids)),
    h('details', {}, h('summary', { text: `事件队列 ${a.events.length} 个` }), list(a.events, ids),
      h('p', { class: 'hint', text: '事件队列是抽取顺序，不保证对应第几个问号房间。' })))));
}
function whyTab(r, tree) {
  const res = evaluateSafe(tree, r);
  if (!res) return h('p', { class: 'empty', text: '无法解释：当前条件与该结果的队伍不一致。' });
  const node = (n, e, bound) => {
    const seats = e.seats?.length ? ` · ${e.seats.map(i => seatName(i, { players: r.players.map(p => p.hero) })).join('、')}` : '';
    const pos = e.pos && KINDS[n.kind]?.max(n, { players: r.players }) > 1 ? ` · 位于第 ${e.pos} ${KINDS[n.kind].unit || '位'}` : '';
    return h('li', { class: e.ok ? 'ok' : 'no' },
      h('span', { class: 'mark', text: e.ok ? '✓' : '✗' }),
      h('span', { text: describe(n, bound) }), h('small', { text: seats + pos }),
      n.children ? h('ul', {}, n.children.map((c, j) => node(c, e.children[j], bound || n.kind === 'players'))) : null);
  };
  return h('div', {},
    h('p', { class: 'verdict ' + (res.ok ? 'ok' : 'no'), text: res.ok ? '该种子满足当前全部条件。' : '该种子不满足当前条件（以下为逐条结果）。' }),
    h('ul', { class: 'why' }, node(tree, res, false)),
    h('p', { class: 'hint', text: '解释由浏览器根据返回结果复算；“同一人满足”组下列出满足该项的席位。' }));
}

/* ───────── 单种分析 ───────── */
async function inspect() {
  if (S.inspecting) return;
  let seed;
  try { seed = normalizeSeed($('#code').value); } catch (e) { toast(e.message, true); return; }
  $('#code').value = seed; S.code = seed; saveDraft();
  S.inspecting = true; updateActions();
  $('#output').replaceChildren(h('div', { class: 'loading' }, h('i'), '正在分析 ', seed, ' …'));
  try {
    const res = await post('/api/inspect', { seed, party: partyBody() });
    S.inspected = { result: await res.json(), party: clone(S.party) };
  } catch (e) {
    S.inspected = { error: e.message, party: clone(S.party) };
  } finally {
    S.inspecting = false; updateActions(); renderOutput();
  }
}
function inspectView() {
  const it = S.inspected;
  if (!it) return h('div', { class: 'empty-state' }, h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '输入种子码，查看整局预测' }),
    h('p', { text: '会展示每幕首领、先古、事件与战斗队列，以及每位玩家的开局选项、前三场奖励和遗物袋顺序。' }),
    h('div', { class: 'row' }, h('button', { text: `试试 ${EXAMPLE}（铁甲 · 静默 · 静默）`, onclick: () => { applyPreset(builtinPresets()[0], true); $('#code').value = EXAMPLE; inspect(); } })));
  if (it.error) return h('div', { class: 'error-state' }, h('h3', { text: '无法分析该种子' }), h('p', { text: it.error }), h('button', { text: '重试', onclick: inspect }));
  return h('div', { class: 'panel' }, detailView(it.result, { party: it.party, tree: S.tree }));
}

/* ───────── 收藏 ───────── */
const savedList = () => store.get('saved', []);
function toggleSaved(r, party) {
  const all = savedList(), key = savedKey(r.seed, party);
  const k = all.findIndex(x => x.key === key);
  if (k >= 0) { all.splice(k, 1); toast('已取消收藏'); }
  else {
    if (all.length >= 300) { toast('收藏夹最多 300 条，请先清理。', true); return; }
    all.unshift({ key, seed: r.seed, party: partyBody(party), result: r, note: '', time: Date.now(), version: cat.version });
    toast('已加入收藏夹');
  }
  store.set('saved', all); updateSavedCount();
  if (S.page === 'saved') renderLibrary();
}
function updateSavedCount() { const n = savedList().length; $('#savedCount').textContent = n ? String(n) : ''; }
function renderLibrary() {
  const all = savedList();
  const lib = $('#library');
  const head = h('div', { class: 'libhead' },
    h('p', { text: all.length ? `共 ${all.length} 条，保存在本机浏览器中。` : '' }),
    h('div', { class: 'row' },
      all.length ? h('button', { text: '复制全部种子', onclick: () => copy(all.map(x => x.seed).join('\n')) }) : null,
      all.length ? h('button', { text: '导出', onclick: () => copy(JSON.stringify(all.map(({ result, ...x }) => x)), '已复制收藏 JSON') }) : null,
      h('button', { text: '导入', onclick: importSaved })));
  if (!all.length) return lib.replaceChildren(head, h('div', { class: 'empty-state' }, h('img', { src: 'tower.svg', alt: '', class: 'art', width: 640, height: 260 }),
    h('h3', { text: '收藏夹还是空的' }), h('p', { text: '在搜索结果或单种分析里点 ☆ 即可收藏，可添加备注、随时复查。' })));
  lib.replaceChildren(head, h('div', { class: 'library' }, all.map(item => {
    const party = { ...item.party, picks: item.party.picks || item.party.players.map(() => '') };
    return h('article', { class: 'result saved' },
      h('div', { class: 'rhead' },
        h('button', { class: 'seed', text: item.seed, title: '复制种子', onclick: () => copy(item.seed) }),
        h('span', { class: 'tag', text: `${party.players.map(name).join(' · ')} · 进阶 ${party.ascension}` }),
        h('div', { class: 'row' },
          item.result ? h('button', { class: 'text', text: '详情', onclick: () => openDetail(item.result, { party, tree: S.tree }) }) : null,
          h('button', { class: 'text', text: '重新分析', onclick: () => {
            S.party = clone(party); S.code = item.seed; $('#code').value = item.seed; changed(true); setPage('inspect'); inspect();
          } }),
          h('button', { class: 'icon ghost', 'aria-label': '删除', title: '删除', text: '×', onclick: () => {
            store.set('saved', savedList().filter(x => x.key !== item.key)); updateSavedCount(); renderLibrary(); toast('已删除');
          } }))),
      item.version && item.version !== cat.version ? h('p', { class: 'err', text: `该收藏来自版本 ${item.version}，与当前 ${cat.version} 不同。` }) : null,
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
        if (!Array.isArray(players) || !players.length || players.length > 4 || !players.every(p => typeof p === 'string' && Object.hasOwn(cat.data.roster, p))) continue;
        const party = { players, ascension: clamp(int(x.party.ascension, 0), 0, 10), picks: players.map((_, i) => x.party.picks?.[i] || '') };
        if (party.picks.some(x => x && (x === 'neows_bones' || !openings(party).includes(x)))) continue;
        const key = savedKey(seed, party);
        if (all.some(y => y.key === key)) continue;
        all.push({ key, seed, party, note: String(x.note || '').slice(0, 200), time: x.time || Date.now(), version: x.version || cat.version });
        added++;
      }
      store.set('saved', all.slice(0, 300)); updateSavedCount(); renderLibrary(); closeModal();
      toast(`已导入 ${added} 条，可点“重新分析”查看详情。`);
    } catch { toast('无法识别的收藏数据。', true); }
  } }))));
}

/* ───────── 预设 ───────── */
function builtinPresets() {
  const hiveBoss = cat.data.maps.Hive?.boss?.[0] || '';
  return [
    { name: '示例：三人全员可选华美发束', note: `对应示例种子 ${EXAMPLE}`, builtin: true,
      party: { players: ['Ironclad', 'Silent', 'Silent'], ascension: 0, picks: ['', '', ''] },
      tree: group('all', [leaf('opening', 'silken_tress', { who: -1 })]) },
    { name: '双人：第一幕暗港，P2 可选金珍珠', builtin: true,
      party: { players: ['Ironclad', 'Silent'], ascension: 0, picks: ['', ''] },
      tree: group('all', [leaf('map', 'Underdocks'), leaf('opening', 'golden_pearl', { who: 2 })]) },
    { name: '同一人：华美发束且首战掉药水', note: '同一位玩家同时满足两项', builtin: true,
      party: { players: ['Ironclad', 'Silent'], ascension: 0, picks: ['', ''] },
      tree: group('all', [group('players', [leaf('opening', 'silken_tress'), leaf('potion', 'yes')], 1)]) },
    { name: '至少两人可选华美发束，排除第二幕首领', note: hiveBoss ? `排除 ${name(hiveBoss)}` : '', builtin: true,
      party: { players: ['Ironclad', 'Silent', 'Defect'], ascension: 0, picks: ['', '', ''] },
      tree: group('all', [group('players', [leaf('opening', 'silken_tress')], 2), group('not', [leaf('boss', hiveBoss, { act: 2 })])]) }
  ];
}
function applyPreset(p, quiet) {
  const players = p.party.players.filter(x => cat.data.roster[x]);
  if (!players.length) return toast('预设中的角色不可用。', true);
  S.party = { players, ascension: clamp(int(p.party.ascension, 0), 0, 10), picks: players.map((_, i) => p.party.picks?.[i] || '') };
  S.tree = clone(p.tree);
  changed(true);
  if (!quiet) { closeModal(); toast(`已载入「${p.name}」`); }
}
function openPresets() {
  const mine = store.get('presets', []);
  const row = (p, i) => h('div', { class: 'preset' },
    h('div', {}, h('b', { text: p.name }), h('small', { text: [p.party.players.map(name).join(' · '), `进阶 ${p.party.ascension}`, `${countNodes(p.tree)} 项条件`, p.note].filter(Boolean).join(' · ') })),
    h('div', { class: 'row' },
      h('button', { text: '载入', onclick: () => applyPreset(p) }),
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
    const list = store.get('presets', []).filter(x => x.name !== nameText);
    list.unshift({ name: nameText, party: clone(S.party), tree: serialize(S.tree), time: Date.now() });
    store.set('presets', list.slice(0, 50)); closeModal(); toast('预设已保存');
  };
  input.addEventListener('keydown', e => { if (e.key === 'Enter') save(); });
  modal('保存预设', h('div', { class: 'form' },
    h('label', {}, '名称', input),
    h('p', { class: 'hint', text: `${S.party.players.map(name).join(' · ')} · 进阶 ${S.party.ascension} · ${countNodes(S.tree)} 项条件。同名预设会被覆盖。` }),
    h('div', { class: 'row end' }, h('button', { class: 'primary', text: '保存', onclick: save }))));
  setTimeout(() => input.focus(), 30);
}

/* ───────── 帮助 ───────── */
function openHelp() {
  modal('使用说明', h('div', { class: 'help' },
    h('h4', { text: '筛选种子' }),
    h('ol', {},
      h('li', { text: '选择人数与每个席位的角色。多人模式下席位顺序会影响结果，请与大厅顺序一致。' }),
      h('li', { text: '在条件树中组合条件：全部满足 = AND，任一满足 = OR，排除 = NOT（只放一项）。' }),
      h('li', { text: '“同一人满足”要求同一位玩家同时满足组内全部个人条件，并可设定“至少 N 人”。组内条件不再选择席位。' }),
      h('li', { text: '个人条件可指定任一人、全员或某个席位；地图、首领、事件等全队条件对整局生效。' }),
      h('li', { text: '可从断点继续搜索。更改队伍或条件后需重新搜索。' })),
    h('h4', { text: '位置范围' }),
    h('p', { text: '“第 a–b”包含首尾：卡牌与药水指前 3 场普通战，商店指第 3 栏遗物的出现序列（最多 26），遗物袋指该稀有度的抽取顺序，事件、精英、普通战指本幕队列中的位置。' }),
    h('h4', { text: '计算前提' }), notesList(),
    h('h4', { text: '隐私' }), h('p', { text: '所有计算均在本机完成。预设与收藏只保存在当前浏览器。' })));
}

/* ───────── 页面切换 ───────── */
const PAGES = {
  search: ['筛选种子', '设置队伍和目标，寻找同一局内满足条件的种子。'],
  inspect: ['单种分析', '输入已知种子，查看整局预测并逐条检查当前条件。'],
  saved: ['收藏夹', '收藏的种子与备注，保存在本机浏览器。']
};
function setPage(page) {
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
  if (page === 'saved') renderLibrary(); else renderOutput();
  updateActions();
  history.replaceState(null, '', '#' + page);
}

/* ───────── 初始化 ───────── */
function bind() {
  $$('#nav button').forEach(b => b.addEventListener('click', () => setPage(b.dataset.page)));
  $('#level').replaceChildren(...Array.from({ length: 11 }, (_, i) => h('option', { value: String(i), text: i ? `进阶 ${i}` : '无进阶' })));
  $('#level').addEventListener('change', e => { S.party.ascension = int(e.target.value, 0); changed(); });
  $('#workers').replaceChildren(h('option', { value: '0', text: `自动（${cat.workers}）` }), ...Array.from({ length: cat.workers || 1 }, (_, i) => h('option', { value: String(i + 1), text: `${i + 1} 线程` })));
  $('#limit').value = S.settings.limit; $('#budget').value = S.settings.budget; $('#workers').value = String(clamp(S.settings.workers, 0, cat.workers || 1)); $('#start').value = S.settings.start || '';
  ['limit', 'budget', 'workers', 'start'].forEach(id => $('#' + id).addEventListener('change', readSettings));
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
  window.addEventListener('beforeunload', e => { if (controller) { e.preventDefault(); e.returnValue = ''; } });
  $('#version').textContent = `原版 v${cat.version}`;
  readSettings();
}
async function boot() {
  try {
    const res = await fetch('/api/catalog');
    if (!res.ok) throw await apiError(res);
    cat = await res.json();
    if (!cat?.data?.roster || !cat.names) throw new Error('目录数据不完整。');
  } catch (e) {
    $('#workspace').replaceChildren(h('div', { class: 'error-state' }, h('h3', { text: '无法连接本地服务' }),
      h('p', { text: `${e.message || e} · 请确认塔镜程序仍在运行，然后刷新页面。` }), h('button', { text: '重新加载', onclick: () => location.reload() })));
    return;
  }
  S.tree = defaultTree();
  loadDraft();
  bind();
  changed(true);
  updateSavedCount();
  const hash = location.hash.slice(1);
  setPage(PAGES[hash] ? hash : 'search');
}
boot();
