//! Independent test input, one digest per run. See docs/verification.md for
//! the ordered record format. No reference executable is needed.
use sha2::{Digest, Sha256};
use spirelens::{
    catalog::{Party, TIERS, Version},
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
fn main_branch() {
    compare_runs(Version::Main, include_str!("fixtures/holdout.txt"));
}

#[test]
fn beta_113_1() {
    compare_runs(Version::Beta113, include_str!("fixtures/v113.txt"));
}

#[test]
fn beta_115_0() {
    compare_runs(Version::Beta115, include_str!("fixtures/v115.txt"));
}

fn compare_runs(version: Version, lines: &str) {
    let heroes = [
        "Ironclad",
        "Silent",
        "Defect",
        "Regent",
        "Necrobinder",
        "Fool",
    ];
    let mut counts = [0; 4];
    let mut failures = 0;
    let mut corrected = vec![];
    for (i, line) in lines.lines().enumerate() {
        let (input, expected) = line.split_once(' ').unwrap();
        let (code, team) = input.split_at(12);
        assert_eq!(team.len(), i % 4 + 1);
        let mut party = Party {
            version,
            players: team
                .bytes()
                .map(|c| heroes[(c - b'0') as usize].to_owned())
                .collect(),
            ascension: ((i / 4) % 11) as u8,
            picks: vec![],
            shop_after: None,
            card_unlocks: vec![],
        };
        if i % 3 != 0 {
            let draft = Run::new(code, &party);
            let picks = (0..team.len())
                .map(|j| draft.offer(j)[0].to_owned())
                .collect();
            party.picks = picks;
        }
        party.check().unwrap();
        let run = Run::new(code, &party);
        let mut actual = fingerprint(&run);
        if version.detailed_rewards() && actual != expected {
            // The external tool advances by one draw for Small Capsule but
            // does not apply the granted relic. Retain every original
            // reference and verify its full fingerprint under that assumption.
            // Installed-game post-choice coverage is separate from this
            // external comparison (see game.rs for the v0.113.1 pick suite).
            let mut reference = party.clone();
            for (seat, pick) in reference.picks.iter_mut().enumerate() {
                if pick == "small_capsule"
                    && matches!(run.capsule(seat), ["PrayerWheel"] | ["WhiteBeastStatue"])
                {
                    // Arcane Scroll has the same one-draw cost and no ongoing
                    // effect on rewards. The offer itself is independent.
                    *pick = "arcane_scroll".into();
                }
            }
            if reference.picks != party.picks {
                corrected.push(code);
                actual = fingerprint(&Run::new(code, &reference));
            }
        }
        if actual != expected {
            if failures < 10 {
                eprintln!("case {i} {code} {party:?}: {actual} != {expected}")
            }
            failures += 1;
        }
        counts[team.len() - 1] += 1;
    }
    if version == Version::Beta115 {
        assert_eq!(
            corrected,
            [
                "RY7A6UR3QPJP",
                "EL2ST1514863",
                "AQLUBEE24VKY",
                "0PX029KPBU6M",
                "SLMD9UWB1GE6",
                "BR9BYY8K0T53",
                "9QTA5UPEWLQ8",
                "WW67JH94HK96",
                "A9F1XWE2B5FJ",
                "04LTMR4SFXY7",
                "M83T4B7990RU",
                "N4N7MNYUZT1Q"
            ]
        );
    } else if version == Version::Beta113 {
        assert_eq!(
            corrected,
            [
                "XA6V3DGKE3R4",
                "338LZYUMLLCT",
                "0P518JA3CZ6F",
                "DAV5SWFDRLNP",
                "D7BY3UY2YM3G",
                "4N99L1T9BTEQ",
                "P2U38BAV3SFU",
                "EY3XPLCR91UX",
                "3PMXP7JQWDBA"
            ]
        );
    }
    assert_eq!(counts, [5000; 4]);
    assert_eq!(failures, 0, "mismatching runs");
}
