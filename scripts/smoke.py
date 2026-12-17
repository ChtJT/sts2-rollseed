"""Native CLI and HTTP checks. Requires Python 3.9+ and no installed game."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
exe = str(Path(sys.argv[1]).resolve())
V = {"0.111.1": "26655341", "0.113.1": "26660232", "0.115.0": "27301894"}
case = json.loads((ROOT / "examples/inspect.json").read_text(encoding="utf-8"))
query = json.loads((ROOT / "examples/party.json").read_text(encoding="utf-8"))


def cli(*args, body=None, env=None):
    data = json.dumps(body).encode() if body else None
    return json.loads(subprocess.check_output([exe, *args], input=data, env=env))


def host_path(path):
    # Optional Wine tests run on Unix but the VDF describes a Windows volume.
    if os.name != "nt" and os.environ.get("SPIRELENS_WINE_TEST") == "1":
        return "Z:" + str(path).replace("/", chr(92))
    return str(path)


def install_tests():
    env = dict(os.environ)
    env.pop("STS2_DIR", None)
    with tempfile.TemporaryDirectory() as temp:
        home = Path(temp)
        steam, external = home / "Steam", home / "Extra Library"
        folder = steam / "steamapps"
        folder.mkdir(parents=True)
        path = host_path(external).replace(chr(92), chr(92) * 2)
        (folder / "libraryfolders.vdf").write_text(f'"path"  "{path}"\n', encoding="utf-8")
        env["STEAM_DIR"] = host_path(steam)
        assert cli("detect", env=env)["detected"] is None
        apps = external / "steamapps"
        game = apps / "common/Slay the Spire 2"
        resources = game / "SlayTheSpire2.app/Contents/Resources"
        resources.mkdir(parents=True)
        manifest = apps / "appmanifest_2868840.acf"
        manifest.write_text(
            '"appid" "2868840"\n"buildid" "26660232"\n"BetaKey" "public-beta"\n'
            '"TargetBuildID" "27301894"\n"LastOwner" "private"\n', encoding="utf-8")
        info = resources / "release_info.json"
        info.write_text('{"version":"v0.113.1","branch":"v0.113.1"}', encoding="utf-8")
        detected = cli("detect", env=env)["detected"]
        assert detected == {"version": "0.113.1", "build": "26660232",
                            "matched": "0.113.1", "branch": "public-beta"}
        info.write_text('{"version":"v0.115.0"}', encoding="utf-8")
        assert cli("detect", env=env)["detected"]["matched"] is None
        env["STS2_DIR"] = host_path(game)
        (game / "release_info.json").write_text('{"version":"v0.111.1"}', encoding="utf-8")
        assert cli("detect", env=env)["detected"]["matched"] == "0.111.1"


def smoke(url):
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def call(path, data=None, header=True):
        body = json.dumps(data).encode() if data is not None else None
        headers = {"Content-Type": "application/json"}
        if header:
            headers["X-SpireLens"] = "1"
        req = urllib.request.Request(url + path, body, headers)
        with opener.open(req, timeout=15) as res:
            return res.read()

    def reject(path, body=None, status=400, header=True):
        try:
            call(path, body, header)
            raise AssertionError("invalid request succeeded")
        except urllib.error.HTTPError as err:
            assert err.code == status and json.load(err)["error"]

    for endpoint in ["/", "/style.css", "/app.js", "/history.js", "/search.js", "/route.js", "/spec.js", "/editor.js", "/editor.css", "/map.css", "/path.js", "/map.js", "/effects.js", "/drill.js", "/tower.svg"]:
        assert len(call(endpoint)) > 500
    scripts = "history effects path spec map drill editor search route app".split()
    styles = "style editor map".split()
    assert call("/ui.js") == b"\n;\n".join(call("/" + n + ".js") for n in scripts)
    assert call("/ui.css") == b"\n".join(call("/" + n + ".css") for n in styles)
    catalog = json.loads(call("/api/catalog"))
    detected = cli("detect")["detected"]
    assert catalog["detected"] == detected
    assert catalog["version"] == ((detected or {}).get("matched") or "0.111.1")
    assert {x["version"]: x["build"] for x in catalog["versions"]} == V
    direct = cli("inspect", str(ROOT / "examples/inspect.json"))
    assert direct == json.loads(call("/api/inspect", case))
    assert direct["version"] == "0.111.1"
    assert direct == cli("inspect", "-", body={"seed": case["seed"], "party": {
        k: v for k, v in case["party"].items() if k != "version"}})
    reject("/api/inspect", {}, 403, False)
    reject("/api/inspect", {"seed": "??", "party": case["party"]})
    reject("/api/catalog?version=0.999.0")
    reject("/api/catalog?version=0.113.1&version=0.111.1")
    reject("/api/catalog?branch=public-beta")
    for v in ("0.111.1", "0.113.0", "0.999.0"):
        party = {"version": v, "players": ["Fool"]}
        reject("/api/inspect", dict(case, party=party))
        reject("/api/search", dict(query, party=party))
    partial = {"version":"0.113.1", "players":["Fool", "Fool"], "card_unlocks":[3, 1]}
    partial_case = dict(case, party=partial)
    actual = json.loads(call("/api/inspect", partial_case))
    assert actual == cli("inspect", "-", body=partial_case)
    reject("/api/search", dict(query, party=partial, filter={"kind":"card","who":2,"value":"ChoLimbs"}))
    for patch in [{"version":"0.111.1","players":["Ironclad","Silent"]}, {"card_unlocks":[0,4]}, {"card_unlocks":[3]}]:
        reject("/api/inspect", dict(case, party={**partial, **patch}))
    capsule = json.loads((ROOT / "examples/capsule.json").read_text(encoding="utf-8"))
    stream = [json.loads(line) for line in call("/api/search", capsule).splitlines()]
    assert stream[-1]["done"] and stream[-1]["scanned"] == 1
    match = stream[-1]["results"][0]
    assert match == cli("inspect", "-", body={"party":capsule["party"], "seed":capsule["start"]})
    winner = match["players"][0]
    assert winner["capsule"] == ["TinyMailbox", "PrayerWheel"]
    assert winner["fights"][0]["gold"] == 12
    assert "WahHammer" in winner["fights"][0]["extra_cards"]
    assert winner["fights"][2]["potion_id"] == "FairyInABottle"
    merchant = json.loads((ROOT / "examples/merchant.json").read_text(encoding="utf-8"))
    stream = [json.loads(line) for line in call("/api/search", merchant).splitlines()]
    assert stream[-1]["done"] and stream[-1]["scanned"] == 1
    market = stream[-1]["results"][0]["players"][0]["merchant"]
    assert market["after"] == 1 and market["removal"] == 75
    assert market["cards"][2] == {"id":"TrueGrit","cost":25,"sale":True}
    assert market["relics"][1]["id"] == "Shovel"
    assert market["potions"][0]["id"] == "WeakPotion"
    reject("/api/search", dict(merchant, party=dict(merchant["party"],shop_after=4)))
    for version, build in V.items():
        main = version == "0.111.1"
        cat = json.loads(call("/api/catalog?version=" + version))
        assert (cat["version"], cat["build"]) == (version, build)
        assert cat["detailed_rewards"] == (not main)
        if not cat["detailed_rewards"]:
            reject("/api/search", dict(merchant, party=dict(merchant["party"], version=version)))
            for kind, value in [("gold", "12"), ("potion", "FirePotion"), ("capsule", "PrayerWheel")]:
                reject("/api/search", dict(query, party=dict(case["party"],version=version),
                                             filter={"kind":kind,"value":value}))
        assert cat["branch"] == ("public" if main else "public-beta")
        assert len(cat["data"]["roster"]) == (5 if main else 6)
        assert len(cat["data"]["maps"]["Glory"]["events"]) == (25 if main else 28)
        if not main:
            live = dict(merchant, party=dict(merchant["party"], version=version))
            assert json.loads(call("/api/search",live).splitlines()[-1])["results"][0]["players"][0]["merchant"] == market
            assert "merchant" in json.loads(call("/api/inspect", dict(case, party=dict(partial, version=version))))["players"][0]
            fool = cat["data"]["roster"]["Fool"]
            assert ("TwinShot" in fool["multi"]["Common"]) == (version == "0.115.0")
            assert cat["names"]["Fool"] == "愚者"
        for count in range(1, 5):
            team = {"version": version, "players": ["Defect" if main else "Fool"] * count,
                    "ascension": 10}
            run = json.loads(call("/api/inspect", {"party": team, "seed": " oi23 "}))
            assert run["seed"] == "0123" and len(run["players"]) == count
            assert len(run["acts"][2]["bosses"]) == 2 and run["version"] == version
            assert all(len(c) == count for c in run["chests"])
        party = dict(case["party"], version=version)
        req = dict(case, party=party)
        expected = cli("inspect", "-", body=req)
        assert expected == json.loads(call("/api/inspect", req))
        assert [p["offer"][2] for p in expected["players"]] == ["silken_tress"] * 3
        player = expected["players"][0]
        act = expected["acts"][0]
        candidates = {"kind":"eventstatic","value":"UnrestSite","from":4,"to":4}
        live = dict(query, party=party, filter=candidates, limit=1, budget=1)
        if version == "0.115.0":
            assert len(cat["data"]["event_rules"]) >= 32
            assert act["events"][3:6] == ["DollRoom","StoneOfAllTime","UnrestSite"]
            assert json.loads(call("/api/search", live).splitlines()[-1])["results"] == [expected]
            reject("/api/search",dict(live,filter=dict(candidates,value="DollRoom")))
            reject("/api/search",dict(live,filter=dict(candidates,value="FakeMerchant",act=2)))
        else:
            assert "event_rules" not in cat["data"]
            reject("/api/search",live)
        assert act["bosses"] == ["VantomBoss" if main else "CeremonialBeastBoss"]
        for kind, value in [
            ("opening", "silken_tress"), ("card", player["fights"][0]["cards"][0]),
            ("shop", player["bags"]["Shop"][0]), ("relic", player["bags"]["Common"][0]),
            ("map", act["map"]), ("potion", "yes" if player["fights"][0]["potion"] else "no"),
            ("boss", act["bosses"][0]), ("ancient", act["ancient"]),
            ("event", act["events"][0]), ("elite", act["elites"][0]),
            ("enemy", act["enemies"][0]), ("chest", expected["chests"][0][0])
        ]:
            q = dict(query, party=party, filter={"kind": kind, "value": value}, limit=1, budget=1)
            stream = [json.loads(line) for line in call("/api/search", q).splitlines()]
            assert stream[0]["scanned"] == 0 and stream[-1]["done"]
            assert all(s["version"] == version for s in stream)
            assert stream[-1]["results"] == [expected], (version, kind)
    print("Install markers, CLI, browser assets, 3 versions, 1-4 players, 36 basic filters, capsule and merchant combos passed")


if __name__ == "__main__":
    install_tests()
    with subprocess.Popen([exe, "--no-browser", "--port", "0"], stdout=subprocess.PIPE) as proc:
        try:
            startup = proc.stdout.readline().decode("utf-8", errors="replace")
            smoke(re.search(r"http://127\.0\.0\.1:\d+", startup).group(0))
        finally:
            proc.terminate()
            proc.wait(timeout=10)
