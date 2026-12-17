use super::*;
use crate::rng::{hash, normalize};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn state(s: &Stream) -> String {
    s.dice.state().map(|v| format!("{v:016x}")).join("")
}
fn word(v: &Value) -> u64 {
    u64::from_str_radix(v.as_str().unwrap(), 16).unwrap()
}
fn num(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

fn calibration(kind: &str, v: &Value) {
    match kind {
        "cal" if v.get("s").is_some() => {
            assert_eq!(hash(v["s"].as_str().unwrap()), word(&v["hash"]))
        }
        "cal" if v.get("run").is_some() => {
            let h = hash("CX79FHSKHB1L");
            assert_eq!(h, word(&v["run"]));
            let player = h.wrapping_add(num(&v["slot"]) as u64);
            assert_eq!(player, word(&v["player"]));
            for (name, stream) in [
                ("Rewards", "rewards"),
                ("Transformations", "transformations"),
                ("NonCombatGeneration", "non_combat_generation"),
            ] {
                let ref_state = &v["streams"][name];
                assert_eq!(ref_state["counter"], 0);
                assert_eq!(
                    Dice::stream(player, stream).state()[0],
                    word(&ref_state["state"])
                );
            }
        }
        "cal" => {
            let k = word(&v["k"]);
            let mut dice = Dice::new(k);
            assert_eq!(json!(dice.state().map(|w| format!("{w:016x}"))), v["state"]);
            assert_eq!(Dice::stream(k, "rewards").state()[0], word(&v["f"]));
            let w = dice.draw();
            assert_eq!(w, word(&v["a"]));
            assert_eq!(rank(w, 37), num(&v["b"]));
            assert_eq!(unit(w), v["d"].as_f64().unwrap());
            assert_eq!(unit(w) as f32, v["c"].as_f64().unwrap() as f32);
        }
        "shuffle" => {
            let mut s = Stream {
                dice: Dice::new(v["k"].as_u64().unwrap()),
                used: 0,
            };
            let mut a: Vec<_> = (0..num(&v["n"])).collect();
            s.shuffle(&mut a);
            for k in ["stable", "unstable"] {
                assert_eq!(json!(a), v[k]);
            }
            assert_eq!(json!(&a[..3.min(a.len())]), v["take"]);
            assert_eq!(s.used, 1);
            for k in ["na", "nb", "nc"] {
                assert_eq!(num(&v[k]), s.used);
            }
        }
        "precision" => {
            let w = word(&v["w"]);
            let u = unit(w);
            assert_eq!(u.to_bits(), word(&v["d64"]));
            assert_eq!((u as f32).to_bits() as u64, word(&v["f32"]));
            assert_eq!(u < 0.5, v["b"]);
            assert_eq!(
                json!([3, 5, 7, 10, 17, 21, 97, 2001, 999983].map(|n| rank(w, n))),
                v["ixs"]
            );
            for (key, n) in [
                ("i2", 2),
                ("i3", 3),
                ("i10", 10),
                ("it", 10),
                ("ix", 999983),
            ] {
                assert_eq!(rank(w, n), num(&v[key]));
            }
            assert_eq!(opening::relic_tier(u as f32), v["rel"]);
        }
        "cut" => {
            let classify = |n: u64| {
                let u = unit(n << 11);
                match v["k"].as_str().unwrap() {
                    "PHIAL_HOLSTER" => opening::potion_tier(u as f32),
                    "SMALL_CAPSULE" => opening::relic_tier(u as f32),
                    "SCROLL_BOXES" => {
                        if opening::claws(u) {
                            "Claws"
                        } else {
                            "Normal"
                        }
                    }
                    k => opening::card_tier(u as f32, num(&v["asc"]) as u8, k != "LOST_COFFER"),
                }
            };
            let first = v["first"].as_u64().unwrap();
            assert_eq!(classify(first), v["to"]);
            assert_eq!(classify(first - 1), v["tag"]);
            assert_eq!(classify(first - 1), v["left"]);
        }
        _ => unreachable!(),
    }
}

fn seat(q: &Value) -> Seat {
    let hero = DATA.heroes.into_iter().find(|&x| x == q["hero"]).unwrap();
    let levels = DATA
        .heroes
        .map(|h| num(q["levels"].get(h).unwrap_or(&q["cards"])) as u8);
    Seat {
        hero,
        levels,
        base: hash(&normalize(q["seed"].as_str().unwrap()).unwrap()),
        slot: num(&q["slot"]),
        multi: num(&q["n"]) > 1,
        asc: num(&q["asc"]) as u8,
        heroes: num(&q["heroes"]),
        colorless: num(&q["colorless"]) as u8,
        potions: num(&q["potions"]) as u8,
        relics: num(&q["relics"]) as u8,
    }
}

fn excluded(ctx: Seat, variant: &str) -> Vec<Id> {
    let mut deck = DATA.deck[ctx.hero].clone();
    deck.retain(|id| {
        let strike = id.starts_with("STRIKE_");
        let defend = id.starts_with("DEFEND_");
        match variant {
            "onlyStrike" => strike,
            "onlyDefend" => defend,
            "noDefend" => !defend,
            "noStrike" => !strike,
            "onlyBasic" => strike || defend,
            "noBasic" => !strike && !defend,
            _ => true,
        }
    });
    if variant == "keep:2" {
        deck.truncate(2);
    }
    ctx.starter_exclusions(&deck, variant != "noStarter")
        .unwrap()
}

/// Expected snapshots include debug fields that the public API never emits.
fn project(q: &Value) -> Value {
    let ctx = seat(q);
    let mut s = Streams::new(
        ctx,
        Delta {
            r: num(&q["r"]),
            g: num(&q["g"]),
            t: num(&q["t"]),
        },
    );
    let key = q["key"].as_str().unwrap();
    let mut out = if DATA.ancients.contains_key(key) || key == "DARV" {
        let key = ANCIENTS.into_iter().find(|&k| k == key).unwrap();
        let mut e = Stream::new(ctx.personal(), key, 0);
        let skipped = excluded(ctx, q["variant"].as_str().unwrap());
        let offer = ancient::predict(ctx, key, num(&q["act"]), &skipped, &mut e, &mut s).unwrap();
        json!({"options":offer.options,"details":offer.details,"E":offer.draws,"post":{"E":state(&e)}})
    } else {
        let id = DATA
            .neow
            .iter()
            .copied()
            .chain(["DISTINGUISHED_CAPE"])
            .find(|k| *k == key)
            .unwrap();
        let orig = q["source"].as_str().unwrap();
        let source = if key != "NEW_LEAF" || orig.is_empty() {
            None
        } else {
            Some(
                DATA.cards[ctx.hero]
                    .iter()
                    .map(|c| c.0)
                    .chain(DATA.deck[ctx.hero].iter().copied())
                    .find(|&c| c == orig)
                    .unwrap(),
            )
        };
        let result = opening::resolve(ctx, &mut s, id, source);
        let mut extra = Vec::new();
        if id == "NEOWS_BONES" {
            extra.push(id);
        }
        extra.extend(result.relics());
        let mut changes: Vec<_> = result
            .steps
            .iter()
            .flat_map(|step| step.changes.clone())
            .collect();
        if id == "NEOWS_BONES" {
            changes.push(format!("+{}", result.curses[0]));
        }
        let mut obj = json!({"changes":changes,"items":result.items,"extra":extra,
            "transforms":result.steps.iter().flat_map(|x|&x.transforms).collect::<Vec<_>>(),
            "groups":result.steps.iter().flat_map(|x|&x.groups).collect::<Vec<_>>(),
            "potions":result.steps.iter().flat_map(|x|&x.potions).collect::<Vec<_>>()});
        if !result.heads.is_empty() {
            obj["heads"] = json!(result.heads);
        }
        obj
    };
    out["delta"] = json!(s.delta());
    for (name, r) in [("R", &s.r), ("T", &s.t), ("G", &s.g)] {
        out["post"][name] = json!(state(r));
    }
    out
}

fn rows(path: &Path, mut run: impl FnMut(&Value)) -> usize {
    let text = fs::read_to_string(path).unwrap();
    for line in text.lines() {
        run(&serde_json::from_str(line).unwrap());
    }
    text.lines().count()
}

#[test]
fn optional_numerical_calibration() {
    let Ok(dir) = std::env::var("PHASE_B_FIXTURES") else {
        return;
    };
    let checked: usize = ["cal", "precision", "cut", "shuffle"]
        .iter()
        .map(|kind| {
            rows(&Path::new(&dir).join(format!("checks/{kind}.jsonl")), |v| {
                calibration(kind, v)
            })
        })
        .sum();
    assert_eq!(checked, 544);
    eprintln!("Checked {checked} calibration rows.");
}

#[test]
fn optional_golden_inputs() {
    let Ok(dir) = std::env::var("PHASE_B_FIXTURES") else {
        return;
    };
    let mut files: Vec<_> = fs::read_dir(Path::new(&dir).join("vectors"))
        .unwrap()
        .map(|p| p.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 22);
    files.push(Path::new(&dir).join("checks/controls.jsonl"));
    let mut total = 0;
    let mut failed = 0;
    for path in files {
        let mut checked = 0;
        let mut errors = 0;
        rows(&path, |v| {
            let got = project(&v["input"]);
            checked += 1;
            if got != v["expected"] {
                errors += 1;
                if errors <= 2 {
                    let k = v["expected"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .find(|k| got[*k] != v["expected"][*k])
                        .unwrap();
                    eprintln!(
                        "{} {} {} {k}: got {} expected {}",
                        v["input"]["key"],
                        v["input"]["seed"],
                        v["input"]["slot"],
                        got[k],
                        v["expected"][k]
                    );
                }
            }
        });
        eprintln!(
            "{} {}/{}",
            path.file_stem().unwrap().to_string_lossy(),
            checked - errors,
            checked
        );
        total += checked;
        failed += errors;
    }
    eprintln!("Total {} / {total}", total - failed);
    assert_eq!(failed, 0);
    assert_eq!(total, 5336 + 239);
}
#[test]
fn rounded_indices_and_capsule_order() {
    assert_eq!(rank(0x5555555555555556, 3), 0);
    let ctx = starter("TARGET19145", 1);
    let result = ctx.opening("neows_bones").unwrap();
    assert_eq!(result.steps[0].relics, ["CENTENNIAL_PUZZLE"]);
    assert_eq!(result.steps[1].relics, ["GORGET", "WHETSTONE"]);
    assert_eq!(result.curses, ["DEBT"]);
    assert_eq!((result.delta.r, result.delta.g), (3, 3));
}

fn starter(seed: &str, slot: usize) -> Seat {
    Seat {
        hero: "DEFECT",
        levels: [3; 6],
        base: hash(seed),
        slot,
        multi: slot > 0,
        asc: 0,
        heroes: 6,
        colorless: 5,
        potions: 2,
        relics: 5,
    }
}

#[test]
fn hidden_box_roll_and_removal_order() {
    let result = starter("CLAW89792", 0).opening("scroll_boxes").unwrap();
    assert_eq!(result.steps[0].changes, ["+CLAW"; 3]);
    assert_eq!(result.delta.r, 2);
    let result = Seat {
        multi: true,
        ..starter("TARGET6114", 0)
    }
    .opening("neows_bones")
    .unwrap();
    assert_eq!(result.steps[0].changes, ["+GUILTY"]);
    assert_eq!(result.steps[1].changes, ["-GUILTY"]);
    assert_eq!(result.curses, ["REGRET"]);
}

#[test]
fn ancient_rows_and_separate_claim() {
    let ctx = starter("BC01004", 0);
    let second = ctx.ancient("Darv", 2, &[]).unwrap();
    assert_eq!(second.draws, 13);
    assert_eq!(
        second.options,
        ["ASTROLABE", "PHILOSOPHERS_STONE", "SNECKO_EYE"]
    );
    let third = ctx.ancient("Darv", 3, &[]).unwrap();
    assert_eq!(third.details, ["", "", "BIASED_COGNITION"]);
    assert_eq!((third.draws, third.delta.r), (11, 1));
    assert!(
        ctx.ancient("Orobas", 2, &["TOUCH_OF_OROBAS", "ARCHAIC_TOOTH"])
            .is_none()
    );
    for off in [0, 1, 17] {
        let cape = ctx.cape(off).unwrap();
        assert_eq!(cape.curses.len(), 2);
        assert_ne!(cape.curses[0], cape.curses[1]);
        assert_eq!(cape.delta.g, 2);
    }
    assert!(ctx.cape(MAX_OFFSET + 1).is_none());
}

#[test]
fn shared_and_personal_event_scopes() {
    let group = events::branch("MorphicGrove", "GROUP").unwrap();
    let hug = events::branch("WhisperingHollow", "HUG").unwrap();
    for slot in 0..2 {
        let party: Party = serde_json::from_value(
            json!({"players":["Ironclad","Ironclad","Ironclad","Ironclad"],"version":"0.115.0"}),
        )
        .unwrap();
        let ctx = Seat::new(&party, hash("CPAR0"), slot).unwrap();
        assert_eq!(
            ctx.event_outcome(group).unwrap(),
            ["CRIMSON_MANTLE", "JUGGERNAUT"]
        );
        assert_eq!(
            ctx.event_outcome(hug).unwrap(),
            [["ONE_TWO_PUNCH", "AGGRESSION"][slot]]
        );
        assert_eq!(
            ctx.event_draw(group, &["CRIMSON_MANTLE", "STRIKE_*"], None, 0)
                .unwrap()
                .items,
            ["CONFLAGRATION", "JUGGERNAUT"]
        );
        assert!(ctx.event_draw(hug, &["ASCENDERS_BANE"], None, 0).is_none());
    }
}

#[test]
fn optional_independent_events() {
    let Ok(folder) = std::env::var("PHASE_C_FIXTURES") else {
        return;
    };
    let dir = Path::new(&folder);
    let mut count = 0;
    let mut observed = std::collections::BTreeSet::new();
    for file in [
        "vectors/WHISPERING_HOLLOW_HUG",
        "vectors/MORPHIC_GROVE_GROUP",
        "vectors/AROMA_OF_CHAOS_LET_GO",
        "vectors/TRASH_HEAP_DIVE_IN",
        "vectors/TRASH_HEAP_GRAB",
        "checks/controls",
    ] {
        let ct = rows(&dir.join(format!("{file}.jsonl")), |row| {
            let q = &row["input"];
            let gold = &row["expected"];
            let b = events::BRANCHES
                .iter()
                .find(|b| same_id(b.event, q["key"].as_str().unwrap()) && b.branch == q["option"])
                .unwrap();
            let ctx = Seat {
                base: hash(&normalize(q["seed"].as_str().unwrap()).unwrap()),
                hero: DATA.heroes.into_iter().find(|&h| h == q["hero"]).unwrap(),
                asc: num(&q["asc"]) as u8,
                multi: num(&q["players"]) > 1,
                slot: num(&q["slot"]),
                heroes: 6,
                levels: [num(&q["unlock"]) as u8; 6],
                colorless: num(&q["colorless"]) as u8,
                relics: 5,
                potions: 2,
            };
            let sources: Vec<_> = q["sources"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| {
                    lookup("eventSources", id.as_str().unwrap())
                        .unwrap_or_else(|| panic!("unknown {id}"))
                })
                .collect();
            let got = ctx.event_draw(b, &sources, None, num(&q["extra"])).unwrap();
            assert_eq!(json!(got.transforms), gold["transforms"], "{q}");
            if sources.is_empty() {
                let field = if b.slot == "relics" {
                    "obtained"
                } else {
                    "added"
                };
                assert_eq!(json!(got.items), gold[field], "{q}");
                observed.extend(got.items);
            }
            assert_eq!(gold["shared"], got.shared);
            assert_eq!(gold["opened"], got.opened);
            assert_eq!(gold["delta"], json!({"Event":got.steps}));
            assert_eq!(gold["state"], got.state, "{q}");
            assert_eq!(gold["opening"], json!({}));
            assert_eq!(gold["bags"], true);
        });
        assert_eq!(ct, if file.starts_with("checks") { 102 } else { 192 });
        count += ct;
    }
    assert_eq!(count, 1062);
    assert_eq!(observed.len(), 15);
    assert_eq!(
        rows(&dir.join("checks/trash_edges.jsonl"), |row| {
            let q = &row["input"];
            let b = events::branch("TrashHeap", q["option"].as_str().unwrap()).unwrap();
            assert_eq!(
                row["expected"]["item"],
                b.items[rank(word(&q["word"]), b.items.len())]
            );
        }),
        43
    );
    eprintln!(
        "E draws checked: 960 independent vectors, 102 controls, 43 boundary cases, all 15 Trash Heap items observed"
    );
}
