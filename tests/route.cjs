'use strict';
const assert = require('node:assert/strict');
const {leaf,group,applyCatalog,routePlan,routeSummary} = require('../web/app.js');
const {text} = require('../web/route.js');
const version = '0.115.0';
applyCatalog({version,branch:'public-beta',build:'5b7e59a8',data:{event_rules:require('../data/events115.json')}});
const party = {version,players:['Ironclad','Silent'],ascension:3,picks:['large_capsule',''],card_unlocks:[3,2],shop_after:1};
const player = (hero,i)=>({
  hero,pick:party.picks[i],offer:i ? ['massive_scroll','A','B'] : ['A','B','large_capsule'],
  capsule:i ? [] : ['PrayerWheel','Other'],
  fights:[{cards:['K'],extra_cards:i ? [] : ['C'],potion:true,potion_id:'Fire',gold:12},
          {cards:['D'],potion:false,gold:13}],
  merchant:{after:1,cards:[{id:'Strike',cost:i ? 50 : 25,sale:!i}],
    potions:[{id:'Fire',cost:55}],relics:[{id:'Shovel',cost:200}]},
  bags:{Shop:['X','Y'],Uncommon:['Z','W']}
});
const acts = ['Neow','Darv','Nonupeipe'].map((ancient,i)=>({
  map:'Zone'+i,ancient,bosses:['Boss'+i],elites:['Elite','Elite'],enemies:['M','N'],
  events:[['MorphicGrove','DollRoom','UnrestSite'],['FakeMerchant','RelicTrader','WarHistorianRepy'],
    ['ThermaeNonupeipe','GraveOfTheForgotten','LuminousChoir']][i]
}));
const run = {version,seed:'R0UTEXAMPLE',players:party.players.map(player),chests:[['ChestA'],[],['ChestC']],acts};
const all = (...children)=>group('all', children);
const render = tree=>text(routePlan(run,{tree,party}));
const team = group('players',[
  leaf('shopcard','Strike',{on_sale:true}), leaf('shoppotion','Fire'),
  group('any',[leaf('potion','Fire'),leaf('card','Missing')]),
  leaf('card','C'),leaf('shoprelic','Shovel')
]);
const result = render(all(
  team,leaf('card','D',{from:2,to:2,who:2}),leaf('gold','12',{who:1}),
  leaf('potion','no',{from:2,to:2,who:2}),leaf('opening','massive_scroll'),
  leaf('shop','Y',{from:2,to:2,who:2}),leaf('relic','W',{from:2,to:2,who:1,tier:'Uncommon'}),
  leaf('capsule','PrayerWheel'),leaf('chest','ChestC',{act:3}),leaf('elite','Elite',{act:3,from:2,to:2}),
  leaf('enemy','N',{act:2,from:2,to:2}),group('not',[leaf('opening','Never')]),
  leaf('eventstatic','UnrestSite',{from:2,to:2})
));
for (const re of [/R0UTEXAMPLE.*0\.115\.0.*5b7e59a8/, /P2 2\/3/,/P1  领取「large_capsule」，开出PrayerWheel/,
  /P2  可选「massive_scroll · 仅多人」/,/P1  第 1 场普通战 · 可选「C」（转经轮/,/P1  第 1 场普通战 · 获得 12 金/,
  /P2  第 2 场普通战 · 不掉药水/,/P2  第 2 场普通战 · 可选「D」/,/P1  首店卡牌第 1 栏 .*25 金/,
  /P1  首店药水第 1 栏 .*55 金/,/P1  首店遗物第 1 栏 .*200 金/,/P2  第 2 家商店 · 遗物第 3 栏/,
  /P1  罕见遗物袋第 2 位/,/第 3 幕 · Zone2[^]*先古  Nonupeipe[^]*宝箱.*ChestC/,
  /精英战  第 2 场/,/普通战  第 2 场 · 「N」/,/排除.*Never/,/有效第 2 位 · 原始第 3 位/,
  /70%/,/99 金/,/MorphicGrove（全员至少 100 金）/,
  /预计有 111 金。单买这件够用/,/单买还差 89 金/,/【全队防歪清单】/,/☐ 第 1 幕 UnrestSite · .*70%/]) assert.match(result,re);
for (const [pick,balance] of [['silken_tress',12],['cursed_pearl',444],['golden_pearl',261]]) {
  const one=structuredClone(run);
  one.players[0].pick=pick;
  one.players[0].merchant.relics[0].cost=259;
  const plan=routePlan(one,{party,tree:leaf('shoprelic','Shovel',{who:1})});
  assert(text(plan).includes('预计有 '+balance+' 金。'+(balance>=259?'单买这件够用':'单买还差 '+(259-balance))));
}
const noGold=structuredClone(run);
delete noGold.players[0].fights[0].gold;
assert.doesNotMatch(text(routePlan(noGold,{party,tree:leaf('shoprelic','Shovel',{who:1})})),/预计有/);
const optional=routePlan(run,{party,tree:leaf('opening','A'),bonuses:[
  {rule:leaf('eventstatic','UnrestSite',{from:2,to:2}),weight:4},{rule:null,weight:5}
]});
assert.match(text(optional),/可选加分[^]*\+4[^]*有效第 2 位 · 原始第 3 位[^]*70%/);
assert(!optional.checks.join('').includes('70%'));
assert.doesNotMatch(text(optional),/\+5/);
assert.doesNotMatch(result,/Missing|P2  首店|P2  第 1 场普通战|未满足整组/);
assert(result.indexOf('获得 12 金')<result.indexOf('首店卡牌') && result.indexOf('首店卡牌')<result.indexOf('可选「D」'));
const blocked=render(all(leaf('event','ThermaeNonupeipe',{act:3}),leaf('event','FakeMerchant',{act:2})));
assert.match(blocked,/本局跳过 · 原始第 1 位/);
assert.match(blocked,/先古为Nonupeipe时跳过/);
assert.match(blocked,/仅单人/);
const risks=render(all(leaf('eventstatic','LuminousChoir',{act:3,from:2,to:2}),
  leaf('eventstatic','WarHistorianRepy',{act:2,from:2,to:2})));
assert.match(risks,/149 金/);
assert.match(risks,/每人至少 1 张可附魔的消耗牌/);
assert.match(risks,/5 件可交易遗物/);
assert.match(risks,/触发前提待确认/);
assert.doesNotMatch(risks,/176 金|FakeMerchant/);
const alternative=group('any',[leaf('eventstatic','UnrestSite'),leaf('opening','A')]);
assert.doesNotMatch(routeSummary(run,{tree:alternative,party}),/70%/);
assert.doesNotMatch(render(alternative),/70%/);
assert.match(render(leaf('card','Missing')), /未满足整组/);
assert.match(render(null),/未提供/);
assert.equal(routePlan(run,{tree:null,party}).checks.length,0);
const original=structuredClone(run);
render(team);
assert.deepEqual(run,original);
const old={...run,version:'0.113.1'};
applyCatalog({version:old.version,data:{}});
const legacy=text(routePlan(old,{tree:leaf('event','UnrestSite',{from:3,to:3}),party:{...party,version:old.version}}));
assert.match(legacy,/原始第 3 位/);
assert.doesNotMatch(legacy,/70%|有效第/);
console.log('Route checks passed for prerequisites, seat witnesses, prices, rewards, sequence boundaries, skipped events and legacy versions');
