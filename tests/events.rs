use serde_json::{Value, json};
use spirelens::{
    catalog::{Party, Version},
    engine::Run,
    query::Rule,
};

fn party(version: Version, n: usize) -> Party {
    let players = &["Ironclad", "Silent", "Silent", "Fool"][..n];
    serde_json::from_value(json!({"version": version,"players":players})).unwrap()
}

fn rule(v: Value) -> Rule {
    serde_json::from_value(v).unwrap()
}

fn event(id: &str, act: usize, pos: usize) -> Rule {
    rule(json!({"kind":"eventstatic","value":id,"act":act,"from":pos,"to":pos}))
}

#[test]
fn eligibility_depends_on_build_region_and_party() {
    for version in [Version::Main, Version::Beta113] {
        let p = party(version, 2);
        assert!(p.version.data().event_rules.is_empty());
        assert!(event("MorphicGrove", 1, 1).validate(&p).is_err());
        assert!(
            rule(json!({"kind":"event","value":"DollRoom"}))
                .validate(&p)
                .is_ok()
        );
    }
    let data = Version::Beta115.data();
    assert_eq!(data.event_rules.len(), 33);
    assert!(
        data.event_rules
            .keys()
            .all(|id| data.maps.values().any(|m| m.events.contains(id)))
    );
    let blocked = [
        vec![
            "DollRoom",
            "CrystalSphere",
            "MuseumOfTorture",
            "StoneOfAllTime",
            "WelcomeToWongos",
            "FakeMerchant",
            "Symbiote",
            "RanwidTheElder",
            "PotionCourier",
            "RelicTrader",
        ],
        vec!["TheLegendsWereTrue"],
        vec![
            "DollRoom",
            "MuseumOfTorture",
            "StoneOfAllTime",
            "WelcomeToWongos",
            "TheLegendsWereTrue",
            "TeaMaster",
            "RoomFullOfCheese",
            "BrainLeech",
        ],
    ];
    for size in 1..=4 {
        let p = party(Version::Beta115, size);
        for (act, map, max) in [
            (1, "Overgrowth", 22),
            (1, "Underdocks", 21),
            (2, "Hive", 28),
            (3, "Glory", 20),
        ] {
            let region = &data.maps[map];
            let cap = max - usize::from(size > 1 && act > 1);
            assert_eq!(data.event_max(region, act, p.multi()), cap);
            for id in &region.events {
                let allow =
                    !(blocked[act - 1].contains(&id.as_str()) || size > 1 && id == "FakeMerchant");
                assert_eq!(
                    event(id, act, 1).validate(&p).is_ok(),
                    allow,
                    "{size}P {map} {id}"
                );
                let first = if act == 1 { map } else { "Underdocks" };
                let q = |pos| {
                    rule(json!({"kind":"all","children":[
                        {"kind":"map","value":first},
                        event(id,act,pos)
                    ]}))
                };
                assert_eq!(q(cap).validate(&p).is_ok(), allow);
                assert!(q(cap + 1).validate(&p).is_err());
                assert!(
                    rule(json!({"kind":"event","act":act,"value":id}))
                        .validate(&p)
                        .is_ok()
                );
            }
        }
    }
}

#[test]
fn event_candidates_preserve_shuffle_and_unknown_conditions() {
    for (seed, len) in [("CX79FHSKHB1L", 21), ("R93J1P8CQA34", 22)] {
        let mut p = party(Version::Beta115, 3);
        if seed == "R93J1P8CQA34" {
            p.players = vec!["Ironclad".into(); 2];
            p.ascension = 10;
        }
        let run = Run::new(seed, &p);
        let reference = Run::new(seed, &p);
        let raw = &reference.acts()[0].events;
        let kept: Vec<_> = raw
            .iter()
            .filter(|s| p.version.data().event_allowed(s, 1, true, None))
            .copied()
            .collect();
        assert_eq!(kept.len(), len);
        for (i, id) in kept.iter().enumerate() {
            let q = event(id, 1, i + 1);
            q.validate(&p).unwrap();
            assert!(q.matches(&run));
        }
        if len == 21 {
            assert_eq!(raw[3], "DollRoom");
            assert_eq!(raw[4], "StoneOfAllTime");
            assert_eq!(raw[5], "UnrestSite");
            assert_eq!(kept[3], "UnrestSite");
            assert_eq!(kept[4], "WhisperingHollow");
            assert!(rule(json!({"kind":"event","value":"DollRoom","from":4,"to":4})).matches(&run));
            assert!(event("MorphicGrove", 1, 1).matches(&run));
            assert!(!event("UnrestSite", 1, 6).matches(&run));
            assert!(!event(kept[20], 1, 22).matches(&run));
        }
        assert_eq!(run.summary(), reference.summary());
    }
}

#[test]
fn act_three_ancients_filter_before_counting() {
    for n in 1..=4 {
        let p = party(Version::Beta115, n);
        for (ancient, id) in [
            ("Tanx", "ShrineOfTheWarlord"),
            ("Nonupeipe", "ThermaeNonupeipe"),
        ] {
            let pair = |kind: &str| {
                rule(json!({"kind":"all","children":[
                    {"kind":"ancient","value":ancient,"act":3},
                    {"kind":kind,"value":id,"act":3}
                ]}))
            };
            assert!(pair("eventstatic").validate(&p).is_err());
            pair("event").validate(&p).unwrap();
        }
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..200 {
            let code = format!("TEST{i:08}");
            let raw = Run::new(&code, &p);
            let third = raw.acts()[2];
            seen.insert(third.ancient);
            let mut pos = 0;
            let lazy = Run::new(&code, &p);
            for &id in &third.events {
                let blocked = matches!(
                    (third.ancient, id),
                    ("Tanx", "ShrineOfTheWarlord") | ("Nonupeipe", "ThermaeNonupeipe")
                );
                if blocked {
                    assert!(
                        !rule(json!({"kind":"eventstatic","act":3,"value":id,"to":19}))
                            .matches(&lazy)
                    );
                } else if p.version.data().event_allowed(id, 3, p.multi(), None) {
                    pos += 1;
                    assert!(event(id, 3, pos).matches(&lazy));
                }
            }
            assert_eq!(third.events, lazy.acts()[2].events);
        }
        assert_eq!(seen.len(), 4);
    }
}

#[test]
fn event_maps_do_not_leak_through_alternatives_or_negation() {
    let p = party(Version::Beta115, 3);
    let map = json!({"kind":"map","value":"Overgrowth"});
    let docks = event("PunchOff", 1, 1);
    for kind in ["any", "not"] {
        let q = rule(json!({"kind":"all","children":[map,{"kind":kind,"children":[docks]}]}));
        q.validate(&p).unwrap();
        assert_eq!(q.matches(&Run::new("CX79FHSKHB1L", &p)), kind == "not");
    }
    assert!(
        rule(json!({"kind":"all","children":[map,docks]}))
            .validate(&p)
            .is_err()
    );
    assert!(event("PunchOff", 1, 22).validate(&p).is_err());
}
