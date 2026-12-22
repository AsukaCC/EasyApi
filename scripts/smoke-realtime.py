"""Check the original dashboard against a disposable gateway and a loopback-only WS provider."""
import json
import argparse
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import tempfile
import time
from urllib.request import ProxyHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[1]
NODE = 'node:22-bookworm-slim@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'


def main():
    parser=argparse.ArgumentParser();mode=parser.add_mutually_exclusive_group();mode.add_argument('--paid',action='store_true');mode.add_argument('--turns',action='store_true')
    parser.add_argument('--forwarded',action='store_true',help='exercise OpenAI group forwarding on a multi-turn connection')
    parser.add_argument('--account-forwarding',action='store_true',help='import account aliases and chain them after OpenAI group forwarding')
    parser.add_argument('--mapped-rates', action='store_true', help='verify per-turn discounts after account forwarding')
    parser.add_argument('--image', help='use an existing local gateway image')
    parser.add_argument('--node-image', default=NODE, help='local Node image for the loopback fixture')
    args=parser.parse_args();turns=args.turns;paid=args.paid or turns
    if args.mapped_rates:
        args.account_forwarding = True
    if args.account_forwarding:
        args.forwarded=True
    if args.forwarded:
        if not turns: parser.error('--forwarded needs --turns')
    ws = ROOT / 'frontend/node_modules/.pnpm/ws@8.19.0/node_modules/ws'
    assert (ws / 'index.js').is_file(), 'install the locked frontend dependencies first'
    name = 'easyapi-rt-' + secrets.token_hex(6)
    admin = {'email': 'rt@example.test', 'password': secrets.token_urlsafe(24)}
    secret = secrets.token_hex(32)
    http = build_opener(ProxyHandler({}))

    def docker(*args, **kw):
        return subprocess.run(['docker', *args], cwd=ROOT, check=True, text=True,
                              stdout=subprocess.PIPE, timeout=600, **kw).stdout.strip()

    def address():
        addr = docker('port', name, '8080/tcp')
        assert addr.startswith('127.0.0.1:')
        for _ in range(600):
            try:
                with http.open('http://'+addr+'/health', timeout=2) as res:
                    if res.status == 200: return 'http://'+addr
            except OSError: pass
            time.sleep(.1)
        raise RuntimeError('gateway did not start')

    def api(path, payload, jwt=None, method='POST', expected=200):
        h = {'Content-Type': 'application/json'}
        if jwt: h['Authorization'] = 'Bearer '+jwt
        with http.open(Request(base+path, data=json.dumps(payload).encode(), headers=h, method=method), timeout=5) as res:
            assert res.status == expected
            return json.load(res)

    with tempfile.TemporaryDirectory() as tmp:
        try:
            if args.image:
                docker('tag', args.image, name)
            else:
                docker('build', '-q', '-t', name, '.')
            docker('run', '-d', '--name', name, '-p', '127.0.0.1::8080', '--read-only', '--cap-drop=ALL',
                   '--tmpfs', f'/var/lib/easyapi-runtime:exec,uid={os.getuid()},gid={os.getgid()},mode=0700',
                   '--user', f'{os.getuid()}:{os.getgid()}', '--mount', f'type=bind,src={tmp},dst=/data',
                   '-e','RUST_MIN_STACK=33554432',
                   '-e',f'EASYAPI_OPENAI_WS_WARMUP={int(not paid)}','-e',f'GATEWAY_OPENAI_WS_MIN_IDLE_PER_ACCOUNT={4 if paid else 1}',
                   '-e',f'EASYAPI_OPENAI_WS_PAID_TEXT={int(paid)}',
                   '-e','EASYAPI_OPENAI_ORIGIN=http://127.0.0.1:19095',name)
            base=address()
            api('/setup/install',{'admin':admin})
            # The wizard and normal server share a socket. Wait for the public
            # settings endpoint before the first (non-idempotent) login.
            for _ in range(100):
                try:
                    with http.open(base+'/api/v1/settings/public',timeout=3) as res:
                        if res.status==200 and json.load(res).get('data') is not None:
                            break
                except OSError:
                    pass
                time.sleep(.1)
            else:
                raise RuntimeError('normal application did not start after install')
            jwt=api('/api/v1/auth/login',admin)['data']['access_token']
            assert not api('/api/v1/admin/compliance/accept',{'phrase':'我已阅读、理解并同意 EasySub2api 部署与运营合规承诺','language':'zh'},jwt)['data']['required']
            account={'name':'fixture','type':'apikey','platform':'openai','concurrency':5,'credentials':{'api_key':secret,'base_url':'http://127.0.0.1:19095'},'extra':{'responses_websockets_v2_enabled':True}}
            account['credentials'].update(header_override_enabled=True, header_overrides={'X-Fixture-Route':' initial ', 'X-Fixture-Empty':''})
            account['priority']=1
            if paid:
                account['rate_multiplier'] = 2
                account['extra'].update(quota_limit=1, quota_daily_limit=1, quota_weekly_limit=1)
                if not turns:
                    account['extra'].update(quota_notify_daily_enabled=True, quota_notify_daily_threshold=0.99949,
                                            quota_notify_total_enabled=True, quota_notify_total_threshold=99.949,
                                            quota_notify_total_threshold_type='percentage')
                    recipients = [
                        {'email':'alerts@example.test','verified':True},
                        {'email':'ALERTS@example.test','verified':True},
                        {'email':'pending@example.test','verified':False},
                        {'email':'disabled@example.test','verified':True,'disabled':True},
                    ]
                    api('/api/v1/admin/settings', {'account_quota_notify_enabled':True,
                                                  'account_quota_notify_emails':recipients}, jwt, 'PUT')
            account['extra']['openai_long_context_billing_enabled'] = bool(args.forwarded)
            account['credentials']['openai_capabilities']=['chat_completions']
            primary_target='gpt-4.1-mini'
            dated_target='gpt-4.1-mini-2025-04-14'
            if args.account_forwarding:
                account['credentials']['model_reasoning_efforts']={'gpt-5.4':' EXTRA-HIGH ','legacy-*':'medium','*':'minimal'}
                account['credentials']['model_forwarding']={'account/base':primary_target,'account/*':dated_target,primary_target:dated_target}
                account['credentials']['model_mapping']={'account/base':dated_target}
                primary_target,dated_target='account/base','account/dated'
            embeddings={**account,'name':'embeddings-only','priority':0,'credentials':{**account['credentials'],'api_key':secrets.token_hex(32),'openai_capabilities':{'embeddings':True}}}
            assert api('/api/v1/admin/accounts/data',{'data':{'proxies':[],'accounts':[embeddings,account]}},jwt)['data']['account_created']==2
            key_params={'name':'ws','quota':1,'rate_limit_5h':1}
            public_model='gpt-5.4' if args.forwarded else 'gpt-4.1-mini'
            group=None
            if args.forwarded:
                rules={public_model:primary_target,'legacy-*':dated_target}
                group=api('/api/v1/admin/groups',{'name':'openai-ws','rate_multiplier':1,'long_context_pricing_enabled':True,'model_forwarding':rules,'max_reasoning_effort':'high' if args.account_forwarding else ''},jwt)['data']['id']
                if args.mapped_rates:
                    offers = [dict(name=label, model=model, enabled=True, discount_coefficient=discount,
                                   start_at='2020-01-01T00:00:00Z', end_at='2099-01-01T00:00:00Z')
                              for label, model, discount in [('Alias', public_model, 0.1), ('Default', '', 0.2),
                                  ('First', 'gpt-4.1-mini', 0.5), ('Reset', 'gpt-4.1-mini-2025-04-14', 0.75)]]
                    api('/api/v1/admin/groups/'+group, {'dynamic_rate_rules': offers}, jwt, 'PUT')
                key_params['group_id']=group
            else:
                api('/api/v1/admin/settings',{'allow_ungrouped_key_scheduling':True},jwt,'PUT')
            key=api('/api/v1/keys',key_params,jwt)['data']['key']
            docker('stop',name)
            dbfile=Path(tmp)/'easyapi.sqlite'
            with sqlite3.connect(dbfile) as db:
                assert db.execute("UPDATE wallet_balances SET recharge_balance='1.00000000'").rowcount==1
                if args.forwarded:
                    assert db.execute("INSERT INTO upstream_account_groups(account_id,group_id) SELECT id,? FROM upstream_accounts WHERE name IN ('fixture','embeddings-only')",(group,)).rowcount==2
                if turns:
                    db.execute("INSERT INTO users(id,email,password_hash,role) SELECT 'reader','reader@example.test',password_hash,'user' FROM users WHERE role='admin'")
                elif paid:
                    db.execute("UPDATE panel_settings SET balance_low_notify_enabled=1,balance_low_notify_threshold='0.99974501'")
                    addresses=[dict(email='low@example.test',verified=True,disabled=False),
                               dict(email='LOW@example.test',verified=True,disabled=False),
                               dict(email='disabled@example.test',verified=True,disabled=True),
                               dict(email='unverified@example.test',verified=False,disabled=False)]
                    db.execute("UPDATE user_directory_profiles SET notify_enabled=1,threshold_value=NULL,notice_emails=?",(json.dumps(addresses),))
                    # The fault scenario follows five settled turns in check-ws-paid.cjs.
                    db.execute("CREATE TRIGGER fail_receipt BEFORE INSERT ON usage_cost_events WHEN (SELECT count(*) FROM usage_cost_events)=5 BEGIN SELECT RAISE(ABORT,'fixture'); END")
            docker('start',name);base=address()
            script=ROOT/'scripts'/('check-ws-turns.cjs' if turns else 'check-ws-paid.cjs' if paid else 'check-realtime.cjs')
            if args.mapped_rates:
                script = ROOT / 'scripts/check-mapped-rates.cjs'
            # stdin is ephemeral; no bearer is placed in argv, container configuration or logs.
            with subprocess.Popen(['docker','run','--rm','-i','--name',name+'-provider','--network','container:'+name,
                   '--cap-drop=ALL','--read-only','--mount',f'type=bind,src={ws},dst=/ws,readonly',
                   '--mount',f'type=bind,src={script},dst=/test.cjs,readonly',args.node_image,'node','/test.cjs','provider'],
                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as provider:
                try:
                    import selectors
                    provider.stdin.write(json.dumps({'secret':secret,'forwarded':True,'accountEffort':args.account_forwarding} if args.forwarded else secret));provider.stdin.close()
                    with selectors.DefaultSelector() as sel:
                        sel.register(provider.stdout,selectors.EVENT_READ)
                        assert sel.select(timeout=12) and provider.stdout.readline()=='READY\n'
                    run=subprocess.run(['node',str(script)],check=True,text=True,timeout=100,stdout=subprocess.PIPE,
                                       input=json.dumps({'base':base,'admin':admin,'key':key,'wsPath':str(ws),'publicModel':public_model,'group':group,'forwarded':args.forwarded,'accountEffort':args.account_forwarding}))
                    if paid and not turns:
                        assert run.stdout.strip()=='EXERCISED', 'incomplete socket exercise'
                        docker('kill',name)
                    assert provider.wait(timeout=10)==0
                finally:
                    if provider.poll() is None:
                        subprocess.run(['docker','rm','-f',name+'-provider'],capture_output=True)
            if args.mapped_rates:
                from decimal import Decimal
                assert run.stdout.strip() == 'EXERCISED'
                docker('stop', name)
                with sqlite3.connect(dbfile) as db:
                    rows = db.execute("SELECT model, json_extract(dynamic_rule,'$.coefficient'), final_rate_e4, actual_cost FROM message_calls WHERE state='settled'").fetchall()
                    assert len(rows) == 4
                    assert sum(row[0] == 'gpt-4.1-mini-2025-04-14' for row in rows) == 1
                    for model, coefficient, rate, cost in rows:
                        expected_rate = 5000 if model == 'gpt-4.1-mini' else 7500
                        assert coefficient == rate == expected_rate, (model, coefficient, rate)
                    total = sum(Decimal(row[3]) for row in rows)
                    balances = db.execute('SELECT recharge_balance,quota_used,usage_5h FROM personal_keys JOIN wallet_balances USING(user_id)').fetchone()
                    assert total > 0 and tuple(map(Decimal, balances)) == (1-total, total, total)
                    assert db.execute('SELECT count(*) FROM wallet_usage_debits').fetchone() == (4,)
                    print('PASS: mapped HTTP and WS discounts, four receipts, wallet and key totals')
                return
            if turns:
                assert run.stdout.strip()=='EXERCISED'
                docker('restart',name);base=address()
                subprocess.run(['node',str(script),'browser'],input=json.dumps({'base':base,'admin':admin}),check=True,text=True,timeout=90)
                docker('stop',name)
                with sqlite3.connect(dbfile) as db:
                    assert dict(db.execute('SELECT state,count(*) FROM message_calls GROUP BY state'))=={'settled':4,'sending':3}
                    expected={(public_model,'gpt-4.1-mini','gpt-4.1-mini',3 if args.forwarded else 4)}
                    if args.forwarded:
                        expected.add(('legacy-reset','gpt-4.1-mini-2025-04-14','gpt-4.1-mini-2025-04-14',1))
                    assert set(db.execute("SELECT requested_model,model,response_model,count(*) FROM message_calls WHERE state='settled' GROUP BY 1,2,3"))==expected
                    if args.account_forwarding:
                        assert set(db.execute("SELECT input_tokens,requested_reasoning_effort,reasoning_effort FROM message_calls WHERE state='settled'"))=={
                            (100,'low','high'),(10,'high','high'),(8,'medium','medium'),(30,'high','high')}
                    assert db.execute('SELECT count(*) FROM wallet_usage_debits').fetchone()==(4,)
                    assert db.execute('SELECT recharge_balance,quota_used,usage_5h FROM personal_keys JOIN wallet_balances USING(user_id)').fetchone()==('0.99992700','0.00007300','0.00007300')
                    assert not any('fixture-private' in str(row) for row in db.execute('SELECT * FROM user_error_events'))
                print('PASS: same-socket continuation, rejection before dispatch, failed and metered outcomes, private WS diagnostics and original desktop/mobile detail');return
            if paid:
                with sqlite3.connect(dbfile) as db:
                    states=dict(db.execute('SELECT state,count(*) FROM message_calls GROUP BY state'))
                    assert states=={'metered':1,'sending':2,'settled':5}, states
                    assert db.execute('SELECT count(*) FROM balance_low_alerts').fetchone()==(0,)
                    assert db.execute('SELECT count(upstream_request_id) FROM message_calls').fetchone()==(0,)
                    db.execute('DROP TRIGGER fail_receipt')
                for _ in range(2):
                    docker('start',name);base=address()
                    rows = api('/api/v1/admin/accounts?search=fixture', None, jwt, 'GET')['data']['items']
                    assert len(rows) == 1
                    for field in ('quota_used', 'quota_daily_used', 'quota_weekly_used'):
                        assert rows[0][field] == 0.00051000, field
                    if _==1: subprocess.run(['node',str(script),'browser'],input=json.dumps({'base':base,'admin':admin,'publicModel':public_model}),check=True,text=True,timeout=80)
                    docker('stop',name)
                    with sqlite3.connect(dbfile.as_uri()+'?mode=ro',uri=True) as db:
                        assert db.execute('SELECT recharge_balance,quota_used,usage_5h FROM personal_keys JOIN wallet_balances USING(user_id)').fetchone()==('0.99974500','0.00025500','0.00025500')
                        assert db.execute('SELECT state,count(*) FROM message_calls GROUP BY state ORDER BY state').fetchall()==[('sending',2),('settled',6)]
                        assert db.execute('SELECT (SELECT count(*) FROM usage_cost_events),(SELECT count(*) FROM wallet_usage_debits)').fetchone()==(6,6)
                        assert db.execute('SELECT recipient,balance,threshold FROM balance_low_alerts').fetchall()==[
                            ('low@example.test','0.999745','0.99974501')]
                        assert db.execute('SELECT dimension,recipient_key FROM account_quota_alerts ORDER BY dimension').fetchall()==[
                            ('daily','alerts@example.test'),('total','alerts@example.test')]
                        assert db.execute('SELECT DISTINCT requested_model,model,response_model FROM message_calls WHERE state=\'settled\'').fetchall()==[(public_model,'gpt-4.1-mini','gpt-4.1-mini')]
                print('PASS: explicit and implicit identity, cancel with/without usage, disconnect, metered recovery, unknown dispatch, two restarts and original WS usage rows');return
            with sqlite3.connect(dbfile.as_uri()+'?mode=ro',uri=True) as db:
                assert db.execute('SELECT recharge_balance FROM wallet_balances').fetchall()==[('1.00000000',)]
                assert db.execute('SELECT (SELECT count(*) FROM message_calls),(SELECT count(*) FROM usage_cost_events),(SELECT count(*) FROM wallet_usage_debits)').fetchone()==(0,0,0)
        finally:
            for args in [('rm','-fv',name+'-provider',name),('image','rm',name)]:
                subprocess.run(['docker',*args],capture_output=True)
    print('PASS: desktop and mobile dashboard polling 0/1 -> 1/1 -> 0/1; two isolated connections, four warmups, zero charges')


if __name__=='__main__': main()
