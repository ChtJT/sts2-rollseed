#!/usr/bin/env python3
"""Exercise MCP using only the standard library and the built executable."""
import json
from pathlib import Path
from queue import Queue
import subprocess
import sys
from threading import Thread

BINARY = Path(sys.argv[1]).resolve()
ROOT = Path(__file__).resolve().parents[1]
META = {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}}
CLIENT = {"name": "local-check", "version": "1"}
SEED = "CX79FHSKHB1L"
PARTY = {"version": "0.115.0", "players": ["Ironclad", "Silent", "Silent"]}


class Client:
    def __init__(self):
        self.process = subprocess.Popen([BINARY, "mcp"], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.messages = Queue()
        self.seq = 0
        self.modern = True
        Thread(target=self.read, daemon=True).start()

    def read(self):
        for line in self.process.stdout:
            self.messages.put(line)
        self.messages.put(b"")

    def send(self, obj):
        data = obj if isinstance(obj, bytes) else json.dumps(obj).encode()
        self.process.stdin.write(data + b"\n")
        self.process.stdin.flush()

    def receive(self):
        data = self.messages.get(timeout=12)
        assert data.endswith(b"\n"), ("unexpected EOF", data[:160])
        message = json.loads(data)
        assert message.get("jsonrpc") == "2.0"
        return message

    def call(self, method, params=None, *, error=None, metadata=None):
        self.seq += 1
        msg = {"jsonrpc": "2.0", "method": method, "id": self.seq, "params": dict(params or {})}
        if metadata is not None or self.modern:
            msg["params"]["_meta"] = META if metadata is None else metadata
        self.send(msg)
        reply = self.receive()
        assert reply["id"] == self.seq, reply
        if error is not None:
            assert reply["error"]["code"] == error, reply
            return reply["error"]
        assert "error" not in reply, reply
        result = reply["result"]
        if self.modern:
            assert result["resultType"] == "complete"
        else:
            assert "resultType" not in result
        return result

    def tool(self, name, args=None, *, fails=False):
        res = self.call("tools/call", {"name": "sts2_" + name, "arguments": args or {}})
        assert res["isError"] == fails, str(res)[:500]
        s = res["content"][0]["text"]
        if fails:
            assert "structuredContent" not in res
            return s
        assert json.loads(s) == res["structuredContent"]
        return res["structuredContent"]

    def close(self):
        self.process.stdin.close()
        try:
            assert not self.process.wait(timeout=4)
            assert self.process.stderr.read() == b""
        finally:
            if self.process.poll() is None:
                self.process.kill()
                self.process.wait()


def sample(name):
    return json.loads((ROOT / "examples" / (name + ".json")).read_text("utf8"))


def protocol(c):
    for problem, code in [(b"{", -32700), (b"\xff", -32700), ([], -32600),
                          (b"a" * 100_000, -32600), ({"method": "ping"}, -32600),
                          ({"id": None, "method": "ping", "jsonrpc": "2.0"}, -32600)]:
        c.send(problem)
        response = c.receive()
        assert response["id"] is None and response["error"]["code"] == code, response
    c.call("server/discover", metadata={}, error=-32602)
    c.call("server/discover", metadata={"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
           error=-32602)
    err = c.call("server/discover", metadata={**META, "io.modelcontextprotocol/protocolVersion": "bad"},
                 error=-32022)
    assert err["data"]["requested"] == "bad"
    intro = c.call("server/discover")
    assert intro["_meta"]["io.modelcontextprotocol/serverInfo"]["name"] == "spirelens"
    assert intro["supportedVersions"][0] == "2026-07-28"
    listing = c.call("tools/list")
    assert listing["cacheScope"] == "public" and listing["ttlMs"] > 0
    tools = listing["tools"]
    assert [t["name"] for t in tools] == ["sts2_catalog", "sts2_inspect",
                                           "sts2_search", "sts2_route_guide"]
    for t in tools:
        assert t["annotations"]["readOnlyHint"] and not t["annotations"]["openWorldHint"]
        assert t["inputSchema"]["additionalProperties"] is False
    c.send({"jsonrpc": "2.0", "method": "notifications/unknown"})
    c.call("ping")
    c.call("unknown", error=-32601)
    c.call("tools/list", {"cursor": "bad"}, error=-32602)
    c.call("tools/call", {"name": "exec"}, error=-32602)
    c.call("tools/call", {"name": "sts2_search", "arguments": []}, error=-32602)


def domain(c):
    catalog = c.tool("catalog")
    assert len(catalog["versions"]) == 3 and catalog["version"] == PARTY["version"]
    assert "branches" in catalog["effects"] and "attachedCurse" in catalog["effects"]
    curse = c.tool("catalog", {"effects": "attachedCurse", "query": "羞耻"})
    assert curse["total"] == 1 and curse["items"][0]["value"] == "SHAME"
    special = json.loads((ROOT / "examples" / "phase-b.json").read_text())
    hit = c.tool("search", special)
    assert hit["ranking"] == [special["start"]] and hit["results"][0]["score"] == 5
    args = {"spec": special["spec"], "seed": special["start"]}
    r = c.tool("inspect", args)
    assert r["matched"] and r["scenario"] == 2 and r["players"][0]["pick"] == "neows_bones"
    guide = c.tool("route_guide", args)
    assert guide["matches"] and "羞耻" in guide["text"] and guide["score"] == 5
    # A multi-scenario search has only a coarse projection. The guide must
    # use P1's actual reward under the winning pick, not the projected map.
    picked = sample("phase-b")["spec"]
    gold = str(r["players"][0]["fights"][0]["gold"])
    picked["root"]["children"].append(dict(card="combat", kind="gold", slots=dict(value=dict(all=[gold]))))
    choice = c.tool("route_guide", dict(args, spec=picked))
    assert choice["scenario"] == 2 and any(s["kind"] == "gold" and s["value"] == gold and
           s["who"] == 1 and s["position"] == 1 for s in choice["steps"])
    for method in ["inspect", "route_guide"]:
        c.tool(method, {**args, "party": PARTY}, fails=True)
    c.tool("search", {**special, "party": PARTY}, fails=True)
    assert catalog["route_maps"]
    paths = sample("phase-c")
    match = c.tool("search", paths)
    assert match["next"] == "00000000000B" and "route" not in match["results"][0]
    args = dict(seed="000000000002", spec=paths["spec"])
    replay = c.tool("inspect", args)
    assert replay["matched"] and replay["route"]["request"]["path"] == ["3455545545"]
    guide = c.tool("route_guide", args)
    assert guide["matches"] and "3455545545" in guide["text"]
    path = next(s for s in guide["steps"] if s["kind"] == "path")
    assert path["columns"] == "3455545545" and path["rooms"] == replay["route"]["steps"]
    assert "F4 列5 问号→普通战" in guide["text"] and "F8 列5 问号→事件" in guide["text"]
    basic = dict(seed="MAP14", party=dict(version="0.115.0", players=["Ironclad"], ascension=0))
    assert c.tool("inspect", dict(basic, route=dict(path=["3323"])))["route"]["steps"][-1]["room"] == "Event"
    c.tool("inspect", dict(basic, route=dict(path=["399"])), fails=True)
    for release in catalog["versions"]:
        party = {**PARTY, "version": release["version"]}
        inventory = c.tool("catalog", {"party": party})
        assert inventory["route_maps"] == (release["version"] == "0.115.0")
        for kind in inventory["kinds"]:
            page = c.tool("catalog", {"party": party, "kind": kind, "limit": 1})
            assert page["total"] > 0 and len(page["items"]) == 1, (release, kind, page)
            assert page["next_offset"] == (1 if page["total"] > 1 else None)
        args = {"party": party, "seed": SEED}
        data = c.tool("inspect", args)
        assert data["seed"] == SEED and data["version"] == party["version"]
        assert len(data["players"]) == 3 and len(data["acts"]) == 3
        assert ("merchant" in data["players"][0]) == release["merchant"]
    assert c.tool("catalog", {"kind": "eventstatic", "query": "无休"})["items"][0]["value"] == "UnrestSite"
    assert c.tool("catalog", {"kind": "eventstatic", "query": "DollRoom"})["total"] == 0
    assert c.tool("catalog", {"kind": "event", "query": "DollRoom"})["total"] == 1
    assert c.tool("catalog", {"party": PARTY, "kind": "eventstatic", "act": 2,
                              "query": "FakeMerchant"})["total"] == 0
    assert c.tool("inspect", {"party": PARTY, "seed": "oi12"})["seed"] == "0112"
    assert c.tool("route_guide", {"party": PARTY, "seed": SEED})["matches"] is None
    for example in ("event", "merchant"):
        q = sample(example)
        r = c.tool("search", q)
        assert r["results"][0]["seed"] == SEED and r["stop_reason"] == "limit"
        assert r["done"] and r["found"] == r["scanned"] == len(r["results"]) == 1
        guide = c.tool("route_guide", {"party": q["party"], "seed": SEED, "filter": q["filter"]})
        assert guide["matches"] is True
        if example == "event":
            ev = next(row for row in guide["steps"] if row["kind"] == "event")
            assert (ev["raw"], ev["rank"], ev["blocked"]) == (6, 4, False)
            assert ev["prior"][0]["value"] == "MorphicGrove"
            assert all(t in guide["text"] for t in ("70%", "100 金", "99 金", "全员同时"))
        else:
            items = [(s["who"], s["cost"], s["position"]) for s in guide["steps"] if "cost" in s]
            assert items == [(1, 25, 3), (1, 259, 2), (1, 50, 1)], items
            wallet = [(s["estimated_gold"], s["shortfall"]) for s in guide["steps"] if "cost" in s]
            assert wallet == [(114, 0), (114, 145), (114, 0)], wallet
            assert "单买还差 145 金" in guide["text"]

    raw = {"kind": "event", "from": 4, "to": 4, "value": "DollRoom"}
    other = {"kind": "map", "value": "Underdocks"}
    req = {"party": PARTY, "seed": SEED}
    failed = c.tool("route_guide", {**req, "filter": {"kind": "all", "children": [raw, other]}})
    assert not failed["matches"] and not any(x["kind"] == "event" for x in failed["steps"])
    good = c.tool("route_guide", {**req, "filter": {"kind": "any", "children": [raw, other]}})
    assert good["matches"] and "本局会跳过" in good["text"] and "暗港" not in good["text"]
    q = {"party": PARTY, "filter": other, "limit": 4, "budget": 1, "start": SEED}
    first = c.tool("search", q)
    assert first["found"] == 0 and first["stop_reason"] == "budget"
    second = c.tool("search", {**q, "start": first["next"], "budget": 40})
    combined = c.tool("search", {**q, "budget": 41})
    assert second["results"] == combined["results"] and second["next"] == combined["next"]
    assert second["scanned"] + 1 == combined["scanned"]
    for diff in ({"gpu_worker": "/nonexistent"}, {"workers": 64}, {"fresh": False},
                 {"party": {"players": ["Ironclad"]}}, {"party": {**PARTY, "players": ["Silent"] * 8}},
                 {"start": "ABC"}, {"budget": 10_000_001}, {"limit": 11}, {"filter": {}}):
        c.tool("search", {**q, **diff}, fails=True)
    c.tool("inspect", {**req, "path": "file:///invalid"}, fails=True)
    c.tool("route_guide", {**req, "filter": {"kind": "not"}}, fails=True)
    c.tool("catalog", {"kind": "all"}, fails=True)


def interrupt(c):
    # Deliberately never matches. Each iteration has to inspect the first shop.
    item = {"kind": "shopcard", "value": "TrueGrit", "to": 7}
    tautology = {"kind": "any", "children": [item, {"kind": "not", "children": [item]}]}
    slow = {"party": PARTY, "budget": 10_000_000, "filter": {"kind": "not", "children": [tautology]}}
    request = {"id": "busy", "jsonrpc": "2.0", "method": "tools/call",
               "params": {"name": "sts2_search", "arguments": slow, "_meta": {**META, "progressToken": "T"}}}
    c.send(request)
    progress = c.receive()
    assert progress["method"] == "notifications/progress" and progress["params"]["progressToken"] == "T"
    assert progress["params"]["progress"] > 0
    c.send({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "stale"}})
    c.send({"jsonrpc": "2.0", "method": "ping", "id": "ping", "params": {"_meta": META}})
    c.send({**request, "id": "busy-2"})
    c.send({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": "busy"}})
    for want in ("ping", "busy-2"):
        reply = c.receive()
        while reply.get("method") == "notifications/progress":
            reply = c.receive()
        assert reply["id"] == want
        if want == "busy-2":
            assert reply["result"]["isError"] and "已有搜索" in reply["result"]["content"][0]["text"]
    assert c.tool("search", sample("event"))["found"] == 1
    c.send(request)  # stdin EOF must also interrupt this scan.


def legacy(c):
    c.modern = False
    c.call("tools/list", error=-32602)
    reply = c.call("initialize", {"capabilities": {}, "protocolVersion": "2025-11-25", "clientInfo": CLIENT})
    assert reply["protocolVersion"] == "2025-11-25"
    c.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
    assert len(c.call("tools/list")["tools"]) == 4
    assert c.tool("search", sample("event"))["found"] == 1
    c.call("ping")


def official():
    """Additional integration check for developers with the optional v2 Python SDK."""
    import asyncio
    import mcp

    config = mcp.StdioServerParameters(command=str(BINARY), args=["mcp"])

    async def exercise(mode):
        async with mcp.Client(config, mode=mode, read_timeout_seconds=15) as sdk:
            listing = await sdk.list_tools()
            names = [t.name for t in getattr(listing, "tools", listing)]
            assert names == ["sts2_catalog", "sts2_inspect", "sts2_search", "sts2_route_guide"]
            q = sample("event")
            args = {"party": q["party"], "seed": q["start"]}
            for name, arg in zip(names, ({}, args, q, {**args, "filter": q["filter"]})):
                reply = await sdk.call_tool(name, arg)
                obj = reply.model_dump(by_alias=True, exclude_none=True)
                assert not obj.get("isError")
                assert json.loads(obj["content"][0]["text"]) == obj["structuredContent"]
            assert "有效第 4 位" in obj["structuredContent"]["text"]

    for mode in ("auto", "legacy"):
        asyncio.run(exercise(mode))
    print("Official MCP Python SDK passed in auto and legacy modes")


if __name__ == "__main__":
    for modern in (True, False):
        client = Client()
        try:
            if modern:
                protocol(client)
                domain(client)
                interrupt(client)
            else:
                legacy(client)
        finally:
            client.close()
    print("MCP passed: discovery, legacy handshake, all four tools, three versions, "
          "event order, shop prices, resume, invalid requests, cancellation and EOF")
    if "--sdk" in sys.argv[2:]:
        official()
