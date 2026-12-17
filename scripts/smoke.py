"""Exercise a compiled native executable. Requires only Python 3.9+."""
import json
import pathlib
import re
import subprocess
import sys
import urllib.error
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[1]
exe = str(pathlib.Path(sys.argv[1]).resolve())
case = json.loads((ROOT / "examples/inspect.json").read_text())
query = json.loads((ROOT / "examples/party.json").read_text())
direct = json.loads(subprocess.check_output([exe, "inspect", str(ROOT / "examples/inspect.json")]))
assert direct["seed"] == case["seed"]
assert [p["offer"][2] for p in direct["players"]] == ["silken_tress"] * 3

with subprocess.Popen([exe, "--no-browser", "--port", "0"], stdout=subprocess.PIPE) as proc:
    try:
        startup = proc.stdout.readline().decode("utf-8", errors="replace")
        url = re.search(r"http://127\.0\.0\.1:\d+", startup).group(0)
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def call(path, data=None, header=True):
            body = json.dumps(data).encode() if data is not None else None
            headers = {"Content-Type": "application/json"}
            if header:
                headers["X-SpireLens"] = "1"
            req = urllib.request.Request(url + path, body, headers)
            with opener.open(req, timeout=15) as res:
                return res.read()

        for endpoint in ["/", "/style.css", "/app.js", "/tower.svg"]:
            assert len(call(endpoint)) > 500
        catalog = json.loads(call("/api/catalog"))
        assert catalog["version"] == "0.111.1"
        assert json.loads(call("/api/inspect", case)) == direct
        for count in range(1, 5):
            p = {"players": ["Defect"] * count, "ascension": 10}
            run = json.loads(call("/api/inspect", {"party": p, "seed": " oi23 "}))
            assert run["seed"] == "0123" and len(run["players"]) == count
            assert len(run["acts"][2]["bosses"]) == 2
            assert all(len(c) == count for c in run["chests"])
        for data, header, status in [({}, False, 403), ({"seed":"??", "party":case["party"]}, True, 400)]:
            try:
                call("/api/inspect", data, header)
                raise AssertionError("invalid request succeeded")
            except urllib.error.HTTPError as err:
                assert err.code == status and json.load(err)["error"]
        for kind, value in [
            ("opening", "silken_tress"), ("card", "FightMe"), ("shop", "MembershipCard"),
            ("relic", direct["players"][0]["bags"]["Common"][0]), ("map", "Overgrowth"),
            ("potion", "no"), ("boss", "VantomBoss"), ("ancient", "Neow"),
            ("event", "BrainLeech"), ("elite", direct["acts"][0]["elites"][0]),
            ("enemy", direct["acts"][0]["enemies"][0]), ("chest","OddlySmoothStone")
        ]:
            q = dict(query, filter={"kind":kind,"value":value}, limit=1, budget=1)
            stream = [json.loads(line) for line in call("/api/search", q).splitlines()]
            assert stream[0]["scanned"] == 0 and stream[-1]["done"]
            assert stream[-1]["results"] == [direct], kind
        print("CLI, assets, API, party sizes, validation and all 12 condition types passed")
    finally:
        proc.terminate()
        proc.wait(timeout=10)
