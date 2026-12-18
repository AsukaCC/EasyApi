import hashlib
import io
import importlib.util
import json
import os
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import Mock, patch
from uuid import uuid4
from zipfile import ZIP_DEFLATED, ZipFile


SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "import-account-backup.py"
spec = importlib.util.spec_from_file_location("account_backup", SCRIPT)
backup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(backup)


class AccountBackupPreflight(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / "accounts.zip"
        self.source = str(uuid4())
        self.accounts = [str(uuid4()), str(uuid4())]
        self.pack = {"accounts": [{"name": "example", "platform": "gemini", "type": "apikey",
                                   "credentials": {"api_key": str(uuid4())}}], "proxies": []}

    def archive(self, last):
        entries = []
        with ZipFile(self.path, "w", ZIP_DEFLATED) as archive:
            for account, raw in zip(self.accounts, [json.dumps(self.pack).encode(), last]):
                name = f"accounts/{account}.json"
                archive.writestr(name, raw)
                entries.append({"source_account_id": account, "status": "exported", "file": name,
                                "sha256": hashlib.sha256(raw).hexdigest()})
            archive.writestr("manifest.json", json.dumps({"version": 1, "source_id": self.source,
                                                         "entries": entries}))

    def test_late_invalid_bundle_fails_before_first_post(self):
        invalid = [
            {**self.pack, "version": True}, {**self.pack, "version": 1.0},
            {**self.pack, "type": "unknown"}, {**self.pack, "proxies": [{}] * 10000},
            {**self.pack, "extra": float("nan")},
            {**self.pack, "skipped_shadows": False}, {**self.pack, "Skipped_Shadows": 1},
            {**self.pack, "proxies": [{"port": True}]},
            {**self.pack, "proxies": [{"expires_at": 1 << 63}]},
            {**self.pack, "proxies": [{"host": []}]},
            *({**self.pack, "accounts": [{**self.pack["accounts"][0], field: value}]}
              for field, value in [("priority", False), ("concurrency", 1.0),
                                   ("expires_at", 1 << 63), ("notes", {}),
                                   ("credentials", []), ("extra", []),
                                   ("rate_multiplier", False), ("auto_pause_on_expired", 1)]),
        ]
        malformed = [
            b'{"accounts":[{}],"accounts":[{}],"proxies":[]}',
            b'{"accounts":[{}],"proxies":[{"port":null,"port":8080}]}',
            b'{"Accounts":[{}],"accounts":[{}],"proxies":[]}',
            b'{"accounts":[{"priority":false,"priority":null}],"proxies":[]}',
            b'{"accounts":[{"TYPE":"oauth","Type":"oauth"}],"proxies":[]}',
            b'{"accounts":[{"Credentials":[]}],"proxies":[]}',
            b'{"accounts":[{}],"proxies":[{"Port":1,"PORT":2}]}',
            b'{"accounts":[{}],"proxies":[{"Port":false}]}',
            b'{"accounts":[{}],"proxies":[],"Exported_At":[],"exported_at":"today"}',
            b'{"accounts":[{}],"proxies":[],"VERSION":false,"version":1}',
            json.dumps(self.pack).encode("utf-16"),
            json.dumps(self.pack).encode() + b"\n",
        ]
        for raw in [*(json.dumps(p).encode() for p in invalid), *malformed]:
            with self.subTest(size=len(raw)):
                self.archive(raw)
                with patch.dict(os.environ, EASYAPI_IMPORT_SESSION="synthetic"), \
                        patch.object(backup.http.client, "HTTPConnection") as connect:
                    with self.assertRaisesRegex(backup.BundleError, self.accounts[-1]):
                        backup.run("http://localhost", self.path)
                    connect.assert_not_called()

    def test_free_form_objects_and_unknown_fields_preserve_original_bytes(self):
        raw = (b'{"ACCOUNTS":[{"Priority":null,"Credentials":{"token":"A","TOKEN":"B"},'
               b'"Extra":{"type":1,"type":2}}],"Proxies":[{"PORT":null,"other":1,"other":2}],'
               b'"TYPE":"ignored","type":"sub2api-data","Type":null,"VERSION":2,"version":1,'
               b'"SKIPPED_SHADOWS":1,"skipped_shadows":0,"Skipped_Shadows":null,'
               b'"EXPORTED_AT":"today","Exported_At":null,"other":1,"other":2}')
        self.archive(raw)
        with ZipFile(self.path) as archive:
            verified, counts = backup.inspect_archive(archive)
            self.assertEqual(counts["exported"], 2)
            name, origin = verified[-1]
            self.assertEqual(origin["sha256"], hashlib.sha256(raw).hexdigest())
            self.assertTrue(backup.import_body(origin, archive.read(name)).endswith(raw + b"}"))

    def test_changed_member_after_inspection_is_not_sent(self):
        self.archive(json.dumps(self.pack).encode())
        checked = backup.inspect_archive

        def inspect_then_change(archive, linked):
            verified, counts = checked(archive, linked)
            archive.read = Mock(return_value=b'{"changed":"synthetic"}')
            return verified, counts

        with patch.dict(os.environ, EASYAPI_IMPORT_SESSION="synthetic"), \
                patch.object(backup, "inspect_archive", side_effect=inspect_then_change), \
                patch.object(backup, "post_account") as post:
            with self.assertRaisesRegex(backup.BundleError, self.accounts[0] + ": backup digest mismatch"):
                backup.run("http://localhost", self.path)
            post.assert_not_called()

    def test_retry_after_lost_receipt_sends_same_per_account_key_and_payload(self):
        self.archive(json.dumps(self.pack).encode())
        targets = {source: str(uuid4()) for source in self.accounts}
        with patch.dict(os.environ, EASYAPI_IMPORT_SESSION="synthetic"), \
                patch.object(backup.http.client, "HTTPConnection") as connect:
            connections = [Mock() for _ in range(4)]
            connect.side_effect = connections
            for conn, source in zip(connections, self.accounts * 2):
                response = conn.getresponse.return_value
                response.status = 200
                binding = dict(source_id=self.source, source_account_id=source,
                               account_id=targets[source], row_index=0)
                response.read.return_value = json.dumps({
                    "code": 0, "data": {"migration_binding": binding}}).encode()
            connections[1].getresponse.side_effect = ConnectionResetError("synthetic-private-detail")
            first = io.StringIO()
            with redirect_stdout(first), self.assertRaises(backup.BundleError) as failure:
                backup.run("http://localhost", self.path)
            self.assertEqual(str(failure.exception), self.accounts[1] +
                             ": import receipt unavailable; retry with the same ZIP and target")
            again = io.StringIO()
            with redirect_stdout(again):
                backup.run("http://localhost", self.path)
            lines = [source + " " + targets[source] for source in self.accounts]
            self.assertEqual(first.getvalue().splitlines(), lines[:1])
            self.assertEqual(again.getvalue().splitlines(), lines)
            for index, source in enumerate(self.accounts):
                request = connections[index].request.call_args
                self.assertEqual(request, connections[index + 2].request.call_args)
                self.assertEqual(request.args[3]["Idempotency-Key"], f"account-import-{self.source}-{source}")
            for conn in connections:
                conn.close.assert_called_once()

    def test_wrong_receipt_index_stops_before_next_account(self):
        self.archive(json.dumps(self.pack).encode())
        for index in (None, False, 7):
            binding = dict(source_id=self.source, source_account_id=self.accounts[0],
                           account_id=str(uuid4()), row_index=index)
            with self.subTest(index=index), patch.dict(os.environ, EASYAPI_IMPORT_SESSION="synthetic"), \
                    patch.object(backup, "post_account", return_value={"migration_binding": binding}) as post:
                with self.assertRaisesRegex(backup.BundleError, "receipt index"):
                    backup.run("http://localhost", self.path)
                post.assert_called_once()

    def test_older_target_must_acknowledge_shadow_request_before_import(self):
        self.archive(json.dumps(self.pack).encode())
        def older_server(_connection, _host, _port, path, _headers, origin, body):
            self.assertTrue(path.endswith("/preflight"))
            self.assertIs(json.loads(body)["restore_linked_shadow"], True)
            return dict(origin, preflight=True, already_bound=False)
        with patch.dict(os.environ, EASYAPI_IMPORT_SESSION="synthetic"), \
                patch.object(backup, "post_account", side_effect=older_server) as post:
            with self.assertRaisesRegex(backup.BundleError, "lacks linked shadow"):
                backup.run("http://localhost", self.path, linked=True)
            post.assert_called_once()

    def test_preflight_counts_account_setting_changes_separately_from_unsampled_sources(self):
        counts = {}
        result = dict(source_account_id=self.accounts[0], already_bound=True)
        backup.summarize_export_settings(counts, result)
        with patch('sys.stderr'):
            backup.summarize_export_settings(counts, dict(result, export_setting_differences=['expires_at']))
        backup.summarize_export_settings(counts, dict(result, already_bound=False, export_setting_differences=[]))
        self.assertEqual(counts['account_export_settings'], {
            'already_bound': dict(unreported_accounts=1, compared_accounts=1, accounts_with_differences=1, expires_at=1),
            'would_restore': dict(compared_accounts=1, accounts_with_differences=0)})
        with self.assertRaises(backup.BundleError):
            backup.summarize_export_settings(counts, dict(result, export_setting_differences=['credentials']))

    def test_explicit_null_headers_use_the_server_defaults(self):
        self.archive(json.dumps({**self.pack, "type": None, "version": None}).encode())
        with ZipFile(self.path) as archive:
            self.assertEqual(backup.inspect_archive(archive)[1]["exported"], 2)

    def test_exact_post_limit_and_compatible_headers(self):
        for kind in ["", "easysub2api-data", "sub2api-data", "sub2api-bundle"]:
            raw = json.dumps({**self.pack, "type": kind, "version": 1}).encode()
            origin = {"source_id": self.source, "source_account_id": self.accounts[-1],
                      "sha256": hashlib.sha256(raw).hexdigest()}
            # Whitespace inside the document is retained by the source digest.
            room = (8 << 20) - len(backup.import_body(origin, raw))
            padded = raw[:-1] + b" " * room + raw[-1:]
            self.archive(padded)
            with ZipFile(self.path) as archive:
                self.assertEqual(backup.inspect_archive(archive)[1]["exported"], 2)
            with ZipFile(self.path) as archive, self.assertRaisesRegex(backup.BundleError, "8 MiB"):
                backup.inspect_archive(archive, linked=True)
            self.archive(padded[:-1] + b" }")
            with ZipFile(self.path) as archive, self.assertRaisesRegex(backup.BundleError, "8 MiB"):
                backup.inspect_archive(archive)
