use serde_json::{Value, json};
use spirelens::{
    catalog::Party,
    engine::Run,
    search::{DetailedInspection, Request, Scan},
    spec::Program,
};

fn team(n: usize) -> Value {
    json!({"version":"0.115.0","players":vec!["Ironclad";n],"ascension":0})
}
fn spec(node: Value) -> Value {
    json!({"schema":2,"party":team(1),"root":node})
}
fn neow(id: &str, child: Value) -> Value {
    json!({"card":"neow","slots":{"option":{"all":[id]}},"children":[child]})
}
fn matches(q: &Value, seed: &str) -> bool {
    Program::compile(q.clone())
        .unwrap()
        .2
        .best(seed, true)
        .is_some()
}
fn inspect(q: &Value, seed: &str) -> Value {
    let input: DetailedInspection = serde_json::from_value(json!({"spec":q,"seed":seed})).unwrap();
    input.inspect().unwrap()
}
fn scan(
    q: &Value,
    seed: &str,
    n: usize,
    budget: usize,
    parallel: bool,
) -> (Vec<Value>, String, Vec<String>) {
    let query: Request = serde_json::from_value(
        json!({"spec":q,"start":seed,"limit":n,"budget":budget,"compact":true}),
    )
    .unwrap();
    let mut s = Scan::new(query, false).unwrap();
    let mut rows = Vec::new();
    for _ in 0..budget + 2 {
        if let Some(p) = s.advance(parallel) {
            rows.extend(p.results);
            if p.done {
                assert_eq!(p.found, rows.len());
                return (rows, p.next, p.ranking.unwrap_or_default());
            }
        }
    }
    panic!("search did not finish")
}

#[test]
fn actual_openings_and_parent_binding() {
    for (seed, root, child) in [
        (
            "CX79FHSKHB1L",
            "lost_coffer",
            json!({"card":"cardGroup","group":1,"slots":{"contains":{"all":["Havoc","BATTLE_TRANCE"]}}}),
        ),
        (
            "R93J1P8CQA34",
            "neows_bones",
            json!({"card":"neowBones","slots":{"attachedCurse":{"all":["SHAME"]},"direct":{"all":["LOST_COFFER","PRECISE_SCISSORS"],"multiset":true}}}),
        ),
        (
            "V1131TEST1",
            "leafy_poultice",
            json!({"card":"transform","pairs":[{"src":"STRIKE_IRONCLAD","dst":{"any":["THRASH"]}},{"src":"DEFEND_*","dst":{"all":["CASCADE"]}}]}),
        ),
        (
            "V1131TEST2",
            "large_capsule",
            json!({"card":"capsule","slots":{"relics":{"all":["GAME_PIECE","GREMLIN_HORN"],"multiset":true}}}),
        ),
        (
            "APXP1LC210",
            "small_capsule",
            json!({"card":"capsule","slots":{"relics":{"all":["VENERABLE_TEA_SET"]}}}),
        ),
        (
            "PR0BE87",
            "neows_bones",
            json!({"card":"neowBones","slots":{"attachedCurse":{"none":["GUILTY"]},"finalCurses":{"all":["REGRET","GUILTY","GREED"]}}}),
        ),
        (
            "PR0BE98",
            "neows_bones",
            json!({"card":"neowBones","slots":{"direct":{"all":["arcane_scroll","large_capsule"]}},"children":[{"card":"capsule","parent":"large_capsule","slots":{"relics":{"all":["KUSARIGAMA","SELF_FORMING_CLAY"]}}}]}),
        ),
    ] {
        let query = spec(neow(root, child));
        assert!(matches(&query, seed), "{seed}");
        let out = inspect(&query, seed);
        assert_eq!(out["matched"], true);
        assert_eq!(
            out["players"][0]["effects"]["opening"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        if seed.len() == 12 {
            let (items, _, _) = scan(&query, seed, 1, 1, true);
            assert_eq!(items[0]["seed"], seed);
            assert!(items[0]["players"][0].get("effects").is_none());
        }
    }
    let switched = spec(neow(
        "leafy_poultice",
        json!({"card":"transform","pairs":[{"src":"DEFEND_*","dst":{"any":["THRASH"]}}]}),
    ));
    assert!(!matches(&switched, "V1131TEST1"));
    let wrong = spec(neow(
        "neows_bones",
        json!({"card":"capsule","parent":"small_capsule","slots":{"relics":{"none":["KUSARIGAMA"]}}}),
    ));
    assert!(!matches(&wrong, "PR0BE98"));
}

#[test]
fn same_seed_two_seats_same_relic_independent() {
    let mut q = spec(neow(
        "large_capsule",
        json!({"card":"capsule","slots":{"relics":{"all":["HappyFlower"]}}}),
    ));
    q["party"] = team(2);
    q["root"]["who"] = json!({"mode":"all"});
    q["scenarios"] = json!([{"picks":["large_capsule","large_capsule"]}]);
    assert!(matches(&q, "PA1R1988"));
}

#[test]
fn bonus_only_is_ranked_but_does_not_move_cursors() {
    let mut q = spec(json!({"op":"all","children":[
        {"card":"map","slots":{"value":{"all":["Overgrowth"]}},"mode":"bonus","weight":5},
        {"card":"eventOutcome","event":"BrainLeech","branch":"RIP","mode":"bonus","weight":3,"slots":{"cards":{"any":["HAVOC"]}}}
    ]}));
    let seed = "CX79FHSKHB1L";
    let a = scan(&q, seed, 40, 200, false);
    let b = scan(&q, seed, 40, 200, true);
    assert_eq!(a.1, b.1);
    assert_eq!(a.2, b.2);
    assert_eq!(a.2.len(), 40);
    let mut sorted = a.0.clone();
    sorted.sort_by_key(|v| {
        (
            std::cmp::Reverse(v["score"].as_u64().unwrap()),
            v["seed"].as_str().unwrap().to_string(),
        )
    });
    assert_eq!(
        a.2,
        sorted
            .iter()
            .map(|v| v["seed"].as_str().unwrap())
            .collect::<Vec<_>>()
    );
    assert!(sorted.iter().all(|r| r["score"] == 0 || r["score"] == 5));
    assert!(sorted.iter().any(|r| r["bonus"]["unknown"] == json!([1])));
    q["root"]["children"][1]["mode"] = json!("must");
    assert!(Program::compile(q).is_err());
}

#[test]
fn effective_order_and_independent_outcomes() {
    let mut q = spec(json!({"op":"all","children":[
        {"card":"eventOrder","act":1,"a":"WoodCarvings","b":"UnrestSite","rel":"immediately"},
        {"card":"eventOrder","act":1,"a":"UnrestSite","rel":"effectiveK","k":4},
        {"card":"eventOutcome","event":"MorphicGrove","branch":"GROUP","who":{"mode":"seat","list":[1]},
         "slots":{"cards":{"any":["FLAME_BARRIER","IMPERVIOUS"]}}}
    ]}));
    q["party"]["players"] = json!(["Ironclad", "Silent", "Silent"]);
    let seed = "CX79FHSKHB1L";
    // Multiplayer transformation pools include additional cards. Use
    // the measured single-seat pair only in the single-seat branch below.
    let outcome = q["root"]["children"].as_array_mut().unwrap().pop().unwrap();
    assert!(matches(&q, seed));
    assert_eq!(scan(&q, seed, 1, 1, false).0.len(), 1);
    q["root"]["children"][0]["basis"] = json!("raw");
    assert!(!matches(&q, seed));
    let p: Party = serde_json::from_value(team(1)).unwrap();
    let r = Run::new(seed, &p);
    let has = r.event_position(1, "MorphicGrove", true).is_some();
    assert_eq!(matches(&spec(outcome), seed), has);
}

#[test]
fn later_ancient_binds_act_seat_and_the_offered_cape() {
    let p: Party = serde_json::from_value(team(1)).unwrap();
    let mut covered = std::collections::BTreeSet::new();
    for i in 0..150 {
        let seed = format!("DEEP{i:08}");
        let run = Run::new(&seed, &p);
        let seat = run.seat(0).unwrap();
        for act in 2..=3 {
            let name = run.acts()[act - 1].ancient;
            let row = seat.ancient(name, act, &[]).unwrap();
            let cape = row.options.contains(&"DISTINGUISHED_CAPE");
            if !covered.insert((act, name, cape)) {
                continue;
            }
            let mut q = spec(
                json!({"card":"ancient","act":act,"slots":{"identity":{"all":[name]},"offer":{"all":row.options}}}),
            );
            if cape {
                q["root"]["take"] = json!("DISTINGUISHED_CAPE");
                q["root"]["children"] = json!([{"card":"ancientEffect","g":7,"slots":{"curses":{"all":seat.cape(7).unwrap().curses}}}]);
            }
            assert!(matches(&q, &seed), "{seed} {q}");
            let result = inspect(&q, &seed);
            assert_eq!(
                result["players"][0]["effects"]["ancients"][act - 2]["offer"]["options"],
                json!(row.options)
            );
            assert_eq!(scan(&q, &seed, 1, 1, false).0.len(), 1);
        }
    }
    assert_eq!(covered.len(), 9);
}

#[test]
fn scenarios_keep_only_successful_pick_and_best_score() {
    let mut q = spec(json!({"op":"all","children":[
        {"card":"neow","take":true,"slots":{"option":{"all":["neows_bones"]}},"mode":"bonus","weight":4}
    ]}));
    q["scenarios"] = json!([{"picks":[""]},{"picks":["neows_bones"]}]);
    let code = "R93J1P8CQA34";
    let res = inspect(&q, code);
    assert_eq!(res["scenario"], 2);
    assert_eq!(res["players"][0]["pick"], "neows_bones");
    assert_eq!(res["score"], 4);
    let (items, _, _) = scan(&q, code, 1, 1, true);
    assert_eq!(items[0]["scenario"], 2);
    assert_eq!(items[0]["score"], 4);
    let other = inspect(&q, "CX79FHSKHB1L");
    assert_eq!(other["scenario"], 1);
    assert_eq!(other["score"], 0);
}

#[test]
fn reject_untrusted_fields_and_cross_version_outcomes() {
    let bone = neow(
        "neows_bones",
        json!({"card":"neowBones","slots":{"attachedCurse":{"all":["REGRET"]}}}),
    );
    let mut bad = spec(bone.clone());
    bad["party"]["version"] = json!("0.113.1");
    assert!(Program::compile(bad).is_err());
    for node in [
        json!({"card":"eventOrder","a":"MorphicGrove","b":"MorphicGrove","rel":"before"}),
        json!({"card":"eventOutcome","event":"UnrestSite","branch":"KILL","mode":"must","slots":{"relics":{"any":["Anchor"]}}}),
        json!({"card":"ancient","take":"DISTINGUISHED_CAPE","act":3,"children":[{"card":"ancientEffect","g":999999,"slots":{"curses":{"all":["SHAME"]}}}],"slots":{}}),
        json!({"card":"neow","take":true,"slots":{"option":{"all":["neows_bones"]}}}),
        json!({"card":"path","floor":{"to":12}}),
        json!({"card":"combat","kind":"card","slots":{"value":{"all":["HAVOC"]}},"position":{"from":0}}),
    ] {
        assert!(Program::compile(spec(node.clone())).is_err(), "{node}");
    }
    let mut q = spec(bone);
    q["schema"] = json!(3);
    assert!(Program::compile(q).is_err());
}

#[test]
fn forecast_leaves_scores_and_traversal_alone() {
    let q = spec(json!({"op":"all","children":[
        {"card":"neow","slots":{"option":{"all":["neows_bones"]}},
          "children":[{"card":"neowBones","slots":{"attachedCurse":{"all":["SHAME"]}}}]},
        {"card":"map","slots":{"value":{"all":["Underdocks"]}},"mode":"bonus"}
    ]}));
    let request = || {
        serde_json::from_value(
            json!({"spec":q,"start":"R93J1P8CQA34","limit":1,"budget":1,"compact":true}),
        )
        .unwrap()
    };
    let mut s = Scan::new(request(), false)
        .unwrap()
        .with_time_limits(5000, 20000);
    let first = s.initial();
    assert!(first.estimated_seeds.unwrap() > 10);
    assert_eq!(first.bottlenecks, vec![json!({"path":"1.1","without":1})]);
    let got = s.advance(false).unwrap();
    assert!(got.bottlenecks.is_empty());
    let mut unmetered = Scan::new(request(), false).unwrap();
    let baseline = unmetered.advance(true).unwrap();
    assert_eq!(got.results, baseline.results);
    assert_eq!(got.next, baseline.next);
}

#[test]
fn projection_preserves_mixed_paths_and_scenario_scope() {
    let opening = json!({"card":"neow","slots":{"option":{"all":["neows_bones"]}},
        "children":[{"card":"neowBones","slots":{"attachedCurse":{"none":["SHAME"]}}}]});
    let exact = json!({"card":"neow","slots":{"option":{"all":["lost_coffer"]}}});
    let not = |x: Value| json!({"op":"not","children":[x]});
    let order = json!({"card":"eventOrder","a":"UnrestSite","b":"WoodCarvings","rel":"before"});
    let cases = [
        not(opening.clone()),
        json!({"op":"any","children":[exact,opening]}),
        json!({"op":"all","children":[not(order.clone()),exact]}),
        json!({"op":"any","children":[order,exact]}),
        json!({"op":"seats","seats":{"mode":"atLeast","k":2},"children":[not(opening.clone()),not(exact.clone())]}),
        json!({"card":"neow","who":{"mode":"cover","distinct":true},"slots":{"value":{"all":["neows_bones","lost_coffer"]}}}),
        json!({"card":"neow","who":{"mode":"seat","list":[1,3]},"slots":{"value":{"none":["lost_coffer"]}}}),
        json!({"op":"not","children":[{"card":"ancient","act":3,"slots":{"identity":{"all":["Vakuu"]},"offer":{"all":["DISTINGUISHED_CAPE"]}}}]}),
    ];
    for node in cases {
        for multiple in [false, true] {
            let mut q = spec(node.clone());
            q["party"] = team(3);
            if multiple {
                q["scenarios"] =
                    json!([{"picks":["lost_coffer","",""]},{"picks":["","neows_bones",""]}]);
            }
            let exact = Program::compile(q.clone()).unwrap().2;
            // The fixed base-34 interval is shorter than two digits; compute
            // a direct independent reference instead of comparing two scans.
            let seq = spirelens::rng::ALPHABET;
            let keys = (0..128)
                .map(|j| format!("P100000000{}{}", seq[j / 34] as char, seq[j % 34] as char));
            let direct = keys
                .filter(|seed| exact.best(seed, false).is_some())
                .collect::<Vec<_>>();
            for parallel in [false, true] {
                let (rows, next, _) = scan(&q, "P10000000000", 200, 128, parallel);
                assert_eq!(
                    next,
                    format!(
                        "P100000000{}{}",
                        seq[128 / 34] as char,
                        seq[128 % 34] as char
                    )
                );
                assert_eq!(
                    rows.into_iter()
                        .map(|r| r["seed"].as_str().unwrap().to_string())
                        .collect::<Vec<_>>(),
                    direct,
                    "{q}"
                );
            }
        }
    }
}

#[test]
fn choice_specific_sources_and_invalid_aliases() {
    let mk = |src: &str| {
        spec(
            json!({"card":"eventOutcome","event":"MorphicGrove","branch":"GROUP",
        "sources":[src,"DEFEND_*"],"slots":{"value":{"none":["SHAME"]}}}),
        )
    };
    assert!(Program::compile(mk("ASCENDERS_BANE")).is_err());
    assert!(Program::compile(mk("UNRECOGNIZED")).is_err());
    let mut dup = mk("BASH");
    dup["root"]["slots"]["value"] = json!({"all":["Clumsy","CLUMSY"]});
    assert!(Program::compile(dup).is_err());
    let q = mk("CLUMSY");
    let mut matched = false;
    for i in 0..24 {
        let result = inspect(&q, &format!("EX{i}"));
        if result["matched"] != true {
            continue;
        }
        let first = &result["explain"]["witnesses"][0]["result"];
        assert_eq!(first["transforms"][0][0], "CLUMSY");
        assert_ne!(first["transforms"][0][1], "CLUMSY");
        assert_eq!(first["transforms"][1][0], "DEFEND_IRONCLAD");
        assert_eq!(first["shared"], true);
        matched = true;
        break;
    }
    assert!(matched);
}

#[test]
fn distinct_cover_explains_a_feasible_non_greedy_assignment() {
    let party: Party = serde_json::from_value(team(2)).unwrap();
    for i in 0..512 {
        let seed = format!("SEAT{i}");
        let r = Run::new(&seed, &party);
        let p1 = r.offer(0);
        let p2 = r.offer(1);
        let (Some(shared), Some(only)) = (
            p1.iter().find(|x| p2.contains(x)),
            p1.iter().find(|x| !p2.contains(x)),
        ) else {
            continue;
        };
        let mut q = spec(json!({"card":"neow","who":{"mode":"cover","distinct":true},
            "slots":{"value":{"all":[shared,only]}}}));
        q["party"] = team(2);
        let run = inspect(&q, &seed);
        let witness = run["explain"]["classic"].as_array().unwrap();
        assert_eq!(witness.len(), 2);
        assert_eq!(witness[0]["rule"]["value"], *shared);
        assert_eq!(witness[0]["seat"], 2);
        assert_eq!(witness[1]["rule"]["value"], *only);
        assert_eq!(witness[1]["seat"], 1);
        return;
    }
    panic!("did not find a pair of overlapping offers");
}
