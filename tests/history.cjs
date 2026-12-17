// Local browser logic tested without a browser or a game installation.
'use strict';
const assert = require('node:assert/strict');
const history = require('../web/history.js');

function scenario() {
  const stat = i => ({
    player_id: String(i),
    ancient_choice: ['GOLDEN_PEARL', 'LOST_COFFER', 'SILKEN_TRESS'].map((TextKey,k)=>({ TextKey, was_chosen: k===i })),
    card_choices: ['B', 'C', 'A'].map(id => ({ card: { id: 'CARD.' + id } })),
    potion_choices: i === 1 ? [{ choice: 'POTION.EXAMPLE' }] : [],
    relic_choices: [{}, {}, { choice: 'RELIC.SHOP_' + i }],
  });
  const point = (type, model_id, map_point_type = type) => ({
    map_point_type, rooms: [{ room_type:type, model_id }], player_stats:[stat(2),stat(1)]
  });
  return {
    build_id: 'v0.113.1', seed: 'CX79FHSKHB1L', game_mode: 'standard', ascension:1,
    players: [{ id: '1', character:'CHARACTER.FOOL' }, { id:'2', character:'CHARACTER.FOOL' }],
    acts: ['ACT.OVERGROWTH'],
    map_point_history: [[
      point('event','EVENT.NEOW','ancient'), point('monster','ENCOUNTER.A_WEAK'),
      point('event','EVENT.BYRDONIS_NEST','unknown'), point('shop',null,'unknown'),
      point('monster','ENCOUNTER.B_WEAK'), point('boss','ENCOUNTER.VANTOM_BOSS')
    ]]
  };
}

async function test() {
  const example = scenario();
  // Two adjacent 64-bit IDs that would otherwise round to the same number.
  const raw = JSON.stringify(example).replaceAll('"1"', '76561190000000000').replaceAll('"2"', '76561190000000001');
  const run = history.parse(raw);
  assert.equal(run.fights.length, 1);
  assert.deepEqual(run.picks, ['lost_coffer','silken_tress']);
  assert(!JSON.stringify(run).includes('7656119'));
  let calls = 0;
  const inspect = ({seed,party}) => {
    assert.deepEqual(Object.keys(party).sort(), ['ascension','picks','players','version']);
    assert.deepEqual(party.picks, calls++ % 2 ? run.picks : ['', '']);
    return {
      seed, version: party.version, players: party.players.map((hero,i) => ({
        hero, offer: ['golden_pearl','lost_coffer','silken_tress'],
        bags: { Shop: ['Shop' + (i+1)] }, fights: [{cards:['A','B','C'], potion:i===0}]
      })),
      acts:[{ map:'Overgrowth', ancient:'Neow', bosses:['VantomBoss'],
        enemies:['AWeak','BWeak'], elites:[], events:['UnrestSite','ByrdonisNest'] }]
    };
  };
  const report = await history.compare(run,inspect);
  assert.equal(report.rows.length,13);
  assert(report.rows.every(r=>r.ok));
  assert.deepEqual(report.rows.find(r=>r.positions).positions, [2]);
  assert.equal(report.skipped.length,0);
  run.fights[0][1].cards[1] = 'CARD.OTHER';
  const changed = await history.compare(run,inspect);
  assert.deepEqual(changed.rows.filter(r=>!r.ok).map(r=>r.title), ['P2 普通战 1 三选一']);
  const rewardLog = scenario();
  const stat = rewardLog.map_point_history[0][1].player_stats[1];
  stat.gold_gained = 15;
  stat.potion_choices[0].choice = 'POTION.FIRE_POTION';
  stat.card_choices.push(...['A','B','F'].map(id=>({card:{id:'CARD.'+id}})));
  const detailed = history.parse(JSON.stringify(rewardLog));
  const withWheel = q => {
    const result = inspect(q);
    Object.assign(result.players[0].fights[0], {gold:15, potion_id:'FirePotion', extra_cards:['F','A','B']});
    return result;
  };
  const full = await history.compare(detailed,withWheel);
  assert.equal(full.rows.length,15);
  assert(full.rows.every(r=>r.ok));
  Object.assign(detailed.fights[0][0], {gold:11, potionId:'POTION.WEAK_POTION'});
  detailed.fights[0][0].cards[4] = 'CARD.C';
  const wrong = await history.compare(detailed,withWheel);
  assert.deepEqual(wrong.rows.filter(r=>!r.ok).map(r=>r.title), [
    'P1 普通战 1 两组三选一','P1 普通战 1 药水种类','P1 普通战 1 金币'
  ]);
  await assert.rejects(history.compare(run, q=>({...inspect(q), version:'0.111.1'})), /版本/);
  for (const patch of [{game_mode:'daily'}, {is_custom_game:true}, {modifiers:['x']}, {build_id:'0.113.1-alpha'}, {seed:'+'}]) {
    assert.throws(()=>history.parse(JSON.stringify({...example,...patch})));
  }
  console.log('History checks passed for 64-bit seats, room types, picks, privacy, version and mismatches');
}
test().catch(e=>{ console.error(e); process.exitCode=1; });
