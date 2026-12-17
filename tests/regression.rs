//! Independent test input, one digest per run. See docs/verification.md for
//! the ordered record format. No reference executable is needed.
use sha2::{Digest, Sha256};
use spirelens::{
    catalog::{Party, TIERS},
    engine::Run,
};

fn fingerprint(r: &Run<'_>) -> String {
    let mut hash = Sha256::new();
    let mut add = |s: &str| {
        hash.update(s.as_bytes());
        hash.update(b"\n");
    };
    for i in 0..r.party.players.len() {
        for x in r.offer(i) {
            add(x)
        }
        for tier in std::iter::once("Shop").chain(TIERS) {
            for x in &r.bags(i)[tier] {
                add(x)
            }
        }
        for fight in r.fights(i) {
            add(if fight.potion { "1" } else { "0" });
            for x in fight.cards {
                add(x)
            }
        }
    }
    for (i, a) in r.acts().iter().enumerate() {
        add(a.map);
        add(a.ancient);
        for xs in [&a.bosses, &a.events, &a.enemies, &a.elites, &r.chests()[i]] {
            for x in xs {
                add(x)
            }
        }
    }
    format!("{:x}", hash.finalize())[..16].to_owned()
}
#[test]
fn compare_twenty_thousand_runs() {
    let heroes = ["Ironclad", "Silent", "Defect", "Regent", "Necrobinder"];
    let mut counts = [0; 4];
    let mut failures = 0;
    for (i, line) in include_str!("fixtures/holdout.txt").lines().enumerate() {
        let (input, expected) = line.split_once(' ').unwrap();
        let (code, team) = input.split_at(12);
        assert_eq!(team.len(), i % 4 + 1);
        let mut party = Party {
            players: team
                .bytes()
                .map(|c| heroes[(c - b'0') as usize].to_owned())
                .collect(),
            ascension: ((i / 4) % 11) as u8,
            picks: vec![],
        };
        if i % 3 != 0 {
            let draft = Run::new(code, &party);
            let picks = (0..team.len())
                .map(|j| draft.offer(j)[0].to_owned())
                .collect();
            party.picks = picks;
        }
        party.check().unwrap();
        let actual = fingerprint(&Run::new(code, &party));
        if actual != expected {
            if failures < 10 {
                eprintln!("case {i} {code} {party:?}: {actual} != {expected}")
            }
            failures += 1;
        }
        counts[team.len() - 1] += 1;
    }
    assert_eq!(counts, [5000; 4]);
    assert_eq!(failures, 0, "mismatching runs");
}
