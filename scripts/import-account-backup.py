"""Import a trusted administrator's account-export ZIP into its matching candidate."""
import argparse
import hashlib
import http.client
import ipaddress
import json
import os
import sys
import zlib
from urllib.parse import urlsplit
from uuid import UUID
from zipfile import BadZipFile, ZipFile


IMPORT_LIMIT = 8 << 20
PROXY_INTEGERS = {"port", "expires_at", "expiry_warn_days"}
PROXY_STRINGS = {"proxy_key", "name", "protocol", "host", "username", "password",
                 "status", "fallback_mode", "backup_proxy_name"}

ACCOUNT_INTEGERS = {"priority", "concurrency", "expires_at"}
ACCOUNT_STRINGS = {"name", "platform", "type", "notes", "proxy_key"}
ACCOUNT_FIELDS = ACCOUNT_INTEGERS | ACCOUNT_STRINGS | {"credentials", "extra", "rate_multiplier",
                                                      "auto_pause_on_expired"}


def is_i64(value):
    return type(value) is int and -(1 << 63) <= value < (1 << 63)


class BundleError(ValueError):
    """A diagnostic containing only a verified source UUID and a fixed reason."""


def uuid_text(value):
    if not isinstance(value, str) or str(UUID(value)) != value:
        raise ValueError("expected canonical UUID")
    return value


def read_member(archive, name, limit=IMPORT_LIMIT):
    if archive.getinfo(name).file_size > limit:
        raise ValueError("archive member exceeds size limit")
    return archive.read(name)


def read_account(archive, name, origin):
    account = origin["source_account_id"]
    try:
        raw = read_member(archive, name)
    except (BadZipFile, KeyError, ValueError, RuntimeError, EOFError, OSError, zlib.error):
        raise BundleError(f"{account}: cannot read complete account backup") from None
    if hashlib.sha256(raw).hexdigest() != origin["sha256"]:
        raise BundleError(f"{account}: backup digest mismatch")
    return raw


def import_body(origin, data, linked=False):
    metadata = json.dumps(origin, separators=(",", ":")).encode("ascii")
    option = b',"restore_linked_shadow":true' if linked else b""
    return b'{"migration_origin":' + metadata + option + b',"data":' + data + b'}'


def reject_nonfinite(_value):
    raise ValueError("invalid JSON constant")


class JsonObject(tuple):
    """JSON object pairs in source order, distinct from a JSON array."""

    def typed_fields(self, known, account, repeatable=()):
        seen = set()
        for spelling, value in self:
            # Rust folds only ASCII letters when binding a known struct field.
            if not spelling.isascii():
                continue
            name = spelling.lower()
            if name in known:
                if name in seen and name not in repeatable:
                    raise BundleError(f"{account}: repeated field in typed backup data")
                seen.add(name)
                yield name, value


def check_proxy(proxy, account):
    if not isinstance(proxy, JsonObject):
        raise BundleError(f"{account}: invalid proxy record")
    for name, value in proxy.typed_fields(PROXY_INTEGERS | PROXY_STRINGS, account):
        if value is None:
            continue
        if name in PROXY_INTEGERS:
            if not is_i64(value):
                raise BundleError(f"{account}: invalid proxy integer")
        elif not isinstance(value, str):
            raise BundleError(f"{account}: invalid proxy text")


def check_account(row, account):
    for name, value in row.typed_fields(ACCOUNT_FIELDS, account):
        if value is None:
            continue
        if name in ACCOUNT_INTEGERS:
            if not is_i64(value):
                raise BundleError(f"{account}: invalid account integer")
        elif name in ACCOUNT_STRINGS:
            if not isinstance(value, str):
                raise BundleError(f"{account}: invalid account text")
        elif name in ("credentials", "extra"):
            if not isinstance(value, JsonObject):
                raise BundleError(f"{account}: invalid account object")
        elif name == "rate_multiplier" and type(value) not in (float, int):
            raise BundleError(f"{account}: invalid account rate")
        elif name == "auto_pause_on_expired" and type(value) is not bool:
            raise BundleError(f"{account}: invalid account expiry flag")


def check_bundle(raw, origin, linked=False):
    account = origin["source_account_id"]
    # RawValue on the server covers the JSON value itself. The source exporter
    # hashes that same span, without whitespace outside the document.
    if raw[:1] in (b" ", b"\t", b"\r", b"\n") or raw[-1:] in (b" ", b"\t", b"\r", b"\n"):
        raise BundleError(f"{account}: whitespace outside backup digest span")
    if len(raw) + len(import_body(origin, b"", linked)) > IMPORT_LIMIT:
        raise BundleError(f"{account}: import request exceeds 8 MiB")
    try:
        pairs = json.loads(raw.decode("utf-8"), parse_constant=reject_nonfinite,
                           object_pairs_hook=JsonObject)
    except (ValueError, RecursionError):
        raise BundleError(f"{account}: invalid UTF-8 JSON backup") from None
    if not isinstance(pairs, JsonObject):
        raise BundleError(f"{account}: invalid account payload")
    # The Go header decoder and the Rust import endpoint consume scalar fields
    # in wire order. Null leaves the previous scalar value in place.
    scalars = {"type", "version", "exported_at", "skipped_shadows"}
    pack = {}
    for name, value in pairs.typed_fields(scalars | {"accounts", "proxies"}, account, scalars):
        if name in scalars:
            if value is None:
                continue
            if name in ("version", "skipped_shadows"):
                if not is_i64(value):
                    raise BundleError(f"{account}: invalid numeric backup header")
            elif not isinstance(value, str):
                raise BundleError(f"{account}: invalid text backup header")
        pack[name] = value
    if pack.get("type", "") not in ("", "easysub2api-data", "sub2api-data", "sub2api-bundle"):
        raise BundleError(f"{account}: unsupported bundle type")
    if pack.get("version", 0) not in (0, 1):
        raise BundleError(f"{account}: unsupported bundle version")
    accounts = pack.get("accounts")
    proxies = pack.get("proxies")
    skipped = pack.get("skipped_shadows", 0)
    if (not isinstance(accounts, list) or len(accounts) != 1
            or not isinstance(accounts[0], JsonObject) or skipped != 0
            or not isinstance(proxies, list)):
        raise BundleError(f"{account}: invalid single-account backup")
    if len(proxies) + len(accounts) > 10000:
        raise BundleError(f"{account}: bundle exceeds 10000 records")
    check_account(accounts[0], account)
    for proxy in proxies:
        check_proxy(proxy, account)


def inspect_archive(archive, linked=False):
    names = archive.namelist()
    if len(names) != len(set(names)):
        raise ValueError("duplicate ZIP member")
    manifest = json.loads(read_member(archive, "manifest.json"))
    if type(manifest["version"]) is not int or manifest["version"] != 1:
        raise ValueError("unsupported manifest version")
    source = uuid_text(manifest["source_id"])
    seen = set()
    expected = {"manifest.json"}
    verified = []
    counts = {"source_id": source, "exported": 0, "shadow": 0, "unavailable": 0}
    if not isinstance(manifest["entries"], list) or not manifest["entries"]:
        raise ValueError("expected a nonempty account manifest")
    for row in manifest["entries"]:
        account = uuid_text(row["source_account_id"])
        if account in seen:
            raise ValueError("duplicate source account")
        seen.add(account)
        if row["status"] in ("shadow", "unavailable"):
            if "file" in row or "sha256" in row:
                raise ValueError("unexpected file for skipped account")
            counts[row["status"]] += 1
            continue
        name = f"accounts/{account}.json"
        if row["status"] != "exported" or row["file"] != name:
            raise ValueError("invalid exported entry")
        origin = dict(source_id=source, source_account_id=account, sha256=row["sha256"])
        check_bundle(read_account(archive, name, origin), origin, linked)
        expected.add(name)
        counts["exported"] += 1
        verified.append((name, origin))
    if set(names) != expected:
        raise ValueError("unexpected archive member")
    return verified, counts


class TargetError(BundleError):
    def __init__(self, status, message):
        super().__init__(message)
        self.status = status


def linked_receipt(result, origin, preview):
    account = origin["source_account_id"]
    if "linked_shadow" not in result:
        raise BundleError(f"{account}: target lacks linked shadow restore support")
    child = result["linked_shadow"]
    if child is None:
        return None
    if type(child) is not dict or type(child.get("already_bound")) is not bool:
        raise BundleError(f"{account}: invalid linked account receipt")
    try:
        if uuid_text(child.get("source_account_id")) == account:
            raise ValueError("duplicate source")
        if not preview or child["already_bound"]:
            uuid_text(child.get("account_id"))
    except ValueError:
        raise BundleError(f"{account}: invalid linked account identity") from None
    return child


def confirmed_target(result, origin):
    account = origin["source_account_id"]
    receipt = result.get("migration_binding")
    if (not isinstance(receipt, dict)
            or any(receipt.get(k) != origin[k] for k in ("source_id", "source_account_id"))):
        raise BundleError(f"{account}: target binding does not match the source account")
    if type(receipt.get("row_index")) is not int or receipt["row_index"] != 0:
        raise BundleError(f"{account}: invalid single-account receipt index")
    try:
        return uuid_text(receipt.get("account_id"))
    except ValueError:
        raise BundleError(f"{account}: invalid target account identity") from None


def post_account(connection, host, port, endpoint, headers, origin, body):
    conn = connection(host, port, timeout=30)
    try:
        key = f"account-import-{origin['source_id']}-{origin['source_account_id']}"
        conn.request("POST", endpoint, body, {**headers, "Idempotency-Key": key})
        response = conn.getresponse()
        if response.status != 200:
            detail = ""
            if response.status in (409, 503):
                try:
                    error = json.loads(response.read(65536))
                except (ValueError, UnicodeError):
                    error = None
                reasons = {
                    "MIGRATION_SHADOW_SNAPSHOT_REQUIRED": "rebuild the candidate from the matching source snapshot",
                    "MIGRATION_SHADOW_CONFLICT": "review the active child, its route and its binding",
                    "MIGRATION_BINDING_INCONSISTENT": "reconcile the candidate binding and import receipts before retrying",
                    "IDEMPOTENCY_KEY_CONFLICT": "the prior import used a different request for this source account",
                    "MIGRATION_SOURCE_MISMATCH": "source does not match the candidate",
                    "ACCOUNT_ALREADY_BOUND": "source account is bound to a different import",
                    "MIGRATION_SOURCE_ACCOUNT_DELETED": "the account was deleted in the source snapshot",
                    "MIGRATION_BILLING_PROBE_CONFLICT": "billing probe account, route or rate differs from the source snapshot",
                    "MIGRATION_OLLAMA_USAGE_CONFLICT": "Ollama account, proxy or group state differs from the source snapshot",
                    "MIGRATION_ACCOUNT_FINGERPRINT_CONFLICT": "compare the current model fingerprint in the backup with the matching source account",
                    "MIGRATION_ACCOUNT_PROTECTION_CONFLICT": "compare the account backup with the matching source protection snapshot",
                    "MIGRATION_ACCOUNT_SETTINGS_CONFLICT": "compare concurrency, priority, account billing rate, expiry and auto-pause with the paired source",
                    "MIGRATION_ACCOUNT_SETTINGS_INCONSISTENT": "reconcile the candidate account inventory with the paired source",
                    "MIGRATION_ACCOUNT_TIMESTAMP_CONFLICT": "rebuild the candidate from the same source snapshot",
                    "MIGRATION_TARGET_DELETED": "the bound target account was deleted",
                    "MIGRATION_ACCOUNT_FALLBACK_CONFLICT": "check the current and original proxies, their backup endpoints, status, expiry and warning days",
                    "MIGRATION_ACCOUNT_ROUTE_CONFLICT": "compare the assigned and backup proxy endpoints, status, expiry and warning days with the paired source",
                    "MIGRATION_PROXY_CONFLICT": "check for missing or ambiguous proxy dependencies and compare the exported settings with the target",
                    "MIGRATION_ACCOUNT_KIND_MISMATCH": "source account platform, type or shadow status differs",
                    "MIGRATION_GROUP_MISMATCH": "reconcile group membership IDs, priorities and deletion status with the source snapshot",
                }
                reason = error.get("reason") if isinstance(error, dict) else None
                if isinstance(reason, str) and reason in reasons:
                    detail = " (" + reasons[reason] + ")"
            message = f'{origin["source_account_id"]}: HTTP {response.status}{detail}'
            raise TargetError(response.status, message)
        raw = response.read(65537)
        if len(raw) > 65536:
            raise ValueError("oversized server receipt")
        envelope = json.loads(raw)
        if (not isinstance(envelope, dict) or type(envelope.get("code")) is not int
                or envelope["code"] != 0 or not isinstance(envelope.get("data"), dict)):
            raise ValueError("invalid server receipt")
        return envelope["data"]
    except TargetError:
        raise
    except (OSError, http.client.HTTPException, ValueError, RecursionError):
        # Never print request headers, upstream bodies or exception text.
        stage = "preflight" if endpoint.endswith("/preflight") else "import"
        raise BundleError(f"{origin['source_account_id']}: {stage} receipt unavailable; "
                          "retry with the same ZIP and target") from None
    finally:
        conn.close()


def summarize_groups(counts, result):
    label = "already_bound" if result["already_bound"] else "would_restore"
    totals = counts.setdefault("group_memberships", {}).setdefault(label, {})
    audit = result.get("group_memberships")
    if audit is None:
        # Older targets and candidates without a group snapshot provide no comparison.
        totals["unreported_accounts"] = totals.get("unreported_accounts", 0) + 1
        return
    fields = ("source", "destination", "missing", "additional", "priority_changed", "group_state_changed")
    if isinstance(audit, dict) and "created_at_changed" in audit:
        fields += ("created_at_changed",)
    if not isinstance(audit, dict) or any(type(audit.get(k)) is not int or audit[k] < 0 for k in fields):
        raise BundleError("invalid group membership audit")
    common = audit["source"] - audit["missing"]
    if (common != audit["destination"] - audit["additional"]
            or audit["priority_changed"] > common or audit.get("created_at_changed", 0) > common
            or audit["group_state_changed"] > audit["source"]):
        raise BundleError("inconsistent group membership audit")
    different = any(audit[k] for k in fields[2:])
    totals["compared_accounts"] = totals.get("compared_accounts", 0) + 1
    totals["accounts_with_differences"] = totals.get("accounts_with_differences", 0) + int(different)
    for k in fields:
        totals[k] = totals.get(k, 0) + audit[k]
    if different:
        details = ", ".join(f"{k}={audit[k]}" for k in fields[2:] if audit[k])
        print(f"{result['source_account_id']}: group memberships differ ({details})", file=sys.stderr)


def summarize_export_settings(counts, result):
    label = "already_bound" if result["already_bound"] else "would_restore"
    totals = counts.setdefault("account_export_settings", {}).setdefault(label, {})
    fields = result.get("export_setting_differences")
    if fields is None:
        totals["unreported_accounts"] = totals.get("unreported_accounts", 0) + 1
        return
    allowed = ("concurrency", "priority", "rate_multiplier", "expires_at", "auto_pause_on_expired")
    if (not isinstance(fields, list) or any(k not in allowed for k in fields)
            or len(set(fields)) != len(fields)):
        raise BundleError("invalid account export settings audit")
    totals["compared_accounts"] = totals.get("compared_accounts", 0) + 1
    totals["accounts_with_differences"] = totals.get("accounts_with_differences", 0) + int(bool(fields))
    for field in fields:
        totals[field] = totals.get(field, 0) + 1
    if fields:
        print(f"{result['source_account_id']}: account settings differ ({', '.join(fields)})", file=sys.stderr)


def summarize_routes(counts, result):
    label = "already_bound" if result["already_bound"] else "would_restore"
    totals = counts.setdefault("proxy_routes", {}).setdefault(label, {})
    if "proxy_routes" not in result:
        totals["unreported_accounts"] = totals.get("unreported_accounts", 0) + 1
        return
    routes = result["proxy_routes"]
    sides = ("current", "fallback_origin")
    if not isinstance(routes, dict) or set(routes) != set(sides):
        raise BundleError("invalid proxy route audit")
    allowed = {"endpoint", "fallback_mode", "status", "expires_at", "expiry_warn_days",
               "backup_endpoint", "backup_status", "backup_expires_at", "backup_expiry_warn_days"}
    differences = []
    for side in sides:
        checks = routes[side]
        if (not isinstance(checks, dict) or "endpoint" not in checks or not allowed.issuperset(checks)
                or any(type(v) is not bool for v in checks.values())
                or (len(checks) > 1 and not checks["endpoint"])
                or ("backup_endpoint" in checks and checks.get("fallback_mode") is not True)
                or (any(k in checks for k in ("backup_status", "backup_expires_at", "backup_expiry_warn_days"))
                    and checks.get("backup_endpoint") is not True)):
            raise BundleError("invalid proxy route field comparison")
        fields = totals.setdefault(side, {})
        for field, same in checks.items():
            metric = fields.setdefault(field, {"compared": 0, "different": 0})
            metric["compared"] += 1
            if not same:
                metric["different"] += 1
                differences.append(f"{side}.{field}")
    totals["compared_accounts"] = totals.get("compared_accounts", 0) + 1
    totals["accounts_with_differences"] = totals.get("accounts_with_differences", 0) + int(bool(differences))
    if differences:
        source = uuid_text(result["source_account_id"])
        print(f"{source}: proxy routes differ ({', '.join(differences)})", file=sys.stderr)


def summarize_capacity(counts, result):
    capacity = result.get("anthropic_capacity")
    if capacity is None:
        return
    # Already-bound accounts replay their first receipt. Keep those figures out of the preview total.
    label = "already_bound" if result["already_bound"] else "would_restore"
    totals = counts.setdefault("anthropic_capacity", {}).setdefault(label, {})
    for field in ("rpm_buckets_sampled", "restored_minute_requests", "sessions_sampled",
                  "session_members_restored", "bindings_expired", "bindings_restored",
                  "bindings_kept_on_destination"):
        value = capacity[field]
        if field == "restored_minute_requests" and value is None:
            value = 0
        if type(value) is not int or value < 0:
            raise ValueError("invalid account capacity receipt")
        totals[field] = totals.get(field, 0) + value


def run(target, path, check_target=False, linked=False):
    url = urlsplit(target)
    host = url.hostname
    if not host or url.username is not None or url.password is not None or url.query or url.fragment:
        raise ValueError("invalid target URL")
    if url.scheme == "https":
        connection = http.client.HTTPSConnection
    elif url.scheme == "http" and (host == "localhost" or ipaddress.ip_address(host).is_loopback):
        connection = http.client.HTTPConnection
    else:
        raise ValueError("HTTPS or loopback HTTP required")
    token = os.environ["EASYAPI_IMPORT_SESSION"]
    if not token:
        raise ValueError("target administrator session required")
    endpoint = url.path.rstrip("/") + "/api/v1/admin/accounts/data"
    headers = {"Authorization": "Bearer " + token, "Content-Type": "application/json"}
    with ZipFile(path) as archive:
        verified, counts = inspect_archive(archive, linked)
        if linked and not verified:
            raise BundleError("linked shadow restore requires an exported parent account")
        if check_target:
            counts.update(would_create=0, already_bound=0, failed=0)
            if linked:
                counts.update(shadow_would_create=0, shadow_already_bound=0)
        for name, origin in verified:
            data = read_account(archive, name, origin)
            body = import_body(origin, data, linked)
            stages = (True,) if check_target else ((True, False) if linked else (False,))
            for preview in stages:
                try:
                    result = post_account(connection, host, url.port,
                                          endpoint + ("/preflight" if preview else ""),
                                          headers, origin, body)
                except TargetError as error:
                    if check_target and error.status in (400, 409):
                        counts["failed"] += 1
                        print(error, file=sys.stderr, flush=True)
                        continue
                    raise
                child = linked_receipt(result, origin, preview) if linked else None
                if preview:
                    if (result.get("preflight") is not True
                            or type(result.get("already_bound")) is not bool
                            or any(result.get(k) != origin[k] for k in ("source_id", "source_account_id"))):
                        raise BundleError(f"{origin['source_account_id']}: target preflight receipt mismatch")
                    if check_target:
                        counts["already_bound" if result["already_bound"] else "would_create"] += 1
                        summarize_groups(counts, result)
                        summarize_export_settings(counts, result)
                        summarize_routes(counts, result)
                        summarize_capacity(counts, result)
                        if "antigravity_internal_error_rounds" in result:
                            rounds = result["antigravity_internal_error_rounds"]
                            if type(rounds) is not int or rounds <= 0:
                                raise BundleError("invalid Antigravity error counter in target receipt")
                            label = "already_bound" if result["already_bound"] else "would_restore"
                            totals = counts.setdefault("antigravity_internal_errors", {}).setdefault(
                                label, {"accounts": 0, "rounds": 0})
                            totals["accounts"] += 1
                            totals["rounds"] += rounds
                        if child:
                            summarize_groups(counts, child)
                            summarize_export_settings(counts, child)
                            summarize_routes(counts, child)
                            counts["shadow_already_bound" if child["already_bound"] else "shadow_would_create"] += 1
                else:
                    parent_target = confirmed_target(result, origin)
                    if child and child["account_id"] == parent_target:
                        raise BundleError(f"{origin['source_account_id']}: duplicate target binding")
                    print(origin["source_account_id"], parent_target, flush=True)
                    if child:
                        print(child["source_account_id"], child["account_id"], flush=True)
        if check_target:
            print(json.dumps(counts))
            if counts["failed"]:
                raise SystemExit(1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check-target", action="store_true",
                      help="rehearse each source account against the target and roll back its transaction")
    mode.add_argument("--check-only", action="store_true",
                      help="verify the ZIP locally and print counts by export status")
    parser.add_argument("--include-linked-shadows", action="store_true",
                        help="restore each exported parent’s active child from the matching candidate")
    parser.add_argument("target", nargs="?", help="candidate server URL for import")
    parser.add_argument("zip")
    args = parser.parse_args()
    try:
        if args.check_only:
            if args.target is not None or args.include_linked_shadows:
                parser.error("--check-only takes the ZIP path alone")
            with ZipFile(args.zip) as archive:
                _, summary = inspect_archive(archive)
            print(json.dumps(summary))
        elif args.target is None:
            parser.error("target URL required for import")
        else:
            run(args.target, args.zip, args.check_target, args.include_linked_shadows)
    except BundleError as error:
        sys.exit(str(error))
    except (BadZipFile, KeyError, ValueError, TypeError, AttributeError, OSError, RuntimeError, http.client.HTTPException):
        sys.exit("Invalid backup, target, session or response. Check the archive and target before retrying.")
