//! Digests are from the installed game's public run interfaces. These tests
//! have no game, .NET or network dependency. See scripts/game-samples.py.
use sha2::{Digest, Sha256};
use spirelens::{
    catalog::{Party, TIERS, Version},
    engine::Run,
};

fn observed(run: &Run<'_>) -> String {
    let mut hash = Sha256::new();
    let mut record = |id: &str| {
        hash.update(id.replace('_', "").to_ascii_lowercase().as_bytes());
        hash.update(b"\n");
    };
    for seat in 0..run.party.players.len() {
        for id in run.offer(seat) {
            record(id);
        }
        let bags = run.bags(seat);
        record(bags["Shop"][0]);
        for tier in TIERS {
            for id in &bags[tier][..3] {
                record(id);
            }
        }
        // The shop queue is consumed from its back. The game observation
        // independently provides its front three and its last item.
        for id in bags["Shop"].iter().rev().take(3) {
            record(id);
        }
    }
    for act in run.acts() {
        record(act.map);
        record(act.ancient);
        for group in [&act.bosses, &act.events, &act.enemies, &act.elites] {
            for id in group {
                record(id);
            }
        }
    }
    format!("{:x}", hash.finalize())
}

#[test]
fn compare_game_113_1() {
    assert_eq!(
        verify_world(Version::Beta113, include_str!("fixtures/game113.txt")),
        [67, 69, 116, 66]
    );
}

fn verify_world(version: Version, lines: &str) -> [usize; 4] {
    let mut counts = [0; 4];
    let mut mismatches = vec![];
    for row in lines.lines() {
        let [code, heroes, ascension, expected]: [&str; 4] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let party = Party {
            version,
            players: heroes.split(',').map(str::to_string).collect(),
            ascension: ascension.parse().unwrap(),
            picks: vec![],
            shop_after: None,
            card_unlocks: vec![],
        };
        party.check().unwrap();
        counts[party.players.len() - 1] += 1;
        if observed(&Run::new(code, &party)) != expected {
            mismatches.push((code, heroes, ascension));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches, starting at {:?}",
        mismatches.len(),
        mismatches.first()
    );
    counts
}

#[test]
fn compare_game_113_1_rewards() {
    let mut checked = 0;
    for row in include_str!("fixtures/rewards113.txt").lines() {
        let [code, heroes, ascension, progress, expected]: [&str; 5] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let party = Party {
            version: Version::Beta113,
            players: heroes.split(',').map(str::to_string).collect(),
            ascension: ascension.parse().unwrap(),
            picks: vec![],
            shop_after: None,
            card_unlocks: progress.bytes().map(|v| v - b'0').collect(),
        };
        party.check().unwrap();
        let r = Run::new(code, &party);
        let mut hash = Sha256::new();
        for n in 0..3 {
            for i in 0..party.players.len() {
                let b = &r.fights(i)[n];
                hash.update(if b.potion { b"1\n" } else { b"0\n" });
                for card in b.cards {
                    hash.update(card.as_bytes());
                    hash.update(b"\n");
                }
                checked += 1;
            }
        }
        assert_eq!(
            format!("{:x}", hash.finalize()),
            expected,
            "{code} {party:?}"
        );
    }
    assert_eq!(checked, 261);
}

fn choose(code: &str, party: &mut Party, picks: &str) {
    assert_eq!(party.players.len(), picks.len());
    let preview = Run::new(code, party);
    party.picks = picks
        .bytes()
        .enumerate()
        .map(|(i, index)| {
            if index == b'-' {
                String::new()
            } else {
                preview.offer(i)[(index - b'0') as usize].to_owned()
            }
        })
        .collect();
}

#[test]
fn compare_game_113_1_choices() {
    assert_eq!(
        verify_rewards(Version::Beta113, include_str!("fixtures/picks113.txt")),
        ([353, 335, 327, 295], 1994, 9552, 171, 63)
    );
}

fn verify_rewards(version: Version, lines: &str) -> ([usize; 4], usize, usize, usize, usize) {
    use std::collections::BTreeSet;
    let mut counts = [0; 4];
    let mut potions = BTreeSet::new();
    let (mut choices, mut fights, mut bundles) = (0, 0, 0);
    let mut mismatch = Vec::new();
    for row in lines.lines() {
        let [code, heroes, ascension, picks, expected]: [&str; 5] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut party = Party {
            version,
            players: heroes.split(',').map(str::to_string).collect(),
            ascension: ascension.parse().unwrap(),
            picks: vec![],
            shop_after: None,
            card_unlocks: vec![],
        };
        assert_eq!(picks.len(), party.players.len());
        counts[picks.len() - 1] += 1;
        choose(code, &mut party, picks);
        choices += picks.bytes().filter(|index| *index != b'-').count();
        party.check().unwrap();
        let run = Run::new(code, &party);
        assert!(run.can_pick());
        let mut hash = Sha256::new();
        let mut add = |x: &str| {
            hash.update(x.as_bytes());
            hash.update(b"\n");
        };
        for (i, pick) in party.picks.iter().enumerate() {
            add(if pick.is_empty() { "-" } else { pick });
            if matches!(pick.as_str(), "large_capsule" | "small_capsule") {
                for x in run.capsule(i) {
                    add(x);
                }
            }
        }
        for j in 0..3 {
            for i in 0..party.players.len() {
                let b = &run.fights(i)[j];
                add(&b.gold.unwrap().to_string());
                assert_eq!(b.potion, b.potion_id.is_some());
                if let Some(id) = b.potion_id {
                    potions.insert(id);
                }
                add(b.potion_id.unwrap_or("-"));
                for x in b.cards {
                    add(x);
                }
                if let Some(extra) = b.extra_cards {
                    bundles += 1;
                    for x in extra {
                        add(x);
                    }
                }
                fights += 1;
            }
        }
        if format!("{:x}", hash.finalize()) != expected {
            mismatch.push((code, picks));
        }
    }
    assert!(
        mismatch.is_empty(),
        "{} differing lobbies: {:?}",
        mismatch.len(),
        mismatch.iter().take(15).collect::<Vec<_>>()
    );
    (counts, choices, fights, bundles, potions.len())
}

#[test]
fn compare_game_113_1_merchant() {
    assert_eq!(
        verify_merchant(Version::Beta113, include_str!("fixtures/merchant113.txt")),
        2661
    );
}

fn verify_merchant(version: Version, lines: &str) -> usize {
    let mut checked = 0;
    let mut mismatches = Vec::new();
    for row in lines.lines() {
        let [code, heroes, ascension, progress, after, picks, expected]: [&str; 7] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut party = Party {
            version,
            players: heroes.split(',').map(str::to_string).collect(),
            ascension: ascension.parse().unwrap(),
            picks: vec![],
            shop_after: Some(after.parse().unwrap()),
            card_unlocks: progress.bytes().map(|v| v - b'0').collect(),
        };
        choose(code, &mut party, picks);
        party.check().unwrap();
        let run = Run::new(code, &party);
        let full = Run::new(code, &party);
        let mut hash = Sha256::new();
        let mut add = |v: &str| {
            hash.update(v.as_bytes());
            hash.update(b"\n");
        };
        for i in 0..party.players.len() {
            let shop = run.merchant(i).unwrap();
            // Compare the early-stopped shop shuffles with the materialized
            // bag path as well as the independent installed-game digest.
            full.bags(i);
            assert_eq!(
                shop.relics.map(|e| e.id),
                full.merchant(i).unwrap().relics.map(|e| e.id)
            );
            for item in shop.cards.iter().chain(&shop.relics).chain(&shop.potions) {
                add(item.id);
                add(&item.cost.to_string());
                add(if item.sale { "1" } else { "0" });
            }
            add(&shop.removal.to_string());
            assert_eq!(shop.relics[2].id, run.bags(i)["Shop"][0]);
            checked += 1;
        }
        if format!("{:x}", hash.finalize()) != expected {
            mismatches.push(code);
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} merchant mismatches: {:?}",
        mismatches.len(),
        mismatches.iter().take(20).collect::<Vec<_>>()
    );
    checked
}

#[test]
fn compare_game_115_0() {
    let version = Version::Beta115;
    assert_eq!(
        verify_world(version, include_str!("fixtures/game115.txt")),
        [3, 5, 2, 2]
    );
    let (teams, choices, fights, bundles, _) =
        verify_rewards(version, include_str!("fixtures/rewards115.txt"));
    assert_eq!((teams, choices, fights, bundles), ([3, 7, 2, 1], 0, 81, 0));
    assert_eq!(
        verify_merchant(version, include_str!("fixtures/merchant115.txt")),
        34
    );
}

#[test]
fn compare_offered_choices_115_0() {
    let mut choices = 0;
    for row in include_str!("fixtures/choices115.txt").lines() {
        let [seed, heroes, ascension, pick, expected]: [&str; 5] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut party = Party {
            version: Version::Beta115,
            players: heroes.split(',').map(str::to_string).collect(),
            ascension: ascension.parse().unwrap(),
            picks: vec![],
            shop_after: None,
            card_unlocks: vec![],
        };
        choose(seed, &mut party, &pick.repeat(2));
        party.check().unwrap();
        let run = Run::new(seed, &party);
        assert!(run.can_pick());
        let mut hash = Sha256::new();
        let mut add = |s: &str| {
            hash.update(s.to_ascii_lowercase().replace('_', "").as_bytes());
            hash.update(b"\n");
        };
        add(party.pick(0));
        for battle in run.fights(0) {
            add(&battle.gold.unwrap().to_string());
            add(battle.potion_id.unwrap_or("-"));
            for card in battle.cards {
                add(card);
            }
        }
        assert_eq!(
            format!("{:x}", hash.finalize()),
            expected,
            "P1 option {pick}"
        );
        choices += 1;
    }
    assert_eq!(choices, 3);
}

#[test]
fn compare_catalog_115_0() {
    let catalog = Version::Beta115.data();
    let shop = catalog.merchant.as_ref().unwrap();
    let mut checked = 0;
    for line in include_str!("fixtures/catalog115.txt").lines() {
        let (hero, expected) = line.split_once(' ').unwrap();
        let mut hash = Sha256::new();
        let mut add = |s: &str| {
            hash.update(s.to_ascii_lowercase().replace('_', "").as_bytes());
            hash.update(b"\n");
        };
        if hero == "Shared" {
            for pool in [&shop.solo, &shop.multi] {
                for t in &TIERS[1..] {
                    for id in &pool[*t] {
                        add(id);
                    }
                }
            }
            let mut excluded = shop.excluded.clone();
            excluded.sort_by_cached_key(|s| s.to_ascii_lowercase());
            for id in excluded {
                add(&id);
            }
        } else {
            let deck = &catalog.roster[hero];
            for pool in [&deck.solo, &deck.multi] {
                for tier in TIERS {
                    let mut cards = pool[tier].clone();
                    if hero != "Fool" {
                        cards.sort_by_cached_key(|s| s.to_ascii_lowercase());
                    }
                    for id in cards {
                        add(tier);
                        add(&id);
                        add(&shop.types[&id]);
                    }
                }
            }
            for group in &catalog.card_unlocks[hero] {
                let mut ids = group.clone();
                ids.sort_by_cached_key(|s| s.to_ascii_lowercase());
                for id in ids {
                    add(&id);
                }
            }
            for tier in TIERS {
                for id in &deck.potions[tier] {
                    add(id);
                }
            }
        }
        assert_eq!(format!("{:x}", hash.finalize()), expected, "{hero}");
        checked += 1;
    }
    assert_eq!(checked, 7);
}
