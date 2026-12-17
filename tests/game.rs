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
    let mut counts = [0; 4];
    let mut mismatches = vec![];
    for row in include_str!("fixtures/game113.txt").lines() {
        let [code, heroes, ascension, expected]: [&str; 4] = row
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
            card_unlocks: vec![],
        };
        party.check().unwrap();
        counts[party.players.len() - 1] += 1;
        if observed(&Run::new(code, &party)) != expected {
            mismatches.push((code, heroes, ascension));
        }
    }
    assert_eq!(counts, [67, 69, 116, 66]);
    assert!(
        mismatches.is_empty(),
        "{} mismatches, starting at {:?}",
        mismatches.len(),
        mismatches.first()
    );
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
    use std::collections::BTreeSet;
    let mut counts = [0; 4];
    let mut potions = BTreeSet::new();
    let (mut choices, mut fights, mut bundles) = (0, 0, 0);
    let mut mismatch = Vec::new();
    for row in include_str!("fixtures/picks113.txt").lines() {
        let [code, heroes, ascension, picks, expected]: [&str; 5] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut party = Party {
            version: Version::Beta113,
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
    assert_eq!(counts, [353, 335, 327, 295]);
    assert_eq!(
        (choices, fights, bundles, potions.len()),
        (1994, 9552, 171, 63)
    );
}

#[test]
fn compare_game_113_1_merchant() {
    let mut checked = 0;
    let mut mismatches = Vec::new();
    for row in include_str!("fixtures/merchant113.txt").lines() {
        let [code, heroes, ascension, progress, after, picks, expected]: [&str; 7] = row
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut party = Party {
            version: Version::Beta113,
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
    assert_eq!(checked, 2661);
}
