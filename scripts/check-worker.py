"""Compare an explicit local worker with independent CPU results and test faults."""
import argparse
import json
from pathlib import Path
import os
import random
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BASE = json.loads((ROOT / "examples/rare.json").read_text(encoding="utf-8"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("worker", type=Path)
    parser.add_argument("--faults", action="store_true", help="POSIX only, run with the CPU reference worker")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable Python assertions")
    exe, worker = map(lambda p: str(p.resolve()), (args.program, args.worker))

    def scan(req, path=None, verify=True, fail=False):
        cmd = [exe, "search", "-"]
        if path:
            cmd += ["--gpu-worker", str(path)]
            if verify:
                cmd += ["--verify-gpu"]
        output = subprocess.run(cmd, input=json.dumps(req), capture_output=True,
                                encoding="utf-8", timeout=35)
        if fail:
            assert output.returncode and output.stderr, output
            assert not any(json.loads(line)["done"] for line in output.stdout.splitlines())
            return output.stderr
        assert not output.returncode, output.stderr
        rows = [json.loads(line) for line in output.stdout.splitlines()]
        assert rows[0]["scanned"] == 0 and rows[-1]["done"]
        assert sum(r["done"] for r in rows) == 1
        hits = [h for row in rows for h in row["results"]]
        final = rows[-1]
        assert len(hits) == final["found"]
        return (hits, final["start"], final["next"], final["scanned"]), output.stderr

    party = BASE["party"]
    opening = dict(kind="opening", value="silken_tress", who=2)
    query = dict(party=party, filter=opening, start="ZZZZZZZZZZYY",
                 budget=3001, limit=90, compact=True, workers=1)
    reqs = [BASE, dict(BASE, start="000142NHK000", budget=1_000_000),
            query, dict(query, start="000000000000", budget=32),
            dict(query, start="000000000000", budget=33),
            dict(query, start="000000000000", budget=31),
            dict(query, party=dict(party, version="0.113.1"), limit=30, compact=False),
            dict(query, filter=dict(kind="map",value="Overgrowth"), budget=5),
            dict(query, filter=dict(kind="all",children=[opening,dict(kind="eventstatic",value="UnrestSite",to=7)])),
            dict(query, filter=dict(kind="all",children=BASE["filter"]["children"][4:8]),budget=30000)]
    # The worker can reject a different first act. Coordinates and room
    # rolls must always be verified on CPU, including the materialized path.
    path_query=json.loads((ROOT / "examples/phase-c.json").read_text(encoding="utf-8"))
    path_query["spec"]["root"]["children"].append(dict(card="map", slots=dict(value=dict(all=["Underdocks"]))))
    reqs.extend([dict(path_query, compact=True, budget=512, limit=12), dict(path_query, compact=False)])
    # Stock IDs differ by seat and build. Derive each target from an actual
    # reference inspection, including two conditions on the same bag.
    rng = random.Random(701)
    for version in ("0.113.1", "0.115.0"):
        for seats in (1,2,3,4):
            p = dict(version=version, players=party["players"][:seats])
            code = "CX79FHSKHB1L"
            result = subprocess.check_output([exe,"inspect","-"], input=json.dumps(dict(party=p, seed=code)), encoding="utf-8")
            player = json.loads(result)["players"][-1]
            for a,b in ((1,1),(2,2),(3,3),(2,3),(1,2),(1,3)):
                reqs.append(dict(query, party=p, start=code,budget=1353, filter=dict(
                    kind="shop",who=seats,value=player["bags"]["Shop"][rng.randint(a,b)-1],
                    **{"from":a,"to":b})))
            rules = [dict(kind="shoprelic",who=seats,value=v["id"],to=i+1)
                     for i,v in enumerate(player["merchant"]["relics"])]
            reqs.append(dict(query, party=p,start=code,filter=dict(kind="all",children=rules)))
    for i, q in enumerate(reqs):
        expected=scan(q)[0]
        actual, diagnostic=scan(q,worker)
        assert not diagnostic and expected==actual,(i,q,diagnostic)
        if i==1:
            assert actual[0][0]["seed"]=="000142NHL27R" and actual[2]=="000142NHL27S"
    print(f"Worker parity passed: {len(reqs)} queries, exact results, split blocks, anchors and cursors")

    unsupported=dict(query,filter=dict(kind="not",children=[opening]))
    assert "GPU" in scan(unsupported,worker,fail=True)
    assert scan(unsupported,worker,False)[0]==scan(unsupported)[0]
    assert scan(query,worker+".missing",False)[0]==scan(query)[0]
    for argv in (["inspect","-","--gpu-worker",worker],["serve","--gpu-worker",worker],
                 ["search","-","--verify-gpu"],["serve","search","-","--gpu-worker",worker]):
        assert subprocess.run([exe]+argv,input="{}",text=True,capture_output=True,timeout=3).returncode!=0
    if not args.faults:
        return
    if os.name!="posix":
        parser.error("Fault injection uses a temporary POSIX executable.")
    with tempfile.TemporaryDirectory() as folder:
        def broken(mode):
            stub=Path(folder)/("worker "+mode)
            stub.write_text("#!/usr/bin/env python3\n"+f"mode={mode!r}\nworker={worker!r}\n"+PROXY, encoding="utf-8")
            stub.chmod(0o700)
            return stub
        expected=scan(query)[0]
        for mode in ["exit","badid","truncated","overflow","empty","all","slow"]:
            path=broken(mode)
            if mode!="slow":
                assert scan(query,path,fail=True)
            if mode=="empty":
                # Structurally valid omissions are detected by strict mode.
                continue
            then=time.monotonic()
            actual,diagnostic=scan(query,path,False)
            assert actual==expected, mode
            if mode!="all":
                assert "CPU" in diagnostic,mode
            if mode=="slow":
                assert 4 < time.monotonic()-then < 12
    print("Worker faults passed: malformed frame, truncation, omissions, false positives, exit, timeout, CPU retry")


PROXY = """
import struct, subprocess, sys, time
for i in range(3):
    packet = sys.stdin.buffer.read(256)
    if len(packet)!=256: break
    reply=subprocess.check_output([worker],input=packet)
    if i:
        if mode=="exit": break
        if mode=="slow": time.sleep(20)
        if mode=="badid": reply=reply[:4]+bytes(4)+reply[8:]
        if mode=="truncated": sys.stdout.buffer.write(reply[:-2]); break
        if mode=="overflow": reply=reply[:8]+bytes([255])*4+reply[12:]
        if mode=="empty": reply=reply[:16]+bytes(len(reply)-16)
        if mode=="all":
            n=struct.unpack_from("<I",reply,8)[0]
            reply=reply[:16]+((1<<n)-1).to_bytes((n+31)//32*4,"little")
    sys.stdout.buffer.write(reply)
    sys.stdout.buffer.flush()
"""
if __name__=="__main__":
    main()
