"""Functional tests for the optional service. Uses only local ephemeral ports."""
import contextlib
import gzip
import http.client
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import time
import zlib

EXE = str(Path(sys.argv[1]).resolve())
ROOT = Path(__file__).resolve().parents[1]
MERCHANT = json.loads((ROOT / "examples/merchant.json").read_text(encoding="utf8"))
SITE = "https://seeds.example.test"
HOST = "seeds.example.test"


@contextlib.contextmanager
def server(*args):
    proc = subprocess.Popen([EXE, *args, "--port", "0"], stdout=subprocess.PIPE)
    try:
        hello = proc.stdout.readline().decode("utf8", "replace")
        yield int(re.search(r"http://127\.0\.0\.1:(\d+)", hello)[1])
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def send(port, path, data=None, host=None, origin=None, header=True, secret=None, encoding=None):
    headers = {"Content-Type": "application/json"}
    if header:
        headers["X-SpireLens"] = "1"
    if host:
        headers["Host"] = host
    if origin:
        headers["Origin"] = origin
    if secret is not None:
        headers["X-SpireLens-Proxy-Secret"] = secret
    if encoding is not None:
        headers["Accept-Encoding"] = encoding
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    conn.request("GET" if data is None else "POST", path, None if data is None else json.dumps(data), headers)
    return conn, conn.getresponse()


def call(*args, status=200, **kwargs):
    conn, response = send(*args, **kwargs)
    try:
        raw = response.read()
        assert status == response.status, (status, response.status, raw[:120])
        if status != 200:
            assert json.loads(raw)["error"]
        return raw
    finally:
        conn.close()


def search(port, q, **kwargs):
    return [json.loads(row) for row in call(port, "/api/search", q, **kwargs).splitlines()]


def check_compact(port, full, cfg):
    q = dict(MERCHANT, compact=True)
    raw = call(port, "/api/search", q, encoding="gzip;q=0, identity", **cfg)
    result = json.loads(raw.splitlines()[-1])["results"][0]
    assert result["compact"] and result["groups"] == [[0]]
    assert result["seed"] == full["seed"] and result["version"] == full["version"]
    assert "chests" not in result and "simulation" not in result
    for compact, original in zip(result["players"], full["players"]):
        assert compact == {k:original[k] for k in ["hero", "pick", "offer", "capsule"]}
    for compact, original in zip(result["acts"], full["acts"]):
        assert compact == {k:original[k] for k in ["map", "bosses", "ancient"]}
    # Include two Players groups in descending cost order. Internal predicate
    # sorting must not reorder the group positions used by the frontend.
    match_silent = dict(kind="players", min=1, children=[dict(kind="opening", value="lead_paperweight")])
    groups = [q["filter"], match_silent]
    q["filter"] = dict(kind="all", children=groups)
    conn, res = send(port, "/api/search", q, encoding="br, gzip", **cfg)
    try:
        assert res.status == 200 and res.getheader("Content-Encoding") == "gzip"
        assert res.getheader("Vary") == "Accept-Encoding"
        assert res.getheader("X-Accel-Buffering") == "no"
        chunks = [json.loads(row) for row in gzip.decompress(res.read()).splitlines()]
        assert chunks[0]["scanned"] == 0 and chunks[-1]["done"]
        assert chunks[-1]["results"][0] == dict(result, groups=[[0], [1]])
    finally:
        conn.close()
    # An incomplete stream must yield progress before the compressor closes.
    long = dict(MERCHANT, limit=10, budget=10000000, compact=True)
    long["filter"] = dict(long["filter"], min=3)
    conn, res = send(port, "/api/search", long, encoding="gzip", **cfg)
    try:
        inflator = zlib.decompressobj(16+zlib.MAX_WBITS)
        raw = b""
        while raw.count(b"\n") < 2:
            piece = res.read1(65536)
            assert piece
            raw += inflator.decompress(piece)
        rows = raw.splitlines()
        assert not inflator.eof and json.loads(rows[0])["scanned"] == 0
        assert not json.loads(rows[1])["done"] and json.loads(rows[1])["scanned"] > 0
    finally:
        res.close()
        conn.close()
    print("Compact list, group order, gzip negotiation, pre-completion flush passed")


def check_proxy():
    def refused(*args):
        result = subprocess.run([EXE, "serve", "--port", "0", *args], capture_output=True, timeout=10)
        assert result.returncode and b"http://" not in result.stdout
        assert key.encode() not in result.stderr + result.stdout

    key = secrets.token_hex(32)
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "proxy.secret"
        args = ("--origin", SITE, "--proxy-secret-file", str(path))
        refused(*args)
        for value in ["", key[:63], "X"*64, key+"\n\n", " "+key, key+"a"]:
            path.write_bytes(value.encode())
            refused(*args)
        path.write_bytes((key+"\n").encode())
        refused("--bind", "10.1.1.1", "--origin", SITE)
        refused("--bind", "100.64.1.1", "--proxy-secret-file", str(path))
        refused("--simulate-eight", *args)
        refused("--default-version", "0.999.9", *args)
        refused("--cache-mb", "129", *args)
        refused("--cache-file", str(path), *args)
        assert path.read_bytes() == (key+"\n").encode()
        for flag, high in [("--slice-cpu-ms",10001), ("--slice-wall-ms",30001)]:
            for n in [0, high]:
                refused(flag, str(n), *args)
        for address in ["0.0.0.0", "::", "192.0.2.1", "100.128.0.1"]:
            refused("--bind", address, *args)
        with server("serve", "--bind", "127.0.0.1", "--capacity", "104", *args) as port:
            cfg = {"host": HOST, "origin": SITE}
            for secret in [None, "", key[:-1], ("1" if key[0]=="0" else "0")+key[1:]]:
                call(port, "/", secret=secret, status=403, **cfg)
                call(port, "/api/search", MERCHANT, secret=secret, status=403, **cfg)
            call(port, "/", host=HOST, origin="https://invalid.example", secret=key, status=403)
            call(port, "/", host="invalid.example", origin=SITE, secret=key, status=403)
            cfg["secret"] = key
            for name in ("ui.js", "ui.css", "map.js", "path.js", "map.css", "effects.js", "drill.js"):
                call(port, "/" + name, host=HOST, origin=SITE, status=403)
            for path in ["/", "/ui.js", "/ui.css", "/app.js", "/style.css", "/tower.svg", "/history.js", "/search.js", "/route.js", "/effects.js", "/spec.js", "/drill.js", "/editor.js", "/editor.css", "/map.css", "/path.js", "/map.js", "/api/catalog"]:
                raw = call(port, path, **cfg)
                assert key.encode() not in raw
                assert gzip.decompress(call(port, path, encoding="gzip", **cfg)) == raw
                if path in ("/ui.js", "/ui.css"):
                    assert call(port, path, encoding="gzip;q=0, br", **cfg) == raw
            assert json.loads(call(port, "/api/catalog", **cfg))["service"]["capacity"] == 104
            q = dict(seed=MERCHANT["start"], party=MERCHANT["party"])
            result = json.loads(call(port, "/api/inspect", q, **cfg))
            assert json.loads(gzip.decompress(call(port, "/api/inspect", q, encoding="gzip", **cfg))) == result
            assert search(port, MERCHANT, **cfg)[-1]["results"] == [result]
            conn, response = send(port, "/api/search", MERCHANT, encoding="br, gzip", **cfg)
            try:
                assert response.getheader("Vary") == "Accept-Encoding"
                assert response.getheader("Content-Encoding") == "gzip"
                assert json.loads(gzip.decompress(response.read()).splitlines()[-1])["results"] == [result]
            finally:
                conn.close()
            call(port, "/api/inspect", dict(q, party=dict(q["party"], players=["Fool"]*8)), **cfg, status=400)
    print("Proxy checks passed: bind, file, secret, Host, Origin, assets, private search, simulation isolation")


def capacity_check():
    """Fill all default slots twice, dropping the first wave mid-search."""
    with server("serve", "--max-budget", "10000000") as port:
        capacity = json.loads(call(port, "/api/catalog"))["service"]["capacity"]
        assert capacity == 96
        party = dict(MERCHANT["party"], players=["Ironclad"]*4)
        long = dict(MERCHANT, party=party, limit=20, budget=10000000)
        long["filter"] = dict(long["filter"], min=4)
        for wave in range(2):
            with contextlib.ExitStack() as sockets:
                deadline = time.monotonic()+15
                for i in range(capacity):
                    long["start"] = f"WAVE{wave}{i:07d}"
                    while True:
                        conn, res = send(port, "/api/search", long)
                        if res.status != 429:
                            sockets.callback(conn.close)
                            sockets.callback(res.close)
                            break
                        res.read()
                        conn.close()
                        assert wave and time.monotonic() < deadline, "capacity did not recover"
                        time.sleep(0.02)
                    assert res.status == 200
                    first = json.loads(res.readline())
                    assert first["scanned"] == 0 and first["next"] == long["start"]
                call(port, "/api/search", MERCHANT, status=429)
                result = json.loads(call(port, "/api/inspect", dict(party=party, seed=MERCHANT["start"])))
                assert len(result["players"]) == 4
        print("Default capacity: two waves of 96 active searches, 97th refused, inspect responsive")


def check_slices():
    alphabet = "0123456789ABCDEFGHJKLMNPQRSTUVWXYZ"
    def number(code):
        return sum(alphabet.index(c) * 34**i for i, c in enumerate(code[::-1]))
    for cpu, wall, reason in [(1, 20000, "cpu_slice"), (10000, 1, "wall_slice")]:
        with server("serve", "--slice-cpu-ms", str(cpu), "--slice-wall-ms", str(wall),
                    *(["--threads", "1"] if cpu == 1 else [])) as port:
            policy = json.loads(call(port,"/api/catalog"))["service"]
            assert policy["max_budget"] == 50_000_000 and policy["auto_ms"] == 600_000
            assert not policy["gpu_available"]
            q = dict(MERCHANT, limit=10, budget=2_000_000, compact=True, start="ZZZZZZZZZZZZ")
            q["filter"] = dict(q["filter"], min=3)
            for _ in range(3):
                parts = search(port, q)
                start, end = parts[0], parts[-1]
                assert start["start"] == start["next"] == q["start"] and not start["done"]
                assert end["done"] and end["stop_reason"] == reason, end
                assert 0 < end["scanned"] < q["budget"] and end["found"] == 0
                assert number(end["next"]) == (number(q["start"]) + end["scanned"]) % 34**12
                assert start["estimated_seeds"] == end["estimated_seeds"] > 0
                assert end["cpu_ms"] >= 0 and end["milliseconds"] >= 1
                if cpu == 1:
                    assert end["cpu_ms"] >= cpu
                assert end["tier_hint"] == "gpu_reserved"
                q["start"] = end["next"]
            single = search(port, dict(q, budget=1))[-1]
            assert single["stop_reason"] == "budget" and single["scanned"] == 1
    print("CPU and wall slices, wraparound, repeated continuation and GPU advisory passed")


def main():
    if not __debug__:
        raise RuntimeError("Disable Python optimization to run service assertions.")
    refused = subprocess.run([EXE, "serve", "--origin", SITE, "--simulate-eight", "--port", "0"],
                             capture_output=True, timeout=10)
    assert refused.returncode != 0
    lobby = dict(MERCHANT["party"], players=["Fool"]*8)
    eight = dict(seed=MERCHANT["start"], party=lobby)
    with server("--no-browser") as port:
        call(port, "/api/inspect", eight, status=400)
        call(port, "/", host=HOST, status=403)
        call(port, "/", origin=SITE, status=403)
        record = search(port, MERCHANT)[-1]
        assert "estimated_seeds" not in record and "stop_reason" not in record
        desktop = record["results"]
        assert len(desktop) == 1 and "simulation" not in desktop[0]
    with server("serve", "--origin", SITE, "--capacity", "1", "--threads", "1",
                "--max-budget", "10000000", "--max-results", "10") as port:
        cfg = {"host": HOST, "origin": SITE}
        call(port, "/api/catalog", status=403)
        call(port, "/api/catalog", host=HOST, origin="https://elsewhere.test", status=403)
        cat = json.loads(call(port, "/api/catalog", **cfg))
        assert cat["version"] == "0.115.0" and cat["detected"] is None
        assert cat["detailed_rewards"] and cat["data"]["merchant"] and cat["data"]["card_unlocks"]
        assert cat["service"] == dict(threads=1, capacity=1, max_budget=10000000,
                                      max_results=10, simulate_eight=False, slice_cpu_ms=5000,
                                      slice_wall_ms=20000, auto_ms=600000, gpu_available=False)
        call(port, "/api/inspect", eight, **cfg, status=400)
        call(port, "/api/search", MERCHANT, **cfg, status=403, header=False)
        for q in (dict(MERCHANT, workers=1), dict(MERCHANT, budget=10000001), dict(MERCHANT, limit=11)):
            for cursor, fresh in [("",False), ("",True), (MERCHANT["start"],False)]:
                call(port, "/api/search", dict(q,start=cursor,fresh=fresh), **cfg, status=400)
        normal = search(port, MERCHANT, **cfg)[-1]
        assert normal["results"] == desktop and "first_queue_us" not in normal
        assert normal["stop_reason"] == "limit" and normal["tier_hint"] == "cpu"
        # A large, valid store query holds the only slot until the client cancels.
        long = dict(MERCHANT, limit=10, budget=10000000)
        long["filter"] = dict(long["filter"], min=3)
        conn, res = send(port, "/api/search", long, **cfg)
        assert res.status == 200 and json.loads(res.readline())["scanned"] == 0
        for cursor, fresh in [("",False), ("",True), (normal["next"],False)]:
            call(port, "/api/search", dict(MERCHANT,start=cursor,fresh=fresh), **cfg, status=429)
        one = dict(seed=MERCHANT["start"], party=MERCHANT["party"])
        assert json.loads(call(port, "/api/inspect", one, **cfg)) == desktop[0]
        res.close()
        conn.close()
        deadline = time.monotonic()+5
        while time.monotonic() < deadline:
            conn, check = send(port, "/api/search", MERCHANT, **cfg)
            body = check.read()
            conn.close()
            if check.status == 200:
                assert json.loads(body.splitlines()[-1])["results"] == desktop
                break
            assert check.status == 429
            time.sleep(0.03)
        else:
            raise AssertionError("slot was not released on disconnect")
        check_compact(port, desktop[0], cfg)
    with server("serve", "--simulate-eight", "--default-version", "0.111.1") as port:
        assert json.loads(call(port, "/api/catalog"))["version"] == "0.111.1"
        assert json.loads(call(port, "/api/catalog?version=0.115.0"))["detailed_rewards"]
        result = json.loads(call(port, "/api/inspect", eight))
        assert len(result["players"]) == 8 and result["simulation"]
        for n in [0,5,7,9]:
            bad = dict(eight, party=dict(lobby, players=["Fool"]*n))
            call(port, "/api/inspect", bad, status=400)
        q = dict(party=lobby, start=MERCHANT["start"], budget=1, limit=1,
                 filter=dict(kind="opening", value=result["players"][7]["offer"][0], who=8))
        last = search(port, q)[-1]
        assert last["simulation"] and last["results"] == [result]
        assert last["total_queue_us"] >= last["first_queue_us"] >= 0
    print("Service tests passed: isolation, eight-seat opt-in, host, origin, limits, overflow and cancellation")
    check_slices()
    if "--full-capacity" in sys.argv[2:]:
        capacity_check()
    if "--proxy" in sys.argv[2:]:
        check_proxy()


if __name__ == "__main__":
    main()
