"""Exercise a temporary SpireLens process on 127.0.0.1 only.

Every simulated room posts a different 8-seat query, with a known hit inside
its own seed interval. No network target, game files or personal data required.
"""
import argparse
import concurrent.futures
import contextlib
import http.client
import json
import math
import os
from pathlib import Path
import re
import socket
import ssl
import statistics
import subprocess
import tempfile
import threading
import time
import zlib


ALPHABET = "0123456789ABCDEFGHJKLMNPQRSTUVWXYZ"
HEROES = ["Ironclad", "Silent", "Defect", "Necrobinder", "Regent", "Fool"]
HEADERS = {"Content-Type": "application/json", "X-SpireLens": "1"}
BASE_MODES = ["mixed", "preferences", "shops", "blend"]
ROUTE_MODES = ["card_shop_event", "card_later_event", "shop_event"]


def code(index):
    chars = []
    for _ in range(12):
        index, pos = divmod(index, len(ALPHABET))
        chars.append(ALPHABET[pos])
    return "".join(reversed(chars))


def get(port, path, body=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    try:
        data = None if body is None else json.dumps(body).encode()
        conn.request("GET" if body is None else "POST", path, data, HEADERS)
        response = conn.getresponse()
        obj = json.load(response)
        if response.status != 200:
            raise ValueError(str(obj))
        return obj
    finally:
        conn.close()


def condition(kind, value, who=0, index=1, **extra):
    return dict(kind=kind, value=value, who=who, **{"from": index}, to=index, **extra)


def stock(kind, items, seat, index):
    item = items[index]
    rule = condition(kind, item["id"], seat, index+1, max_price=item["cost"])
    if item["sale"]:
        rule["on_sale"] = True
    return rule


def mixed(run):
    """80 positive player conditions AND seven team conditions."""
    rules = []
    for seat, player in enumerate(run["players"], 1):
        fights = player["fights"]
        shop = player["merchant"]
        rules.extend([
            condition("opening", player["offer"][0], seat),
            condition("card", fights[0]["cards"][0], seat),
            condition("card", fights[1]["cards"][1], seat, 2),
            condition("potion", fights[0].get("potion_id", "no"), seat),
            condition("gold", str(fights[1]["gold"]), seat, 2),
            condition("relic", player["bags"]["Common"][0], seat),
            condition("shop", player["bags"]["Shop"][0], seat),
            stock("shopcard", shop["cards"], seat, 2),
            stock("shoprelic", shop["relics"], seat, 1),
            stock("shoppotion", shop["potions"], seat, 0),
        ])
    a = run["acts"][0]
    rules.extend([condition("map", a["map"]), condition("boss", a["bosses"][0]),
                  condition("ancient", run["acts"][1]["ancient"], act=2),
                  condition("event", a["events"][0]), condition("elite", a["elites"][0]),
                  condition("enemy", a["enemies"][0]), condition("chest", run["chests"][0][0])])
    return {"kind": "all", "children": rules}


def shops(run):
    """OR between seats, AND inside each seat. A miss must visit every store."""
    groups = []
    for seat, player in enumerate(run["players"], 1):
        shop = player["merchant"]
        rules = [stock("shopcard", shop["cards"], seat, k) for k in range(7)]
        rules.extend([stock("shoprelic", shop["relics"], seat, k) for k in range(2)])
        rules.append(stock("shoppotion", shop["potions"], seat, 0))
        groups.append({"kind": "all", "children": rules})
    return {"kind": "any", "children": groups}


def route(run, mode):
    """No opening or map. Ten goals per seat plus one shared event.

    Require a particular normal reward within three fights if requested.
    The first two modes then require a particular relic either in the first
    store or in one of the next two stores. The last mode has no card gate.
    Each seat also has an OR list of alternative shop-only relics.
    """
    rules = []
    for seat, player in enumerate(run["players"], 1):
        bag = player["bags"]["Shop"]
        shop = player["merchant"]["relics"]
        need_card = mode != "shop_event"
        if need_card:
            card = player["fights"][2]["cards"][0]
            rules.append(dict(condition("card", card, seat), to=3))
        if mode == "card_later_event":
            rules.append(dict(condition("shop", bag[1], seat, 2), to=3))
        else:
            rules.append(dict(condition("shoprelic", shop[0]["id"], seat), to=2))
        alternatives = [condition("shoprelic", name, seat, 3) for name in bag[:8 if need_card else 9]]
        assert alternatives[0]["value"] == shop[2]["id"]
        rules.append(dict(kind="any", children=alternatives))
    rules.append(dict(condition("event", run["acts"][0]["events"][0]), to=5))
    return dict(kind="all", children=rules)


def preferences(run):
    """Eight lists of ten alternatives. Each player needs one, plus two shared goals."""
    groups = []
    for seat, p in enumerate(run["players"], 1):
        fights, shop = p["fights"], p["merchant"]
        def within(kind, value, to, **kw):
            return dict(condition(kind, value, seat, **kw), to=to)
        options = [
            condition("opening", p["offer"][0], seat),
            condition("opening", p["offer"][2], seat),
            within("card", fights[0]["cards"][0], 3),
            within("card", fights[1]["cards"][1], 3),
            within("potion", shop["potions"][1]["id"], 3),
            within("relic", p["bags"]["Rare"][0], 3, tier="Rare"),
            within("shop", p["bags"]["Shop"][0], 2),
            within("shopcard", shop["cards"][2]["id"], 5),
            within("shoprelic", shop["relics"][0]["id"], 2),
            within("shoppotion", shop["potions"][0]["id"], 3),
        ]
        groups.append({"kind": "any", "children": options})
    groups += [condition("boss", run["acts"][0]["bosses"][0]),
               condition("ancient", run["acts"][1]["ancient"], act=2)]
    return {"kind": "all", "children": groups}


def meets_preferences(hit, target):
    if (hit["acts"][0]["bosses"] != target["acts"][0]["bosses"] or
            hit["acts"][1]["ancient"] != target["acts"][1]["ancient"]):
        return False
    for p, t in zip(hit["players"], target["players"]):
        shop, goal = p["merchant"], t["merchant"]
        cards = {c for f in p["fights"] for c in f["cards"]}
        if not (p["hero"] == t["hero"] and (
                t["offer"][0] in p["offer"] or t["offer"][2] in p["offer"] or
                t["fights"][0]["cards"][0] in cards or t["fights"][1]["cards"][1] in cards or
                goal["potions"][1]["id"] in {b.get("potion_id") for b in p["fights"]} or
                t["bags"]["Rare"][0] in p["bags"]["Rare"][:3] or
                t["bags"]["Shop"][0] in p["bags"]["Shop"][:2] or
                goal["cards"][2]["id"] in {c["id"] for c in shop["cards"][:5]} or
                goal["relics"][0]["id"] in {r["id"] for r in shop["relics"][:2]} or
                goal["potions"][0]["id"] in {b["id"] for b in shop["potions"]})):
            return False
    return True


def scenario(port, number, budget, mode, compact=False, version="0.113.1"):
    # Disjoint intervals with a known interior hit. Only preferences can
    # finish before the anchor, when ten earlier results fill the request.
    if mode == "blend":
        mode = ["mixed", "preferences", "shops", "preferences"][number % 4]
    base = 5_831_259_734_955_100 + number * 101_000_000
    players = [HEROES[(number + i * (1 if number % 2 else 5)) % len(HEROES)] for i in range(8)]
    party = dict(version=version, players=players, ascension=number % 11,
                 card_unlocks=[(number + i) % 4 for i in range(8)],
                 shop_after=3 if mode in ROUTE_MODES else 1 + number % 3)
    anchor = code(base + budget * 3 // 4)
    run = get(port, "/api/inspect", dict(party=party, seed=anchor))
    assert run["simulation"] and [p["hero"] for p in run["players"]] == players
    if mode in ROUTE_MODES:
        filters = route(run, mode)
    else:
        filters = {"mixed": mixed, "shops": shops, "preferences": preferences}[mode](run)
    req = dict(party=party, start=code(base), limit=10, budget=budget, filter=filters)
    if compact:
        req["compact"] = True
    return json.dumps(req, separators=(",", ":")).encode(), base, budget, run, mode


def project(run):
    """Independent projection of a full inspect result for these unbound queries."""
    return dict(version=run["version"], seed=run["seed"], compact=True, simulation=True, groups=[],
        players=[{k:p[k] for k in ("hero","pick","offer","capsule")} for p in run["players"]],
        acts=[{k:a[k] for k in ("map","ancient","bosses")} for a in run["acts"]])


@contextlib.contextmanager
def endpoint(port, nginx):
    """Optional HTTPS check. Ephemeral loopback listener, key and certificate."""
    if not nginx:
        yield port, None
        return
    with tempfile.TemporaryDirectory(prefix="spirelens-") as directory:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            https_port = sock.getsockname()[1]
        subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                        "-keyout", "key.pem", "-out", "cert.pem", "-days", "1",
                        "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1"],
                       check=True, cwd=directory, capture_output=True)
        ctx = ssl.create_default_context(cafile=str(Path(directory) / "cert.pem"))
        config = f"""
daemon off;
worker_processes 1;
pid nginx.pid;
error_log stderr warn;
events {{ worker_connections 1024; }}
http {{
    access_log off;
    client_body_temp_path client;
    proxy_temp_path proxy;
    scgi_temp_path scgi;
    fastcgi_temp_path fastcgi;
    uwsgi_temp_path uwsgi;
    server {{
        listen 127.0.0.1:{https_port} ssl;
        ssl_certificate cert.pem;
        ssl_certificate_key key.pem;
        location / {{
            proxy_pass http://127.0.0.1:{port};
            proxy_http_version 1.1;
            proxy_set_header Host $http_host;
            proxy_set_header Accept-Encoding $http_accept_encoding;
            proxy_set_header Connection "";
            proxy_buffering off;
            proxy_read_timeout 180s;
            proxy_cache off;
            gzip off;
        }}
    }}
}}
"""
        (Path(directory) / "nginx.conf").write_text(config, encoding="ascii")
        proxy = subprocess.Popen([str(nginx.resolve()), "-p", directory + "/", "-e", "stderr",
                                  "-c", "nginx.conf"], cwd=directory)
        try:
            for _ in range(100):
                if proxy.poll() is not None:
                    raise RuntimeError("Nginx startup failed")
                try:
                    with socket.create_connection(("127.0.0.1", https_port), 0.5):
                        break
                except ConnectionRefusedError:
                    time.sleep(0.03)
            else:
                raise RuntimeError("Nginx startup timed out")
            yield https_port, ctx
        finally:
            proxy.terminate()
            proxy.wait(timeout=10)


def decoded_lines(response, lengths):
    encoding = response.getheader("Content-Encoding", "identity")
    assert encoding in ("identity", "gzip")
    decoder = zlib.decompressobj(16 + zlib.MAX_WBITS) if encoding == "gzip" else None
    pending = b""
    while chunk := response.read1(65536):
        lengths[0] += len(chunk)
        data = decoder.decompress(chunk) if decoder else chunk
        lengths[1] += len(data)
        pending += data
        while b"\n" in pending:
            line, pending = pending.split(b"\n", 1)
            yield line
    assert not pending and (not decoder or decoder.eof)


def query(address, sample, gate, compact, gzip):
    body, base, budget, expected, mode = sample
    start = code(base)
    port, tls = address
    conn = (http.client.HTTPSConnection("127.0.0.1", port, timeout=180, context=tls)
            if tls else http.client.HTTPConnection("127.0.0.1", port, timeout=180))
    try:
        # Include TCP and (for HTTPS) the TLS handshake in request latency.
        gate.wait(timeout=20)
        sent = time.perf_counter()
        encoding = "gzip" if gzip else "identity"
        headers = {**HEADERS, "Accept-Encoding": "br, gzip" if gzip else "identity"}
        first = first_slice = first_hit = first_queue = None
        hits = []
        messages = scans = attempts = upload = queue_us = 0
        max_gap = 0
        prev = sent
        lengths = [0, 0]
        request = json.loads(body)
        # This test intentionally exhausts the specified scan interval, even
        # for rare rules. Limit browser-style controls to the actual browser.
        while scans < budget and len(hits) < 10:
            payload = body if not attempts else json.dumps(dict(request, start=code(base+scans),
                budget=budget-scans, limit=10-len(hits)), separators=(",", ":")).encode()
            attempts += 1
            upload += len(payload)
            conn.request("POST", "/api/search", payload, headers)
            response = conn.getresponse()
            if response.status != 200:
                raise ValueError(str(response.status) + " " + response.read().decode()[:150])
            assert response.getheader("Content-Encoding", "identity") == encoding
            if gzip:
                assert "accept-encoding" in response.getheader("Vary","").lower()
            last = None
            previous_hits = len(hits)
            for line in decoded_lines(response, lengths):
                now = time.perf_counter()
                max_gap = max(max_gap, now - prev)
                prev = now
                part = json.loads(line)
                if part.get("error"):
                    raise ValueError(part["error"])
                if first is None:
                    first = now-sent
                if first_slice is None and part["scanned"] > 0:
                    first_slice = now-sent
                assert part["version"] == request["party"]["version"] and part["simulation"]
                assert part["start"] == code(base + scans)
                assert part["next"] == code(base + scans + part["scanned"])
                if last is None:
                    assert part["scanned"] == part["found"] == 0
                else:
                    assert not last["done"] and (part["scanned"] > last["scanned"] or
                        (part["done"] and part["scanned"] == last["scanned"]))
                hits.extend(part["results"])
                if hits and first_hit is None:
                    first_hit = now-sent
                assert part["found"] == len(hits) - previous_hits
                messages += 1
                last = part
            assert last and last["done"] and 1 <= last["scanned"] <= budget - scans
            assert last["total_queue_us"] >= last["first_queue_us"] >= 0
            if first_queue is None:
                first_queue = last["first_queue_us"]
            queue_us += last["total_queue_us"]
            scans += last["scanned"]
            if scans < budget and len(hits) < 10:
                assert last["stop_reason"] in ("cpu_slice", "wall_slice")
        done = time.perf_counter()
        assert scans == budget or len(hits) == 10
        anchor = project(expected) if compact else expected
        checks = []
        if mode == "preferences":
            codes = [r["seed"] for r in hits]
            assert 1 <= len(codes) <= 10 and codes == sorted(set(codes))
            assert start <= codes[0] <= codes[-1] < last["next"]
            if expected["seed"] < last["next"]:
                assert anchor in hits
            if compact:
                # Verify the full matches outside timed work, without running
                # a second inspection workload in parallel with the benchmark.
                checks = [(json.loads(body)["party"], r, expected) for r in hits]
            else:
                assert all(r["simulation"] and len(r["players"]) == 8 and meets_preferences(r, expected)
                           for r in hits)
        else:
            assert hits == [anchor], "missing, duplicated or unexpected hit"
        return dict(mode=mode, sent=sent, done=done, seconds=done-sent, first=first, first_slice=first_slice,
                    max_gap=max_gap, scanned=scans, messages=messages, requests=attempts,
                    first_hit=first_hit, hits=len(hits), wire=lengths[0], raw=lengths[1],
                    first_queue_ms=first_queue/1000, queue_s=queue_us/1e6,
                    upload=upload, checks=checks)
    finally:
        conn.close()


def usage(pid):
    try:
        stats = Path(f"/proc/{pid}/stat").read_text().split(") ")[1].split()
        cpu = (int(stats[11]) + int(stats[12])) / os.sysconf("SC_CLK_TCK")
        info = dict(re.findall(r"^(VmHWM|VmRSS|Threads):\s*(\d+)", Path(f"/proc/{pid}/status").read_text(), re.M))
        return dict(cpu_s=cpu, current_mib=round(int(info["VmRSS"])/1024, 2),
                    descriptors=len(list(Path(f"/proc/{pid}/fd").iterdir())),
                    peak_mib=round(int(info["VmHWM"])/1024, 2), threads=int(info["Threads"]))
    except (OSError, ValueError, AttributeError, IndexError, KeyError):
        return {}


def bench(exe, rooms, budget, modes, workers, nginx, compact, gzip, version, wall, cache_mb):
    cmd = [exe, "serve", "--port", "0", "--simulate-eight", "--capacity", str(max(96, rooms)),
           "--max-budget", str(max(100000, budget))]
    if workers:
        cmd += ["--threads", str(workers)]
    if wall:
        cmd += ["--slice-wall-ms", str(wall)]
    if cache_mb is not None:
        cmd += ["--cache-mb", str(cache_mb)]
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE)
    try:
        hello = proc.stdout.readline().decode("utf8", "replace")
        if not (match := re.search(r"http://127\.0\.0\.1:(\d+)", hello)):
            raise RuntimeError("Unable to start local simulation service")
        port = int(match[1])
        service = get(port, "/api/catalog?version="+version)["service"]
        assert service["simulate_eight"]
        with endpoint(port, nginx) as address:
            for i, mode in enumerate(modes, 1):
                cases = [scenario(port, n, budget, mode, compact, version) for n in range(rooms)]
                run_batch(proc, service, address, cases, budget, mode, i, port, compact, gzip or bool(nginx))
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def run_batch(proc, service, address, cases, budget, mode, batch, port, compact, gzip):
    rooms = len(cases)
    gate = threading.Barrier(rooms)
    print(f"Starting {mode}: {rooms} rooms x 8 seats x {budget} seeds, "
          f"{service['threads']} shared CPU workers", flush=True)
    before = usage(proc.pid)
    errors, ok = [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=rooms) as pool:
        start = time.perf_counter()
        futures = [pool.submit(query, address, sample, gate, compact, gzip) for sample in cases]
        pending = set(futures)
        while pending:
            _, pending = concurrent.futures.wait(pending, timeout=20)
            if pending:
                print("Running", round(time.perf_counter()-start, 1), "s. Pending", len(pending),
                      "Server", usage(proc.pid), flush=True)
        for i, future in enumerate(futures):
            try:
                ok.append(future.result())
            except Exception as err:
                errors.append([i, repr(err)])
    after = usage(proc.pid)
    for row in ok:
        for party, card, expected in row["checks"]:
            details = get(port, "/api/inspect", dict(party=party, seed=card["seed"]))
            assert card == project(details) and meets_preferences(details, expected)
    summary = dict(mode=mode, rooms=rooms, seats=rooms*8, rules_per_seat=10, budget=budget,
                   compact=compact, gzip=gzip, version=cases[0][3]["version"],
                   transport="https-nginx" if address[1] else "http", batch_in_process=batch,
                   finished=len(ok), errors=len(errors), cpu_workers=service["threads"])
    if ok:
        elapsed = max(t["done"] for t in ok) - min(t["sent"] for t in ok)
        spread = max(t["sent"] for t in ok) - min(t["sent"] for t in ok)
        def pct(key, quantile):
            return round(sorted(t[key] for t in ok)[math.ceil(len(ok)*quantile)-1], 4)
        scanned = sum(t["scanned"] for t in ok)
        concurrent_requests = max(sum(t["sent"] <= at["sent"] < t["done"] for t in ok) for at in ok)
        summary.update(scanned=scanned, elapsed_s=round(elapsed, 4), launch_spread_ms=round(spread*1000, 1),
                       requests=sum(t["requests"] for t in ok), max_requests=max(t["requests"] for t in ok),
                       peak_inflight=concurrent_requests, hits=sum(t["hits"] for t in ok),
                       messages=sum(t["messages"] for t in ok), request_bytes=sum(t["upload"] for t in ok),
                       body_bytes=sum(t["wire"] for t in ok), raw_bytes=sum(t["raw"] for t in ok),
                       filled_rooms=sum(t["hits"] == 10 for t in ok),
                       seeds_per_second=round(scanned/elapsed),
                       median_s=round(statistics.median(t["seconds"] for t in ok), 4),
                       p95_s=pct("seconds", .95), slowest_s=pct("seconds", 1),
                       first_reply_p95_s=pct("first", .95), first_progress_p95_s=pct("first_slice", .95),
                       first_hit_p95_s=pct("first_hit", .95),
                       first_queue_ms=[pct("first_queue_ms", q) for q in (.5, .95, 1)],
                       total_queue_s=[pct("queue_s", q) for q in (.5, .95, 1)],
                       max_stream_gap_s=pct("max_gap", 1))
        if before and after:
            cpu = after["cpu_s"] - before["cpu_s"]
            summary.update(cpu_seconds=round(cpu, 3), average_cpu_cores=round(cpu/elapsed, 2),
                           cpu_us_per_seed=round(cpu * 1e6 / scanned, 4),
                           cpu_ms_per_room=round(cpu * 1000 / len(ok), 3),
                           process_peak_mib=after["peak_mib"], process_threads=after["threads"],
                           idle_mib=before["current_mib"],
                           resident_mib=after["current_mib"], open_fds=after["descriptors"])
        if mode == "blend":
            summary["by_mode"] = {}
            for kind in sorted({t["mode"] for t in ok}):
                rows = [t for t in ok if t["mode"] == kind]
                times = sorted(t["seconds"] for t in rows)
                summary["by_mode"][kind] = dict(rooms=len(rows),
                    p95_s=round(times[math.ceil(len(times) * .95)-1], 4),
                    hits=sum(t["hits"] for t in rows), scanned=sum(t["scanned"] for t in rows))
    print(json.dumps(summary, ensure_ascii=False), flush=True)
    if errors:
        raise RuntimeError(f"{len(errors)} failed rooms. First errors: {errors[:5]}")
    if not all(row["mode"] == "preferences" or row["scanned"] == budget for row in ok):
        raise RuntimeError("Scan ended early")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("--rooms", type=int, default=80)
    parser.add_argument("--budget", type=int, default=10000)
    parser.add_argument("--threads", type=int, default=0)
    parser.add_argument("--cache-mb", type=int, choices=range(129), metavar="0..128",
                        help="Use 0 for a pure CPU comparison. Omit when testing a pre-1.2 binary.")
    parser.add_argument("--version", choices=["0.113.1","0.115.0"], default="0.113.1")
    parser.add_argument("--slice-wall-ms", type=int, help="Override the service slice to exercise resumption")
    parser.add_argument("--nginx", type=Path, help="Optional local Linux Nginx binary for HTTPS and gzip tests")
    parser.add_argument("--compact", action="store_true", help="Ask for the browser result list instead of full runs")
    parser.add_argument("--gzip", action="store_true", help="Request and verify gzip on direct HTTP connections")
    parser.add_argument("--reuse", action="store_true",
                        help="Keep the same server and proxy across all batches to check resource reuse")
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--mode", choices=BASE_MODES + ROUTE_MODES + ["all", "routes", "extended"],
                        default="all", help="all runs the four original scenarios, extended adds three routes")
    args = parser.parse_args()
    if not 1 <= args.rooms <= 128 or not 1 <= args.budget <= 100_000_000:
        parser.error("Use 1–128 rooms and 1–100,000,000 seeds per room")
    if not __debug__:
        parser.error("Assertions are needed to verify every response. Disable Python optimization.")
    if not 1 <= args.repeat <= 20:
        parser.error("Use 1–20 repetitions")
    if args.slice_wall_ms is not None and not 1 <= args.slice_wall_ms <= 30000:
        parser.error("Wall budget must be between 1 and 30000 ms")
    modes = {"all": BASE_MODES, "routes": ROUTE_MODES,
             "extended": BASE_MODES + ROUTE_MODES}.get(args.mode, [args.mode])
    batches = modes * args.repeat
    for group in ([batches] if args.reuse else [[mode] for mode in batches]):
        bench(str(args.program.resolve()), args.rooms, args.budget, group, args.threads, args.nginx,
              args.compact, args.gzip, args.version, args.slice_wall_ms, args.cache_mb)


if __name__ == "__main__":
    main()
