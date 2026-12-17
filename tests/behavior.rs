use serde_json::{Value, json};
use spirelens::{
    catalog::{DATA, Party, TIERS, options},
    engine::Run,
    query::Rule,
    search::{Inspection, Plan, Progress, Scan},
};
fn example() -> Party {
    serde_json::from_value(json!({"players":["Ironclad","Silent","Silent"]})).unwrap()
}
fn test(rule: Value) -> Result<bool, String> {
    let party = example();
    let predicate: Rule = serde_json::from_value(rule).unwrap();
    predicate.validate(&party)?;
    Ok(predicate.matches(&Run::new("CX79FHSKHB1L", &party)))
}
#[test]
fn known_lobby() {
    let party = example();
    let run = Run::new("CX79FHSKHB1L", &party);
    assert_eq!(
        run.offer(0),
        &["neows_torment", "lost_coffer", "silken_tress"]
    );
    assert_eq!(run.offer(1), &["small_capsule", "new_leaf", "silken_tress"]);
    assert_eq!(run.offer(2), &["golden_pearl", "new_leaf", "silken_tress"]);
    assert_eq!(run.acts()[0].events[0], "BrainLeech");
    assert_eq!(run.acts()[1].ancient, "Tezcatara");
    assert_eq!(run.acts()[2].bosses, vec!["AeonglassBoss"]);
    assert_eq!(run.bags(0)["Shop"][0], "MembershipCard");
    assert_eq!(run.fights(0)[0].cards, ["FightMe", "Cinder", "TwinStrike"]);
    assert!(!run.fights(0)[0].potion);
    assert_eq!(run.chests()[0][0], "OddlySmoothStone");
}
#[test]
fn same_seat_is_distinct_from_two_existentials() {
    let a = json!({"kind":"opening","value":"small_capsule"});
    let b = json!({"kind":"opening","value":"golden_pearl"});
    assert!(test(json!({"kind":"all","children":[a,b]})).unwrap());
    assert!(!test(json!({"kind":"players","min":1,"children":[a,b]})).unwrap());
    assert!(
        test(json!({"kind":"players","min":2,"children":[{"kind":"any","children":[a,b]}]}))
            .unwrap()
    );
    assert!(test(json!({"kind":"opening","value":"silken_tress","who":-1})).unwrap());
    assert!(!test(json!({"kind":"opening","value":"new_leaf","who":-1})).unwrap());
    assert!(test(json!({"kind":"opening","value":"new_leaf","who":3})).unwrap());
    assert!(
        test(json!({"kind":"not","children":[{"kind":"opening","value":"new_leaf","who":1}]}))
            .unwrap()
    );
}
#[test]
fn combinations_and_ranges() {
    assert!(
        test(json!({"kind":"all","children":[
            {"kind":"map","value":"Overgrowth"},{"kind":"boss","value":"VantomBoss"},
            {"kind":"ancient","act":3,"value":"Vakuu"},
            {"kind":"event","value":"BrainLeech","from":1,"to":1},
            {"kind":"shop","who":1,"value":"MembershipCard"},
            {"kind":"card","who":1,"value":"FightMe"},
            {"kind":"chest","value":"OddlySmoothStone","act":1},
            {"kind":"potion","who":1,"from":2,"to":3,"value":"yes"}
        ]}))
        .unwrap()
    );
    assert!(!test(json!({"kind":"event","value":"BrainLeech","from":2,"to":4})).unwrap());
    assert!(
        !test(json!({"kind":"shop","who":1,"value":"MembershipCard","from":2,"to":26})).unwrap()
    );
}
#[test]
fn invalid_conditions() {
    for q in [
        json!({"kind":"opening","who":4,"value":"new_leaf"}),
        json!({"kind":"opening","value":"silver_crucible"}),
        json!({"kind":"card","value":"FightMe","from":0}),
        json!({"kind":"card","value":"FightMe","to":4}),
        json!({"kind":"not","children":[]}),
        json!({"kind":"all","children":[{"kind":"map","value":"Underdocks"},{"kind":"boss","value":"VantomBoss"}]}),
        json!({"kind":"all","children":[{"kind":"opening","value":"golden_pearl","who":2},{"kind":"opening","value":"cursed_pearl","who":2}]}),
        json!({"kind":"players","min":4,"children":[{"kind":"opening","value":"new_leaf"}]}),
        json!({"kind":"players","children":[{"kind":"map","value":"Overgrowth"}]}),
    ] {
        assert!(test(q.clone()).is_err(), "{q}")
    }
}
#[test]
fn impossible_pick_and_ascension() {
    let mut p = example();
    p.picks = vec!["new_leaf".into(), "".into(), "".into()];
    assert!(
        Inspection {
            seed: "CX79FHSKHB1L".into(),
            party: p.clone()
        }
        .inspect()
        .is_err()
    );
    p.picks.clear();
    p.ascension = 10;
    let r = Run::new("CX79FHSKHB1L", &p);
    assert_eq!(r.acts()[2].bosses.len(), 2);
    assert_ne!(r.acts()[2].bosses[0], r.acts()[2].bosses[1]);
    p.ascension = 11;
    assert!(p.check().is_err());
    p.ascension = 0;
    p.players.clear();
    assert!(p.check().is_err());
}
#[test]
fn data_is_complete() {
    let names: Value = serde_json::from_str(include_str!("../data/zh.json")).unwrap();
    for h in DATA.roster.values() {
        for (tier, len) in [("Common", 26), ("Uncommon", 32), ("Rare", 38), ("Shop", 26)] {
            assert_eq!(h.bags[tier].len(), len);
            for x in &h.bags[tier] {
                assert!(names[x.as_str()].is_string(), "{x}");
            }
        }
        for t in TIERS {
            for x in h.solo[t].iter().chain(&h.multi[t]) {
                assert!(names[x.as_str()].is_string(), "{x}");
            }
        }
    }
    for x in options(true).into_iter().chain(options(false)) {
        assert!(names[x].is_string(), "{x}")
    }
}
fn find(start: &str, limit: usize, workers: usize) -> (Vec<String>, String) {
    let q = serde_json::from_value(
        json!({"party":example(),"filter":{"kind":"opening","value":"silken_tress","who":1},
        "budget":10000,"limit":limit,"workers":workers,"start":start}),
    )
    .unwrap();
    let task = Plan::new(q).unwrap();
    let mut out = vec![];
    let mut next = String::new();
    task.execute(
        |p: Progress| {
            out.extend(
                p.results
                    .iter()
                    .map(|v| v["seed"].as_str().unwrap().to_owned()),
            );
            if p.done {
                next = p.next;
                assert_eq!(out.len(), p.found)
            }
            true
        },
        || false,
    );
    assert_eq!(out.len(), limit);
    (out, next)
}
#[test]
fn deterministic_resume() {
    let (mut a, next) = find("000000000000", 5, 1);
    let (b, end) = find(&next, 7, 0);
    a.extend(b);
    assert_eq!((a, end), find("000000000000", 12, 0));
}
#[test]
fn cancellation() {
    let q = serde_json::from_value(
        json!({"party":example(),"filter":{"kind":"map","value":"Overgrowth"}}),
    )
    .unwrap();
    let mut calls = 0;
    Plan::new(q).unwrap().execute(
        |p| {
            calls += 1;
            assert_eq!(p.scanned, 0);
            false
        },
        || false,
    );
    assert_eq!(calls, 1);
}

#[test]
fn conditional_branches_and_exclusions() {
    let impossible = json!({"kind":"all","children":[
        {"kind":"opening","value":"silken_tress","who":1},
        {"kind":"opening","value":"large_capsule","who":1}
    ]});
    assert!(test(impossible.clone()).is_err());
    assert!(test(json!({"kind":"not","children":[impossible]})).unwrap());
    assert!(
        test(json!({"kind":"any","children":[impossible,{"kind":"map","value":"Overgrowth"}]}))
            .unwrap()
    );
    assert!(test(json!({"kind":"card","value":"Offering","who":1,"to":1})).is_err());
    assert!(test(json!({"kind":"card","value":"Anger","who":-1,"to":3})).is_err());
    assert!(test(json!({"kind":"card","value":"Anger","who":1,"to":3})).is_ok());
}

#[test]
fn reordered_parallel_filter_matches_direct_scan() {
    let mut request = json!({"party":example(),"filter":{"kind":"all","children":[
        {"kind":"boss","value":"VantomBoss"},
        {"kind":"any","children":[
            {"kind":"event","value":"BrainLeech","from":1,"to":3},
            {"kind":"opening","value":"new_leaf","who":2}
        ]},
        {"kind":"not","children":[{"kind":"potion","value":"yes","who":1}]}
    ]},"limit":200,"budget":1000,"start":"000000000000"});
    let party = example();
    let rule: Rule = serde_json::from_value(request["filter"].clone()).unwrap();
    rule.validate(&party).unwrap();
    let expected: Vec<_> = (0..1000)
        .map(|i| {
            format!(
                "0000000000{}{}",
                spirelens::rng::ALPHABET[i / 34] as char,
                spirelens::rng::ALPHABET[i % 34] as char
            )
        })
        .filter(|s| rule.matches(&Run::new(s, &party)))
        .collect();
    assert!(!expected.is_empty() && expected.len() < 200);
    for workers in [0, 1] {
        request["workers"] = json!(workers);
        let plan = Plan::new(serde_json::from_value(request.clone()).unwrap()).unwrap();
        let mut actual = Vec::<String>::new();
        plan.execute(
            |batch| {
                actual.extend(
                    batch
                        .results
                        .into_iter()
                        .map(|r| r["seed"].as_str().unwrap().to_owned()),
                );
                true
            },
            || false,
        );
        assert_eq!(actual, expected);
    }
}

#[test]
fn service_slices_preserve_desktop_order_and_cursor() {
    let mut input = json!({"party":{"version":"0.113.1","players":["Fool","Silent","Defect","Ironclad"]},
        "filter":{"kind":"all","children":[
            {"kind":"opening","who":1,"value":"silken_tress"},
            {"kind":"shopcard","who":4,"value":"TrueGrit","from":3,"to":4,"on_sale":true}
        ]},"budget":25000, "limit":20, "start":"CX79FHSKHB1L"});
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(2)
        .build()
        .unwrap();
    for limit in [1, 20] {
        input["limit"] = json!(limit);
        let mut expected = Vec::new();
        let mut cursor = String::new();
        Plan::new(serde_json::from_value(input.clone()).unwrap())
            .unwrap()
            .execute(
                |batch| {
                    expected.extend(batch.results);
                    cursor = batch.next;
                    true
                },
                || false,
            );
        assert!(!expected.is_empty());
        for alternate in [false, true] {
            let mut scan =
                Scan::new(serde_json::from_value(input.clone()).unwrap(), false).unwrap();
            let mut result = Vec::new();
            let mut step = 0;
            assert_eq!(scan.initial().next, input["start"]);
            loop {
                step += 1;
                let parallel = alternate && step % 2 == 0;
                if let Some(batch) = pool.install(|| scan.advance(parallel)) {
                    assert!(!batch.simulation);
                    result.extend(batch.results);
                    assert_eq!(result.len(), batch.found);
                    if batch.done {
                        assert_eq!(batch.next, cursor);
                        assert_eq!(expected, result);
                        break;
                    }
                }
            }
        }
    }
}
