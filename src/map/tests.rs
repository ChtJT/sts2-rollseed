use super::*;
use crate::rng::{hash, normalize, rank};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fmt::Write, fs, path::PathBuf};

fn samples(file: &str, count: usize, mut check: impl FnMut(&Value, &Value)) {
    let Ok(folder) = std::env::var("PHASE_C_FIXTURES") else {
        return;
    };
    let data = fs::read_to_string(PathBuf::from(folder).join(format!("{file}.jsonl"))).unwrap();
    assert_eq!(data.lines().count(), count);
    for line in data.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        check(&v["input"], &v["expected"]);
    }
    eprintln!("Verified {count} rows for {file}");
}
fn u(v: &Value) -> u8 {
    v.as_u64().unwrap().try_into().unwrap()
}
fn word(v: &Value) -> u64 {
    u64::from_str_radix(v.as_str().unwrap(), 16).unwrap()
}
fn base(seed: &str) -> u64 {
    hash(&normalize(seed).unwrap())
}
fn state(words: [u64; 4]) -> String {
    words.iter().fold(String::new(), |mut s, x| {
        write!(s, "{x:016x}").unwrap();
        s
    })
}
fn checksum(layout: &ActMap) -> String {
    let mut s = String::new();
    for Point(r, c, t, cols) in &layout.points {
        if !s.is_empty() {
            s.push('\n')
        }
        write!(s, "{c},{r}:{t:?}->").unwrap();
        for (i, col) in cols.iter().enumerate() {
            if i > 0 {
                s.push(';')
            }
            write!(s, "{col},{}", r + 1).unwrap();
        }
    }
    format!("{:x}", Sha256::digest(s.as_bytes()))
}
fn sample_graph(q: &Value) -> Graph {
    use Room::*;
    let mut g = Graph::new(u(&q["height"]) - 1);
    let types = [
        Unknown, Shop, Treasure, RestSite, Monster, Elite, Boss, Ancient,
    ];
    for v in q["types"].as_array().unwrap() {
        let n = v.as_u64().unwrap() as usize;
        g.place((n / 10) as u8, Some(types[n % 10 - 1]));
    }
    for edge in q["edges"].as_array().unwrap() {
        g.link(u(&edge[0]), u(&edge[1]))
    }
    g
}
fn x_positions(g: &Graph) -> Vec<u8> {
    g.existing().map(|i| g[i].x).collect()
}

#[test]
fn optional_projection_stages() {
    samples("checks/layout", 100, |q, v| {
        let mut g = sample_graph(q);
        for (i, step) in [Graph::center, Graph::spread, Graph::straighten]
            .into_iter()
            .enumerate()
        {
            step(&mut g);
            assert_eq!(
                json!(x_positions(&g)),
                v["stages"][i],
                "{} stage {i}",
                q["id"]
            );
        }
    });
}
#[test]
fn optional_pruning() {
    samples("checks/pruning", 100, |q, v| {
        let mut g = sample_graph(q);
        let mut rng = Stream::new(Dice::new(q["seed"].as_u64().unwrap()));
        assert_eq!(json!(g.groups(false)), v["groups"], "{} groups", q["id"]);
        g.prune(&mut rng);
        let edges: Vec<_> = g
            .existing()
            .filter(|&id| id != g.end())
            .map(|id| {
                let mut line = vec![id];
                line.extend_from_slice(g[id].children.list());
                line
            })
            .collect();
        assert_eq!(json!(edges), v["after"], "{} after", q["id"]);
        assert_eq!(v["steps"], rng.draws, "{} steps", q["id"]);
        assert_eq!(json!(g.groups(false)), v["left"], "{} left", q["id"]);
    });
}
#[test]
fn optional_gaussian_boundaries() {
    samples("checks/gaussian", 312, |q, v| {
        let a = word(&q["hi"]);
        let b = word(&q["lo"]);
        assert_eq!(v["i"], rank(a, 7));
        assert_eq!(v["d"], format!("{:08x}", (unit(a) as f32).to_bits()));
        assert_eq!(v["value"], gaussian(unit(a), unit(b), 7), "{q}");
        assert_eq!(v["steps"], 2);
    });
}
#[test]
fn optional_map_stages() {
    samples("checks/stages", 182, |q, v| {
        let seed = base(q["seed"].as_str().unwrap());
        let (act, multi, asc) = (u(&q["act"]), u(&q["players"]) > 1, u(&q["asc"]));
        let mut rng = Stream::new(Dice::stream(seed, &format!("act_{act}_map")));
        assert_eq!(json!(build::quotas(&mut rng, act, asc)), v["quota"], "{q}");
        assert_eq!(rng.draws, v["pre"], "{q}");
        for (key, prune) in [("unpruned", false), ("final", true)] {
            let layout = build::standard(seed, act, multi, asc, prune, true);
            assert_eq!(v[key]["ctr"], layout.terminal.unwrap().0, "{q} {key}");
            assert_eq!(v[key]["hash"], checksum(&layout), "{q} {key}");
        }
    })
}
#[test]
fn optional_maps() {
    let (mut nodes, mut edges) = (0, 0);
    samples("vectors/maps", 300, |q, v| {
        let seed = base(q["seed"].as_str().unwrap());
        let map = ActMap::new(
            seed,
            u(&q["act"]),
            u(&q["players"]) > 1,
            u(&q["asc"]),
            q["golden"].as_bool().unwrap(),
        );
        assert_eq!(map.kind, v["kind"], "{q}");
        assert_eq!(json!(map.terminal.map(|t| t.0)), v["ctr"], "{q}");
        assert_eq!(json!(map.terminal.map(|t| state(t.1))), v["state"], "{q}");
        let got = json!(map.points);
        for (i, p) in v["points"].as_array().unwrap().iter().enumerate() {
            assert_eq!(got[i], *p, "{q} point {i}")
        }
        assert_eq!(got, v["points"], "{q}");
        nodes += map.points.len();
        edges += map.points.iter().map(|p| p.3.len()).sum::<usize>();
    });
    if nodes != 0 {
        assert_eq!((nodes, edges), (15961, 19581));
    }
}
fn layout_preserves_paths(seed: u64, act: u8, multi: bool, asc: u8, final_map: &ActMap) {
    let raw = ActMap::build(seed, act, multi, asc, false, false);
    assert_eq!(raw.terminal, final_map.terminal);
    assert_eq!(raw.points.len(), final_map.points.len());
    let mut positions = [[u8::MAX; 7]; 18];
    for (a, b) in raw.points.iter().zip(&final_map.points) {
        assert_eq!((a.0, a.2), (b.0, b.2));
        positions[usize::from(a.0)][usize::from(a.1)] = b.1;
    }
    for (a, b) in raw.points.iter().zip(&final_map.points) {
        assert!(
            a.3.iter()
                .map(|&x| positions[usize::from(a.0) + 1][usize::from(x)])
                .eq(b.3.iter().copied())
        );
    }
}

#[test]
fn optional_stress_maps() {
    let Ok(folder) = std::env::var("PHASE_C_FIXTURES") else {
        return;
    };
    let file = PathBuf::from(folder).join("checks/stress.tsv");
    let Ok(data) = fs::read_to_string(file) else {
        return;
    };
    assert_eq!(data.lines().count(), 16200);
    let mut misses = 0;
    for line in data.lines() {
        let mut it = line.split('\t');
        let seed = it.next().unwrap();
        let mut num = || it.next().unwrap().parse::<u8>().unwrap();
        let (act, multi, asc) = (num(), num() > 1, num());
        let map = ActMap::new(base(seed), act, multi, asc, false);
        layout_preserves_paths(base(seed), act, multi, asc, &map);
        let count = it.next().unwrap().parse::<usize>().unwrap();
        let expected = it.next().unwrap();
        if count != map.terminal.unwrap().0 || checksum(&map) != expected {
            if misses < 8 {
                eprintln!("Mismatch {line} with {} draws", map.terminal.unwrap().0)
            }
            misses += 1;
        }
    }
    assert_eq!(misses, 0);
    eprintln!("Verified 16200 stress maps");
}
#[test]
fn sample_layout() {
    let map = ActMap::new(base("CM0000"), 1, false, 0, false);
    layout_preserves_paths(base("CM0000"), 1, false, 0, &map);
    assert_eq!(map.points.len(), 60);
    assert_eq!(map.points.iter().map(|p| p.3.len()).sum::<usize>(), 72);
    assert_eq!(map.points[0], Point(0, 3, Room::Ancient, vec![0, 3, 6]));
    assert_eq!(map.terminal.unwrap().0, 123);
    assert_eq!(
        checksum(&map),
        "03a44a886c206ba170ecc3114a1ff1d33feaf88807900ba1cd7a1dee02f30997"
    );
}

fn odds_fmt(values: [f32; 4]) -> [String; 4] {
    values.map(|f| format!("{:08x}", f.to_bits()))
}
#[test]
fn optional_unknown_boundaries() {
    samples("checks/unknown_edges", 96, |q, v| {
        let mut odds = std::array::from_fn(|i| f32::from_bits(word(&q["odds"][i]) as u32));
        let ban: Vec<Room> = serde_json::from_value(q["ban"].clone()).unwrap();
        let room = route::roll(unit(word(&q["word"])) as f32, &mut odds, &ban, false, false);
        assert_eq!(json!(room), v["room"], "{q}");
        assert_eq!(json!(odds_fmt(odds)), v["odds"], "{q}");
        assert_eq!(v["steps"], 1);
    });
}

#[test]
fn optional_routes_and_prefixes() {
    let (mut total, mut unknown, mut blocked) = (0, 0, 0);
    samples("vectors/routes", 150, |q, v| {
        let seed = base(q["seed"].as_str().unwrap());
        let req = RouteRequest {
            golden: q["golden"].as_bool().unwrap(),
            path: serde_json::from_value(q["path"].clone()).unwrap(),
            juzu_from: (q["juzu"].as_i64().unwrap() >= 0).then_some(1),
        };
        let maps = std::array::from_fn(|i| {
            ActMap::new(
                seed,
                i as u8 + 1,
                u(&q["players"]) > 1,
                u(&q["asc"]),
                req.golden,
            )
        });
        let (walk, steps) = req.replay(seed, &maps).unwrap();
        assert_eq!(v["state"], state(walk.dice.state()));
        assert_eq!(v["steps"].as_array().unwrap().len(), steps.len());
        let mut prefix = RouteRequest {
            path: Vec::new(),
            ..req
        };
        for (i, s) in steps.iter().enumerate() {
            let mut got = json!(s);
            got["odds"] = json!(odds_fmt(s.odds));
            got["u"] = json!(s.u.map(|x| format!("{:08x}", x.to_bits())));
            assert_eq!(v["steps"][i], got, "{q} step {i}");
            if s.row == 0 {
                prefix.path.push(String::new())
            }
            prefix
                .path
                .last_mut()
                .unwrap()
                .push(char::from(b'0' + s.col));
            let (_, again) = prefix.replay(seed, &maps).unwrap();
            assert_eq!(again, steps[..=i], "{q} prefix {i}");
            total += 1;
            unknown += usize::from(s.u.is_some());
            blocked += usize::from(s.ban.is_some_and(|b| !b.is_empty()));
        }
    });
    if total != 0 {
        assert_eq!((total, unknown, blocked), (6816, 2125, 334));
        eprintln!(
            "Verified {total} path prefixes with {unknown} unknown rooms and {blocked} shop bans"
        );
    }
}

#[test]
fn history_matters_even_when_the_last_unknown_is_the_same() {
    let replay = |code: &str, path: &str, juzu_from: Option<u8>| {
        let q = RouteRequest {
            path: vec![path.into()],
            golden: false,
            juzu_from,
        };
        let seed = base(code);
        let maps = std::array::from_fn(|i| ActMap::new(seed, i as u8 + 1, false, 0, false));
        q.replay(seed, &maps).unwrap().1.pop().unwrap()
    };
    for (code, a, b) in [
        ("MAP14", "3333", "3323"),
        ("MAP71", "36666666665", "32334565545"),
    ] {
        let (x, y) = (replay(code, a, None), replay(code, b, None));
        assert_eq!((x.col, x.u, x.ctr), (y.col, y.u, y.ctr));
        assert_eq!((x.room, y.room), (Room::Shop, Room::Event));
    }
    assert_eq!(replay("APXP1LC210", "322", Some(3)).room, Room::Event);
    assert_eq!(replay("APXP1LC210", "322", Some(4)).room, Room::Monster);
}

// Oracle without pruning or state merging. Count actual rooms and original
// question marks independently, including seeds with incompatible forks.
#[test]
fn connected_predicates_match_all_prefixes() {
    use Room::*;
    fn enumerate(
        map: &ActMap,
        row: u8,
        x: u8,
        mut walk: route::Walk,
        flags: &RouteRequest,
        steps: &mut Vec<Step>,
        out: &mut Vec<Vec<Step>>,
    ) {
        let point = map.spot(row, x).unwrap();
        steps.push(walk.enter(map, point, flags));
        if row == 9 {
            out.push(steps.clone());
        } else {
            for &to in &point.3 {
                enumerate(map, row + 1, to, walk.clone(), flags, steps, out);
            }
        }
        steps.pop();
    }
    let mut disjoint = 0;
    let mut total = 0;
    for i in 0..48 {
        let code = format!("BRANCH{i:03}");
        let players = if i % 2 == 0 {
            json!(["Ironclad"])
        } else {
            json!(["Silent", "Silent"])
        };
        let p: crate::catalog::Party = serde_json::from_value(
            json!({"version":"0.115.0","players":players,"ascension":(i/2)%11}),
        )
        .unwrap();
        let flags = RouteRequest {
            juzu_from: (i % 5 == 0).then_some(4),
            ..Default::default()
        };
        let seed = hash(&code);
        let map = ActMap::new(seed, 1, p.multi(), p.ascension, false);
        let mut paths = vec![];
        enumerate(
            &map,
            0,
            3,
            route::Walk::new(seed),
            &flags,
            &mut vec![],
            &mut paths,
        );
        assert!(!paths.is_empty());
        total += paths.len();
        let count = |steps: &[Step], kind| {
            steps
                .iter()
                .filter(|s| match kind {
                    Unknown => s.point == Unknown,
                    _ => s.room == kind && s.point != Ancient,
                })
                .count()
        };
        let have = |kind| paths.iter().map(|path| count(path, kind)).max().unwrap();
        let most_elites = have(Elite);
        let most_shops = have(Shop);
        let both =
            |steps: &[Step]| count(steps, Elite) == most_elites && count(steps, Shop) == most_shops;
        if !paths.iter().any(|steps| both(steps)) {
            disjoint += 1
        }
        for (test,mut raw) in [
            json!({"counts":{"shop":{"min":most_shops,"max":most_shops},"elite":{"min":most_elites,"max":most_elites}}}),
            json!({"order":["Shop","Elite"],"counts":{"elite":{"min":2}},"unknown":{"resolve":"Event"}}),
            json!({"counts":{"unknown":{"max":2},"event":{"max":0},"monster":{"min":3}}}),
            json!({"order":["Unknown","Monster","Treasure"],"prefix":[format!("3{}",paths[0][1].col)]}),
            json!({"unknown":{"resolve":"Shop"}}),
        ].into_iter().enumerate() {
            raw["floor"]=json!({"to":10});
            raw["juzu_from"]=json!(flags.juzu_from);
            let oracle=paths.iter().find(|s|match test {
                0=>both(s),
                1=>count(s,Elite)>=2 && count(s,Event)>=1 && s.iter().position(|t|t.room==Shop).is_some_and(|k|s[k+1..].iter().any(|t|t.room==Elite)),
                2=>count(s,Unknown)<=2 && count(s,Event)==0 && count(s,Monster)>=3,
                3=>s[1].col==paths[0][1].col && (1..9).any(|k| s[k].room==Monster && count(&s[..k],Unknown)>0 && count(&s[k+1..],Treasure)>0),
                _=>s.iter().any(|t|t.point==Unknown&&t.room==Shop),
            }).map(|items|items.iter().map(|s|char::from(b'0'+s.col)).collect::<String>());
            let criterion=selector::Criterion::parse(&raw,&p).unwrap();
            if oracle.is_some() {criterion.feasible(&p).unwrap();}
            let actual=criterion.find(&code,&p).unwrap().map(|r|r.path[0].clone());
            assert_eq!(actual,oracle,"{code} {raw}");
        }
    }
    assert!(
        disjoint > 0,
        "test corpus must contain incompatible branches"
    );
    eprintln!("Checked {total} connected prefixes, {disjoint} seeds with incompatible maxima");
}
