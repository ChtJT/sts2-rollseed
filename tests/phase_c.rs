use serde_json::{Value, json};
use spirelens::{
    map::RouteRequest,
    search::{DetailedInspection, Request, Scan},
    spec::Program,
};

fn example() -> Value {
    serde_json::from_str(include_str!("../examples/phase-c.json")).unwrap()
}
fn inspect(seed: &str, spec: &Value) -> Value {
    let q: DetailedInspection = serde_json::from_value(json!({"seed":seed,"spec":spec})).unwrap();
    q.inspect().unwrap()
}
fn scan(q: Value, parallel: bool) -> (Vec<Value>, String, usize) {
    let v: Request = serde_json::from_value(q).unwrap();
    let mut scan = Scan::new(v, false).unwrap();
    let mut all = vec![];
    loop {
        let Some(p) = scan.advance(parallel) else {
            continue;
        };
        assert!(p.error.is_none());
        all.extend(p.results);
        if p.done {
            assert_eq!(all.len(), p.found);
            return (all, p.next, p.scanned);
        }
    }
}

#[test]
fn search_is_connected_and_resumable() {
    let mut q = example();
    let (full, _, _) = scan(q.clone(), false);
    q["compact"] = json!(true);
    let (rows, next, count) = scan(q.clone(), false);
    assert_eq!((count, next.as_str()), (11, "00000000000B"));
    assert_eq!(scan(q.clone(), true), (rows.clone(), next.clone(), count));
    q["limit"] = json!(1);
    let (first, middle, n) = scan(q.clone(), true);
    assert_eq!(first, &rows[..1]);
    q["start"] = json!(middle);
    let (last, end, m) = scan(q.clone(), false);
    assert_eq!(last, &rows[1..]);
    assert_eq!((next, count), (end, n + m));
    for (i, (seed, columns)) in [
        ("000000000002", "3455545545"),
        ("00000000000A", "3444544444"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(rows[i]["seed"], seed);
        assert!(rows[i].get("route").is_none());
        let r = inspect(seed, &q["spec"]);
        assert_eq!(r["matched"], true);
        assert_eq!(full[i]["route"], r["route"]);
        assert_eq!(r["route"]["request"]["path"], json!([columns]));
        let steps = r["route"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 10);
        let rooms = |name: &str| {
            steps
                .iter()
                .filter(|s| s["room"] == name)
                .map(|s| s["tf"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        assert!(rooms("Elite").len() >= 2);
        assert!(rooms("Shop")[0] < *rooms("Elite").last().unwrap());
        assert!(
            steps
                .iter()
                .any(|s| s["point"] == "Unknown" && s["room"] == "Event")
        );
    }
}

#[test]
fn floor_basis_and_modifiers_cross_act_edges() {
    let mut q = example()["spec"].clone();
    q["scenarios"] = json!([{"picks":["",""]}]);
    q["party"] = json!({"version":"0.115.0","players":["Ironclad","Silent"],"ascension":10});
    q["root"] = json!({"card":"path","golden":true,"juzu_from":1,"act":2,"floor":{"basis":"act"},
        "unknown":{"resolve":"Event","min":4},"counts":{"treasure":{"min":2},"elite":{"min":2}},
        "order":["Ancient","Monster","Event","Shop","Elite","Boss"]});
    let r = inspect("CP0000", &q);
    assert_eq!(r["matched"], true);
    let route = &r["route"];
    assert_eq!(route["request"]["path"][1], "33333333333333333");
    assert_eq!(route["steps"][16]["act"], 2);
    assert_eq!(route["steps"][16]["tf"], 17);
    assert_eq!(route["steps"][16]["af"], 1);
    assert_eq!(route["steps"][32]["room"], "Boss");
    assert_eq!(route["next"][0]["point"], "Ancient");
    assert_eq!(route["next"][0]["tf"], 34);
    assert_eq!(route["maps"][1]["kind"], "GoldenPathActMap");
    q["root"] = json!({"card":"path","golden":true,"floor":{"basis":"total","from":47,"to":48},
        "order":["Boss","Boss"],"counts":{"boss":{"min":2}}});
    let r = inspect("CP0000", &q);
    assert_eq!(r["matched"], true);
    assert_eq!(r["route"]["steps"].as_array().unwrap().len(), 48);
    assert_eq!(r["route"]["next"], json!([]));
    q["root"]["floor"]["to"] = json!(49);
    assert!(Program::compile(q).is_err());
}

#[test]
fn identical_rolls_keep_previous_room_and_frozen_odds() {
    for (a, b, tf, seed) in [
        ("3333", "3323", 4, "MAP14"),
        ("36666666665", "32334565545", 11, "MAP71"),
    ] {
        let mut q = example()["spec"].clone();
        q["party"]["ascension"] = json!(0);
        q["root"] = json!({"card":"path","prefix":[a],"floor":{"basis":"act","from":tf,"to":tf},"unknown":{"resolve":"Shop"}});
        assert_eq!(inspect(seed, &q)["matched"], true);
        q["root"]["prefix"] = json!([b]);
        assert_eq!(inspect(seed, &q)["matched"], false);
        q["root"]["unknown"]["resolve"] = json!("Event");
        assert_eq!(inspect(seed, &q)["matched"], true);
    }
}

#[test]
fn negation_and_bonus_must_not_drop_or_promote_routes() {
    let mut q = example();
    let path = q["spec"]["root"]["children"][0].clone();
    q["budget"] = json!(12);
    q["limit"] = json!(12);
    q["compact"] = json!(true);
    let (yes, _, _) = scan(q.clone(), false);
    q["spec"]["root"] = json!({"op":"not","children":[path]});
    let (no, _, _) = scan(q.clone(), true);
    assert_eq!(yes.len() + no.len(), 12);
    assert!(
        yes.iter()
            .all(|p| no.iter().all(|n| p["seed"] != n["seed"]))
    );
    q["spec"]["root"] = path;
    q["spec"]["root"]["mode"] = json!("bonus");
    q["spec"]["root"]["weight"] = json!(4);
    let (ranked, _, _) = scan(q, false);
    assert_eq!(ranked.len(), 12);
    for p in ranked {
        assert_eq!(
            p["score"],
            if yes.iter().any(|n| p["seed"] == n["seed"]) {
                4
            } else {
                0
            }
        );
    }
}

#[test]
fn rejecting_impossible_and_unsupported_inputs() {
    let mut q = example()["spec"].clone();
    let node = q["root"]["children"][0].clone();
    for bad in [
        json!({"card":"path","floor":{"to":52},"counts":{"shop":{"min":1}}}),
        json!({"card":"path","counts":{"event":{"min":2,"max":1}}}),
        json!({"card":"path","counts":{"shop":{"min":2}},"act":3,"floor":{"basis":"total"}}),
        json!({"card":"path","order":["Unknown"],"unknown":{"resolve":"Elite"}}),
        json!({"card":"path","unknown":{"resolve":"Shop"},"counts":{"shop":{"max":0}}}),
        json!({"card":"path","first_shop_after":2}),
        json!({"card":"path","unknown":{"resolve":"Event"},"prefix":["30","3"]}),
        json!({"card":"path","counts":{"shop":{"min":2}},"juzu_from":0}),
        json!({"card":"path","event":"UnrestSite"}),
        json!({"op":"all","children":[node,node]}),
        json!({"op":"seats","children":[node]}),
    ] {
        q["root"] = bad.clone();
        assert!(Program::compile(q.clone()).is_err(), "{bad}");
    }
    q["root"] = node;
    q["party"]["version"] = json!("0.113.1");
    assert!(Program::compile(q.clone()).is_err());
    let team = serde_json::from_value(example()["spec"]["party"].clone()).unwrap();
    for path in [
        json!(["0"]),
        json!(["37"]),
        json!(["3x"]),
        json!(["3", "3"]),
        json!(["3", "3", "3", "3"]),
    ] {
        let req: RouteRequest = serde_json::from_value(json!({"path":path})).unwrap();
        assert!(req.inspect("MAP14", &team).is_err());
    }
}

#[test]
fn static_limits_reject_only_positive_requirements() {
    for card in [
        json!({"card":"path","floor":{"to":6},"counts":{"elite":{"min":1}}}),
        json!({"card":"path","floor":{"from":10,"to":10},"counts":{"treasure":{"max":0}}}),
        json!({"card":"path","juzu_from":1,"unknown":{"resolve":"Monster"}}),
        json!({"card":"path","act":2,"golden":true,"unknown":{"resolve":"Shop"}}),
        json!({"card":"path","floor":{"from":1,"to":2},"order":["Monster","Ancient"]}),
        json!({"card":"path","act":1,"counts":{"event":{"min":1},"unknown":{"max":0}}}),
        json!({"card":"path","act":1,"counts":{"boss":{"min":2}}}),
    ] {
        let mut q = example()["spec"].clone();
        q["root"] = card.clone();
        assert!(Program::compile(q.clone()).is_err(), "{card}");
        q["root"] = json!({"op":"not","children":[card]});
        assert_eq!(inspect("CX79FHSKHB1L", &q)["matched"], true);
        q["root"] = card;
        q["root"]["mode"] = json!("bonus");
        let hit = inspect("CX79FHSKHB1L", &q);
        assert_eq!(hit["matched"], true);
        assert_eq!(hit["score"], 0);
    }
}

#[test]
fn first_merchant_must_be_reached_at_the_promised_battle_count() {
    for n in 1..=3 {
        let mut q = example();
        q["spec"]["party"]["shop_after"] = json!(n);
        q["spec"]["root"] = json!({"card":"path","floor":{"to":n+2},"first_shop_after":n});
        q["limit"] = json!(1);
        q["budget"] = json!(512);
        let (hits, _, _) = scan(q.clone(), false);
        assert!(!hits.is_empty());
        let r = inspect(hits[0]["seed"].as_str().unwrap(), &q["spec"]);
        let steps = r["route"]["steps"].as_array().unwrap();
        assert_eq!(steps.len(), n + 2);
        assert!(steps[1..=n].iter().all(|s| s["room"] == "Monster"));
        assert_eq!(steps[n + 1]["room"], "Shop");
    }
}
