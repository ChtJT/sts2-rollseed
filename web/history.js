'use strict';
// The browser reads a run once. Only a seed and a versioned lobby are passed
// to inspect(). Keep account identifiers and route details out of requests.
const SpireHistory = (() => {
  const hero = { IRONCLAD: 'Ironclad', SILENT: 'Silent', DEFECT: 'Defect', REGENT: 'Regent', NECROBINDER: 'Necrobinder', FOOL: 'Fool' };
  const key = s => String(s || '').split('.').pop().replace(/_/g, '').toLowerCase();
  const list = a => Array.isArray(a) ? a : [];
  const choice = c => String(c?.TextKey || c?.title?.key?.split('.')[0] || '').toLowerCase();
  const label = (i, what) => 'P' + (i + 1) + ' ' + what;
  const norm = a => a.map(key).join('|');
  const clean = v => typeof v === 'string' && /^[A-Za-z0-9_.]{1,100}$/.test(v) ? v : '';
  function parse(text) {
    if (typeof text !== 'string' || text.length > 8 * 1024 * 1024) throw new Error('历史记录需为 8 MB 以内的 .run 文件。');
    let d;
    try {
      // Decimal Steam IDs need string precision to associate rows with seats.
      d = JSON.parse(text.replace(/^\uFEFF/, '').replace(/("(?:player_id|id)"\s*:\s*)(\d{15,20})(?=\s*[,}])/g, '$1"$2"'));
    } catch { throw new Error('无法解析历史记录，请选择单局 .run 文件。'); }
    if (!d || !Array.isArray(d.map_point_history) || !d.map_point_history.length || !list(d.players).length || d.players.length > 4)
      throw new Error('缺少可用的队伍或楼层记录。');
    if (d.game_mode !== 'standard' || d.is_custom_game || list(d.modifiers).length)
      throw new Error('只核对无修改器的标准对局。');
    const version = /^v?(\d+\.\d+\.\d+)$/.exec(d.build_id)?.[1];
    if (!version) throw new Error('没有可核对的游戏版本号。');
    const seed = String(d.seed || '').trim().toUpperCase().replace(/O/g, '0').replace(/I/g, '1');
    const players = d.players.map(p => hero[p.character?.split('.').pop()]);
    if (!/^[0-9A-Z]{1,12}$/.test(seed) || players.some(p => !p) || !Number.isInteger(d.ascension) || d.ascension < 0 || d.ascension > 10)
      throw new Error('无法识别该记录的种子、进阶或角色。');
    const stats = point => {
      const rows = list(point?.player_stats);
      return d.players.map((p, i) => {
        if (p.id == null || rows.every(r => r.player_id == null)) return rows[i] || {};
        return rows.find(r => String(r.player_id) === String(p.id)) || {};
      });
    };
    const first = d.map_point_history[0]?.[0];
    const offers = stats(first).map(s => list(s.ancient_choice).map(choice).filter(Boolean));
    const picks = stats(first).map(s => clean(choice(list(s.ancient_choice).find(c => c.was_chosen))));
    const party = { version, players, ascension: d.ascension, picks: players.map(() => '') };
    const shops = [], fights = [], acts = [];
    let consecutive = true;
    for (const [act, points] of d.map_point_history.slice(0, 3).entries()) {
      if (!list(points).length) continue;
      const seen = { act, map: clean(d.acts?.[act]), enemies: [], elites: [], bosses: [], events: [], chests: [] };
      acts.push(seen);
      for (const [j, pt] of points.entries()) {
        const rooms = list(pt.rooms);
        if (!act && j && (rooms.length !== 1 || rooms[0].room_type !== 'monster')) consecutive = false;
        for (const room of rooms) {
          const id = clean(room.model_id);
          if (j === 0 && pt.map_point_type === 'ancient') { seen.ancient = id; continue; }
          // A '?' can resolve into a shop, battle or event. The resolved type
          // controls queue consumption, not the map icon.
          switch (room.room_type) {
            case 'monster':
              seen.enemies.push(id);
              if (!act && consecutive && fights.length < 3) {
                fights.push(stats(pt).map(s => ({
                  cards: list(s.card_choices).map(c => clean(c.card?.id)),
                  potion: !!list(s.potion_choices).length,
                  potionId: s.potion_choices?.length === 1 ? clean(s.potion_choices[0]?.choice) : '',
                  gold: Number.isSafeInteger(s.gold_gained) ? s.gold_gained : null
                })));
              }
              break;
            case 'elite': seen.elites.push(id); break;
            case 'boss': seen.bosses.push(id); break;
            case 'event': if (id) seen.events.push(id); break;
            case 'shop':
              shops.push(stats(pt).map(s => s.relic_choices?.length === 3 ? clean(s.relic_choices[2].choice) : ''));
              break;
            case 'treasure':
              seen.chests.push([...new Set(stats(pt).flatMap(s => list(s.relic_choices).map(c => clean(c.choice))).filter(Boolean))]);
              break;
          }
        }
      }
    }
    return { seed, party, offers, picks, acts, fights, shops };
  }

  async function compare(run, inspect) {
    const { seed, party } = run;
    const predict = async p => {
      const result = await inspect({ seed, party: p });
      if (result.version !== party.version || result.seed !== seed || result.players?.length !== party.players.length ||
          result.players.some((p, i) => p.hero !== party.players[i])) throw new Error('预测返回的版本、种子或队伍不一致，已中止核对。');
      return result;
    };
    const initial = await predict(party);
    const picks = run.picks.map((c, i) => (c !== 'neows_bones'||party.version==='0.115.0') && initial.players[i].offer.includes(c) ? c : '');
    const selected = { ...party, picks };
    const predicted = run.fights.length && picks.some(Boolean) ? await predict(selected) : initial;
    const rows = [], skipped = [];
    function check(title, actual, expected, unordered = false) {
      if (!actual.length || !actual.every(Boolean)) { skipped.push(title); return; }
      const order = a => unordered ? a.map(key).sort().join('|') : norm(a);
      rows.push({ title, actual, expected, ok: order(actual) === order(expected) });
    }
    run.offers.forEach((offer, i) => {
      if (offer.length === 3) check(label(i, '涅奥选项'), offer, initial.players[i].offer);
      else skipped.push(label(i, '开局选项不完整'));
    });
    for (const seen of run.acts) {
      const i = seen.act, a = predicted.acts[i], prefix = '第' + (i + 1) + '幕 ';
      if (seen.map) check(prefix + '区域', [seen.map], [a.map]);
      if (seen.ancient) check(prefix + '先古', [seen.ancient], [a.ancient]);
      for (const [k, title] of [['bosses', '首领'], ['enemies', '普通战'], ['elites', '精英战']]) {
        if (seen[k].length) check(prefix + title, seen[k], a[k].slice(0, seen[k].length));
      }
      if (seen.events.length) {
        let cursor = 0;
        const positions = seen.events.map(id => {
          const idx = a.events.findIndex((e, n) => n >= cursor && key(e) === key(id));
          if (idx >= 0) cursor = idx + 1;
          return idx + 1;
        });
        rows.push({ title: prefix + '事件相对顺序', actual: seen.events, expected: [], positions, ok: positions.every(Boolean) });
      }
      if (seen.chests.length === 1 && seen.chests[0].length === party.players.length)
        check(prefix + '宝箱候选', seen.chests[0], predicted.chests[i], true);
      else if (seen.chests.length) skipped.push(prefix + '存在额外宝箱或候选记录不完整');
    }
    run.shops.forEach((slots, j) => slots.forEach((slot, i) => {
      const expected = predicted.players[i].bags.Shop[j];
      if (slot && expected) check(label(i, '商店 ' + (j + 1) + ' 第三栏'), [slot], [expected]);
      else skipped.push(label(i, '商店 ' + (j + 1) + ' 栏位不完整'));
    }));
    run.fights.forEach((fights, j) => fights.forEach((f, i) => {
      const title = label(i, '普通战 ' + (j + 1));
      if (![3, 6].includes(f.cards.length) || !picks[i]) { skipped.push(title + ' 缺少标准奖励或可模拟的开局领取'); return; }
      const expected = predicted.players[i].fights[j];
      if (expected.gold == null && ['small_capsule', 'large_capsule'].includes(picks[i])) {
        skipped.push(title + ' 此版本无法还原扭蛋开出的遗物效果');
        return;
      }
      // History may put the chosen card first. Retain duplicates across
      // Prayer Wheel bundles, ignoring display order and upgrades.
      const cards = expected.cards.concat(expected.extra_cards || []);
      check(title + (cards.length === 6 ? ' 两组三选一' : ' 三选一'), f.cards, cards, true);
      check(title + ' 药水', [f.potion ? 'yes' : 'no'], [expected.potion ? 'yes' : 'no']);
      if (f.potionId && expected.potion_id)
        check(title + ' 药水种类', [f.potionId], [expected.potion_id]);
      if (f.gold != null && expected.gold != null)
        check(title + ' 金币', [String(f.gold)], [String(expected.gold)]);
    }));
    return { rows, skipped, selected };
  }
  return { parse, compare, key };
})();
if (typeof module !== 'undefined') module.exports = SpireHistory;
