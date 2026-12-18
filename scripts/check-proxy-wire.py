"""Exercise both directions of the original Go proxy JSON handlers and the Docker UI."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PIN = '385a7400af04b522122bcf9343009d8519955719'


def main():
    migrated = len(sys.argv) > 2 and sys.argv[2] in ('--migrated-candidate', '--migrated-rates', '--migrated-user-keys')
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and not migrated):
        raise SystemExit('usage: check-proxy-wire.py PINNED_CHECKOUT LOCAL_IMAGE|--migrated-candidate|--migrated-rates|--migrated-user-keys [LOCAL_IMAGE]')
    source = Path(sys.argv[1]).resolve()
    head = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=source, text=True).strip()
    if head != PIN:
        raise SystemExit('upstream checkout does not match the pinned revision')
    subprocess.run(['git', 'diff', '--quiet', 'HEAD', '--', 'backend'], cwd=source, check=True)
    with tempfile.TemporaryDirectory(prefix='easyapi-proxy-wire-') as tmp:
        binary = Path(tmp) / 'handler-test'
        overlay = Path(tmp) / 'overlay.json'
        injected = source / 'backend/internal/handler/admin/easyapi_proxy_wire_test.go'
        overlay.write_text(json.dumps({'Replace': {str(injected): str(ROOT / 'scripts/legacy_proxy_wire_test.go')}}))
        subprocess.run(['go', 'test', '-mod=readonly', '-p=2', '-overlay', str(overlay), '-c',
                        '-o', str(binary), './internal/handler/admin'], cwd=source / 'backend', check=True)
        subprocess.run([str(binary), '-test.run=^TestEasyApi(BatchDeleteJSON|BatchCreateJSON|ManualProxyJSON|OriginalScheduleToggle|OriginalBatchAccountReset|TempRecovery|RevertProxyJSON|FileImportProbeCalls|ProxyCreateReceipt)$', '-test.v'], check=True)
        if migrated:
            # The rehearsal opens SQLite with both binaries; their embedded SQLx chains must match.
            subprocess.run(['cargo','build','--locked','--features','legacy-postgres','--bins',
                            '--target-dir',str(ROOT/'target')], cwd=ROOT, check=True)
            subprocess.run([sys.executable, '-u', 'scripts/smoke-legacy-users.py', str(source),
                            '--creation-browser', '--proxy-go-test', str(binary),
                            *(['--account-rates'] if sys.argv[2] in ('--migrated-rates','--migrated-user-keys') else []),
                            *(['--admin-user-keys'] if sys.argv[2] == '--migrated-user-keys' else []),
                            *(['--candidate-image', sys.argv[3]] if len(sys.argv) == 4 else [])], cwd=ROOT, check=True)
            return
        subprocess.run(['node', 'scripts/check-proxy-export.cjs', sys.argv[2]], cwd=ROOT,
                       env={**os.environ, 'EASYAPI_PROXY_GO_TEST': str(binary)}, check=True)


if __name__ == '__main__':
    main()
