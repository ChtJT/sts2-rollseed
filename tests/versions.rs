use serde_json::{Value, json};
use spirelens::{
    catalog::{Party, RELEASES, TIERS, Version},
    engine::Run,
    query::Rule,
};

fn party(version: Version, players: &[&str]) -> Party {
    serde_json::from_value(json!({"version":version, "players":players})).unwrap()
}
fn accepted(p: &Party, value: Value) -> bool {
    serde_json::from_value::<Rule>(value)
        .unwrap()
        .validate(p)
        .is_ok()
}

#[test]
fn only_mandatory_rules_compete_for_slots() {
    let p = party(Version::Beta115, &["Ironclad", "Ironclad"]);
    let run = Run::new("CX79FHSKHB1L", &p).summary();
    let stock = &run["players"][0]["merchant"];
    let all =
        |a: Value, b: Value| json!({"kind":"all","children":[a,{"kind":"all","children":[b]}]});
    let a = |act, value: &str| json!({"kind":"ancient","act":act,"value":value});
    assert!(!accepted(&p, all(a(2, "Darv"), a(3, "Darv"))));
    assert!(!accepted(&p, all(a(2, "Pael"), a(2, "Orobas"))));
    assert!(accepted(&p, all(a(2, "Darv"), a(2, "Darv"))));
    assert!(accepted(
        &p,
        json!({"kind":"any","children":[a(2,"Darv"),a(3,"Darv")]})
    ));
    assert!(accepted(
        &p,
        all(a(2, "Darv"), json!({"kind":"not","children":[a(3,"Darv")]}))
    ));
    let ids = &p.version.data().shared["Common"];
    let chest = |i: usize| json!({"kind":"chest","value":ids[i]});
    assert!(!accepted(&p, all(chest(0), all(chest(1), chest(2)))));
    assert!(accepted(&p, all(chest(0), all(chest(1), chest(1)))));
    let potion = |slot: usize, who, from, to| json!({"kind":"shoppotion","value":stock["potions"][slot]["id"],"who":who,"from":from,"to":to});
    let first = potion(0, 1, 1, 1);
    let second = potion(1, 1, 1, 1);
    assert!(!accepted(&p, all(first.clone(), second.clone())));
    assert!(!accepted(&p, all(first.clone(), potion(0, 1, 2, 2))));
    assert!(accepted(&p, all(potion(0, 0, 1, 1), potion(1, 0, 1, 1))));
    assert!(!accepted(
        &p,
        json!({"kind":"players","children":[potion(0,0,1,1),potion(1,0,1,1)]})
    ));
    assert!(accepted(&p, all(first.clone(), potion(1, 2, 1, 1))));
    assert!(!accepted(
        &p,
        all(first.clone(), all(potion(1, 1, 1, 2), potion(2, 1, 1, 2)))
    ));
    assert!(accepted(
        &p,
        all(first.clone(), all(potion(1, 1, 1, 2), potion(2, 1, 1, 3)))
    ));
    assert!(accepted(
        &p,
        json!({"kind":"not","children":[all(first,second)]})
    ));
    let special =
        json!({"kind":"shoprelic","value":stock["relics"][2]["id"],"from":3,"to":3,"who":1});
    assert!(!accepted(
        &p,
        all(
            special,
            json!({"kind":"shop","value":run["players"][0]["bags"]["Shop"][1],"who":1})
        )
    ));
    let card = |slot: usize| json!({"kind":"shopcard","value":stock["cards"][slot]["id"],"from":1,"to":5,"on_sale":true,"who":1});
    assert!(!accepted(&p, all(card(0), card(1))));
    let drop = |value: &str| json!({"kind":"potion","value":value,"who":1});
    assert!(!accepted(&p, all(drop("yes"), drop("no"))));
    assert!(accepted(&p, all(drop("yes"), drop("FirePotion"))));
}

#[test]
fn versioned_opening_and_first_act() {
    let heroes = ["Ironclad", "Silent", "Silent"];
    for entry in RELEASES {
        let p = party(entry.version, &heroes);
        let r = Run::new("CX79FHSKHB1L", &p);
        let main = entry.version == Version::Main;
        assert_eq!(r.summary()["version"], json!(entry.version));
        assert_eq!(r.map(), "Overgrowth");
        for seat in 0..3 {
            assert_eq!(r.offer(seat)[2], "silken_tress");
        }
        if !main {
            assert_eq!(
                r.offer(0),
                &["phial_holster", "lost_coffer", "silken_tress"]
            );
            assert_eq!(
                r.offer(1),
                &["lost_coffer", "lead_paperweight", "silken_tress"]
            );
            assert_eq!(
                r.offer(2),
                &["kaleidoscope", "golden_pearl", "silken_tress"]
            );
            assert_eq!(r.bags(0)["Shop"][0], "WingCharm");
        }
        assert_eq!(
            r.acts()[0].bosses[0],
            if main {
                "VantomBoss"
            } else {
                "CeremonialBeastBoss"
            }
        );
        assert_eq!(r.acts()[0].events.len(), if main { 30 } else { 31 });
        assert_eq!(
            accepted(
                &p,
                json!({"kind":"event","act":3,"value":"ShrineOfTheWarlord","to":27})
            ),
            !main
        );
        assert!(!accepted(
            &p,
            json!({"kind":"event","act":3,"value":"Trial","to":28})
        ));
    }
}

#[test]
fn versioned_cards_and_unlocks() {
    let heroes = ["Fool", "Fool"];
    assert!(party(Version::Main, &heroes).check().is_err());
    let beta = party(Version::Beta115, &heroes);
    let mut old = party(Version::Beta113, &heroes);
    let new_card = json!({"kind":"card", "value":"TwinShot", "to":3});
    assert!(accepted(&beta, new_card.clone()));
    assert!(!accepted(&old, new_card));
    old.card_unlocks = vec![3, 1];
    old.check().unwrap();
    assert!(accepted(
        &old,
        json!({"kind":"card","who":1,"value":"ChoLimbs"})
    ));
    assert!(!accepted(
        &old,
        json!({"kind":"card","who":2,"value":"ChoLimbs"})
    ));
    assert!(!accepted(
        &old,
        json!({"kind":"card","who":-1,"value":"ChoLimbs"})
    ));
    assert!(accepted(
        &old,
        json!({"kind":"card","who":2,"value":"Compost"})
    ));
    let all = party(Version::Beta113, &heroes);
    for seed in ["1234", "XYZ", "V1131TEST2"] {
        let p = Run::new(seed, &old);
        let q = Run::new(seed, &all);
        assert_eq!(p.offer(1), q.offer(1));
        assert_eq!(p.bags(1), q.bags(1));
        assert_eq!(p.fights(0)[0].cards, q.fights(0)[0].cards);
        assert_eq!(p.chests(), q.chests());
    }
    for counts in [vec![3], vec![3, 4], vec![1, 2, 3]] {
        old.card_unlocks = counts;
        assert!(old.check().is_err());
    }
    let mut newer = beta;
    newer.card_unlocks = vec![0, 1];
    newer.check().unwrap();
    old.card_unlocks = newer.card_unlocks.clone();
    for (id, new) in [("Honing", false), ("Quiver", true)] {
        let rule = json!({"kind":"card","who":1,"value":id,"to":3});
        assert_eq!(accepted(&newer, rule.clone()), new);
        assert_eq!(accepted(&old, rule), !new);
        assert!(accepted(
            &newer,
            json!({"kind":"card","who":2,"value":id,"to":3})
        ));
    }
    let kinds = &Version::Beta115.data().merchant.as_ref().unwrap().types;
    for id in ["SteadyCadence", "Fear", "Optimism"] {
        assert_eq!(kinds[id], "Skill");
    }
    assert_eq!(kinds["TwinShot"], "Attack");
    assert!(!kinds.contains_key("RapidShot"));
}

#[test]
fn catalog_labels_and_pool_lengths() {
    let zh: Value = serde_json::from_str(include_str!("../data/zh.json")).unwrap();
    for rel in RELEASES {
        let catalog = rel.version.data();
        assert_eq!(rel.card_unlocks, !catalog.card_unlocks.is_empty());
        assert_eq!(rel.merchant, catalog.merchant.is_some());
        if let Some(stock) = &catalog.merchant {
            for pool in [&stock.solo, &stock.multi] {
                for tier in ["Uncommon", "Rare"] {
                    assert!(!pool[tier].is_empty());
                    for id in &pool[tier] {
                        assert!(zh[id].is_string(), "missing colorless card {id}");
                    }
                }
            }
        }
        for area in catalog.maps.values() {
            for item in area
                .events
                .iter()
                .chain(&area.weak)
                .chain(&area.normal)
                .chain(&area.boss)
                .chain(&area.elite)
            {
                assert!(zh[item].is_string(), "{item}");
            }
        }
        for (hero, deck) in &catalog.roster {
            for item in deck
                .bags
                .values()
                .chain(deck.multi.values())
                .chain(deck.solo.values())
                .chain(deck.potions.values())
                .flatten()
            {
                assert!(zh[item].is_string(), "{item}");
            }
            if rel.version.detailed_rewards() {
                for tier in TIERS {
                    assert_eq!(deck.potions[tier].len(), 16);
                }
            } else {
                assert!(deck.potions.is_empty());
            }
            if rel.card_unlocks {
                for people in [vec![hero.as_str()], vec![hero.as_str(); 2]] {
                    let mut p = party(rel.version, &people);
                    let full = p.cards(0);
                    for n in 0..=3u8 {
                        p.card_unlocks = vec![n; people.len()];
                        p.check().unwrap();
                        if let Some(stock) = &catalog.merchant {
                            for t in TIERS {
                                for kind in ["Attack", "Skill", "Power"] {
                                    if t == "Common" && kind == "Power" {
                                        continue;
                                    }
                                    let len = p.cards(0)[t]
                                        .iter()
                                        .filter(|id| stock.types[*id] == kind)
                                        .count();
                                    assert!(
                                        len >= if kind == "Power" { 1 } else { 2 },
                                        "not enough {t} {kind} for {hero}, progress {n}"
                                    );
                                }
                            }
                        }
                        // Packs always contain three cards, but e.g. Silent
                        // does not unlock one card of each rarity per pack.
                        let mut missing: Vec<_> = catalog.card_unlocks[hero][n as usize..]
                            .iter()
                            .flatten()
                            .collect();
                        let mut removed: Vec<_> = TIERS
                            .iter()
                            .flat_map(|&t| full[t].iter().filter(|id| !p.cards(0)[t].contains(id)))
                            .collect();
                        missing.sort();
                        removed.sort();
                        assert_eq!(removed.len(), usize::from(3 - n) * 3);
                        assert_eq!(removed, missing);
                    }
                }
            }
        }
    }
}

#[test]
fn capsule_preview_and_granted_effects() {
    let mut p = party(Version::Beta113, &["Fool"]);
    p.ascension = 3;
    let preview = Run::new("C0100000006V", &p);
    assert_eq!(preview.capsule(0), &["TinyMailbox", "PrayerWheel"]);
    assert!(preview.fights(0)[0].extra_cards.is_none());
    let target = json!({"kind":"capsule","value":"PrayerWheel"});
    let wheel: Rule = serde_json::from_value(target.clone()).unwrap();
    assert!(wheel.matches(&preview));

    p.picks = vec!["large_capsule".into()];
    let r = Run::new("C0100000006V", &p);
    let first = &r.fights(0)[0];
    assert_eq!(
        first.extra_cards,
        Some(["KiHop", "MourningBlow", "WahHammer"])
    );
    assert_eq!(first.gold, Some(12));
    let third = &r.fights(0)[2];
    assert_eq!(third.potion_id, Some("FairyInABottle"));
    assert!(third.cards.contains(&"KiWhip") && third.extra_cards.unwrap().contains(&"KiWhip"));
    let q: spirelens::search::Request =
        serde_json::from_str(include_str!("../examples/capsule.json")).unwrap();
    q.filter.validate(&p).unwrap();
    assert!(q.filter.matches(&r));

    let aubergine = Run::new("B0100000001Q", &p);
    assert!(aubergine.capsule(0).contains(&"AmethystAubergine"));
    assert!(aubergine.fights(0).iter().all(|b| b.gold == Some(15)));
    p.ascension = 4;
    p.picks = vec!["small_capsule".into()];
    let statue = Run::new("C011000001J1", &p);
    assert_eq!(statue.capsule(0), &["WhiteBeastStatue"]);
    assert_eq!(
        statue.fights(0).each_ref().map(|b| b.potion_id.unwrap()),
        ["FirePotion", "RadiantTincture", "WeakPotion"]
    );
    assert_eq!(
        statue.fights(0).each_ref().map(|b| b.gold.unwrap()),
        [7, 7, 8]
    );

    let mixed = party(Version::Beta113, &["Fool", "Silent"]);
    for who in [-1, 0, 1, 2] {
        assert_eq!(
            accepted(
                &mixed,
                json!({"kind":"potion","who":who,"value":"GhostInAJar"})
            ),
            who == 0 || who == 2
        );
    }
    {
        let other = party(Version::Main, &["Silent"]);
        assert!(!accepted(&other, target.clone()));
        assert!(!accepted(
            &other,
            json!({"kind":"potion","value":"FirePotion"})
        ));
        assert!(!accepted(&other, json!({"kind":"gold","value":"15"})));
        assert!(accepted(&other, json!({"kind":"potion","value":"yes"})));
        let result = Run::new("TEST", &other).summary();
        assert!(result["players"][0].get("capsule").is_none());
        assert!(result["players"][0]["fights"][0].get("gold").is_none());
    }
    assert!(accepted(&p, json!({"kind":"gold","value":"7"})));
    assert!(!accepted(&p, json!({"kind":"gold","value":"16"})));
    assert!(!accepted(&p, json!({"kind":"gold","value":"07"})));
    assert!(!accepted(&mixed, json!({"kind":"gold","value":"7"})));
    assert!(accepted(&mixed, json!({"kind":"gold","value":"20"})));
}

#[test]
fn first_shop_conditions() {
    let q: spirelens::search::Request =
        serde_json::from_str(include_str!("../examples/merchant.json")).unwrap();
    let mut p = q.party;
    q.filter.validate(&p).unwrap();
    let r = Run::new(&q.start, &p);
    assert!(q.filter.matches(&r));
    let m = r.merchant(0).unwrap();
    assert_eq!(
        m.cards.iter().map(|x| (x.id, x.cost)).collect::<Vec<_>>(),
        vec![
            ("Thunderclap", 52),
            ("SwordBoomerang", 52),
            ("TrueGrit", 25),
            ("DemonicShield", 74),
            ("StoneArmor", 73),
            ("DramaticEntrance", 84),
            ("MasterOfStrategy", 175)
        ]
    );
    assert!(m.cards[2].sale);
    assert_eq!(m.relics[2].id, "WingCharm");
    assert_eq!(m.removal, 75);
    let mut expensive = q.filter.clone();
    expensive.children[0].max_price = Some(24);
    assert!(!expensive.matches(&r));
    let mut other_seat = q.filter.clone();
    other_seat.min = 2;
    assert!(!other_seat.matches(&r));
    for bad in [
        json!({"kind":"shopcard","value":"TrueGrit","from":1,"to":2}),
        json!({"kind":"shopcard","value":"MasterOfStrategy","from":6,"to":7,"on_sale":true}),
        json!({"kind":"shopcard","value":"MasterOfStrategy","from":7,"to":8}),
        json!({"kind":"shoprelic","value":"Shovel","from":3,"to":3}),
        json!({"kind":"shoprelic","value":"OldCoin","to":2}),
        json!({"kind":"shoprelic","value":"TheCourier","to":2}),
        json!({"kind":"shoppotion","value":"GhostInAJar","who":1}),
        json!({"kind":"shoppotion","value":"FirePotion","max_price":0}),
        json!({"kind":"shoppotion","value":"FirePotion","on_sale":true}),
        json!({"kind":"opening","value":"lost_coffer","max_price":25}),
    ] {
        assert!(!accepted(&p, bad.clone()), "unexpected rule {bad}");
    }
    assert!(accepted(
        &p,
        json!({"kind":"shopcard","value":"MasterOfStrategy","from":7,"to":7})
    ));
    assert!(accepted(
        &p,
        json!({"kind":"shoppotion","value":"GhostInAJar","who":2})
    ));
    p.shop_after = Some(4);
    assert!(p.check().is_err());
    {
        p.version = Version::Main;
        p.shop_after = Some(1);
        assert!(p.check().is_err());
        p.shop_after = None;
        assert!(!accepted(
            &p,
            json!({"kind":"shopcard","value":"TrueGrit","to":5})
        ));
        assert!(Run::new(&q.start, &p).merchant(0).is_none());
    }
}
