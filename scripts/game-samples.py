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


def record(sample, expected=("v0.113.1", "d09d48e5")):
    meta = sample["version"]
    if (meta["release_version"], meta["release_commit"]) != expected:
        raise ValueError(f"Expected game {expected}")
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


def audit115(directory, kind):
    """Convert only synthetic public-API v0.115.0 observations to fingerprints."""
    version = ("v0.115.0", "5b7e59a8")

    def read(name):
        doc = json.loads((directory / (name + "_v1150.json")).read_text(encoding="utf-8-sig"))
        stamp = doc["version"]
        if (stamp["release_version"], stamp["release_commit"]) != version:
            raise ValueError(f"Expected game {version}")
        return doc

    def sha(parts, normalize=False):
        data = "".join(str(x) + "\n" for x in parts)
        if normalize:
            data = data.replace("_", "").lower()
        return hashlib.sha256(data.encode("ascii")).hexdigest()

    if kind == "game":
        for sample in read("suite")["samples"]:
            yield record(sample, version)
        return
    if kind == "rewards":
        for sample in read("combat_rewards")["exp6_multi_seed_baseline_catalog"]:
            seats = sample["neow_actions"]
            assert len(sample["fights"]) == 3
            assert all(p["before_pick"]["rewards_counter"] == p["after_pick"]["rewards_counter"] == 0
                       and not p["selection_log"] for p in seats)
            parts = ["-"] * len(seats)
            for fight in sample["fights"]:
                assert len(fight["players"]) == len(seats)
                for p in fight["players"]:
                    parts.extend([p["gold"], (p.get("potion") or {}).get("type_name", "-")])
                    parts.extend(c["type_name"] for c in p["cards"])
            yield (sample["effective_seed"], ",".join(p["character"].title() for p in seats),
                   sample["ascension"], "-" * len(seats), sha(parts))
        return
    if kind == "choices":
        # Only successful, offered choices. The separate forced relic matrix
        # contains failures even when it includes later combat data.
        matrix = read("combat_rewards")["exp7_common_neow_picks_impact"]
        for i, option in enumerate(matrix["offered_neow_options_2p_v1131_test2"]):
            if not option["success"]:
                continue
            parts = [option["applied_relic"]]
            for battle in option["fights"]:
                parts.extend([battle["gold"], battle.get("potion", "-"), *battle["cards"]])
            yield "V1131TEST2", "Fool,Fool", 1, i, sha(parts, True)
        return
    audit = read("merchant_audit")
    if kind == "merchant":
        for sample in audit["merchant_samples"]:
            players = sample["players"]
            parts = []
            for seat, p in enumerate(players):
                assert seat == p["seat_index"] and p["shops_rng_before"] == 0
                for key in ["character_cards", "colorless_cards", "relics", "potions"]:
                    for item in p[key]:
                        parts.extend([item["type"], item["cost"], int(item.get("on_sale", False))])
                parts.append(p["removal_cost"])
            yield (sample["effective_seed"], ",".join(p["character"].title() for p in players),
                   sample["ascension"], "3"*len(players), sample["shop_after"], "-"*len(players), sha(parts))
        return
    pools = read("pool_audit")
    tiers = ("Common", "Uncommon", "Rare")
    types = {k.replace("_", ""): v for k,v in audit["card_types_flat"].items()}
    for hero in pools["characters"]:
        key = hero["character"]
        parts = []
        for n in [1, 2]:
            for tier in tiers:
                if "full_ordered_pool" in hero:
                    cards = hero["full_ordered_pool"][f"possible_{n}p_by_rarity"][tier]
                else:
                    # Only Fool has an ordered public-API reward dump. Other
                    # character audits give membership, rarity and card type.
                    cards = sorted(c["id"].replace("_", "") for c in audit["card_types_by_character"][key]
                                   if c["rarity"] == tier and (n == 2 or c["mp_constraint"] == "None"))
                for card in cards:
                    parts.extend([tier, card, types[card.replace("_", "")]])
        for group in audit["card_unlocks_by_character"][key]["epochs"]:
            parts.extend(sorted(c["id"].replace("_", "") for c in group["cards"]))
        potions = hero["potions"]
        assert potions["options_1p_equals_2p_exact_order"]
        rarity = {p["id"]:p["rarity"] for p in potions["char_potions"] + pools["shared_potion_pool"]["entries"]}
        for tier in tiers:
            parts.extend(p for p in potions["options_1p_order"] if rarity[p] == tier)
        yield key.title(), sha(parts, True)
    neutral = audit["colorless_pools"]
    parts = [item for scope in ("solo","multi") for tier in tiers[1:] for item in neutral[scope][tier]]
    parts.extend(sorted(r["id"].replace("_", "") for r in audit["shop_excluded_relics"]["shared"]))
    yield "Shared", sha(parts, True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", nargs="+", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--rewards", action="store_true", help="Use compact post-choice game observations")
    mode.add_argument("--merchant", action="store_true", help="Use compact merchant game observations")
    mode.add_argument("--audit115", choices=("game","rewards","merchant","catalog","choices"),
                      help="Use a directory containing v0.115.0 public-API audit files")
    args = parser.parse_args()
    rows = {}
    for path in args.inputs:
        source = audit115(path, args.audit115) if args.audit115 else observations(path)
        for sample in source:
            project = merchant if args.merchant else rewards if args.rewards else record
            result = sample if args.audit115 else project(sample)
            if result:
                *key, digest = result
                previous = rows.setdefault(tuple(key), digest)
                if previous != digest:
                    raise ValueError("Conflicting observations for the same lobby")
    for lobby, digest in rows.items():
        print(*lobby, digest)


if __name__ == "__main__":
    main()
