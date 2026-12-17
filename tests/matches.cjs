// Reuse the browser's exact evaluator without a DOM or a live server.
'use strict';
const assert = require('node:assert/strict');
const { leaf, group, evaluate, highlights, serialize, normalizeSeed, parseInstall } = require('../web/app.js');
const { eventRows, applyCatalog } = require('../web/app.js');
const rules = require('../data/events115.json');
const catalog = {version:'0.115.0', data:{event_rules:rules}};
applyCatalog(catalog);
const events = ['MorphicGrove','A','B','DollRoom','StoneOfAllTime','UnrestSite','WhisperingHollow'];
const observed = {version:catalog.version,players:[{}, {}, {}], acts:[{events}]};
const staticTarget = leaf('eventstatic','UnrestSite',{from:4,to:4});
assert.equal(evaluate(staticTarget,observed).pos,4);
assert.equal(evaluate(leaf('event','DollRoom',{from:4,to:4}),observed).pos,4);
assert(!evaluate(leaf('eventstatic','DollRoom',{from:4,to:4}),observed).ok);
assert(!evaluate(staticTarget,{...observed,version:'0.113.1'}).ok);
assert.deepEqual(eventRows(events,1,3,rules).map(x=>x.rank),[1,2,3,0,0,4,5]);
for (let size = 1; size <= 4; size++) {
  for (const [key,act,count] of [['Overgrowth',1,22],['Underdocks',1,21],['Hive',2,28],['Glory',3,20]]) {
    const rows = eventRows(require('../data/beta.json').events[key],act,size,rules);
    assert.equal(rows.filter(x=>x.rank).length,count - Number(size>1 && act>1));
    assert.equal(rows.find(x=>x.id==='RelicTrader').blocked,act===1);
    if (act===3) for (const [ancient,id] of [['Nonupeipe','ThermaeNonupeipe'],['Tanx','ShrineOfTheWarlord']]) {
      const filtered=eventRows(rows.map(x=>x.id),act,size,rules,ancient);
      assert.equal(filtered.find(x=>x.id===id).rank,0);
      assert.equal(filtered.filter(x=>x.rank).length,count-1-Number(size>1));
    }
    assert.equal(rows.find(x=>x.id==='FakeMerchant').blocked,size>1 || act===1);
    assert(rows.filter(x=>['WarHistorianRepy','GraveOfTheForgotten'].includes(x.id)).every(x=>!!x.rank && !!x.note));
  }
}

const player = (cost, sale, drop) => ({
  offer: ['A', 'B', 'C'],
  capsule: ['Wheel'],
  bags: { Shop: ['X'], Common: ['Y', 'Z'] },
  fights: [
    { potion: drop, potion_id: drop ? 'Fire' : undefined, gold: 12, cards: ['K'], extra_cards: ['Q'] },
    { potion: false, gold: 12, cards: ['Q'] }
  ],
  merchant: {
    cards: [{id: 'K', cost, sale}],
    potions: [{id: 'Fire', cost: 50, sale: false}],
    relics: [{id: 'Y', cost: 150, sale: false}]
  }
});
const run = {
  players: [player(25, true, true), player(26, true, true), player(25, false, false)],
  acts: [1, 2].map(() => ({ bosses: ['Boss'], elites: ['E', 'Other', 'E'], enemies: ['M'], events: ['Event'] }))
};
const card = leaf('shopcard', 'K', { on_sale:true, max_price:25 });
const potion = leaf('potion', 'Fire');
const together = group('players', [card, group('any', [potion, leaf('gold', '18')])]);
const decision = evaluate(together, run);
assert.deepEqual(decision.seats, [0]);
assert.deepEqual(decision.per.map(parts => parts.map(v => v.ok)), [[true,true],[false,true],[false,false]]);
assert(!evaluate({ ...together, min:2 }, run).ok);
assert(evaluate(group('all', [card, leaf('potion', 'no')]), run).ok);
assert(!evaluate(group('players', [card, leaf('potion', 'no')]), run).ok);
assert.deepEqual(serialize(together).children[0], card);
assert(!evaluate(leaf('potion', 'yes', {who:-1}), run).ok);

const target = group('all', [
  together, leaf('card', 'Q', { who: 2 }),
  leaf('elite', 'E', { act: 2, from:3, to:3 }),
  group('not', [leaf('opening', 'B')]),
  leaf('relic', 'Y', { who:1 }),
  leaf('capsule', 'Wheel', { who:2 })
]);
assert.equal(evaluate(target, run).children[2].pos, 3);
const hit = highlights(target, run);
const compact = { ...run, compact:true, groups:[[0]], players:run.players.map(({offer}) => ({offer})) };
const boundOpener = group('players', [leaf('opening', 'A'), card]);
const previewHit = highlights(boundOpener, compact);
assert(previewHit('opening', 'A', 0));
assert(!previewHit('opening', 'A', 1));
assert(!previewHit('opening', 'A', 2));
assert(hit('shopcard', 'K', 0, 1));
assert(!hit('shopcard', 'K', 1, 1));
assert(!hit('shopcard', 'K', 2, 1));
assert(!hit('card', 'K', 0, 1));
assert(!hit('shoppotion', 'Fire', 0, 1));
assert(hit('potion', 'Fire', 0, 1));
assert(!hit('potion', 'Fire', 1, 1));
assert(hit('card', 'Q', 1, 1));
assert(!hit('card', 'Q', 1, 2));
assert(!hit('card', 'Q', 0, 1));
assert(!hit('elite', 'E', 0, 3));
assert(!hit('elite', 'E', 1, 1));
assert(hit('elite', 'E', 1, 3));
assert(!hit('opening', 'B', 1));
assert(hit('relic', 'Y', 0, 1, 'Common'));
assert(!hit('relic', 'Y', 0, 1, 'Rare'));
assert(hit('capsule', 'Wheel', 1));
assert(!highlights(null, run)('opening', 'A', 0));
const priceOnly = highlights(card, run);
assert.deepEqual([0, 1, 2].map(i => priceOnly('shopcard', 'K', i)), [true, false, false]);

assert.equal(normalizeSeed('oi7', false), '017');
assert.throws(() => normalizeSeed('123', true));
assert.equal(parseInstall('{"version":"v0.113.1"}').version, '0.113.1');
const acf = parseInstall('"AppState" {"appid" "2868840" "TargetBuildID" "27301894" "buildid" "26660232"}');
assert.equal(acf.build, '26660232');
assert.throws(() => parseInstall('"AppState" {"appid" "9" "buildid" "26660232"}'));
console.log('Browser matching checks passed for seat groups, ranges, prices, versions and highlights');
