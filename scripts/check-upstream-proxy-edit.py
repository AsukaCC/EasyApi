"""Run the pinned Go proxy repository tests against a disposable loopback PostgreSQL."""
import json
import os
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile

PIN = '385a7400af04b522122bcf9343009d8519955719'


def function(source, name):
    match = re.search(r'^func ' + name + r'\(.*?^\}$', source, re.M | re.S)
    if not match:
        raise ValueError(f'Missing pinned Go function {name}')
    return match.group()


def main(source, expiry=False):
    assert subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=source, text=True).strip() == PIN
    pkg = source / 'backend/internal/repository'
    subprocess.run(['git', 'diff', '--quiet', 'HEAD', '--', 'backend'], cwd=source, check=True)
    harness = pkg / 'integration_harness_test.go'
    # The selected tests use PG, never Redis.
    hook = '''func TestMain(m *testing.M) {
    if dsn := os.Getenv("EASYAPI_LOCAL_PG_TEST_DSN"); dsn != "" {
        ctx := context.Background()
        if err := timezone.Init("UTC"); err != nil { panic("timezone init failed") }
        var err error
        integrationDB, err = openSQLWithRetry(ctx, dsn, 30*time.Second)
        if err != nil { panic("temporary postgres did not start") }
        if err = ApplyMigrations(ctx, integrationDB); err != nil { panic("upstream migrations failed") }
        integrationEntClient = dbent.NewClient(dbent.Driver(entsql.OpenDB(dialect.Postgres, integrationDB)))
        code := m.Run()
        integrationEntClient.Close()
        os.Exit(code)
    }'''
    with tempfile.TemporaryDirectory(prefix='easyapi-edit-contract-') as tmp:
        tmp = Path(tmp)
        (tmp / 'harness.go').write_text(harness.read_text().replace('func TestMain(m *testing.M) {', hook, 1))
        duplicate = pkg / 'easyapi_proxy_edit_test.go'
        # The full tagged integration package still has numeric-ID fixtures.
        # Compile only the exercised functions and their upstream fixture helpers.
        selected = Path(__file__).with_name('legacy_proxy_edit_test.go').read_text()
        selected = selected.replace('import (', '''import (
            "time"
            dbent "github.com/AsukaCC/EasySub2api/ent"
            dbaccount "github.com/AsukaCC/EasySub2api/ent/account"''', 1)
        for file, names in [
            ('fixtures_integration_test.go', ['mustCreateProxy', 'mustCreateAccount']),
            ('account_repo_ollama_cloud_usage_integration_test.go', ['TestProxyIdentityUpdateInvalidatesOllamaSnapshotAndRejectsInFlightCAS']),
            ('upstream_billing_probe_persistence_integration_test.go', ['TestProxyIdentityUpdateInvalidatesProbeAndRejectsInFlightSnapshot']),
        ]:
            original = (pkg / file).read_text()
            for name in names:
                body = function(original, name)
                if name == 'TestProxyIdentityUpdateInvalidatesProbeAndRejectsInFlightSnapshot':
                    assert body.count('[]int64') == 2
                    body = body.replace('[]int64', '[]string')  # Current upstream UUIDs.
                selected += '\n' + body + '\n'
        (tmp / 'selected.go').write_text(selected)
        files = {str(path): '' for path in pkg.glob('*_test.go')}
        files.update({str(harness): str(tmp / 'harness.go'), str(duplicate): str(tmp / 'selected.go')})
        if expiry:
            for name in ['proxy_expiry_integration_test.go', 'proxy_repeated_expiry_integration_test.go']:
                # The pinned tests still declare account/proxy UUIDs as integers.
                # Keep integer counts and production Go/SQL intact.
                code = (pkg / name).read_text().replace('*int64','*string').replace('[]int64','[]string')
                code = code.replace('backupID *string) int64 {','backupID *string) string {')
                code = code.replace('mkAccountWithProxy(proxyID string) int64 {','mkAccountWithProxy(proxyID string) string {')
                fixture = tmp / name
                fixture.write_text(code)
                files[str(pkg / name)] = str(fixture)
        (tmp / 'overlay.json').write_text(json.dumps({'Replace': files}))
        binary = tmp / 'repo-test'
        subprocess.run(['go','test','-mod=readonly','-p=2','-tags=integration','-overlay',str(tmp/'overlay.json'),'-c','-o',str(binary),'./internal/repository'],cwd=source/'backend',check=True)
        password = secrets.token_urlsafe(24)
        env = {**os.environ, 'POSTGRES_PASSWORD':password}
        container = subprocess.check_output(['docker','run','-d','-e','POSTGRES_PASSWORD','-p','127.0.0.1::5432','postgres:16-alpine'],env=env,text=True).strip()
        try:
            addr = subprocess.check_output(['docker','port',container,'5432/tcp'],text=True).strip()
            assert addr.startswith('127.0.0.1:') and addr[10:].isdigit()
            env['EASYAPI_LOCAL_PG_TEST_DSN'] = f'postgres://postgres:{password}@{addr}/postgres?sslmode=disable&TimeZone=UTC'
            pattern = '^TestProxyExpirySuite$' if expiry else '^Test(EasyApiEmailBlacklistStorage|EasyApiAdminKeyGroupStorage|EasyApiAccountResetStorage|EasyApiAccountDeleteStorage|EasyApiBulkAccountSchedulingStorage|EasyApiBulkAccountFilterAndGroupStorage|EasyApiBulkAccountScalarStorage|EasyApiBulkAccountRates|EasyApiQualitySnapshot|EasyApiManualProxyMeasurement|EasyApiBatchProxyStorageBounds|EasyApiExplicitProxyCreation|EasyApiDuplicateProxyEdit|EasyApiProxySoftDelete|ProxyIdentityUpdateInvalidatesProbeAndRejectsInFlightSnapshot|ProxyIdentityUpdateInvalidatesOllamaSnapshotAndRejectsInFlightCAS)$'
            subprocess.run([str(binary),'-test.v','-test.run='+pattern],cwd=pkg,env=env,check=True)
        finally:
            subprocess.run(['docker','rm','-fv',container],stdout=subprocess.DEVNULL,check=True)


if __name__ == '__main__':
    if len(sys.argv) not in (2,3) or (len(sys.argv)==3 and sys.argv[2]!='--expiry'):
        raise SystemExit('usage: check-upstream-proxy-edit.py PINNED_CHECKOUT [--expiry]')
    main(Path(sys.argv[1]).resolve(), len(sys.argv)==3)
