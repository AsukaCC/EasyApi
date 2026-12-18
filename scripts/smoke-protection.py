"""Exercise the release image with an isolated database and synthetic credentials."""
import json
import secrets
import subprocess
import sys
import time
from urllib.error import HTTPError, URLError
from urllib.request import ProxyHandler, Request, build_opener


def main(image):
    container = subprocess.check_output([
        "docker", "run", "--detach", "--publish", "127.0.0.1::8080",
        "--env", "TOTP_ENCRYPTION_KEY=" + secrets.token_hex(32), image
    ], text=True).strip()
    try:
        base = "http://" + subprocess.check_output(
            ["docker", "port", container, "8080/tcp"], text=True
        ).strip()
        http = build_opener(ProxyHandler({}))
        token = None

        def call(path, payload=None, method=None, expected=200):
            headers = {"Content-Type": "application/json"}
            if token:
                headers["Authorization"] = "Bearer " + token
            body = None if payload is None else json.dumps(payload).encode()
            req = Request(base + path, data=body, method=method, headers=headers)
            try:
                response = http.open(req, timeout=10)
            except HTTPError as err:
                response = err
            with response:
                assert response.status == expected, (req.get_method(), path, response.status)
                return json.load(response)

        for _ in range(120):
            try:
                if call("/health") == {"status": "ok"}:
                    break
            except (OSError, URLError):
                pass
            time.sleep(1)
        else:
            raise RuntimeError("service startup timed out")
        with http.open(Request(base + "/setup", headers={"Accept": "text/html"})) as res:
            assert b'id="app"' in res.read()
        print("PASS health and setup page", flush=True)
        admin = {"email": "admin@example.test", "password": secrets.token_urlsafe(24)}
        call("/setup/install", {"admin": admin})
        # The installer hands off to another listener. Only retry a read,
        # never the install, login or protection writes.
        for _ in range(120):
            try:
                if call("/setup/status").get("data", {}).get("needs_setup") is False:
                    break
            except (OSError, URLError):
                pass
            time.sleep(0.1)
        else:
            raise RuntimeError("Installed server did not become ready")
        token = call("/api/v1/auth/login", admin)["data"]["access_token"]
        assert call("/api/v1/auth/me")["data"]["role"] == "admin"
        path = "/api/v1/admin/compliance"
        phrase = call(path)["data"]["ack_phrase_en"]
        assert not call(path + "/accept", {"phrase": phrase})["data"]["required"]
        print("PASS installation and administrator login", flush=True)
        accounts = "/api/v1/admin/accounts"
        account = {"name": "probe-fixture", "platform": "openai", "type": "apikey",
                   "credentials": {"api_key": "synthetic-offline-probe"}, "concurrency": 0}
        imported = call(accounts + "/data", {"data": {"accounts": [account], "proxies": []}})
        assert imported["data"]["account_created"] == 1
        account_id = next(row["id"] for row in call(accounts)["data"]["items"]
                          if row["name"] == account["name"])
        print("PASS synthetic account import and readback", flush=True)
        toggle = accounts + "/" + account_id + "/anti-degrade"
        assert call(toggle, {"enabled": True}, "PUT")["data"]["protection_scope"] == "generic_v1"
        call(toggle + "/integrity", {"mode": "enforce"}, "PUT")
        preview = call(toggle + "?mode=native_baseline")["data"]
        assert preview["runtime"]["integrity_mode"] == "enforce" and preview["enabled"]
        print("PASS protection and integrity preview", flush=True)
        denied = call(toggle, {"enabled": False}, "PUT", expected=400)
        assert denied["reason"] == "PROTECTION_CONFIRM_REQUIRED"
        assert call(toggle + "?mode=native_baseline")["data"]["enabled"]
        audit = "/api/v1/admin/audit-logs"
        entries = call(audit + "?action=account.protection.update&success=false")["data"]["items"]
        entry = next(row for row in entries if row["status_code"] == 400
                     and row["extra"]["params"]["id"] == account_id)
        detail = call(audit + "/" + entry["id"])["data"]
        assert detail["extra"]["enabled"] is False and detail["extra"]["confirm"] is False
        assert not detail.get("request_body")
        print("PASS denied change and redacted audit detail", flush=True)
        call(toggle + "/revert", {"confirm_disable": True})
        assert not call(toggle + "?mode=native_baseline")["data"]["enabled"]
        print("PASS confirmed revert and readback", flush=True)
    finally:
        subprocess.run(["docker", "rm", "--force", "--volumes", container], check=True,
                       stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    main(sys.argv[1])
