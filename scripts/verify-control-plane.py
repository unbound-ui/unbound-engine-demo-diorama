#!/usr/bin/env python3
import argparse
import json
import os
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request


def http_json(base_url, method, path, token=None, payload=None):
    headers = {}
    data = None
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(f"{base_url}{path}", data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            raw = resp.read().decode("utf-8")
            return resp.status, json.loads(raw) if raw else None
    except urllib.error.HTTPError as err:
        raw = err.read().decode("utf-8")
        body = json.loads(raw) if raw else None
        return err.code, body


def verify_mode(binary_path, extra_args, expect_debug):
    with tempfile.TemporaryDirectory(prefix="diorama-cp-smoke-") as runtime_dir:
        cmd = [
            binary_path,
            "--headless-ctl",
            "--control-plane-http",
            "--control-plane-runtime-dir",
            runtime_dir,
            *extra_args,
        ]
        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            ready_line = proc.stdout.readline()
            if not ready_line:
                stderr_out = proc.stderr.read()
                raise RuntimeError(f"process exited before ready: {stderr_out}")
            ready = json.loads(ready_line)
            tcp_addr = ready["tcpAddr"]
            token = ready.get("token")
            base_url = f"http://{tcp_addr}"

            status, cmds = http_json(base_url, "GET", "/commands", token)
            assert status == 200, f"GET /commands failed: {status}"
            cmd_names = {c.get("name") for c in cmds if isinstance(c, dict)}
            for required in ("app.capabilities", "app.version", "app.health", "app.graceful_exit"):
                assert required in cmd_names, f"missing required capability {required}"

            if expect_debug:
                assert "world.summary" in cmd_names, "debug mode missing world.summary"
                assert "input.inject" in cmd_names, "debug mode missing input.inject"
                assert "time_machine.seek" in cmd_names, "debug mode missing time_machine.seek"
            else:
                assert "world.summary" not in cmd_names, "default mode leaked world.summary"
                assert "input.inject" not in cmd_names, "default mode leaked input.inject"
                assert "time_machine.seek" not in cmd_names, "default mode leaked time_machine.seek"

            status, ver = http_json(
                base_url, "POST", "/ext", token, {"method": "app.version", "params": {}}
            )
            assert status == 200 and ver["appName"] == "diorama-demo"

            status, health = http_json(
                base_url, "POST", "/ext", token, {"method": "app.health", "params": {}}
            )
            assert status == 200 and health["status"] == "ok"

            status, mcp_list = http_json(
                base_url,
                "POST",
                "/mcp",
                token,
                {"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}},
            )
            assert status == 200
            mcp_names = {t["name"] for t in mcp_list["result"]["tools"]}
            assert {"app_capabilities", "app_version", "app_health", "app_graceful_exit"} <= mcp_names
            if expect_debug:
                assert {"world_summary", "input_inject", "time_machine_seek"} <= mcp_names
            else:
                assert "input_inject" not in mcp_names

            status, exit_resp = http_json(
                base_url,
                "POST",
                "/ext",
                token,
                {"method": "app.graceful_exit", "params": {"reason": "verify-control-plane"}},
            )
            assert status == 200 and exit_resp["accepted"] is True

            exit_code = proc.wait(timeout=10)
            assert exit_code == 0, f"expected clean exit 0, got {exit_code}"
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def main():
    parser = argparse.ArgumentParser(description="Verify diorama-demo IPC/MCP control plane.")
    parser.add_argument("--bin", required=True, help="Path to diorama-demo binary")
    args = parser.parse_args()
    if not os.path.isfile(args.bin):
        raise SystemExit(f"binary not found: {args.bin}")
    verify_mode(args.bin, [], expect_debug=False)
    verify_mode(args.bin, ["--enable-debug-capabilities"], expect_debug=True)
    verify_mode(args.bin, ["--dev-ctl"], expect_debug=True)
    print("verify-control-plane: OK (default + --enable-debug-capabilities + --dev-ctl)")


if __name__ == "__main__":
    main()
