"""Offline Rex contract test. No Rex server, agent, profile or database needed."""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import shutil
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
import uuid

from lupa import LuaError, LuaRuntime, lua_type
from pty_terminal import session

ROOT = Path(__file__).resolve().parents[1]
SHELL = "com.superlogical.terminal.shell"
SHARE = "dev.radverk.share"
# Only this temporary CLI talks to the fixture. The attach payload stays in memory.
CLI = """#!/usr/bin/env python3
import json, os, socket, sys
with socket.socket(socket.AF_UNIX) as s:
    s.connect(os.environ["FIXTURE"])
    data = sys.stdin.read() if sys.argv[-1] == "-" else None
    s.sendall(json.dumps([sys.argv[1:], data]).encode())
    s.shutdown(socket.SHUT_WR)
    response = s.makefile("rb").read()
    if not response:
        sys.exit(1)
    sys.stdout.buffer.write(response)
"""


def block(label, flavor=SHELL, host="local"):
    return dict(block_id=f"block:{uuid.uuid4()}", label=label, host_id=host,
                flavor=flavor, placement="placed" if flavor == SHELL else "detached")


class Handler(socketserver.StreamRequestHandler):
    def handle(self):
        try:
            args, data = json.load(self.rfile)
            assert args[:3] == ["--autostart=false", "--timeout", "3s"]
            result = self.server.dispatch(args[3:], data)
            self.wfile.write(json.dumps(result).encode())
        except LuaError as error:
            if not self.server.expect_collision:
                self.server.failure = error
        except Exception as error:
            self.server.failure = error


class Host(socketserver.UnixStreamServer):
    failure = None
    attached = None
    owned = None
    split = False
    calls = 0
    expect_collision = False

    def dispatch(self, args, data):
        self.calls += 1
        if args == ["whoami", "--json"]:
            return dict(endpoint="unix://" + self.server_address)
        if args[0] == "do":
            assert args[1:4] == ["-s", self.anchor, "-e"]
            params = dict(item.split("=", 1) for item in args[5:])
            if "new_block" in args[4]:
                assert SHARE in args[4] and not self.owned
                self.owned = block(params["label"], SHARE)
                assert self.owned["label"].startswith("radverk-")
                self.blocks.append(self.owned)
                return self.owned
            lua = LuaRuntime()
            lua.globals().panes = lua.table_from(self.blocks, recursive=True)
            lua.globals().params = lua.table_from(params)
            lua.execute("""
                rex = {args=params, json={array=function(t) return t end}, session={
                    list_blocks=function() return {blocks=panes} end,
                    view=function() return {windows={}} end
                }}
                function rex.block(id)
                    for _, b in ipairs(panes) do
                        if b.block_id == id then
                            assert(b.host_id == 'local' and id ~= params.anchor)
                            return {process=function() return {foreground=b.fg} end}
                        end
                    end
                end
            """)
            scan = lua.execute(args[4])
            return dict(agents=[dict(row) for row in scan.agents.values()], occupied=scan.occupied)
        api = self.owned["block_id"]
        if args[0] == "split":
            assert args[1:3] == ["-b", self.anchor]
            assert f"RADVERK_BLOCK={api}" in args and "--no-daemon" in args
            assert "-c" not in args and "--strict-config" in args
            if sys.platform == "darwin":
                assert args[args.index("--enable") + 1] == "network_proxy"
            else:
                assert "--enable" not in args
            assert f"REX_SERVER=unix://{self.server_address}" in args
            name = args[args.index("--profile") + 1]
            assert name.startswith("radverk-rex-")
            home = Path(self.server_address).parent / "codex-home"
            assert f"CODEX_HOME={home}" in args
            self.profile = home / f"{name}.config.toml"
            assert self.profile.is_file()
            self.split = True
            return dict(block_ids=[self.pane["block_id"]])
        if args[1] == "close":
            assert args == ["block", "close", "-s", self.anchor, api]
            self.blocks.remove(self.owned)
            self.owned = None
            return {}
        assert args == ["block", "call", "-b", api, "attach", "-"]
        self.attached = json.loads(data)
        return dict(attached=True)


TARGET = dict(profile="string?", database="string?")
READ = dict(TARGET, sql="string", limit="integer?", max_bytes="integer?",
            timeout="integer?", summary="boolean?")
DATABASE = {
    "list_tables": dict(TARGET, offset="integer?", limit="integer?"),
    "overview": dict(TARGET, budget="integer?"),
    "search_schema": dict(TARGET, term="string", budget="integer?"),
    "describe": dict(TARGET, name="string"),
    "relations": dict(TARGET, name="string"),
    "find_join_path": {**TARGET, "from": "string", "to": "string", "budget": "integer?"},
    "query": READ, "explain": READ,
}
METHODS = {
    **DATABASE,
    **dict.fromkeys(("guide", "list_databases", "current_sql", "results", "messages",
                     "history", "connection", "plan", "selection", "context"), {}),
    "draft": dict(sql="string"), "replace": dict(sql="string", edit_id="string"),
    "attach": dict(key="string", id="string"),
}


def check_contract():
    """Probe the registered Lua methods without a server or a real socket."""
    lua = LuaRuntime()
    lua.execute("""
        rex = {
            block_type=function(spec) api=spec end,
            json={null={}, array=function(t) return setmetatable(t, {array=true}) end,
                  encode=function() return "{}" end},
            after=function(seconds, fn) assert(seconds == 2) pulse=fn end,
            block=function() return true end,
            exec=function() error("Unexpected socket call") end
        }
    """)
    lua.execute((ROOT / "scripts/rex/radverk.lua").read_text())
    api = lua.globals().api
    assert api.name == SHARE and api["keys"] is None
    assert set(api.methods.keys()) == METHODS.keys()
    for name, fields in METHODS.items():
        spec = api.methods[name]
        assert dict(spec.args) == fields and spec["keys"] is None, name
    lua.execute("""
        ctx = {principal={kind="peer", transport="unix", pid=42}}
        local link = {key=string.rep("a",64), id=string.rep("b",32)}
        for name, method in pairs(api.methods) do
            local self = {cache={}, state={}}
            local function denied(c)
                assert(method.run(self, link, c).error == "forbidden", name)
            end
            denied(nil)
            denied({})
            denied({principal=1})
            denied({principal={kind="client", transport="unix", pid=42}})
            denied({principal={kind="peer", transport="tcp", pid=42}})
            for _, pid in ipairs({false, "42", 0, 1, 2.5, 2147483648}) do
                denied({principal={kind="peer", transport="unix", pid=pid}})
            end
            assert(not next(self.state) and not next(self.cache))
        end
        local first = {cache={}, state={}}
        local attach = api.methods.attach.run
        assert(attach(first, {}, ctx).error == "invalid_input")
        assert(attach(first, {id=1, key=link.key}, ctx).error == "invalid_input")
        assert(attach(first, link, ctx).error == "bridge_unavailable")
        assert(not next(first.cache) and not pulse)
        rex.exec = function() return {ok=true, stdout="fixture"} end
        rex.json.decode = function() return {connected=true} end
        assert(attach(first, link, ctx).attached)
        assert(attach(first, link, ctx).error == "forbidden")
        local guide = api.methods.guide.run
        assert(guide(first, nil, ctx).error == "invalid_input")
        -- A second workspace and a reload with only persisted state have no link.
        assert(guide({cache={},state={}}, {}, ctx).error == "disconnected")
        assert(not next(first.state))
        assert(guide({cache={},state=first.state}, {}, ctx).error == "disconnected")
        rex.json.encode = function(msg) sent=msg return "{}" end
        rex.exec = function() return {ok=true, stdout="fixture"} end
        for _, code in ipairs({"cancelled", "timeout"}) do
            rex.json.decode = function() return {error=code} end
            assert(guide(first, {pid=77}, ctx).error == code and sent.pid == 42)
        end
        rex.json.decode = function() error("Truncated reply") end
        assert(guide(first, {}, ctx).error == "disconnected")
        rex.exec = function() return {ok=false} end
        local beat = pulse
        pulse = nil
        beat()
        assert(sent.type == "pulse" and not pulse)
        rex.exec = function() return {ok=true, stdout="fixture"} end
    """)
    print("PASS  21 method schemas, no default keys, caller checks, cache loss and errors")
    reply = {"columns": ["same", "same", "same"], "rows": [
        [{"$radverk": "null"}, "null", "[]"], {"$radverk": "array"}]}
    lua.globals().rex.json.decode = lambda _: lua.table_from(reply, recursive=True)
    lua.execute("""
        local result = api.methods.results.run({cache={link={}}}, {}, ctx)
        assert(#result.columns == 3 and result.columns[1] == result.columns[2])
        assert(result.rows[1][1] == rex.json.null)
        assert(result.rows[1][2] == "null" and result.rows[1][3] == "[]")
        assert(#result.rows[2] == 0 and getmetatable(result.rows[2]).array)
    """)
    print("PASS  Lua preserves NULL, literal strings, duplicate names and empty arrays")


NULL = object()


def check_bridge(binary, root):
    # The pinned plugin must work with spaces and Lua punctuation in the path.
    folder = root / 'Rex "build" \\ test'
    folder.mkdir()
    copy = folder / "radverk"
    shutil.copy2(binary, copy)
    pinned = subprocess.check_output([copy, "skill", "rex-plugin", "--pin-executable"], text=True)
    lua = LuaRuntime()
    lua.execute("""
        rex = { block_type=function(spec) api=spec end, after=function() end,
                exec=function(cmd) launched=cmd return {ok=true,stdout="ok"} end,
                json={encode=function() return "{}" end, decode=function() return {connected=true} end} }
    """)
    lua.execute(pinned)
    lua.execute("""
        local ctx = {principal={kind="peer", transport="unix", pid=42}}
        local args = {id=string.rep("a",32), key=string.rep("b",64), executable="/wrong"}
        assert(api.methods.attach.run({cache={}}, args, ctx).attached)
    """)
    assert Path(lua.globals().launched[1]) == copy.resolve()

    link = uuid.uuid4().hex
    directory = Path("/tmp") / ("radverk-rex-" + link)
    request = b'{"type":"pulse","key":"synthetic"}\n'

    def reject(arg, data=request):
        result = subprocess.run([binary, "rex-bridge", arg], input=data, capture_output=True, timeout=3)
        assert result.returncode and not result.stdout and b"synthetic" not in result.stderr

    reject("../../invalid")
    reject(link)
    endpoint = directory / "s"
    with ExitStack() as cleanup:
        directory.mkdir(mode=0o700)
        cleanup.callback(directory.rmdir)
        cleanup.callback(endpoint.unlink, missing_ok=True)
        endpoint.touch()
        reject(link)
        endpoint.unlink()
        endpoint.symlink_to(root / "absent")
        reject(link)
        endpoint.unlink()
        listener = cleanup.enter_context(socket.socket(socket.AF_UNIX))
        listener.bind(str(endpoint))
        listener.listen()
        listener.settimeout(3)
        directory.chmod(0o755)
        reject(link)
        directory.chmod(0o700)
        for data in (b"", request[:-1], request * 2, b"x" * (512 * 1024) + b"\n"):
            reject(link, data)
        # Killing the actual bridge must close its reply channel immediately.
        with subprocess.Popen([binary, "rex-bridge", link], stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE) as child:
            try:
                child.stdin.write(request)
                child.stdin.close()
                with listener.accept()[0] as peer:
                    peer.settimeout(3)
                    assert peer.recv(len(request), socket.MSG_WAITALL) == request
                    child.kill()
                    child.wait(timeout=3)
                    assert peer.recv(1) == b""
                    assert child.stdout.read() == b""
            finally:
                child.kill()
    print("PASS  Pinned bridge, private socket, bounded input and process cancellation")


def plugin(link, pid):
    lua = LuaRuntime()
    rex = lua.globals()
    lua.execute("""
        rex = { block_type=function(spec) api=spec end, after=function(_, fn) pulse=fn end,
                block=function(id) return id == "fixture" end, json={} }
        self = {cache={}, state={}, id="fixture"}
    """)
    lua.execute((ROOT / "scripts/rex/radverk.lua").read_text())
    def exchange(command, options):
        assert [command[i] for i in (1, 2, 3)] == ["radverk", "rex-bridge", link["id"]]
        message = json.loads(options.stdin)
        name = message["type"]
        expected = 3 if name == "pulse" else 6
        if name in DATABASE:
            assert message["args"] == database_args(name) and "sql" not in message
        assert options.timeout == expected and len(command) == 3
        result = subprocess.run([command[i] for i in (1, 2, 3)], input=options.stdin,
                                capture_output=True, text=True, timeout=expected)
        return lua.table(ok=result.returncode == 0, stdout=result.stdout)

    def encode(value):
        assert lua_type(value) == "table"
        return dict(value)

    rex.rex.exec = exchange
    rex.rex.json.encode = lambda obj: json.dumps(obj, default=encode)
    rex.rex.json.null = NULL
    rex.rex.json.array = lambda table: list(table.values())
    rex.rex.json.decode = lambda raw: lua.table_from(json.loads(raw), recursive=True)

    def call(method, caller=pid, transport="unix", kind="peer", **fields):
        if rex.pulse:
            rex.pulse()
        principal = lua.table(kind=kind, transport=transport, pid=caller)
        reply = rex.api.methods[method].run(rex.self, lua.table_from(fields),
                                            lua.table(principal=principal))
        assert not list(rex.self.state.items())
        return dict(reply)

    assert call("attach", **link)["attached"]
    for bad in (dict(transport="tcp"), dict(kind="client"), dict(caller=0)):
        assert call("selection", **bad)["error"] == "forbidden"
    return call


def database_args(name):
    examples = {"string": "fixture", "integer": 1, "boolean": False}
    args = {k: examples[t.rstrip("?")] for k, t in DATABASE[name].items()}
    if "sql" in args:
        args.update(sql="SELECT City", max_bytes=2000)
    return args


def check_demo(call, binary, pid):
    version = subprocess.check_output([binary, "--version"], text=True).split()[1]
    guide = (ROOT / ".agents/skills/radverk/references/rex.md").read_text()
    assert call("guide") == {"version": version, "guide": guide}
    assert call("guide", caller=os.getpid(), pid=pid) == {"error": "forbidden"}
    assert call("connection") == {"simulated": True, "database": "Demo"}
    assert call("context") == {"error": "not_shared"}
    assert call("history") == {"text": "", "masked": True}
    for method in ("plan", "messages"):
        reply = call(method)
        assert isinstance(reply["text"], str) and isinstance(reply["editor_changed"], bool)
    grid = call("results")
    assert grid["simulated"] is True and grid["partial"] is False
    assert grid["columns"][1] == "Id" and grid["rows"] == []
    assert call("list_databases") == dict(version=1, ok=True, target=NULL, partial=False, data=[])
    for name in DATABASE:
        reply = call(name, **database_args(name))
        assert reply["version"] == 1 and reply["ok"] is False
        assert reply["error"].code == "forbidden", name
    print("PASS  Running guide, workspace replies, empty target list and denied database calls")


def test(binary, root, stack):
    server = stack.enter_context(Host(str(root / "fixture"), Handler))
    worker = threading.Thread(target=server.serve_forever, daemon=True)
    worker.start()
    stack.callback(server.shutdown)
    (root / "radverk").symlink_to(binary)
    (root / "rex").write_text(CLI)
    (root / "rex").chmod(0o700)
    for name in ("codex", "claude"):
        subprocess.run(["cc", "-x", "c", "-", "-o", root / name], check=True,
                       input=b"#include <unistd.h>\nint main(void) { sleep(90); }")

    # Native Claude installations expose a symlink to a versioned binary.
    version = root / "share/claude/versions/1.2.3"
    version.parent.mkdir(parents=True)
    (root / "claude").rename(version)
    (root / "claude").symlink_to(version)
    processes = {}

    def pane(name):
        process = subprocess.Popen([root / name])
        processes[process.pid] = process
        stack.enter_context(process)
        stack.callback(process.terminate)
        return dict(block("same"), fg=dict(pid=process.pid, path=str((root / name).resolve())))

    anchor, other = block("local"), block("radverk", SHARE)
    server.anchor = anchor["block_id"]
    server.pane = pane("codex")
    pid = server.pane["fg"]["pid"]
    second, third = pane("codex"), pane("claude")
    server.blocks = [anchor, other, block("remote", host="remote")]
    (root / "codex-home").mkdir(mode=0o700)
    os.environ.update(HOME=str(root), CODEX_HOME=str(root / "codex-home"), RADVERK_CONFIG_DIR=str(root / "config"),
                      REX_BIN_DIR=str(root), REX_BLOCK=server.anchor, FIXTURE=server.server_address,
                      PATH=os.pathsep.join([str(root), str(Path(sys.executable).parent), "/usr/bin", "/bin"]))
    for key in ("REX_SERVER", "RADVERK_REX_DEMO", "RADVERK_REX_LINK", "XDG_CONFIG_HOME"):
        os.environ.pop(key, None)

    def wait(check, timeout=6):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if server.failure:
                raise server.failure
            if check():
                return
            time.sleep(0.03)
        raise TimeoutError("Missing fixture state")

    def screen(text):
        wait(lambda: text in tui.capture())

    sql = root / "demo.sql"
    sql.write_text("SELECT N'Malmö';")
    # Stale launcher data or an invalid pane must not enable Rex.
    with session(["--env", "REX_BLOCK=invalid", "--env", "RADVERK_REX_LINK=stale",
                  "--", binary, "--file", sql], False) as (tui, _):
        screen("Malmö")
        tui.send("\x05")
        screen("1 Sessions")
        screen("Sessions · MCP labels are supplied by the agent")
        assert "4 Rex" not in tui.capture() and not server.calls

    with session(["--", binary, "--file", sql], False) as (tui, _):
        screen("Malmö")
        tui.send("\r\x01\x05")
        screen("No agents found")
        tui.send("1")
        screen("Sessions · Enter Agent access · MCP labels are supplied by the agent")
        assert "4 Rex" in tui.capture()
        tui.send("4")
        screen("No agents found")
        tui.send("n")
        screen("Start Codex with access")
        tui.send("\r")
        screen("Esc Cancel")
        tui.send("\x1b")
        screen("No agents found")
        assert not server.split and not any((root / "codex-home").iterdir())
        server.blocks.append(server.pane)
        tui.send("4")
        screen(f"Codex · PID {pid}")
        assert "[ A Allow all ]" not in tui.capture() and server.owned is None
        server.blocks.remove(server.pane)
        # A PID on two panes is ambiguous. A stale PID with the wrong
        # executable must not appear either.
        duplicate = dict(block("same"), fg=second["fg"].copy())
        wrong = dict(block("same"), fg=dict(pid=os.getpid(), path=str(root / "claude")))
        server.blocks.extend([server.pane, second, duplicate, wrong])
        tui.send("4")
        screen(f"PID {pid}")
        assert tui.capture().count("· PID") == 1
        server.blocks.remove(duplicate)
        server.blocks.append(third)
        tui.send("4")
        screen("Claude Code · PID")
        rows = tui.capture()
        assert rows.count("Codex · PID") == 2 and f"PID {pid}" in rows
        tui.send("\r")
        screen("Agent access ")
        screen("Mask editor")
        wait(lambda: "Checking saved permissions" not in tui.capture())
        assert server.pane["block_id"][-12:] in tui.capture()
        call = plugin(server.attached, pid)
        for method in ("draft", "selection", "current_sql", "replace"):
            assert call(method, sql="SELECT City")["error"] == "forbidden"
        tui.send("nlr\r")
        screen("Malmö")
        assert call("selection") == {"text": sql.read_text(), "masked": False}
        assert call("selection", caller=second["fg"]["pid"])["error"] == "forbidden"
        assert call("draft", sql="SELECT City")["error"] == "forbidden"
        # A local edit changes the selection. Only the API can return the full buffer.
        long_text = "SELECT [Ångström],\n" + "       [東京],\n" * 42 + "       [Slut]"
        tui.send("\x1b[200~" + long_text + "\x1b[201~")
        screen("Slut")
        assert "Ångström" not in tui.capture()
        assert call("selection") == {"text": "", "masked": False}
        tui.send("\x01")
        assert call("selection") == {"text": long_text, "masked": False}
        tui.send("\x1a\x01")
        screen("Malmö")
        assert call("selection") == {"text": sql.read_text(), "masked": False}
        print("PASS  Changed, empty and off-screen Unicode selections")
        tui.send("\x05")
        screen(server.owned["block_id"])
        tui.send("ey")
        screen("EDIT once")
        current = call("selection")
        assert current["text"] == sql.read_text()
        assert call("replace", edit_id=current["edit_id"], sql="SELECT City") == {"applied": True}
        screen("SELECT City")
        assert sql.read_text() == "SELECT N'Malmö';"
        tui.send("\x1a\x01")
        screen("Malmö")
        tui.send("\x054")
        screen("Claude Code · PID")
        tui.send("\x1b[B\r")
        screen(f"PID {second['fg']['pid']}")
        screen("Mask editor")
        tui.send("\x1b")
        screen("Access unchanged")
        assert call("selection")["text"] == sql.read_text()
        # Simulate lost heartbeats. No approvals survive a new connection.
        wait(lambda: "Rex link lost" in tui.capture(), 12)
        wait(lambda: server.owned is None)
        assert other in server.blocks
        assert call("selection")["error"] == "disconnected"

        # Reconnect the original process. A duplicate label appearing in
        # the review window must fail closed and leave the other block alone.
        server.blocks = [anchor, other, server.pane]
        tui.send("4")
        screen(f"PID {pid}")
        tui.send("\r")
        screen("Mask editor")
        wait(lambda: "Checking saved permissions" not in tui.capture())
        collision = block(server.owned["label"], SHARE)
        server.expect_collision = True
        server.blocks.append(collision)
        tui.send("\r")
        screen("Agent or block changed")
        wait(lambda: server.owned is None)
        assert collision in server.blocks and other in server.blocks
        server.expect_collision = False
        server.blocks.remove(collision)

        tui.send("\r")
        screen("Mask editor")
        wait(lambda: "Checking saved permissions" not in tui.capture())
        again = plugin(server.attached, pid)
        tui.send("\r")
        screen("Malmö")
        assert again("selection")["error"] == "not_shared"
        assert again("draft", sql="SELECT City") == {"pending": True}
        tui.send("\x05" + "1\r")
        screen("Mask editor")
        wait(lambda: "Checking saved permissions" not in tui.capture())
        tui.send("a\r")
        screen("EDIT SQL")
        tui.send("\x051P")
        screen("PAUSED")
        assert again("current_sql")["error"] == "forbidden"
        server.blocks.remove(server.pane)
        tui.send("P")
        screen("Still paused")
        assert again("draft", sql="SELECT 0")["error"] == "forbidden"
        server.blocks.append(server.pane)
        tui.send("P")
        screen("same process")
        tui.send("\x1b")
        screen("Malmö")
        print("PASS  Pause, missing pane denied, original recipient resumed")
        check_demo(again, binary, pid)
        read = again("current_sql")
        assert read["masked"] and read["text"] == "SELECT N?;"
        assert again("replace", edit_id=read["edit_id"], sql=read["text"]) == {"error": "masked_input"}
        screen("Malmö")
        for field in ("City", "Region"):
            read = again("current_sql")
            assert again("replace", edit_id=read["edit_id"], sql="SELECT " + field) == {"applied": True}
            screen("SELECT " + field)
            assert sql.read_text() == "SELECT N'Malmö';"
        for expected in ("SELECT City", "Malmö"):
            tui.send("\x1a")
            screen(expected)
        assert sql.read_text() == "SELECT N'Malmö';"
        print("PASS  Masked placeholder rejected, two session edits, two undos and unchanged file")
        assert again("history")["text"] == ""
        # Test terminal input only. Rex client binding resolution requires a real client.
        tui.send("\x01SELECT [?YgG] FROM dbo.Wide")
        screen("[?YgG]")
        tui.send("\x10qy5?")
        screen("No matching commands")
        tui.send("\x1b")
        wait(lambda: "No matching commands" not in tui.capture())
        screen("SELECT [?YgG] FROM dbo.Wide")
        masked = again("current_sql")
        assert "error" not in masked, masked.get("error")
        assert masked["masked"] and masked["text"] == "SELECT ? FROM dbo.Wide"
        assert again("history")["text"] == ""
        # Intentionally start and cancel only the in-memory demo stream.
        tui.send("\x01SELECT * FROM dbo.Wide;")
        screen("SELECT * FROM dbo.Wide;")
        tui.send("\x1b[15~\x1b[17~")
        screen("Cancelled")
        assert again("results")["partial"] is True
        assert "Cancelled" in again("history")["text"]
        assert sql.read_text() == "SELECT N'Malmö';"
        print("PASS  Editor input, command palette, F5 and F6 on a simulated stream")
        processes[pid].terminate()
        processes[pid].wait(timeout=3)
        wait(lambda: server.owned is None)
        assert other in server.blocks

    server.pane = second
    server.blocks = [anchor, other, second]
    pid = second["fg"]["pid"]

    with session(["--", sys.executable, ROOT / "scripts/rex-sharing-demo.py",
                  "--binary", binary], False) as (tui, _):
        screen("Start Codex with access")
        assert not server.split
        tui.send("y")
        screen("Mask editor")
        assert server.split
        call = plugin(server.attached, pid)
        assert call("draft", sql="SELECT City")["error"] == "forbidden"
        assert call("selection")["error"] == "forbidden"
        wait(lambda: "Checking saved permissions" not in tui.capture())
        server.blocks.remove(server.pane)
        tui.send("\r")
        screen("Agent or block changed")
        wait(lambda: server.owned is None)
        assert other in server.blocks
        # Closing the PTY forcibly would bypass Radverk's destructors.
        # The profile follows the running agent, even after a failed review.
        assert server.profile.exists()
        processes[pid].terminate()
        processes[pid].wait(timeout=3)
        wait(lambda: not server.profile.exists())
    print("PASS  Offline Rex fixture, discovery, access review, selection, link loss and demo")


if __name__ == "__main__":
    if not __debug__ or sys.platform not in ("darwin", "linux") or len(sys.argv) != 2:
        sys.exit("Run with Python assertions enabled on macOS or Linux and pass the binary path")
    check_contract()
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder:
        check_bridge(Path(sys.argv[1]).resolve(strict=True), Path(folder))
    if sys.platform == "linux":
        from rex_mcp_fixture import check
        with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder:
            check(Path(sys.argv[1]).resolve(strict=True), Path(folder), METHODS)
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as folder, ExitStack() as stack:
        test(Path(sys.argv[1]).resolve(strict=True), Path(folder), stack)
