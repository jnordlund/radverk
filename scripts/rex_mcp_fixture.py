"""Linux-only stdio checks for the dedicated Codex profile, with a synthetic Rex CLI."""
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import time
import uuid


CLI = """#!/usr/bin/env python3
import json, os, sys, time
from pathlib import Path
args = sys.argv[1:]
assert args[:5] == ["--autostart=false", "--timeout", "7s", "-S", os.environ["EXPECTED_SERVER"]]
block = os.environ["EXPECTED_BLOCK"]
if args[5:] == ["block", "inspect", block, "--json"]:
    print(Path("inspect.json").read_text())
else:
    name = args[-2]
    assert args[5:] == ["block", "call", "-b", block, name, "-"]
    payload = json.load(sys.stdin)
    with open("calls", "a") as log:
        print(name, file=log)
    if Path("stall").exists():
        Path("pid").write_text(str(os.getpid()))
        time.sleep(20)
    if Path("reply").exists():
        print(Path("reply").read_text())
    else:
        print(json.dumps({"name":name, "payload":payload, "rows":[[None], []]}))
"""


def check(binary, root, methods):
    block = f"block:{uuid.uuid4()}"
    endpoint = "unix://" + str(root / "socket")
    cli = root / "rex-test"
    cli.write_text(CLI)
    cli.chmod(0o700)
    env = dict(os.environ, HOME=str(root), EXPECTED_SERVER=endpoint, EXPECTED_BLOCK=block,
               REX_SERVER="unix:///wrong", RADVERK_BLOCK="wrong")
    info = dict(block=dict(block_id=block, flavor="dev.radverk.share"),
                api=dict(methods={name: {} for name in methods}))
    inspect = root / "inspect.json"
    inspect.write_text(json.dumps(info))
    calls = root / "calls"
    command = [binary, "rex-mcp", "--rex", cli, "--server", endpoint, "--block", block]
    with socket.socket(socket.AF_UNIX) as sock:
        sock.bind(str(root / "socket"))
        for index, value in [(-1, "radverk"), (-3, "tcp://localhost:9000"), (3, "rex")]:
            invalid = command.copy()
            invalid[index] = value
            result = subprocess.run(invalid, cwd=root, env=env, input=b"", capture_output=True, timeout=5)
            assert result.returncode and not result.stdout
        with subprocess.Popen(command, cwd=root, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as proc:
            try:
                exercise(proc, root, methods, info, inspect, calls)
            finally:
                proc.stdin.close()
                proc.wait(timeout=5)
            assert proc.returncode == 0
    print("PASS  Dedicated Rex MCP methods, fixed target, errors, revocation and cancellation")


def exercise(proc, root, methods, info, inspect, calls):
    def send(method, params, **kwargs):
        proc.stdin.write(json.dumps(dict(jsonrpc="2.0", method=method, params=params, **kwargs)).encode() + b"\n")
        proc.stdin.flush()

    def rpc(method, **params):
        send(method, params, id=1)
        assert select.select([proc.stdout], [], [], 5)[0]
        reply = json.loads(proc.stdout.readline())
        assert reply["id"] == 1
        return reply

    def call(name, args, failed=False):
        result = rpc("tools/call", name=name, arguments=args)["result"]
        assert result["isError"] == failed
        assert json.loads(result["content"][0]["text"]) == result["structuredContent"]
        return result["structuredContent"]

    hello = rpc("initialize", protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="test", version="1"))
    assert hello["result"]["serverInfo"]["name"] == "radverk_rex"
    assert "guide" in hello["result"]["instructions"]
    send("notifications/initialized", {})
    tools = rpc("tools/list")["result"]["tools"]
    assert {t["name"] for t in tools} == methods.keys() - {"attach"}
    for forbidden in ("attach", "pair_tui", "list_profiles", "block", "send", "execute"):
        assert rpc("tools/call", name=forbidden, arguments={})["error"]["code"] == -32602
    for name, args in [("selection", {"block": "another"}), ("guide", {"pid": 42}),
                       ("replace", {"sql": "SELECT 1"}), ("list_tables", {"limit": 101}),
                       ("query", {"sql": "SELECT 1", "summary": 1}),
                       ("overview", {"budget": 1}), ("query", {"sql": "SELECT 1", "timeout": 5})]:
        assert call(name, args, True) == {"error": "invalid_input"}
    assert not calls.exists()
    for tool in tools:
        name = tool["name"]
        fields = methods[name]
        schema = tool["inputSchema"]
        assert schema["additionalProperties"] is False
        assert set(schema["properties"]) == set(fields)
        assert set(schema["required"]) == {k for k, v in fields.items() if not v.endswith("?")}
        assert tool["annotations"]["readOnlyHint"] == (name not in ("replace", "draft"))
        values = {"integer": 3, "string": "sample", "boolean": False}
        args = {k: values[v.rstrip("?")] for k, v in fields.items()}
        for k, v in fields.items():
            assert schema["properties"][k]["type"] == v.rstrip("?")
        if "sql" in fields:
            args["sql"] = "SELECT N'Malmö';\r\n-- sample"
        if "edit_id" in fields:
            args["edit_id"] = "a" * 32
        assert call(name, args) == dict(name=name, payload=args, rows=[[None], []])
    previous = calls.read_text()
    for field in ("block_id", "flavor"):
        bad = dict(info, block={**info["block"], field: "another"})
        inspect.write_text(json.dumps(bad))
        assert call("selection", {}, True) == {"error": "disconnected"}
    inspect.write_text(json.dumps(dict(info, api={"methods": {}})))
    assert call("selection", {}, True) == {"error": "disconnected"}
    assert calls.read_text() == previous
    inspect.write_text(json.dumps(info))
    reply = root / "reply"
    for error in [{"error": "not_shared"}, {"ok": False, "error": {"code": "forbidden"}}]:
        reply.write_text(json.dumps(error))
        assert call("selection", {}, True) == error
    reply.write_text("invalid")
    assert call("selection", {}, True) == {"error": "disconnected"}
    (root / "stall").touch()
    send("tools/call", dict(name="selection", arguments={}), id=2)
    for _ in range(250):
        if (root / "pid").exists() and (root / "pid").read_text():
            break
        time.sleep(.02)
    pid = int((root / "pid").read_text())
    assert rpc("ping")["result"] == {}
    send("notifications/cancelled", {"requestId": 2})
    for _ in range(100):
        if not Path(f"/proc/{pid}").exists():
            break
        time.sleep(.02)
    assert not Path(f"/proc/{pid}").exists()
    assert rpc("ping")["result"] == {}
