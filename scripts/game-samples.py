"""Reduce *synthetic* headless verifier observations to reusable test vectors.

Use only explicitly generated, fully unlocked test lobbies, never user history.
This tool never invokes the game. It accepts verifier JSONL or a suite JSON.
The output omits player IDs, paths, DLL metadata and raw predictions.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path


def observations(path):
    if path.suffix == ".jsonl":
        with path.open(encoding="utf-8-sig") as stream:
            for line in stream:
                if line.strip():
                    yield json.loads(line)
    else:
        doc = json.loads(path.read_text(encoding="utf-8-sig"))
        yield from doc.get("samples", [doc])


def record(sample):
    meta = sample["version"]
    if (meta["release_version"], meta["release_commit"]) != ("v0.113.1", "d09d48e5"):
        raise ValueError("Expected game v0.113.1 / d09d48e5")
    people = sample["players"]
    if any(p["unlock_mode"] != "all" for p in people):
        return None
    assert len(people) in range(1, 5)
    code = sample["effective_seed"]
    assert re.fullmatch("[0-9A-HJ-NP-Z]{1,12}", code)
    heroes = ",".join(p["character"].title() for p in people)
    parts = []
    for seat, p in enumerate(people):
        assert p["seat_index"] == seat and len(p["neow_options"]) == 3
        parts.extend(x["relic_entry"] for x in p["neow_options"])
        bag = p["personal_relic_bag"]
        parts.append(bag["first_shop_slot3_relic"])
        for rarity in ["Common", "Uncommon", "Rare", "Shop"]:
            front = bag["top_front_by_rarity"][rarity]
            assert len(front) >= 3
            parts.extend(front[:3])
    assert len(sample["acts"]) == 3
    for act in sample["acts"]:
        parts.extend([act["act_entry"], act["ancient_entry"], act["boss_entry"]])
        if act.get("second_boss_entry"):
            parts.append(act["second_boss_entry"])
        parts.extend(act["events"][1:])
        parts.extend(act["normal_encounters"])
        parts.extend(act["elite_encounters"])
    canonical = "".join(s.lower().replace("_", "") + "\n" for s in parts)
    digest = hashlib.sha256(canonical.encode("ascii")).hexdigest()
    return code, heroes, sample["ascension"], digest


def rewards(sample):
    """Compact observations from actual EventOption choices on a synthetic lobby."""
    if sample["version"] != "d09d48e5":
        raise ValueError("Expected game v0.113.1 / d09d48e5")
    seats = sample["seats"]
    # Exclude the entire run if any interactive action failed, was not
    # supported, or required a renderer the headless runner did not provide.
    if any(not s["ok"] or s.get("pick") == "NEOWS_BONES" for s in seats):
        return None
    assert 1 <= len(seats) <= 4 and len(sample["fights"]) == 3
    assert re.fullmatch("[0-9A-HJ-NP-Z]{1,12}", sample["code"])
    heroes = ",".join(s["hero"].title() for s in seats)
    choices, parts = [], []
    for s in seats:
        pick = s.get("pick")
        choices.append(str(s["offer"].index(pick)) if pick else "-")
        parts.append((pick or "-").lower())
        if pick in ("SMALL_CAPSULE", "LARGE_CAPSULE"):
            extras = [x.split(".")[0] for x in s["owned"][2:]]
            assert len(extras) == (2 if pick == "LARGE_CAPSULE" else 1)
            parts.extend(extras)
    for fight in sample["fights"]:
        assert len(fight["people"]) == len(seats)
        for p in fight["people"]:
            assert len(p["cards"]) in (3, 6)
            parts.extend([str(p["gold"]), p.get("potion", "-"), *p["cards"]])
    digest = hashlib.sha256("".join(x + "\n" for x in parts).encode("ascii")).hexdigest()
    return sample["code"], heroes, sample["asc"], "".join(choices), digest


def merchant(sample):
    """Project the first unmodified, normal shop for each synthetic seat."""
    if sample["version"] != "d09d48e5":
        raise ValueError("Expected game v0.113.1 / d09d48e5")
    choices = None
    if "shop" in sample:
        seats = sample["seats"]
        if any(not s["ok"] or s.get("pick") == "NEOWS_BONES" for s in seats):
            return None
        choices = "".join(str(s["offer"].index(s["pick"])) if s.get("pick") else "-" for s in seats)
        sample = sample["shop"]
    first = [o for o in sample["offers"] if o["n"] == 0]
    assert 1 <= len(first) <= 4
    assert re.fullmatch("[0-9A-HJ-NP-Z]{1,12}", sample["seed"])
    heroes = ",".join(o["hero"].title() for o in first)
    groups = sample.get("groups", "3" * len(first))
    parts = []
    for i, shop in enumerate(first):
        assert i == shop["i"] and shop["before"]["shops_counter"] == 0
        for key, count in [("cards", 7), ("relics", 3), ("potions", 3)]:
            assert len(shop[key]) == count
            for item in shop[key]:
                parts.extend([item["id"], str(item["cost"]), "1" if item.get("sale") else "0"])
        parts.append(str(shop["removal"]))
    digest = hashlib.sha256("".join(x + "\n" for x in parts).encode("ascii")).hexdigest()
    return (sample["seed"], heroes, sample["ascension"], groups, sample["encounters"],
            choices or "-" * len(first), digest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--rewards", action="store_true", help="Use compact post-choice game observations")
    mode.add_argument("--merchant", action="store_true", help="Use compact merchant game observations")
    args = parser.parse_args()
    rows = {}
    for path in args.inputs:
        for sample in observations(path):
            project = merchant if args.merchant else rewards if args.rewards else record
            result = project(sample)
            if result:
                *key, digest = result
                previous = rows.setdefault(tuple(key), digest)
                if previous != digest:
                    raise ValueError("Conflicting observations for the same lobby")
    for lobby, digest in rows.items():
        print(*lobby, digest)


if __name__ == "__main__":
    main()
