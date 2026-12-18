"""Check a real, disposable upstream PostgreSQL schema against a local SQLite fixture."""

import argparse
import hashlib
import hmac
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import signal
import socket
import sqlite3
import subprocess
import tempfile
import time
from decimal import Decimal

BASELINE = '895bbb145330b837e5bee817749dda7a13326dac'
PREVIOUS = '385a7400af04b522122bcf9343009d8519955719'
ROOT = Path(__file__).resolve().parents[1]


def login_rehearsal(cli, target, source, env, admin_id, passwords, seed, ordinary_id, browser, access=None, keys=None):
    def snapshot_digest():
        with sqlite3.connect(target.as_uri()+'?mode=ro', uri=True) as db:
            return hashlib.sha256(db.serialize()).digest()
    before = snapshot_digest()
    proc = subprocess.Popen([cli, 'rehearse-keys' if keys else 'rehearse-access' if access else 'rehearse-login', target, source, '--include-admins'],
                            env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        line = proc.stdout.readline()
        assert line, 'isolated login rehearsal did not start'
        ready = json.loads(line)
        assert ready['users'] == 4 and ready['target_writes'] == 0
        path = ready['socket']
        class Local(http.client.HTTPConnection):
            def connect(self):
                self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                self.sock.settimeout(10)
                self.sock.connect(path)
        def call(route, status, body=None, token=None):
            client = Local('localhost')
            headers = {'Content-Type':'application/json'}
            if token:
                headers['Authorization'] = 'Bearer ' + token
            try:
                client.request('POST' if body is not None else 'GET', route,
                               json.dumps(body) if body is not None else None, headers)
                res = client.getresponse()
                assert res.status == status, f'{route}: expected {status}, received {res.status}'
                data = res.read()
                return json.loads(data, parse_float=Decimal) if data else None
            finally:
                client.close()
        def login(email, password, status):
            return call('/api/v1/auth/login', status, {'email':email, 'password':password})
        def factor(token, code, status):
            return call('/api/v1/auth/login/2fa', status, {'temp_token':token, 'totp_code':code})
        def otp(step):
            digest = hmac.digest(seed, step.to_bytes(8, 'big'), 'sha1')
            offset = digest[-1] & 15
            return f'{(int.from_bytes(digest[offset:offset+4], "big") & 0x7fffffff) % 1000000:06}'
        call('/setup/install', 404, {})
        call('/api/v1/auth/me', 401)
        login('reused@example.test', passwords['archived'], 401)
        login('normal@example.test', passwords['admin'], 401)
        login('disabled@example.test', passwords['disabled'], 403)
        ordinary = login('normal@example.test', passwords['normal'], 200)['data']
        if access:
            from legacy_access_fixture import check_access
            call('/api/v1/groups/available',401)
            call('/api/v1/keys',405 if keys else 404,{},ordinary['access_token'])
            check_access(call, ordinary['access_token'], access, 'normal')
            if keys:
                from legacy_key_fixture import check_key_access
                call('/api/v1/keys',401)
                check_key_access(call,ordinary['access_token'],keys)
        else:
            call('/api/v1/groups/available',404)
        me = call('/api/v1/auth/me', 200, token=ordinary['access_token'])['data']
        assert (me['id'], me['role'], me['bonus_balance']) == (ordinary_id, 'user', Decimal('0.00000001'))
        auth = login('reused@example.test', passwords['admin'], 200)['data']
        assert auth['requires_2fa'] and 'access_token' not in auth and 'refresh_token' not in auth
        temp = auth['temp_token']
        # Do not use the overlap window from the simulated cutover.
        barrier = ready['last_step']
        factor(temp, otp(barrier - 1), 400)
        time.sleep(max(0, (barrier+1)*30 - time.time() + .1))
        code = otp(int(time.time())//30)
        admin = factor(temp, code, 200)['data']
        if access:
            check_access(call, admin['access_token'], access, 'admin')
        if keys:
            check_key_access(call,admin['access_token'],keys,admin=True)
        me = call('/api/v1/auth/me', 200, token=admin['access_token'])['data']
        assert (me['id'], me['role']) == (admin_id, 'admin')
        assert [me[k] for k in ('recharge_balance','bonus_balance','frozen_recharge_balance','frozen_bonus_balance','total_recharged')] == [Decimal('999999999999.99999999'),3,Decimal('0.00000001'),Decimal('0.25'),0]
        factor(temp, code, 400)
        second = login('reused@example.test', passwords['admin'], 200)['data']
        factor(second['temp_token'], code, 400)
        if browser:
            subprocess.run(['node', ROOT/'scripts/check-legacy-login.cjs'], check=True,
                           input=json.dumps({'socket':path, 'id':ordinary_id, 'password':passwords['normal'], 'access':bool(access),'keys':bool(keys)}),
                           text=True, timeout=80)
    finally:
        if proc.poll() is None:
            proc.send_signal(signal.SIGINT)
        proc.wait(timeout=10)
    assert not Path(path).exists()
    assert snapshot_digest() == before
    print('PASS: four isolated identities, old bcrypt and authenticator, replay rejection, exact wallet and original target unchanged',flush=True)
    return ordinary['access_token']


def upstream_sql(upstream):
    # Read committed blobs, not uncommitted SQL in the operator's source checkout.
    def git(*args):
        return subprocess.check_output(['git', '-C', upstream, *args]).decode()
    files = git('ls-tree', '-r', '--name-only', BASELINE, 'backend/migrations').splitlines()
    parts = ['CREATE TABLE public.schema_migrations(filename text PRIMARY KEY, checksum text NOT NULL, applied_at timestamptz NOT NULL DEFAULT now());']
    for path in sorted(files):
        name = Path(path).name
        if not re.fullmatch(r'[0-9A-Za-z_]+\.sql', name):
            continue
        sql = git('show', BASELINE + ':' + path).strip()
        if not sql:
            continue
        digest = hashlib.sha256(sql.encode()).hexdigest()
        transactional = not name.endswith('_notx.sql')
        parts.extend(['BEGIN;' if transactional else '', sql,
                      f"INSERT INTO public.schema_migrations(filename,checksum) VALUES('{name}','{digest}');",
                      'COMMIT;' if transactional else ''])
    return '\n'.join(parts)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('upstream', type=Path)
    contracts = parser.add_mutually_exclusive_group()
    contracts.add_argument('--user-purge-contract', action='store_true', help='run the pinned Go permanent deletion contract on the disposable source schema')
    contracts.add_argument('--account-tier-contract', action='store_true', help='check the pinned account tier repository and database triggers')
    contracts.add_argument('--account-profit-contract', action='store_true', help='exercise pinned account profit periods and subscription costs')
    parser.add_argument('--browser', action='store_true', help='also submit the original Vue login form in Chromium')
    parser.add_argument('--mixed-browser', action='store_true', help='exercise only the two mixed-history pages in Chromium')
    parser.add_argument('--orders-browser', action='store_true', help='exercise the order history page and its original cached feature guard in Chromium')
    parser.add_argument('--attributes-browser', action='store_true', help='edit a migrated user attribute in the restored candidate using the original Vue form')
    parser.add_argument('--creation-browser', action='store_true', help='verify original desktop/mobile user creation on an isolated migrated candidate')
    parser.add_argument('--announcement-browser', action='store_true', help='inspect a migrated read receipt on desktop and after restore on mobile')
    parser.add_argument('--panel-rate-browser', action='store_true', help='inspect migrated panel rate limits on desktop and after restore on mobile')
    parser.add_argument('--subscriptions-browser', action='store_true', help='verify owner subscriptions and pending cards in the original Vue page at two widths')
    parser.add_argument('--candidate-core', action='store_true', help='only exercise the restored staging database and candidate archive boundaries')
    parser.add_argument('--candidate-image', help='existing local EasyApi image to exercise with the candidate database')
    parser.add_argument('--proxy-go-test', type=Path, help='pinned Go exporter test binary for the combined migration rehearsal')
    parser.add_argument('--account-rates', action='store_true', help='also verify edited account rates before and after restoring the candidate')
    parser.add_argument('--admin-user-keys', action='store_true', help='verify admin reads of migrated personal keys on candidate and restore')
    parser.add_argument('--email-blacklist', action='store_true', help='reconcile migrated registration blacklist in the candidate and restored directory')
    parser.add_argument('--ordered-key-groups', action='store_true', help='include an ordered group list whose first entry differs from the legacy primary')
    args = parser.parse_args()
    contract = None
    if args.user_purge_contract:
        contract = ('legacy_user_purge_test.go', 'TestEasyApiUserPurgeContract')
    elif args.account_tier_contract:
        contract = ('legacy_account_tier_test.go', 'TestEasyApiAccountTierContract')
    elif args.account_profit_contract:
        contract = ('legacy_account_profit_test.go', 'TestEasyApiAccountProfitContract')
    if args.account_rates and not args.proxy_go_test:
        parser.error('--account-rates requires --proxy-go-test')
    ddl = upstream_sql(args.upstream)
    name = 'easyapi-legacy-' + secrets.token_hex(6)
    reader_password = secrets.token_hex(24)
    admin_password = secrets.token_hex(24)
    passwords = {name:secrets.token_hex(24) for name in ('admin','archived','disabled','normal')}
    def docker(*args, **kwargs):
        return subprocess.run(['docker', *args], check=True, capture_output=True, text=True, **kwargs)
    def sql(text, database="postgres"):
        result = subprocess.run(['docker','exec','-i',name,'psql','-qXAt','-v','ON_ERROR_STOP=1','-U','postgres','-d',database],
                                text=True,input=text,capture_output=True)
        if result.returncode:
            # Fixture setup may include synthetic secrets. Never echo the SQL or a data row.
            raise RuntimeError('fixture SQL failed; no source row or statement was logged')
        return result.stdout.strip()
    with tempfile.TemporaryDirectory() as tmp:
        # Keep both embedded migration chains fixed throughout the multi-container rehearsal.
        if not contract:
            binaries = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target')) / 'debug'
            panel = shutil.copy2(binaries / 'easyapi', tmp)
            cli = shutil.copy2(binaries / 'easyapi-users', tmp)
        docker('run','--rm','-d','--name',name,'--tmpfs','/var/lib/postgresql/data',
               '-p','127.0.0.1::5432','-e','POSTGRES_PASSWORD','postgres:16-alpine',
               env={**os.environ,'POSTGRES_PASSWORD':admin_password})
        try:
            for _ in range(160):
                if subprocess.run(['docker','exec',name,'pg_isready','-h','127.0.0.1','-q'],capture_output=True).returncode == 0:
                    break
                time.sleep(.25)
            else:
                raise RuntimeError('isolated PostgreSQL did not start')
            sql(ddl)
            print('Applied fixed upstream PostgreSQL schema:',sql('SELECT count(*) FROM schema_migrations'),'migrations',flush=True)
            if contract:
                addr = docker('port', name, '5432/tcp').stdout.strip()
                assert addr.startswith('127.0.0.1:')
                backend = args.upstream.resolve() / 'backend'
                git = ['git', '-C', args.upstream]
                if (subprocess.check_output([*git,'rev-parse','HEAD'],text=True).strip() != BASELINE
                        or subprocess.check_output([*git,'status','--porcelain','--','backend'])):
                    archive = Path(tmp) / 'backend.tar'
                    subprocess.run([*git,'archive','--output',archive,BASELINE,'backend'],check=True)
                    subprocess.run(['tar','-xf',archive,'-C',tmp],check=True)
                    backend = Path(tmp) / 'backend'
                overlay = Path(tmp) / 'overlay.json'
                filename, test_name = contract
                test = backend / 'internal/repository' / filename
                overlay.write_text(json.dumps({'Replace':{str(test):str(ROOT/'scripts'/filename)}}))
                subprocess.run(['go','test','-mod=readonly','-overlay',overlay,'-count=1','-run',
                                '^'+test_name+'$','./internal/repository'],cwd=backend,check=True,
                               env={**os.environ,'EASYAPI_CONTRACT_DSN':f'postgres://postgres:{admin_password}@{addr}/postgres?sslmode=disable'})
                if args.account_profit_contract:
                    audit = (ROOT / 'scripts/check-legacy-account-profit.sql').read_text()
                    counts = json.loads(sql(r"\set stats_timezone Asia/Shanghai" + "\n" + audit))
                    expected = {
                        'timezone': 'Asia/Shanghai', 'stored_days': 9, 'detail_only_days': 1,
                        'stored_only_days': 3, 'days_with_both': 6, 'different_request_counts_with_both': 1,
                        'stored_profit_differs_from_rounded_difference': 1, 'archived_account_stored_days': 5,
                        'missing_account_stored_days': 2, 'subscription_cost_settings': 2,
                        'missing_account_settings': 2, 'numeric_id_stored_days': 1, 'numeric_id_settings': 1,
                        'snapshot_names_matching_multiple_accounts_days': 6,
                        'snapshot_names_different_from_owner_days': 2,
                    }
                    if counts != expected:
                        raise RuntimeError(f'account profit source counts differ: {counts}')
                    print('Verified account profit read-only source counts', flush=True)
                return
            # Generate a real bcrypt value inside PostgreSQL; neither a hash nor a password is kept as a fixture file.
            sql(f"""CREATE EXTENSION IF NOT EXISTS pgcrypto;
            CREATE ROLE migration_reader LOGIN PASSWORD '{reader_password}';
            GRANT USAGE ON SCHEMA public TO migration_reader;
            GRANT SELECT ON ALL TABLES IN SCHEMA public TO migration_reader;
            INSERT INTO users(email,password_hash,role,status,recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged,deleted_at)
            VALUES ('reused@example.test',crypt('{passwords['archived']}',gen_salt('bf',4)),'user','disabled',-2.00000001,-0.00000001,0,0,1,now()),
                   ('reused@example.test',crypt('{passwords['admin']}',gen_salt('bf',4)),'admin','active',999999999999.99999999,3,0.00000001,0.25,0,null);""")
            addr = docker('port',name,'5432/tcp').stdout.strip()
            assert addr.startswith('127.0.0.1:')
            env={k:v for k,v in os.environ.items() if not k.startswith(('EASYAPI_', 'PG'))}
            env['EASYAPI_LEGACY_PG_URL']=f'postgres://migration_reader:{reader_password}@{addr}/postgres?sslmode=disable'
            # Populate the target using the real binary and its versioned migrations.
            server=subprocess.Popen([panel],env={**env,'EASYAPI_DATA_DIR':tmp,'EASYAPI_BIND':'127.0.0.1:0'},stderr=subprocess.PIPE,text=True)
            try:
                assert 'listening' in server.stderr.readline()
            finally:
                server.terminate(); server.wait(timeout=10)
            target=Path(tmp)/'easyapi.sqlite'
            source='01933333-1111-7000-8000-000000000001'
            private_markers=[reader_password,admin_password,*passwords.values(),'@example.test','$2a$','$2b$']
            def invoke(expected, *args, settings=None):
                p=subprocess.run([cli,*args],env=env if settings is None else settings,text=True,capture_output=True)
                assert not any(s in p.stdout+p.stderr for s in private_markers)
                assert p.returncode==expected, f'CLI exit {p.returncode} instead of {expected}: {p.stderr}'
                return json.loads(p.stdout) if expected!=1 else p.stderr
            def check(expected):
                return invoke(expected,'check',target)
            def check_stage(expected, dest=target, settings=None):
                report=invoke(expected,'check',dest,source,'--include-admins',settings=settings)
                if expected==1:
                    return report
                assert report['changes_written']==0
                return report['user_stage_check']
            def stage(expected, dest=target, settings=None):
                return invoke(expected,'stage',dest,source,'--include-admins',settings=settings)
            def wallets(expected, dest=target, settings=None):
                return invoke(expected,'prepare-wallets',dest,source,'--include-admins',settings=settings)
            def groups(expected, dest=target, settings=None):
                return invoke(expected,'stage-groups',dest,source,'--include-admins',settings=settings)
            def identities(expected, dest=target, settings=None):
                return invoke(expected,'stage-identities',dest,source,'--include-admins',settings=settings)
            def staged(dest=target):
                with sqlite3.connect(dest) as db:
                    return db.execute('SELECT * FROM legacy_user_stage ORDER BY user_id').fetchall()
            before=target.read_bytes()
            first=check(0)
            assert first['source_revision'] == BASELINE
            # Only the disposable fixture owner modifies schema_migrations.
            # 293 is data-only, so the previous schema remains comparable.
            last = '293_retire_account_protection.sql'
            checksum = sql(f"DELETE FROM schema_migrations WHERE filename='{last}' RETURNING checksum")
            assert re.fullmatch(r'[0-9a-f]{64}', checksum)
            assert check(0)['source_revision'] == PREVIOUS
            sql(f"INSERT INTO schema_migrations(filename,checksum) VALUES('{last}','{checksum}'),('999_unrecognized.sql',repeat('0',64))")
            assert 'unsupported source migration chain' in check(1)
            sql("DELETE FROM schema_migrations WHERE filename='999_unrecognized.sql'")
            assert first['users']==2 and first['archived']==1 and first['admins']==1
            assert first['wallet']=={'recharge_balance':'999999999997.99999998','bonus_balance':'2.99999999','frozen_recharge_balance':'0.00000001','frozen_bonus_balance':'0.25000000','total_recharged':'1.00000000'}
            assert first==check(0) and before==target.read_bytes()
            assert 'read-only' in invoke(1,'check',target,settings={**env,'EASYAPI_LEGACY_PG_URL':f'postgres://postgres:{admin_password}@{addr}/postgres?sslmode=disable'})
            assert invoke(2,'stage',target,source)['issues']=={'admins_not_acknowledged':1}
            assert staged()==[]
            # Both rows have the expected bcrypt length and alphabet. Only the
            # unused bits in the salt or checksum are invalid for the login decoder.
            sql("""INSERT INTO users(email,password_hash)
                SELECT 'padding-' || pos || '@example.test',overlay(password_hash placing '/' from pos for 1)
                FROM users CROSS JOIN (VALUES (29),(60)) positions(pos) WHERE role='admin'""")
            rejected_hashes = stage(2)
            assert rejected_hashes['issues'] == {'unsupported_password_hash_or_cost': 2}
            assert rejected_hashes['changes_written'] == 0 and staged() == []
            sql("DELETE FROM users WHERE email IN ('padding-29@example.test','padding-60@example.test')")
            sql("UPDATE users SET balance_notify_extra_emails='[3]' WHERE role='admin'")
            assert stage(2)['issues']=={'unsupported_balance_notice':1}
            sql('''UPDATE users SET balance_notify_extra_emails=CASE WHEN role='admin'
                THEN '[" old@example.test ","",null,"second@example.test","third@example.test","fourth@example.test"]'
                ELSE '[{"email":"new@example.test","verified":true,"Verified":false,"Disabled":true,"disabled":null}]' END''')
            sql("INSERT INTO users(email,password_hash) SELECT upper(email),password_hash FROM users WHERE role='admin'")
            assert check(2)['issues']=={'source_active_email_conflict':2}
            sql("DELETE FROM users WHERE email='REUSED@EXAMPLE.TEST'")
            old_key=Path(tmp)/'old-factor-key'
            seed=secrets.token_bytes(20)
            ciphertext=subprocess.check_output(['go','run',ROOT/'scripts/fixtures/legacy-factor.go',old_key],input=seed).decode()
            sql(f"UPDATE users SET totp_enabled=true, totp_enabled_at=now(), totp_secret_encrypted='{ciphertext}' WHERE role='admin'")
            assert stage(2)['issues']=={'mfa_key_required':1}
            wrong=Path(tmp)/'wrong-key'
            with wrong.open('xb') as out:
                os.fchmod(out.fileno(),0o600); out.write(secrets.token_hex(32).encode())
            assert stage(2,settings={**env,'EASYAPI_LEGACY_TOTP_KEY_FILE':str(wrong)})['issues']=={'mfa_material_invalid':1}
            env['EASYAPI_LEGACY_TOTP_KEY_FILE']=str(old_key)
            assert check(0)['totp_bound']==1
            assert staged()==[]
            assert wallets(2)['wallet_openings']=={'inserted':0,'unchanged':0,'conflicts':2}
            assert check_stage(0)=={'new':2,'unchanged':0,'conflicts':0,'would_insert':2}
            assert staged()==[]
            assert stage(0)['stage']=={'inserted':2,'unchanged':0,'conflicts':0}
            assert check_stage(0)=={'new':0,'unchanged':2,'conflicts':0,'would_insert':0}
            assert stage(0)['stage']=={'inserted':0,'unchanged':2,'conflicts':0}
            with sqlite3.connect(target) as db:
                assert db.execute('SELECT count(*) FROM users').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM legacy_user_stage').fetchone()==(2,)
                assert db.execute('SELECT count(*) FROM installation').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM wallet_balances').fetchone()==(0,)
            assert invoke(2,'prepare-wallets',target,source)['issues']=={'admins_not_acknowledged':1}
            first_wallet=wallets(0)
            assert first_wallet['wallet_openings']=={'inserted':2,'unchanged':0,'conflicts':0} and first_wallet['wallet']==first['wallet']
            assert wallets(0)['wallet_openings']=={'inserted':0,'unchanged':2,'conflicts':0}
            with sqlite3.connect(target) as db:
                assert db.execute('SELECT recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged FROM wallet_balances WHERE user_id IS NULL ORDER BY recharge_balance').fetchall()==[
                    ('-2.00000001','-0.00000001','0.00000000','0.00000000','1.00000000'),
                    ('999999999999.99999999','3.00000000','0.00000001','0.25000000','0.00000000')]
            original=staged()
            # Preserve explicit grants, expired terms and assignment history as source records,
            # without making any of them live. Use the database's real UUIDs and NUMERIC(20,10).
            gid=sql("INSERT INTO groups(name,is_exclusive) VALUES ('migration-private',true) RETURNING id")
            sql("INSERT INTO groups(name,platform,is_exclusive) VALUES ('live-shadow-tariff','openai',true)")
            sid=sql("INSERT INTO groups(name,platform,subscription_type,weekly_limit_usd) VALUES ('migration-plan','openai','subscription',10) RETURNING id")
            admin_id=sql("SELECT id FROM users WHERE role='admin'")
            archived_id=sql("SELECT id FROM users WHERE deleted_at IS NOT NULL")
            # Distinct owners share an email and the two providers use the same subject text.
            subject=secrets.token_hex(24)
            private_markers.append(subject)
            identity=sql(f"INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject,metadata) VALUES ('{archived_id}','wechat','wechat-main','{subject}',jsonb_build_object('private','{subject}')) RETURNING id")
            other_identity=sql(f"""INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject,verified_at,metadata)
                VALUES ('{admin_id}','oidc','fixture','{subject}',now(),'{{"suggested_avatar_url":"https://avatar.example.test/admin"}}') RETURNING id""")
            channel=sql(f"INSERT INTO auth_identity_channels(identity_id,provider_type,provider_key,channel,channel_app_id,channel_subject) VALUES ('{identity}','wechat','wechat-main','mobile','fixture','{subject}') RETURNING id")
            assert invoke(2,'stage-identities',target,source)['issues']=={'admins_not_acknowledged':1}
            assert identities(0)['identity_stage']=={'inserted':3,'unchanged':0,'conflicts':0}
            assert identities(0)['identity_stage']=={'inserted':0,'unchanged':3,'conflicts':0}
            with sqlite3.connect(target) as db:
                owners=dict(db.execute('SELECT identity_id,user_id FROM legacy_identity_stage'))
                assert owners=={identity:archived_id,other_identity:admin_id}
                assert db.execute('SELECT channel_id,identity_id FROM legacy_identity_channel_stage').fetchall()==[(channel,identity)]
                assert db.execute('SELECT count(*) FROM users').fetchone()==(0,)
            # Equal row counts do not prove the original binding is still present.
            replacement=sql(f"UPDATE auth_identity_channels SET id=gen_random_uuid(),channel_subject='replacement' WHERE id='{channel}' RETURNING id")
            assert identities(2)['identity_stage']['inserted']==0
            with sqlite3.connect(target) as db:
                assert db.execute('SELECT channel_id FROM legacy_identity_channel_stage').fetchall()==[(channel,)]
            sql(f"UPDATE auth_identity_channels SET id='{channel}',channel_subject='{subject}' WHERE id='{replacement}'")
            sql(f"UPDATE auth_identity_channels SET identity_id='{other_identity}' WHERE id='{channel}'")
            assert identities(2)['issues']['identity_channel_provider_mismatch']==1
            sql(f"UPDATE auth_identity_channels SET identity_id='{identity}' WHERE id='{channel}'")
            extra_id=sql(f"INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject) VALUES ('{admin_id}','wechat','wechat','{subject}') RETURNING id")
            assert identities(2)['issues']['wechat_identity_owner_conflict']==1
            sql(f"UPDATE auth_identities SET provider_subject='different' WHERE id='{extra_id}'")
            extra_channel=sql(f"INSERT INTO auth_identity_channels(identity_id,provider_type,provider_key,channel,channel_app_id,channel_subject) VALUES ('{extra_id}','wechat','wechat','mobile','fixture','{subject}') RETURNING id")
            assert check(2)['issues']['wechat_channel_owner_conflict']==1
            sql(f"DELETE FROM auth_identity_channels WHERE id='{extra_channel}'; UPDATE auth_identities SET user_id='{admin_id}' WHERE id='{identity}'")
            assert identities(2)['identity_stage']['inserted']==0
            with sqlite3.connect(target) as db:
                assert dict(db.execute('SELECT identity_id,user_id FROM legacy_identity_stage'))==owners
            sql(f"DELETE FROM auth_identities WHERE id='{extra_id}'; UPDATE auth_identities SET user_id='{archived_id}' WHERE id='{identity}'")
            sql(f"INSERT INTO user_allowed_groups(user_id,group_id) VALUES ('{archived_id}','{gid}'),('{admin_id}','{sid}')")
            sql(f"""INSERT INTO user_subscriptions(user_id,group_id,starts_at,expires_at,assigned_by,daily_usage_usd,notes,deleted_at)
                VALUES ('{admin_id}','{sid}',now()-interval '2 days',now()-interval '1 day','{archived_id}',0.0000000001,'private synthetic note',now()),
                       ('{admin_id}','{sid}',now(),now()+interval '1 day',NULL,9999999999.9999999999,NULL,NULL)""")
            assert invoke(2,'stage-groups',target,source)['issues']=={'admins_not_acknowledged':1}
            assert invoke(2,'stage-groups',target,'01933333-1111-7000-8000-000000000002','--include-admins')['group_stage']['inserted']==0
            access=groups(0)
            n_groups=access['linked_rows']['groups']; n_access=n_groups+4
            assert access['group_stage']=={'inserted':n_access,'unchanged':0,'conflicts':0}
            assert groups(0)['group_stage']=={'inserted':0,'unchanged':n_access,'conflicts':0}
            with sqlite3.connect(target) as db:
                assert db.execute('SELECT count(*) FROM users').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM legacy_grant_stage').fetchone()==(2,)
                terms=db.execute('SELECT assigned_by,envelope FROM legacy_subscription_stage').fetchall()
                assert {r[0] for r in terms}=={None,archived_id}
                assert all(b'private synthetic note' not in blob and b'daily_usage_usd' not in blob for _,blob in terms)
            # A new group and a one-unit change at the tenth decimal place must roll back together.
            extra=sql("INSERT INTO groups(name) VALUES ('migration-new') RETURNING id")
            sql("UPDATE user_subscriptions SET daily_usage_usd=0.0000000002 WHERE deleted_at IS NOT NULL")
            assert groups(2)['group_stage']['inserted']==0
            with sqlite3.connect(target) as db:
                assert db.execute('SELECT count(*) FROM legacy_group_stage WHERE group_id=?',(extra,)).fetchone()==(0,)
            sql(f"DELETE FROM groups WHERE id='{extra}'; UPDATE user_subscriptions SET daily_usage_usd=0.0000000001 WHERE deleted_at IS NOT NULL")
            # Remove one grant and introduce a different one. Matching row counts alone cannot pass.
            sql(f"UPDATE user_allowed_groups SET group_id='{sid}' WHERE user_id='{archived_id}'")
            assert groups(2)['group_stage']['conflicts']==1
            sql(f"UPDATE user_allowed_groups SET group_id='{gid}' WHERE user_id='{archived_id}'")
            for row in original:
                assert b'@example.test' not in row[-1] and b'totp_' not in row[-1] and b'password_hash' not in row[-1]
            # Use the real operator CLI. Staging ciphertext and its indexes must survive recovery unchanged.
            backup_env={**env,'EASYAPI_DATA_DIR':tmp,'EASYAPI_SIGNING_KEY_FILE':str(target)+'.session-key'}
            copy=Path(tmp)/'copy.sqlite'; recovered=Path(tmp)/'recovered'
            subprocess.run([panel,'backup',copy],env=backup_env,check=True,capture_output=True)
            subprocess.run([panel,'restore',copy,recovered],env=backup_env,check=True,capture_output=True)
            recovered_db=recovered/'easyapi.sqlite'
            assert check_stage(0,recovered_db,backup_env)=={'new':0,'unchanged':2,'conflicts':0,'would_insert':0}
            assert staged(recovered_db)==original and stage(0,recovered_db,backup_env)['stage']['unchanged']==2
            assert wallets(0,recovered_db,backup_env)['wallet_openings']['unchanged']==2
            assert groups(0,recovered_db,backup_env)['group_stage']['unchanged']==n_access
            assert identities(0,recovered_db,backup_env)['identity_stage']['unchanged']==3
            if args.candidate_core:
                invoke(0,'stage-keys',recovered_db,source,'--include-admins',settings=backup_env)
                def candidate(label, expected, silences, resets):
                    dest = Path(tmp)/label
                    report = invoke(0,'build-candidate',recovered_db,source,dest,'--include-admins',settings=backup_env)
                    assert report['linked_rows']['ops_alert_silences_table_present'] == silences
                    assert report['linked_rows']['ops_alert_silences'] == silences
                    assert report['linked_rows']['claude_reset_records'] == resets
                    def verify(path):
                        with sqlite3.connect(path.as_uri()+'?mode=ro',uri=True) as db:
                            assert db.execute('PRAGMA integrity_check').fetchall()==[('ok',)]
                            assert not db.execute('PRAGMA foreign_key_check').fetchall()
                            assert db.execute('SELECT account_id,operation_id FROM legacy_account_duplicates ORDER BY account_id').fetchall()==sorted(expected)
                            assert db.execute('SELECT copies FROM legacy_account_duplicate_manifest WHERE source_id=?',(source,)).fetchall()==[(len(expected),)]
                            assert db.execute('SELECT rule_id,platform,until_us FROM ops_alert_silences').fetchall()==[('1','openai',1893456000000000)]*silences
                            assert db.execute('SELECT count(*) FROM users').fetchone()==(2,)
                            assert db.execute('SELECT receipts,fences FROM legacy_claude_reset_manifest WHERE source_id=?',(source,)).fetchall()==[(resets,0)]
                            assert db.execute('SELECT key_hash,status,envelope FROM claude_reset_receipts').fetchall()==[('d'*64,'processing',None)]*resets
                    dbfile = dest/'data/easyapi.sqlite'
                    verify(dbfile)
                    restored = Path(tmp)/(label+'-restored')
                    subprocess.run([panel,'restore',dbfile,restored],env={**backup_env,'EASYAPI_SIGNING_KEY_FILE':str(dest/'secrets/session-key')},check=True,capture_output=True)
                    verify(restored/'easyapi.sqlite')
                candidate('empty-archives', [], 0, 0)
                # Reproduce deployments where the Up section was applied separately.
                up = subprocess.check_output(['git','-C',args.upstream,'show',BASELINE+':backend/migrations/037_ops_alert_silences.sql'],text=True).split('-- +goose Down')[0]
                sql(up+"\nINSERT INTO ops_alert_silences(rule_id,platform,until) VALUES(1,'openai','2030-01-01T00:00:00Z')")
                command = ('check-history', recovered_db, source, '--include-admins')
                assert 'permission denied' in invoke(1,*command,settings=backup_env)
                sql('GRANT SELECT ON public.ops_alert_silences TO migration_reader')
                expected=[]
                for i,op in enumerate(['a'*64,'b'*64,'invalid','c'*64]):
                    account = sql(f"""INSERT INTO accounts(name,platform,type,extra,deleted_at)
                        VALUES('copy {i}','openai','apikey',jsonb_build_object('duplicate_operation_id','{op}'),
                        CASE WHEN {i}=3 THEN now() END) RETURNING id""")
                    if i<2:
                        expected.append((account,op))
                # The retired platform has no runtime routes. Keep its historical
                # idempotency records and verify the encrypted stream boundary.
                sql("""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,expires_at) VALUES
                    ('claude_reset_redeem',repeat('d',64),repeat('e',64),'processing',now()+interval '1 day'),
                    ('claude_reset_redeem',repeat('e',64),repeat('f',64),'processing',now()-interval '1 day')""")
                candidate('with-archives',expected,1,1)
                candidate('repeat',expected,1,1)
                assert staged(recovered_db)==original
                print('PASS: candidate archive counts, absent and restricted silence table, two duplicate operations, independent rebuild and restore',flush=True)
                return
            ordinary_id=sql(f"INSERT INTO users(email,password_hash,bonus_balance,balance_notify_extra_emails) VALUES ('normal@example.test',crypt('{passwords['normal']}',gen_salt('bf',4)),0.00000001,'null') RETURNING id")
            sql(f"INSERT INTO users(email,password_hash,status) VALUES ('disabled@example.test',crypt('{passwords['disabled']}',gen_salt('bf',4)),'disabled')")
            assert stage(0,recovered_db,backup_env)['stage']['inserted']==2
            assert invoke(2,'rehearse-login',recovered_db,source,settings=backup_env)['issues']['admins_not_acknowledged']==1
            assert invoke(2,'rehearse-login',recovered_db,source,'--include-admins',settings=backup_env)['issues']['rehearsal_conflicts']==2
            assert wallets(0,recovered_db,backup_env)['wallet_openings']['inserted']==2
            assert invoke(2,'rehearse-access',recovered_db,source,settings=backup_env)['issues']=={'admins_not_acknowledged':1}
            with sqlite3.connect(recovered_db) as db:
                db.execute("UPDATE wallet_balances SET bonus_balance='0.00000002' WHERE staged_id=?",(ordinary_id,))
            assert invoke(2,'rehearse-login',recovered_db,source,'--include-admins',settings=backup_env)['issues']=={'rehearsal_conflicts':1}
            with sqlite3.connect(recovered_db) as db:
                db.execute("UPDATE wallet_balances SET bonus_balance='0.00000001' WHERE staged_id=?",(ordinary_id,))
            login_rehearsal(cli,recovered_db,source,backup_env,admin_id,passwords,seed,ordinary_id,False)
            # Independent restored branch: preserve the prior two-row fixture for existing recovery tests.
            access_dir=Path(tmp)/'access-copy'
            subprocess.run([panel,'restore',recovered_db,access_dir],env=backup_env,check=True,capture_output=True)
            access_db=access_dir/'easyapi.sqlite'
            from legacy_access_fixture import make_access_fixture
            expected, cleanup=make_access_fixture(sql,ordinary_id,admin_id,gid,sid)
            assert invoke(2,'rehearse-access',access_db,source,'--include-admins',settings=backup_env)['issues']['rehearsal_conflicts']>0
            assert groups(0,access_db,backup_env)['group_stage']['inserted']>0
            login_rehearsal(cli,access_db,source,backup_env,admin_id,passwords,seed,ordinary_id,args.browser,expected)
            from legacy_key_fixture import make_key_fixture
            keys, exercise_keys, remove_keys = make_key_fixture(sql,ordinary_id,admin_id,archived_id,expected['priced'],private_markers,
                secondary=expected['historical_source'] if args.ordered_key_groups else None)
            assert invoke(2,'stage-keys',access_db,source,settings=backup_env)['issues']=={'admins_not_acknowledged':1}
            def stage_keys(code, dest=access_db):
                return invoke(code,'stage-keys',dest,source,'--include-admins',settings=backup_env)['personal_key_stage']
            def check_keys(code):
                report=invoke(code,'check-keys',access_db,source,'--include-admins',settings=backup_env)
                assert report['changes_written']==0
                return report['personal_key_check']
            assert invoke(2,'rehearse-keys',access_db,source,'--include-admins',settings=backup_env)['issues']['rehearsal_conflicts']>0
            rejected=Path(tmp)/'not-published'
            assert invoke(2,'build-candidate',access_db,source,rejected,'--include-admins',settings=backup_env)['issues']['candidate_conflicts']>0
            assert not rejected.exists()
            exercise_keys(stage_keys,check_keys,access_db,backup_env['EASYAPI_SIGNING_KEY_FILE'])
            key_dir=Path(tmp)/'restored-keys'
            subprocess.run([panel,'restore',access_db,key_dir],env=backup_env,check=True,capture_output=True)
            key_db=key_dir/'easyapi.sqlite'
            assert stage_keys(0,key_db)['unchanged']==int(sql('SELECT count(*) FROM api_keys'))
            old_session=login_rehearsal(cli,key_db,source,backup_env,admin_id,passwords,seed,ordinary_id,args.browser,expected,keys)
            print('PASS: personal key ownership, states, exact limits and windows, encrypted staging, rollback and read-only recovery',flush=True)
            from legacy_candidate_fixture import verify_candidate
            # The panel rehearsal adds historical rows whose FKs intentionally retain owners.
            # Give it a private copy so later corruption tests can use the original snapshot.
            sql('CREATE DATABASE panel_rehearsal TEMPLATE postgres', 'template1')
            def panel_sql(text):
                return sql(text, 'panel_rehearsal')
            panel_env = {**backup_env, 'EASYAPI_LEGACY_PG_URL':
                         backup_env['EASYAPI_LEGACY_PG_URL'].replace('/postgres?', '/panel_rehearsal?')}
            assert panel_env['EASYAPI_LEGACY_PG_URL'] != backup_env['EASYAPI_LEGACY_PG_URL']
            panel_sql("INSERT INTO settings(key,value) VALUES('allow_ungrouped_key_scheduling','true'),('allow_user_view_error_requests','true') ON CONFLICT(key) DO UPDATE SET value=excluded.value")
            verify_candidate(docker,invoke,panel_sql,key_db,source,panel_env,seed,passwords,admin_id,ordinary_id,expected,keys,old_session,ROOT,args.browser,args.mixed_browser,args.orders_browser,args.attributes_browser,args.creation_browser,args.subscriptions_browser,args.proxy_go_test,args.candidate_image,account_rates=args.account_rates,admin_user_keys=args.admin_user_keys,email_blacklist=args.email_blacklist,announcement_browser=args.announcement_browser,panel_rate_browser=args.panel_rate_browser)
            remove_keys()
            cleanup()
            with sqlite3.connect(recovered_db) as db:
                assert db.execute('SELECT count(*) FROM users').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM wallet_balances WHERE staged_id IS NOT NULL').fetchone()==(4,)
                # Return disposable test data to the original two-row snapshot for corruption tests below.
                db.execute('DELETE FROM wallet_balances WHERE staged_id NOT IN (?,?)',(admin_id,archived_id))
                db.execute('DELETE FROM legacy_user_stage WHERE user_id NOT IN (?,?)',(admin_id,archived_id))
            sql("DELETE FROM users WHERE email IN ('normal@example.test','disabled@example.test')")
            assert subject.encode() not in copy.read_bytes()
            with sqlite3.connect(recovered_db) as db:
                db.execute('UPDATE legacy_identity_channel_stage SET lookup_tag=randomblob(32) WHERE channel_id=?',(channel,))
            assert identities(2,recovered_db,backup_env)['identity_stage']['conflicts']==1
            with sqlite3.connect(recovered_db) as db:
                db.execute('UPDATE legacy_subscription_stage SET assigned_by=NULL WHERE assigned_by IS NOT NULL')
            assert groups(2,recovered_db,backup_env)['group_stage']['conflicts']==1
            # First UUID is absent, second conflicts. Roll back even the valid pending insert.
            with sqlite3.connect(recovered_db) as db:
                db.execute('DELETE FROM wallet_balances WHERE staged_id=?',(original[0][1],))
                db.execute("UPDATE wallet_balances SET bonus_balance='7.00000000'")
            assert wallets(2,recovered_db,backup_env)['wallet_openings']=={'inserted':0,'unchanged':0,'conflicts':1}
            with sqlite3.connect(recovered_db) as db:
                assert db.execute('SELECT staged_id,bonus_balance FROM wallet_balances').fetchall()==[(original[1][1],'7.00000000')]
            wrong.write_bytes(secrets.token_bytes(32))
            assert 'does not match' in stage(1,settings={**env,'EASYAPI_SIGNING_KEY_FILE':str(wrong)})
            with sqlite3.connect(recovered_db) as db:
                db.execute('UPDATE legacy_user_stage SET envelope=zeroblob(length(envelope)) WHERE user_id=?',(original[0][1],))
            assert 'authentication failed' in check_stage(1,recovered_db,backup_env)
            assert 'authentication failed' in stage(1,recovered_db,backup_env)
            sql("UPDATE users SET notes='changed synthetic row' WHERE role='admin'")
            sql("INSERT INTO users(id,email,password_hash) SELECT '00000000-0000-0000-0000-000000000001','extra@example.test',password_hash FROM users WHERE role='admin'")
            assert check_stage(2)=={'new':1,'unchanged':1,'conflicts':1,'would_insert':0}
            assert staged()==original
            assert stage(2)['stage']=={'conflicts':1,'unchanged':1,'inserted':0} and staged()==original
            assert wallets(2)['wallet_openings']=={'conflicts':2,'unchanged':1,'inserted':0}
            sql("DELETE FROM users WHERE email='extra@example.test'")
            user_id=sql("SELECT id FROM users WHERE role='admin'")
            with sqlite3.connect(target) as db:
                db.execute("INSERT INTO users(id,email,role,password_hash) VALUES(?,?,'user','unused')",(user_id,'REUSED@example.test'))
                assert db.execute('SELECT recharge_balance FROM wallet_balances WHERE user_id=?',(user_id,)).fetchone()==('0.00000000',)
            sql("UPDATE users SET totp_secret_encrypted=NULL WHERE role='admin'")
            blocked=check(2)['issues']
            for label in ['target_id_conflict','target_email_conflict','mfa_material_missing']:
                assert blocked[label]==1, label
            assert sql('SELECT count(*) FROM users')=='2'
            # A missing target must not create a DB/key; unsupported baselines must not produce a partial pass.
            missing=Path(tmp)/'missing.sqlite'
            assert subprocess.run([cli,'check',str(missing)],env=env,capture_output=True).returncode==1
            assert not missing.exists()
            sql("UPDATE schema_migrations SET checksum=repeat('0',64) WHERE filename='280_wallet_balance_bucket_split.sql'")
            assert subprocess.run([cli,'check',str(target)],env=env,capture_output=True).returncode==1
            print('PASS: legacy users, wallet openings, groups, identity/channel ownership, alias conflicts, rollback, MFA, snapshot recovery and schema guards')
        finally:
            subprocess.run(['docker','rm','-f',name],check=False,capture_output=True)


if __name__=='__main__':
    main()
