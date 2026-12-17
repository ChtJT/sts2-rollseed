"""Time fixed, bounded prefixes of examples/rare.json over isolated loopback HTTP."""
import argparse
import contextlib
import http.client
import json
from pathlib import Path
import re
import statistics
import subprocess
import time


def measure(port, query):
    start = time.monotonic()
    with contextlib.closing(http.client.HTTPConnection("127.0.0.1", port, timeout=40)) as conn:
        conn.request("POST", "/api/search", json.dumps(query),
                     {"Content-Type":"application/json", "X-SpireLens":"1"})
        res = conn.getresponse()
        assert res.status == 200, (res.status, res.read()[:180])
        rows = [json.loads(line) for line in res]
    elapsed = time.monotonic() - start
    last = rows[-1]
    assert last["done"] and last["start"] == query["start"] and not rows[0].get("cached")
    assert last["stop_reason"] == "budget" and last["scanned"] == query["budget"]
    assert not last["found"] and not any(r["results"] for r in rows)
    return elapsed, last


def bench(binary, query, threads, repeats, baseline):
    args = [str(binary.resolve()), "serve", "--port", "0", "--threads", str(threads)]
    if not baseline:
        args += ["--cache-mb", "0"]
    with subprocess.Popen(args, stdout=subprocess.PIPE) as proc:
        try:
            port = int(re.search(rb"http://127\.0\.0\.1:(\d+)", proc.stdout.readline())[1])
            # Touch the catalog and initialize the lookup tables before timing.
            measure(port, dict(query, budget=10000))
            samples = [measure(port, query) for _ in range(repeats)]
        finally:
            proc.terminate()
            proc.wait(timeout=10)
    seconds = statistics.median(s for s, _ in samples)
    assert len({r["next"] for _, r in samples}) == 1
    return dict(version=query["party"]["version"], threads=threads, repeats=repeats,
                scanned=query["budget"], hits=0, next=samples[0][1]["next"],
                median_seconds=round(seconds, 6),
                median_cpu_ms=statistics.median(r["cpu_ms"] for _, r in samples),
                seeds_per_second=round(query["budget"]/seconds))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("--threads", type=int, choices=range(1, 33), default=1)
    parser.add_argument("--repeats", type=int, choices=range(1, 10), default=3)
    parser.add_argument("--baseline", action="store_true", help="Run a v1.1 binary without --cache-mb")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Enable assertions.")
    example = Path(__file__).resolve().parents[1] / "examples" / "rare.json"
    request = json.loads(example.read_text(encoding="utf-8"))
    assert request["budget"] == 10_000_000 and request["start"] == "000000000000"
    print(json.dumps(bench(args.program, request, args.threads, args.repeats, args.baseline)))
