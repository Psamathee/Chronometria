#!/usr/bin/env python3
"""End-to-end smoke test for a locally built server. Uses a disposable state directory."""
import base64
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time
import urllib.parse

BINARY = Path(sys.argv[1] if len(sys.argv) > 1 else "Server/target/debug/chronometria").resolve()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def call(port, method, path, data=None, headers=None, status=200):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    headers = dict(headers or {})
    if isinstance(data, dict):
        if path == "/":
            headers["Content-Type"] = "application/x-www-form-urlencoded"
            data = urllib.parse.urlencode(data)
        else:
            headers["Content-Type"] = "application/json"
            data = json.dumps(data)
    try:
        conn.request(method, path, body=data, headers=headers)
        r = conn.getresponse()
        body = r.read()
        assert r.status == status, (method, path, status, r.status)
        assert r.getheader("Cache-Control") == "no-store"
        return r.headers, body
    finally:
        conn.close()


def start(root, data):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    process = subprocess.Popen(
        [str(BINARY)], env=dict(os.environ, CHRONO_ROOT=str(root), CHRONO_STATE=str(data),
                                CHRONO_LISTEN=f"127.0.0.1:{port}", LIBRARIES="A,冬夏"))
    try:
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError("server startup failed")
            try:
                headers, body = call(port, "GET", "/health")
                assert headers["X-Chrono-Protocol"] == "3"
                assert headers["X-Chrono-Version"]
                if body == b"ok":
                    return process, port
            except ConnectionRefusedError:
                time.sleep(.05)
        raise TimeoutError("health check failed")
    except BaseException:
        stop(process)
        raise


def stop(process):
    process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()
        raise


def exercise(root, data):
    proc, port = start(root, data)
    try:
        setup = (data / "Setup.txt").read_text().strip()
        account = {"user": "admin", "password": "only-for-testing-2026"}
        reg = dict(account, setup=setup, action="setup")
        response, _ = call(port, "POST", "/", reg, status=303)
        cookie = response["Set-Cookie"]
        assert "Secure" in cookie and "HttpOnly" in cookie and "SameSite=Strict" in cookie
        cookies = {"Cookie": cookie.split(";", 1)[0]}
        assert not (data / "Setup.txt").exists()
        call(port, "POST", "/", reg, status=403)
        page = call(port, "GET", "/", headers=cookies)[1].decode()
        csrf = re.search(r'name=csrf value="([^"]+)"', page)[1]
        book = re.search(r'name=id value="([^"]+)"><b>A</b>', page)[1]
        call(port, "POST", "/", {"action": "issue", "id": book}, cookies, 403)
        issued = call(port, "POST", "/", {"action": "issue", "id": book, "csrf": csrf}, cookies)[1].decode()
        code = re.search(r'<code>(cp2_[\w-]+)</code>', issued)[1]
        assert code not in (root / "A" / "Chronometria.txt").read_text()
        pair = {"device": "测试 Mac", "invite": code}
        grant = json.loads(call(port, "POST", "/v3/pair", pair)[1])
        assert grant["library"] == "A"
        call(port, "POST", "/v3/pair", pair, status=401)
        auth = {"Authorization": "Bearer " + grant["token"]}
        call(port, "GET", "/v3/folders", status=401)
        assert json.loads(call(port, "GET", "/v3/folders", headers=auth)[1]) == ["文档"]

        def scan(params):
            headers, payload = call(port, "POST", "/v3/index", params, auth)
            assert headers["Content-Type"] == "application/x-ndjson"
            frames = [json.loads(line) for line in payload.splitlines()]
            assert len(frames) >= 2 and all("progress" in f and "page" not in f for f in frames[:-1])
            final = frames[-1]
            if "page" in final:
                assert final["progress"]["phase"] == "ready"
            return final

        scope = {"folder": "文档", "full": True}
        empty = scan(scope)["page"]
        assert empty["folder"] == "文档" and empty["entries"] == []
        name = "文档/报告 + A&B#1.txt"
        file = root / "A" / name
        path_headers = {**auth, "X-Chrono-Path": base64.b64encode(name.encode()).decode()}

        def upload(content, previous=None, expected=204):
            precondition = {"If-Match": f'"{previous}"'} if previous else {"If-None-Match": "*"}
            meta = {"X-Chrono-Folder": base64.b64encode(scope["folder"].encode()).decode(),
                    "X-Chrono-SHA256": sha(content), "X-Chrono-Size": str(len(content)),
                    "X-Chrono-Mtime": "1798000000123456789"}
            call(port, "PUT", "/v3/file", content, {**path_headers, **precondition, **meta}, expected)

        first = b"abc" * 800_000
        upload(first)
        assert file.read_bytes() == first
        upload(b"stale", sha(b"wrong"), 409)
        assert file.read_bytes() == first
        upload(b"changed", sha(first))
        versions = list(data.glob("libraries/*/Versions/*/" + name))
        assert any(p.read_bytes() == first for p in versions)
        index = scan({"folder": "", "full": True})["page"]
        assert [x["path"] for x in index["entries"]] == ["文档", name]
        assert index["entries"][1]["file"]["hash"] == sha(b"changed")
        frame = scan({"folder": "文档", "full": False})
        assert frame["page"]["entries"] == index["entries"][1:]
        assert frame["progress"]["bytes"] == 0
        sibling = root / "A" / "文档0"
        sibling.mkdir()
        (sibling / "other.txt").write_bytes(b"outside")
        partial = scan(scope)["page"]
        assert partial["folder"] == scope["folder"] and partial["entries"] == index["entries"][1:]
        assert scan({"folder": "missing", "full": False}) == {"error": "index_changed"}
        download = {**path_headers, "If-Match": f'"{sha(b"changed")}"'}
        assert call(port, "GET", "/v3/file", headers=download)[1] == b"changed"
        assert not (root / "冬夏" / name).exists()
        scoped = {**download, "X-Chrono-Folder": base64.b64encode("文档".encode()).decode()}
        call(port, "POST", "/v3/absent", headers=path_headers, status=409)
        call(port, "DELETE", "/v3/file", headers=path_headers, status=428)
        call(port, "DELETE", "/v3/file", headers={**scoped, "If-Match": f'"{sha(first)}"'}, status=409)
        assert file.read_bytes() == b"changed"
        call(port, "DELETE", "/v3/file", headers=scoped, status=204)
        assert not file.exists()
        call(port, "POST", "/v3/absent", headers=path_headers, status=204)
        assert any(p.read_bytes() == b"changed" for p in data.glob("libraries/*/Versions/*/" + name))
        assert scan(scope)["page"]["entries"] == []
        upload(b"changed")
    finally:
        stop(proc)

    proc, port = start(root, data)
    try:
        assert call(port, "GET", "/v3/file", headers=download)[1] == b"changed"
        assert not (data / "Setup.txt").exists()
        call(port, "POST", "/", dict(action="revoke", id=grant["id"], csrf=csrf), cookies, 303)
        call(port, "GET", "/v3/folders", headers=auth, status=401)
        call(port, "DELETE", "/v3/file", headers=scoped, status=401)
        assert file.read_bytes() == b"changed"
    finally:
        stop(proc)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp) / "libraries"
        (root / "A" / "文档").mkdir(parents=True)
        (root / "冬夏").mkdir()
        (root / "冬夏" / "other.txt").write_text("out of scope")
        exercise(root, Path(temp) / "data")
        print("PASS: setup, pairing, conditional transfers and deletion, versions, isolation, restart, revocation")

