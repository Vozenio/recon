#!/usr/bin/env python3
"""Exercise the shipped ad-hoc macOS ZIP with an isolated profile and local origins."""

import argparse
import concurrent.futures
import ctypes
import hashlib
import http.client
import http.server
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import secrets
import shutil
import socket
import ssl
import stat
import subprocess
import sys
import tempfile
import threading
import time
import tomllib
import urllib.error
import urllib.request


ROOT = Path(__file__).resolve().parents[1]


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def command(*args):
    result = subprocess.run(args, capture_output=True, text=True, timeout=120)
    require(result.returncode == 0, f"{args[0]} failed: {result.stderr}")
    return result.stdout + result.stderr


def wait_for(description, predicate, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        result = predicate()
        if result:
            return result
        time.sleep(0.1)
    raise RuntimeError(f"Timed out waiting for {description}")


def free_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def process_alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def terminate_app(pid):
    # Target this process, not a bundle id that may also belong to the user's app.
    ctypes.CDLL("/System/Library/Frameworks/AppKit.framework/AppKit")
    objc = ctypes.CDLL("/usr/lib/libobjc.A.dylib")
    objc.objc_getClass.argtypes = [ctypes.c_char_p]
    objc.objc_getClass.restype = ctypes.c_void_p
    objc.sel_registerName.argtypes = [ctypes.c_char_p]
    objc.sel_registerName.restype = ctypes.c_void_p

    def send(receiver, selector, result_type, argument_types=(), arguments=()):
        function = ctypes.CFUNCTYPE(
            result_type, ctypes.c_void_p, ctypes.c_void_p, *argument_types
        )(("objc_msgSend", objc))
        return function(receiver, objc.sel_registerName(selector), *arguments)

    pool = send(objc.objc_getClass(b"NSAutoreleasePool"), b"new", ctypes.c_void_p)
    try:
        app = send(
            objc.objc_getClass(b"NSRunningApplication"),
            b"runningApplicationWithProcessIdentifier:",
            ctypes.c_void_p,
            (ctypes.c_int,),
            (pid,),
        )
        require(app, "The launched app is not registered with macOS")
        require(send(app, b"terminate", ctypes.c_bool), "macOS refused graceful termination")
    finally:
        send(pool, b"drain", None)


class Origin(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        self.do_POST()

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        record = {
            "path": self.path,
            "host": self.headers.get("Host"),
            "markers": self.headers.get_all("X-Recon-QA", []),
            "body": body.decode("utf-8"),
        }
        with self.server.records_lock:
            self.server.records.append(record)
        payload = json.dumps(record, ensure_ascii=False).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *_args):
        pass


class MCP:
    def __init__(self, port, token):
        self.url = f"http://127.0.0.1:{port}/mcp"
        self.token = token
        self.session = None
        self.sequence = 0
        self.protocol = "2025-06-18"
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(self, method, params=None, notify=False, token=None, origin=None):
        self.sequence += 1
        body = {"jsonrpc": "2.0", "method": method, "params": params or {}}
        if not notify:
            body["id"] = self.sequence
        headers = {
            "Content-Type": "application/json",
            "Accept": "application/json, text/event-stream",
            "Authorization": f"Bearer {self.token if token is None else token}",
        }
        if self.session:
            headers["Mcp-Session-Id"] = self.session
            headers["MCP-Protocol-Version"] = self.protocol
        if origin:
            headers["Origin"] = origin
        request = urllib.request.Request(self.url, json.dumps(body).encode(), headers)
        with self.opener.open(request, timeout=25) as response:
            if response.headers.get("Mcp-Session-Id"):
                self.session = response.headers["Mcp-Session-Id"]
            data = response.read()
        if not data:
            return {}
        value = json.loads(data)
        require("error" not in value, f"{method}: {value.get('error')}")
        return value.get("result", {})

    def connect(self):
        result = self.request("initialize", {
            "protocolVersion": self.protocol,
            "capabilities": {},
            "clientInfo": {"name": "Recon macOS package QA", "version": "1"},
        })
        self.protocol = result["protocolVersion"]
        self.request("notifications/initialized", notify=True)

    def call(self, tool, **arguments):
        result = self.request("tools/call", {"name": tool, "arguments": arguments})
        require(not result.get("isError"), f"{tool}: {result.get('content')}")
        if "structuredContent" in result:
            return result["structuredContent"]
        return json.loads(next(item["text"] for item in result["content"] if item["type"] == "text"))


class Acceptance:
    def __init__(self, archive, output):
        self.output = output
        self.archive = archive
        self.version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
        self.checks = []
        self.process = None
        self.servers = []
        self.log = None
        self.last_pid = None
        self.update_confirmation = output / "update-started.json"
        self.updated_closed = False
        self.token = secrets.token_hex(32)
        self.mcp_port = free_port()
        self.proxy_port = free_port()
        while self.proxy_port == self.mcp_port:
            self.proxy_port = free_port()
        self.config = output / "profile/config/recon/config.toml"
        self.state = output / "profile/state/recon"
        self.projects = output / "profile/projects"
        self.env = dict(os.environ)
        for name in ("RECON_SNAPSHOT", "RECON_SNAPSHOT_DIR", "RECON_SNAPSHOT_SIZE"):
            self.env.pop(name, None)
        self.env.update({
            "XDG_CONFIG_HOME": str(output / "profile/config"),
            "XDG_STATE_HOME": str(output / "profile/state"),
            "RECON_PROJECTS_HOME": str(self.projects),
        })

    def passed(self, description):
        self.checks.append(description)
        print(f"PASS {description}", flush=True)

    def package(self):
        checksums = {}
        for line in (self.archive.parent / "SHA256SUMS-macos.txt").read_text().splitlines():
            digest, name = line.split(maxsplit=1)
            checksums[name.lstrip("*")] = digest
        require(self.archive.name in checksums, "Archive missing from checksum manifest")
        for name, expected in checksums.items():
            package = self.archive.parent / name
            require(package.name == name, "Checksum filename must not contain a path")
            with package.open("rb") as stream:
                actual = hashlib.file_digest(stream, "sha256").hexdigest()
            require(actual == expected, f"Checksum mismatch: {name}")
        self.passed("release ZIP checksums")
        installed = self.output / "Installed apps"
        installed.mkdir()
        command("/usr/bin/ditto", "-x", "-k", str(self.archive), str(installed))
        self.bundle = installed / "Recon.app"
        self.executable = self.bundle / "Contents/MacOS/recon"
        info = plistlib.loads((self.bundle / "Contents/Info.plist").read_bytes())
        require(info["CFBundleIdentifier"] == "com.recon.app", "Wrong bundle identity")
        require(info["CFBundleShortVersionString"] == self.version, "Stale app version")
        require(info["CFBundleVersion"] == self.version, "Stale bundle build version")
        require((self.bundle / "Contents/Resources/Recon.icns").is_file(), "Missing icon")
        require(os.access(self.executable, os.X_OK), "App is not executable after extraction")
        command("/usr/bin/codesign", "--verify", "--deep", "--strict", str(self.bundle))
        signature = command("/usr/bin/codesign", "-d", "--verbose=4", str(self.bundle))
        require("Signature=adhoc" in signature, "Expected an ad-hoc signed app")
        (self.output / "signature.txt").write_text(signature)
        architectures = command("/usr/bin/lipo", "-archs", str(self.executable)).split()
        require(platform.machine() in architectures, "Package does not support this processor")
        dependencies = command("/usr/bin/otool", "-L", str(self.executable))
        (self.output / "linked-libraries.txt").write_text(dependencies)
        require(not any(path in dependencies for path in ("/opt/homebrew/", "/Users/", "/usr/local/")),
                "App links to a development-machine library")
        self.passed("extracted bundle identity, version, icon, architecture and ad-hoc signature")

    def launch(self, phase):
        confirmation = self.output / f"{phase}-started.json"
        plan = self.output / f"{phase}-plan.json"
        plan.write_text(json.dumps({
            "target": str(self.bundle), "incoming": str(self.output / "unused-incoming"),
            "backup": str(self.output / "unused-backup"), "parent_pid": os.getpid(),
            "tag": f"v{self.version}", "mac": True,
            "result": str(self.output / "unused-result"), "confirmation": str(confirmation),
        }))
        self.log = (self.output / f"{phase}.log").open("w")
        self.process = subprocess.Popen(
            [str(self.executable), "--recon-update-startup", str(plan)],
            env=self.env, stdout=self.log, stderr=subprocess.STDOUT,
        )

        def started():
            require(self.process.poll() is None, f"App exited during {phase}; inspect {phase}.log")
            return confirmation.is_file()

        wait_for("initialized native window", started, timeout=45)
        require(json.loads(confirmation.read_text())["pid"] == self.process.pid,
                "Startup confirmation belongs to another process")
        self.passed(f"{phase}: native app window and update startup confirmation")

    def close(self):
        if self.process is None:
            return
        process = self.process
        if process.poll() is None:
            terminate_app(process.pid)
            require(process.wait(timeout=20) == 0, "App did not exit cleanly")
        else:
            raise RuntimeError(f"App exited unexpectedly with {process.returncode}")
        self.process = None
        self.last_pid = process.pid
        self.log.close()
        self.log = None

    def replace_package(self, project_id):
        directory = self.output / "Installed apps/.recon-update-acceptance"
        directory.mkdir()
        incoming = directory / "incoming"
        command("/usr/bin/ditto", str(self.bundle), str(incoming))
        # Distinguish the previous copy without modifying the shipped archive.
        marker = self.bundle / "Contents/Resources/previous-copy.txt"
        marker.write_text("This file must disappear when the incoming package replaces the app.")
        command("/usr/bin/codesign", "--force", "--sign", "-", str(self.bundle))
        helper = directory / "helper"
        shutil.copy2(self.executable, helper)
        plan = directory / "install.json"
        result_file = self.output / "update-result.txt"
        plan.write_text(json.dumps({
            "target": str(self.bundle), "incoming": str(incoming),
            "backup": str(directory / "previous"), "parent_pid": self.last_pid,
            "tag": f"v{self.version}", "mac": True,
            "result": str(result_file), "confirmation": str(self.update_confirmation),
        }))
        with (self.output / "update-helper.log").open("w") as log:
            result = subprocess.run(
                [str(helper), "--recon-install-update", str(plan)], env=self.env,
                stdout=log, stderr=subprocess.STDOUT, timeout=90,
            )
        require(result.returncode == 0, "Package replacement failed; inspect update-helper.log")
        require(self.update_confirmation.is_file(), "Updated app did not confirm startup")
        require(not marker.exists(), "Incoming package did not replace the previous app")
        require(not result_file.exists(), "Update reported an error")
        require(not directory.exists(), "Successful update did not clean its helper and backup")
        command("/usr/bin/codesign", "--verify", "--deep", "--strict", str(self.bundle))
        restored = MCP(self.mcp_port, self.token)
        restored.connect()
        require(restored.call("get_status")["project_id"] == project_id, "Update lost the active project")
        require(restored.call("list_findings")["findings"], "Update lost the finding")
        self.close_updated_app()
        self.passed("real update helper replaces the local package, confirms startup, retains project data and cleans its backup")

    def close_updated_app(self):
        if not self.updated_closed and self.update_confirmation.is_file():
            pid = json.loads(self.update_confirmation.read_text())["pid"]
            if process_alive(pid):
                terminate_app(pid)
                wait_for("updated app to quit", lambda: not process_alive(pid), timeout=20)
            self.updated_closed = True

    def origin(self, tls=False):
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Origin)
        server.daemon_threads = True
        server.records = []
        server.records_lock = threading.Lock()
        if tls:
            certificate = self.output / "origin.pem"
            key = self.output / "origin-key.pem"
            config = self.output / "origin.cnf"
            config.write_text("[req]\ndistinguished_name=dn\nx509_extensions=ext\nprompt=no\n"
                              "[dn]\nCN=localhost\n[ext]\nsubjectAltName=DNS:localhost,IP:127.0.0.1\n")
            command("/usr/bin/openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
                    "-days", "1", "-config", str(config), "-keyout", str(key), "-out", str(certificate))
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.load_cert_chain(certificate, key)
            server.socket = context.wrap_socket(server.socket, server_side=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.servers.append(server)
        return server

    def proxy_get(self, origin, path, tls=False):
        if tls:
            context = ssl.create_default_context(cafile=self.state / "proxy/root-certificate.pem")
            client = http.client.HTTPSConnection("127.0.0.1", self.proxy_port, timeout=20, context=context)
            client.set_tunnel("localhost", origin.server_port)
            target = path
        else:
            client = http.client.HTTPConnection("127.0.0.1", self.proxy_port, timeout=20)
            target = f"http://127.0.0.1:{origin.server_port}{path}"
        try:
            client.request("GET", target)
            response = client.getresponse()
            body = response.read()
            require(response.status == 200, f"Proxy returned {response.status}")
            return json.loads(body)
        finally:
            client.close()

    def run(self):
        self.package()
        self.launch("first-launch")
        require(self.config.is_file(), "Fresh launch did not create isolated preferences")
        preferences = tomllib.loads(self.config.read_text())
        require(not preferences["proxy"]["enabled"] and not preferences["mcp"]["enabled"],
                "Fresh profile unexpectedly enabled a listener")
        require(preferences["appearance"]["language"] == "en", "Fresh profile did not default to English")
        require(not (self.state / "proxy/root-key.pem").exists(), "Fresh install generated a proxy key")
        self.close()
        self.passed("fresh profile defaults and graceful native Quit")

        self.config.write_text(
            f'[mcp]\nenabled = true\nport = {self.mcp_port}\ntoken = "{self.token}"\n'
            f'[proxy]\nenabled = true\nport = {self.proxy_port}\nallow-lan = false\n'
            '[sending]\nverify-tls = false\ntimeout-secs = 15\n'
        )
        self.launch("workflow")
        mcp = MCP(self.mcp_port, self.token)
        mcp.connect()
        names = {tool["name"] for tool in mcp.request("tools/list")["tools"]}
        require({"send_request", "create_project", "set_intercept", "add_finding"} <= names,
                "Required workflow tools missing from native catalog")
        for token, origin, expected in [("invalid-qa-token", None, 401), (None, "https://example.com", 403)]:
            try:
                mcp.request("ping", token=token, origin=origin)
                raise RuntimeError("MCP accepted invalid authentication or browser origin")
            except urllib.error.HTTPError as error:
                require(error.code == expected, f"Unexpected MCP rejection status: {error.code}")
        self.passed("MCP initialization, typed discovery, token and browser Origin checks")

        project = mcp.call("create_project", name="macOS package acceptance")
        mcp.call("set_scope", hosts=["localhost", "127.0.0.1", "qa.example.test"])
        plain = self.origin()
        secure = self.origin(tls=True)
        body = '{"message":"macOS 验收"}'
        raw = ("POST /repeater HTTP/1.1\r\nHost: qa.example.test\r\n"
               "X-Recon-QA: first\r\nX-Recon-QA: second\r\n"
               f"Content-Type: application/json\r\nContent-Length: {len(body.encode())}\r\n\r\n{body}")
        tab = mcp.call("new_repeater_tab", request=raw, host="127.0.0.1",
                       port=plain.server_port, tls=False, send=True)
        sent = tab["sent"]
        echoed = json.loads(sent["body"])
        require(sent["status"] == 200 and echoed["host"] == "qa.example.test", "Connection target changed Host")
        require(echoed["body"] == body and echoed["markers"] == ["first", "second"], "Request bytes changed")
        exchange = mcp.call("get_exchange", id=sent["id"], part="full")
        require(exchange["request"] == raw, "Logger changed raw request bytes")
        self.passed("Repeater send, independent connection target, duplicate headers, UTF-8 body and Logger readback")

        require(self.proxy_get(plain, "/proxy-http")["path"] == "/proxy-http", "HTTP proxy failed")
        require(self.proxy_get(secure, "/proxy-https", tls=True)["path"] == "/proxy-https", "TLS interception failed")
        key = self.state / "proxy/root-key.pem"
        require(stat.S_IMODE(key.stat().st_mode) == 0o600, "Proxy private key permissions are not 0600")
        require(stat.S_IMODE(key.parent.stat().st_mode) == 0o700, "Proxy directory permissions are not 0700")
        self.passed("HTTP proxy and HTTPS CONNECT/MITM using test-client-only CA trust; private key permissions")

        mcp.call("set_intercept", enabled=True, requests=True, responses=True, hosts=[])
        with concurrent.futures.ThreadPoolExecutor(max_workers=1) as executor:
            pending = executor.submit(self.proxy_get, plain, "/held-original")

            def held(direction):
                rows = mcp.call("list_intercepted")["held"]
                return next((row for row in rows if row["direction"].lower().endswith(direction)), None)

            request = wait_for("held request", lambda: held("request"))
            require(not pending.done(), "Intercepted request did not wait")
            edited = request["message"].replace("/held-original", "/held-edited")
            mcp.call("resolve_intercepted", id=request["id"], action="forward", request=edited)
            response = wait_for("held response", lambda: held("response"))
            require(not pending.done(), "Intercepted response did not wait")
            mcp.call("resolve_intercepted", id=response["id"], action="forward")
            require(pending.result(timeout=20)["path"] == "/held-edited", "Edited request was not forwarded")
            mcp.call("set_intercept", enabled=True, requests=True, responses=False)
            with plain.records_lock:
                count = len(plain.records)
            dropped = executor.submit(self.proxy_get, plain, "/must-not-reach-origin")
            request = wait_for("request to drop", lambda: held("request"))
            mcp.call("resolve_intercepted", id=request["id"], action="drop")
            require(dropped.exception(timeout=20) is not None, "Dropped request unexpectedly completed")
            with plain.records_lock:
                require(len(plain.records) == count, "Dropped request reached the origin")
        mcp.call("set_intercept", enabled=False)
        self.passed("request/response interception, edited Forward and Drop without sending to origin")

        finding = mcp.call("add_finding", title="Package acceptance evidence", severity="info",
                           description="Local synthetic evidence only.", exchange_id=sent["id"])
        mcp.call("update_finding", id=finding["id"], status="confirmed")
        mcp.call("manage_project_resource", action="add", name="qa.marker", type="variable", content="persisted-marker")
        history = mcp.call("get_history", filter='req.path cont "/proxy-"')["exchanges"]
        require(len(history) == 2, "HTTPQL did not find both proxied exchanges")
        other = mcp.call("create_project", name="Other isolated project")
        require(not mcp.call("list_findings")["findings"], "Findings leaked between projects")
        mcp.call("switch_project", id=project["id"])
        require(mcp.call("get_finding", id=finding["id"])["status"] == "Confirmed", "Project switch lost finding")
        require(other["id"] != project["id"], "Project ids collided")
        self.close()
        self.passed("finding evidence, resource save, HTTPQL and project-switch isolation")

        self.launch("restart")
        restored = MCP(self.mcp_port, self.token)
        restored.connect()
        require(restored.call("get_status")["project_id"] == project["id"], "Active project was not restored")
        restored_tab = restored.call("get_repeater_tab", number=tab["number"], part="full")
        require(restored_tab["request"] == raw and restored_tab["status"] == 200, "Repeater was not restored")
        require("macOS" in restored_tab["response"], "Repeater response was not restored")
        require(restored.call("get_finding", id=finding["id"])["status"] == "Confirmed", "Finding was not restored")
        resource = restored.call("get_project_resource", name="qa.marker", part="value")
        require(resource["content"] == "persisted-marker", "Resource was not restored")
        require(restored.call("get_exchange", id=sent["id"], part="request")["content"] == raw,
                "Logger request was not restored")
        require("qa.example.test" in restored.call("get_scope")["hosts"], "Scope was not restored")
        self.close()
        self.passed("restart restores project, Repeater request/response, Logger, finding, resource and scope")
        self.replace_package(project["id"])
        for saved, expected, phase in [
            ("system", "en", "legacy-system-language"),
            ("zh-CN", "zh-CN", "manual-chinese"),
        ]:
            text, changed = re.subn(
                r'(?m)^language\s*=\s*"[^"]*".*$',
                f'language = "{saved}"', self.config.read_text(), count=1,
            )
            require(changed == 1, "Saved language preference was not found")
            self.config.write_text(text)
            self.launch(phase)
            self.close()
            require(tomllib.loads(self.config.read_text())["appearance"]["language"] == expected,
                    f"Language preference did not survive {phase}")
            self.passed(f"{phase}: preference restores and saves as {expected}")

    def cleanup(self):
        self.close_updated_app()
        if self.process and self.process.poll() is None:
            try:
                self.close()
            except Exception:
                self.process.kill()
                self.process.wait(timeout=10)
        if self.log:
            self.log.close()
        for server in self.servers:
            server.shutdown()
            server.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, help="macOS release ZIP (defaults to target/Recon-<version>-macos.zip)")
    parser.add_argument("--output-dir", type=Path, help="new directory for isolated profiles, logs and report")
    args = parser.parse_args()
    require(sys.platform == "darwin", "This test requires macOS and a logged-in graphical session")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    archive = (args.archive or ROOT / f"target/Recon-{version}-macos.zip").resolve()
    if args.output_dir:
        output = args.output_dir.resolve()
        output.mkdir(parents=True, exist_ok=False)
    else:
        output = Path(tempfile.mkdtemp(prefix="recon-macos-acceptance-"))
    print(f"Evidence: {output}", flush=True)
    test = Acceptance(archive, output)
    error = None
    try:
        test.run()
    except Exception as exception:
        error = str(exception)
        print(f"FAIL {error}", file=sys.stderr)
    finally:
        try:
            test.cleanup()
        except Exception as exception:
            error = error or f"Cleanup failed: {exception}"
            print(f"FAIL cleanup: {exception}", file=sys.stderr)
        (output / "report.json").write_text(json.dumps({
            "version": version, "platform": platform.platform(), "archive": str(archive),
            "passed": test.checks, "error": error,
        }, ensure_ascii=False, indent=2) + "\n")
    return 1 if error else 0


if __name__ == "__main__":
    sys.exit(main())
