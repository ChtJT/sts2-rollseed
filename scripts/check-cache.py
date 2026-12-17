"""Loopback-only cache, flight sharing, cancellation and persistence checks."""
import argparse
import concurrent.futures
import contextlib
import gzip
import http.client
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile
import threading
import time

PARTY = dict(version="0.115.0", players=["Ironclad", "Silent", "Silent"])
SEED = "CX79FHSKHB1L"
AREA = dict(kind="map", value="Overgrowth")
QUERY = dict(party=PARTY, start=SEED, filter=AREA, limit=10, budget=500, compact=True)


@contextlib.contextmanager
def service(*flags):
    with subprocess.Popen([exe, "serve", "--port", "0", *flags], stdout=subprocess.PIPE) as proc:
        try:
            banner = proc.stdout.readline().decode("utf-8", errors="replace")
            port = int(re.search(r"http://127\.0\.0\.1:(\d+)", banner)[1])
            yield port, proc
        finally:
            proc.terminate()
            proc.wait(timeout=10)


def metrics(proc):
    path = Path(f"/proc/{proc.pid}")
    if not path.exists():
        return 0, 0
    stat = (path / "stat").read_text().split()
    cpu = sum(map(int, stat[13:15])) / os.sysconf("SC_CLK_TCK")
    peak = int(re.search(r"VmHWM:\s+(\d+)", (path / "status").read_text())[1]) / 1024
    return cpu, peak


def open_stream(port, query, path="/api/search", compressed=False, status=200):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    conn.request("POST", path, json.dumps(query), {
        "Content-Type": "application/json", "X-SpireLens": "1",
        "Accept-Encoding": "br, gzip" if compressed else "identity"
    })
    response = conn.getresponse()
    assert response.status == status, (response.status, response.read()[:200])
    return conn, response


def finish(conn, response):
    with contextlib.closing(conn), contextlib.closing(response):
        raw = response.read()
        if response.getheader("Content-Encoding") == "gzip":
            raw = gzip.decompress(raw)
        assert raw.endswith(b"\n")
        rows = [json.loads(line) for line in raw.splitlines()]
        assert rows[-1]["done"]
        assert rows[-1]["found"] == sum(len(row["results"]) for row in rows)
        assert all(row["start"] == rows[0]["start"] for row in rows)
        return rows


def search(port, query, source=None, compressed=False):
    conn, response = open_stream(port, query, compressed=compressed)
    if source:
        assert response.getheader("X-Spirelens-Search") == source
    return finish(conn, response)


def details(port, party, seed, state=None):
    conn, response = open_stream(port, dict(party=party, seed=seed), "/api/inspect", compressed=True)
    with contextlib.closing(conn):
        assert response.getheader("X-Spirelens-Inspect") == state
        body = response.read()
        return json.loads(gzip.decompress(body) if response.getheader("Content-Encoding") else body)


def hits(rows):
    return [r["seed"] for row in rows for r in row["results"]]


def functional(mb):
    with service("--cache-mb", "0") as (port, _):
        for _ in range(2):
            out = search(port, dict(QUERY,start=""), "direct")
            assert out[-1]["scanned"] >= 10 and not out[0].get("cached")
        assert details(port,PARTY,SEED)["seed"] == SEED
    with service("--cache-mb", str(mb)) as (port, proc):
        original = details(port,PARTY,SEED,"miss")
        assert details(port,PARTY," " + SEED.lower().replace("1","i") + " ","hit") == original
        values = [dict(PARTY, version="0.113.1"), dict(PARTY, players=["Silent","Ironclad","Silent"]),
                  dict(PARTY,ascension=10), dict(PARTY,card_unlocks=[0,3,3]), dict(PARTY,shop_after=0),
                  dict(PARTY,picks=["silken_tress","",""])]
        for p in values:
            details(port,p,SEED,"miss")
        invalid = dict(QUERY, party=dict(PARTY,picks=["","","",""]))
        conn, res = open_stream(port,invalid,status=400)
        assert json.load(res)["error"]
        conn.close()
        explicit = search(port,QUERY,"direct")
        want = hits(explicit)
        assert len(want) == 10 and want[0] == SEED
        assert search(port, QUERY)[-1]["next"] == explicit[-1]["next"]
        # Full and compact responses share seeds, rendered for each request.
        first = dict(QUERY,start="",limit=3)
        for i in range(3):
            hot = search(port,dict(first,compact=i!=0),"leader",compressed=i==0)
            assert len(hot)==1 and hot[0]["cached"]==3
            assert hot[0]["scanned"]==0 and hot[0]["start"]==hot[0]["next"]
            assert hits(hot)==want[3*i:3*i+3]
            if not i:
                assert hot[0]["results"][0]==original
        for p in values[:-1]:
            assert not search(port,dict(first,party=p,budget=1))[0].get("cached")
        assert not search(port,dict(first,fresh=True),"direct")[0].get("cached")
        again=search(port,dict(first,start=explicit[-1]["next"]),"direct")
        assert again[0]["start"]==explicit[-1]["next"] and not again[0].get("cached")
        assert set(hits(again)).isdisjoint(want)
        # Sorted AND children can reuse the pool. Changing the queue semantics cannot.
        static = dict(kind="eventstatic",value="UnrestSite",**{"from":4,"to":4})
        combine=lambda rules:dict(QUERY,budget=1,limit=1,filter=dict(kind="all",children=rules))
        assert hits(search(port,combine([AREA,static])))==[SEED]
        assert hits(search(port,dict(combine([static,AREA]),start="")))==[SEED]
        assert not search(port,dict(combine([dict(static,kind="event"),AREA]),start=""))[0].get("cached")
        partial=search(port,dict(combine([AREA,static]),start="",limit=2))
        assert partial[0]["cached"]==1 and not partial[0]["done"]
        assert partial[-1]["scanned"]==1 and hits(partial)[0]==SEED
        # A costly query with no hit must not poison subsequent requests.
        miss=dict(QUERY,budget=1,limit=1,filter=dict(kind="map",value="Underdocks"))
        assert not hits(search(port,miss))
        assert not search(port,dict(miss,start=""))[0].get("cached")
        print(json.dumps(dict(test="identity/rotation/partial/fresh/inspect",peak_mib=metrics(proc)[1])))


def programs(mb):
    """A score, an ordering of picks, and a detail view must never cross keys."""
    from copy import deepcopy
    example = Path(__file__).resolve().parents[1] / "examples" / "phase-b.json"
    q = json.loads(example.read_text(encoding="utf-8"))
    seed, spec = q["start"], q["spec"]

    def inspect(port, query, state):
        conn, response = open_stream(port, query, "/api/inspect", compressed=True)
        with contextlib.closing(conn):
            assert response.getheader("X-Spirelens-Inspect") == state
            body = response.read()
            return json.loads(gzip.decompress(body) if response.getheader("Content-Encoding") else body)

    def reject(port, query, path="/api/search"):
        conn, res = open_stream(port, query, path, status=400)
        with contextlib.closing(conn):
            assert json.load(res)["error"]

    with service("--cache-mb", str(mb)) as (port, _):
        explicit = search(port, q, "direct", True)
        assert hits(explicit) == [seed]
        hit = explicit[-1]["results"][0]
        assert hit["compact"] and "explain" not in hit and "effects" not in hit["players"][0]
        assert hit["score"] == 5 and hit["scenario"] == 2 and hit["bonus"]["hits"] == [0]
        first = dict(q, start="")
        reused = search(port, first, "leader")[0]
        assert reused["cached"] == 1 and reused["results"] == [hit]
        assert reused["start"] == reused["next"] and reused["scanned"] == 0
        assert not search(port, dict(first, budget=1, fresh=True), "direct")[0].get("cached")
        assert not search(port, dict(q, start=explicit[-1]["next"]), "direct")[0].get("cached")

        iq = dict(seed=seed, spec=spec)
        original = inspect(port, iq, "miss")
        assert original["matched"] and original["score"] == 5 and original["scenario"] == 2
        assert original["explain"]["witnesses"] and original["players"][0]["effects"]
        assert inspect(port, iq, "hit") == original
        plain = dict(seed=seed, party=spec["party"])
        assert "effects" not in inspect(port, plain, "miss")["players"][0]
        assert "effects" in inspect(port, dict(plain, details=True), "miss")["players"][0]
        assert "effects" not in inspect(port, plain, "hit")["players"][0]

        for score, scene in ((4, 2), (5, 1)):
            changed = deepcopy(q)
            changed["spec"]["root"]["children"][1]["weight"] = score
            if scene == 1:
                changed["spec"]["scenarios"].reverse()
            assert not search(port, dict(changed, start="", budget=1))[0].get("cached")
            row = search(port, changed, "direct")[-1]["results"][0]
            probe = inspect(port, dict(iq, spec=changed["spec"]), "miss")
            assert (row["score"], row["scenario"]) == (score, scene)
            assert (probe["score"], probe["scenario"]) == (score, scene)
        assert inspect(port, iq, "hit") == original

        reject(port, dict(q, filter=AREA))
        reject(port, dict(q, party=PARTY))
        reject(port, dict(iq, party=PARTY), "/api/inspect")
        reject(port, dict(q, start=explicit[-1]["next"], budget=100000001))
        reject(port, dict(q, spec=dict(spec, scenarios=spec["scenarios"] * 3)))
        reject(port, dict(q, spec=dict(spec, schema=3)))
        deep = spec["root"]
        for _ in range(11):
            deep = dict(op="not", children=[deep])
        reject(port, dict(q, spec=dict(spec, root=deep)))
        big = dict(op="any", children=[dict(card="map", slots=dict(value=dict(all=["Overgrowth"])))] * 100)
        reject(port, dict(q, spec=dict(spec, root=big)))
        assert inspect(port, iq, "hit") == original

    with service("--cache-mb", "0") as (port, _):
        assert search(port, q, "direct")[-1]["results"] == [hit]
        assert inspect(port, iq, None) == original
    print(json.dumps(dict(test="spec/compact/ranking/cache/limits", passed=True)))


def persistence():
    with tempfile.TemporaryDirectory(prefix="spirelens-cache-") as temp:
        f=Path(temp)/"seeds.jsonl"
        flags=("--cache-mb","1","--cache-file",str(f))
        with service(*flags) as (port,_):
            known=hits(search(port,QUERY))
            deadline=time.monotonic()+5
            while not f.exists() and time.monotonic()<deadline:
                time.sleep(.02)
            valid=f.read_bytes()
            assert len(valid)<=1024*1024 and b"Ironclad" not in valid and SEED.encode() in valid
            if os.name=="posix":
                assert f.stat().st_mode & 0o077 == 0
            assert list(Path(temp).iterdir())==[f]
        with service(*flags) as (port,_):
            out=search(port,dict(QUERY,start=""))
            assert out[0]["cached"]==10 and hits(out)==known
        for broken in (b"broken", valid[:-3], valid.replace(SEED.encode(),b"000000000000"),
                       valid.replace(b'"schema":1',b'"schema":0'), b"x"*(1024*1024+1)):
            f.write_bytes(broken)
            with service(*flags) as (port,_):
                assert not search(port,dict(QUERY,start="",budget=1))[0].get("cached")
        missing=Path(temp)/"missing"/"seeds.jsonl"
        targets=[missing]
        if os.name=="posix":
            link=Path(temp)/"link"
            link.symlink_to(f)
            targets.append(link)
        sentinel=b"preserve this unrelated file"
        f.write_bytes(sentinel)
        for dest in targets:
            with service(*flags[:-1],str(dest)) as (port,_):
                assert hits(search(port,QUERY))==known
                time.sleep(.05)
                assert search(port,dict(QUERY,start=""))[0]["cached"]==10
            assert not missing.exists() and f.read_bytes()==sentinel
            if dest!=missing:
                assert dest.is_symlink()
        print(json.dumps(dict(test="restart/corruption/incompatible/oversize/write-failure",file_bytes=len(valid))))


def long_query(port):
    # Exact, real hit outside our random scan window. A slow conjunction with
    # no cheap gate keeps an otherwise identical cohort in flight long enough.
    party = dict(PARTY, players=PARTY["players"]+["Defect","Regent","Necrobinder","Fool","Fool"])
    run = details(port,party,SEED,"miss")
    children = []
    for slot,p in enumerate(run["players"],1):
        for j,card in enumerate(p["merchant"]["cards"]):
            children.append({"kind":"shopcard","from":j+1,"to":j+1,"value":card["id"],"who":slot})
    q = dict(QUERY,party=party,filter=dict(kind="all",children=children))
    assert hits(search(port,dict(q,budget=1))) == [SEED]
    return dict(q,start="",budget=50_000_000)


def flights(rooms, threads, mb):
    with service("--cache-mb",str(mb),"--simulate-eight","--capacity",str(max(rooms,104)),
                 "--threads",str(threads),"--slice-cpu-ms","3000","--slice-wall-ms","8000") as (port,proc):
        query=long_query(port)
        ready=threading.Barrier(rooms,timeout=15)
        def one(index):
            ready.wait()
            before=time.perf_counter()
            conn,res=open_stream(port,query,compressed=bool(index%2))
            mode=res.getheader("X-Spirelens-Search")
            rows=finish(conn,res)
            return mode, rows, time.perf_counter()-before
        cpu,_=metrics(proc)
        start=time.perf_counter()
        with concurrent.futures.ThreadPoolExecutor(max_workers=rooms) as pool:
            results=list(pool.map(one,range(rooms)))
        elapsed=time.perf_counter()-start
        after,peak=metrics(proc)
        leaders=sum(item[0]=="leader" for item in results)
        followers=sum(item[0]=="joined" for item in results)
        assert (leaders,followers)==(1,rooms-1),(leaders,followers)
        reference=results[0][1]
        assert reference[0]["cached"]==1 and hits(reference)[0]==SEED
        assert len(reference)>=3 and reference[-1]["scanned"]>0
        assert all(item[1]==reference for item in results)
        print(json.dumps(dict(test="singleflight",rooms=rooms,leaders=leaders,joined=followers,
                              elapsed_s=round(elapsed,4),cpu_s=round(after-cpu,3),peak_mib=round(peak,2),
                              scanned_once=reference[-1]["scanned"],frames=len(reference))))
        # Fill the simple pool, then record 100 small independent requests
        # so timings measure reuse separately from coalesced work.
        warm = dict(QUERY,party=query["party"])
        assert len(hits(search(port,warm)))==10
        latency=[]
        for _ in range(rooms):
            start=time.perf_counter()
            rows=search(port,dict(warm,start=""),compressed=True)
            latency.append((time.perf_counter()-start)*1000)
            assert len(rows)==1 and rows[0]["cached"]==10 and rows[0]["scanned"]==0
        print(json.dumps(dict(test="hot",requests=rooms,hits=rooms*10,median_ms=round(statistics.median(latency),3),
                              p95_ms=round(sorted(latency)[(rooms*95-1)//100],3),peak_mib=round(metrics(proc)[1],2))))


def cancellation(mb):
    with service("--cache-mb",str(mb),"--simulate-eight","--capacity","3",
                 "--threads","1","--slice-cpu-ms","2400") as (port,proc):
        query=long_query(port)
        leader,lr=open_stream(port,query)
        first=json.loads(lr.readline())
        second=json.loads(lr.readline())
        assert second["scanned"]>0 and not second["done"]
        follower,fr=open_stream(port,query)
        assert fr.getheader("X-Spirelens-Search")=="joined"
        assert json.loads(fr.readline())==first and json.loads(fr.readline())==second
        lr.close()
        leader.close()
        following=json.loads(fr.readline())
        assert following["scanned"]>second["scanned"]
        fr.close()
        follower.close()
        # Leave no readers and check that CPU consumption stops well before
        # the slice deadline. The next request must create a new producer.
        time.sleep(.2)
        cpu=metrics(proc)[0]
        time.sleep(.3)
        assert metrics(proc)[0]-cpu<.12
        after,ar=open_stream(port,query)
        assert ar.getheader("X-Spirelens-Search")=="leader"
        assert json.loads(ar.readline())["start"]!=first["start"]
        ar.close()
        after.close()
        print(json.dumps(dict(test="late-join/leader-disconnect/all-disconnect",passed=True)))


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("--rooms",type=int,default=8)
    parser.add_argument("--threads",type=int,default=1)
    parser.add_argument("--cache-mb",type=int,default=64)
    args=parser.parse_args()
    if not __debug__ or not 1<=args.rooms<=128 or not 1<=args.cache_mb<=128:
        parser.error("Enable assertions. Choose 1–128 rooms and 1–128 MiB.")
    exe=str(args.program.resolve())
    functional(args.cache_mb)
    programs(args.cache_mb)
    persistence()
    flights(args.rooms,args.threads,args.cache_mb)
    cancellation(args.cache_mb)
