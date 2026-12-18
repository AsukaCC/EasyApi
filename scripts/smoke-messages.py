"""Check native paid text messages, an interrupted provider call, and local settlement replay."""
import argparse
import json
import os
from pathlib import Path
import secrets
import selectors
import sqlite3
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
NODE = 'node:22-bookworm-slim@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--browser', action='store_true')
    ap.add_argument('--composite', action='store_true', help='route a public alias through a bound Anthropic group member')
    ap.add_argument('--forwarded', action='store_true', help='prepend group model forwarding to the composite route')
    ap.add_argument('--claude-fallback', action='store_true', help='schedule non-CLI requests through an Anthropic fallback group')
    ap.add_argument('--fallback-composite-target', action='store_true', help='resolve the scheduling model in a composite fallback group')
    args = ap.parse_args()
    if args.forwarded:
        args.composite = True
    if args.fallback_composite_target:
        args.claude_fallback = True
    name = 'easyapi-msg-' + secrets.token_hex(8)
    inputs = {'admin': {'email': 'test@example.test', 'password': secrets.token_urlsafe(24)}, 'upstream': secrets.token_hex(32), 'composite': args.composite, 'forwarded': args.forwarded, 'fallback': args.claude_fallback}
    inputs['fallbackCompositeTarget'] = args.fallback_composite_target

    def docker(*argv):
        subprocess.run(['docker', *argv], check=True, cwd=ROOT, stdout=subprocess.DEVNULL, timeout=600)

    def command(phase, service=name):
        return ['docker','run','--rm','-i','--name',name+'-test','--network','container:'+service,'--read-only','--cap-drop=ALL',
                '--mount',f'type=bind,src={ROOT}/scripts/check-messages.cjs,dst=/fixture.cjs,readonly', NODE,'node','/fixture.cjs',phase]

    def exercise(phase, service=name):
        return subprocess.run(command(phase, service), input=json.dumps(inputs),check=True,stdout=subprocess.PIPE,text=True,timeout=35).stdout

    with tempfile.TemporaryDirectory() as tmp:
        file = Path(tmp)/'easyapi.sqlite'
        try:
            docker('build','-q','-t',name,'.')
            routing_fixture = args.claude_fallback and not args.composite and not args.fallback_composite_target
            scheduling_env = ['-e','GATEWAY_SCHEDULING_PREFER_SOONEST_RESET=true'] if routing_fixture else []
            docker('run','-d','--name',name,'--network','none','--read-only','--cap-drop=ALL','--user',f'{os.getuid()}:{os.getgid()}',*scheduling_env,
                   '--mount',f'type=bind,src={tmp},dst=/data','-e','EASYAPI_PAID_MESSAGES=1','-e','EASYAPI_ANTHROPIC_ORIGIN=http://127.0.0.1:19092',name)
            inputs['key'] = json.loads(exercise('install'))
            docker('stop', name)
            # This trigger only exists in the stopped disposable fixture. The second wallet effect must roll back.
            with sqlite3.connect(file) as db:
                assert db.execute("UPDATE wallet_balances SET recharge_balance='1.00000000'").rowcount==1
                if args.composite and not args.claude_fallback:
                    assert db.execute("INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g WHERE a.name='fixture' AND g.name='composite-fixture'").rowcount == 1
                if args.claude_fallback:
                    assert db.execute("INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g WHERE a.name='fixture' AND g.name='fallback-target'").rowcount == 1
                    if not args.composite and not args.fallback_composite_target:
                        assert db.execute("INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g WHERE a.name='routed-count' AND g.name='fallback-target'").rowcount == 1
                db.execute("CREATE TRIGGER inject_ledger_failure BEFORE INSERT ON usage_cost_events WHEN EXISTS(SELECT 1 FROM usage_cost_events) BEGIN SELECT RAISE(ABORT,'fixture'); END")
            docker('start', name)
            exercise('forward')
            with subprocess.Popen(command('interrupt'),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True) as child:
                try:
                    child.stdin.write(json.dumps(inputs));child.stdin.close()
                    with selectors.DefaultSelector() as sel:
                        sel.register(child.stdout,selectors.EVENT_READ)
                        assert sel.select(timeout=18) and child.stdout.readline()=='RECEIVED\n'
                    docker('kill',name)
                    assert child.wait(timeout=10)==0
                finally:
                    if child.poll() is None: child.kill()
            with sqlite3.connect(file) as db:
                assert db.execute('SELECT state,count(*) FROM message_calls GROUP BY state ORDER BY state').fetchall()==[('metered',1),('sending',1),('settled',1)]
                assert db.execute("SELECT d.rate_limited_at>1,d.rate_limit_reset_at FROM upstream_account_data d JOIN upstream_accounts a ON a.id=d.account_id WHERE a.name='fixture'").fetchone()==(1,1)
                assert db.execute('SELECT recharge_balance FROM wallet_balances').fetchone()==('0.99960000',)
                assert db.execute('SELECT count(*) FROM wallet_usage_debits').fetchone()==(1,)
                assert db.execute('SELECT quota_used FROM personal_keys').fetchone()==('0.00040000',)
                db.execute('DROP TRIGGER inject_ledger_failure')
                # Stop-time fault injection in this disposable database only.
                assert db.execute("UPDATE message_calls SET actual_cost='0.00040001' WHERE state='metered'").rowcount == 1
            checker = name + '-check'
            docker('run','-d','--name',checker,'--network','none','--read-only','--cap-drop=ALL','--user',f'{os.getuid()}:{os.getgid()}',
                   '--mount',f'type=bind,src={tmp},dst=/data','-e','EASYAPI_PAID_MESSAGES=0',name)
            exit_code = subprocess.run(['docker','wait',checker],capture_output=True,text=True,check=True,timeout=12).stdout.strip()
            assert exit_code == '1'
            logs = subprocess.run(['docker','logs',checker],capture_output=True,text=True,check=True,timeout=5)
            assert 'metered receipt does not match tariff v1' in logs.stderr + logs.stdout
            with sqlite3.connect(file) as db:
                assert db.execute('SELECT count(*) FROM wallet_usage_debits').fetchone() == (1,)
                assert db.execute('SELECT recharge_balance FROM wallet_balances').fetchone() == ('0.99960000',)
                assert db.execute("UPDATE message_calls SET actual_cost='0.00040000' WHERE state='metered'").rowcount == 1
            docker('start',checker);exercise('disabled',checker);docker('stop',checker)
            for _ in range(2):
                docker('start',name);exercise('recover');docker('stop',name)
            with sqlite3.connect(file.as_uri()+'?mode=ro',uri=True) as db:
                if args.claude_fallback:
                    assert db.execute("SELECT DISTINCT g.name,c.rate_e8 FROM message_calls c JOIN groups g ON g.id=c.group_id").fetchall() == [('fallback-source',100000000)]
                if args.fallback_composite_target and not args.composite:
                    assert db.execute("SELECT model,response_model,actual_cost FROM message_calls WHERE requested_model='fixture/owned-haiku' AND state='settled'").fetchall() == [('claude-haiku-4-5-20251001','claude-haiku-4-5-20251001','0.00040000')]
                assert db.execute('SELECT count(*) FROM message_calls WHERE state=\'sending\' AND actual_cost IS NULL').fetchone()==(1,)
                assert db.execute("SELECT input_tokens,output_tokens,actual_cost FROM message_calls WHERE state='settled'").fetchall()==[(50,70,'0.00040000')]*2
                assert db.execute('SELECT charge.amount,e.actual_cost FROM wallet_usage_debits charge JOIN message_calls c USING(key_id,request_tag) JOIN usage_cost_events e ON e.id=c.id').fetchall()==[('-0.00040000','0.00040000')]*2
                assert db.execute('SELECT recharge_balance FROM wallet_balances').fetchone()==('0.99920000',)
                assert db.execute('SELECT quota_used,usage_5h,usage_1d,usage_7d FROM personal_keys').fetchone()==('0.00080000',)*4
            if args.browser:
                with sqlite3.connect(file) as db:
                    # Only after all ungrouped gateway/recovery checks; no provider is running in the UI phase.
                    assert db.execute("SELECT used_percent,reset_us>observed_us FROM account_weekly_observation").fetchall()==[(25,1)]
                    if not args.composite:
                        db.execute("INSERT INTO upstream_account_groups(account_id,group_id) SELECT a.id,g.id FROM upstream_accounts a CROSS JOIN groups g WHERE g.name='default'")
                    # A second synthetic identity for the isolation check; no keys or calls.
                    db.execute("INSERT INTO users(id,email,password_hash,role) SELECT 'reader','reader@example.test',password_hash,'user' FROM users WHERE role='admin'")
                docker('run','-d','--name',name+'-browser','-p','127.0.0.1::8080','--read-only','--cap-drop=ALL','--user',f'{os.getuid()}:{os.getgid()}',
                       '--mount',f'type=bind,src={tmp},dst=/data','-e','EASYAPI_PAID_MESSAGES=0',name)
                addr=subprocess.check_output(['docker','port',name+'-browser','8080/tcp'],text=True).strip()
                assert addr.startswith('127.0.0.1:')
                subprocess.run(['node',str(ROOT/'scripts/check-key-usage.cjs')],input=json.dumps({'base':'http://'+addr,'key':inputs['key']}),text=True,check=True,timeout=75)
                subprocess.run(['node',str(ROOT/'scripts/check-usage-history.cjs')],input=json.dumps({'base':'http://'+addr,'admin':inputs['admin'],'expectedModel':'team/text' if args.composite else None}),text=True,check=True,timeout=120)
                def billing_snapshot():
                    with sqlite3.connect(file.as_uri()+'?mode=ro',uri=True) as db:
                        return tuple(db.execute('SELECT * FROM '+table+' ORDER BY 1,2').fetchall() for table in
                                     ('message_calls','wallet_usage_debits','usage_cost_events','wallet_balances','personal_keys'))
                before=billing_snapshot()
                if not args.composite:  # This separate dashboard fixture expects an Anthropic-only group.
                    subprocess.run(['node',str(ROOT/'scripts/check-reconciliation.cjs')],input=json.dumps({'base':'http://'+addr,'admin':inputs['admin']}),text=True,check=True,timeout=120)
                assert before==billing_snapshot()
            if routing_fixture:
                docker('start',name)
                exercise('busy')
                docker('stop',name)
                with sqlite3.connect(file) as db:
                    # A crash receipt already occupies one slot on fixture. With both accounts
                    # below their hard caps, load goes from 20% vs 0% to 20% vs 50%.
                    assert db.execute("UPDATE upstream_account_data SET priority=1,concurrency=5,load_factor=CASE WHEN account_id=(SELECT id FROM upstream_accounts WHERE name='fixture') THEN 5 ELSE 2 END").rowcount == 2
                    assert db.execute("UPDATE groups SET admin_config=json_set(admin_config,'$.model_routing_enabled',json('false')) WHERE name='fallback-target'").rowcount == 1
                docker('start',name)
                exercise('load')
                docker('stop',name)
                with sqlite3.connect(file) as db:
                    assert db.execute("UPDATE upstream_account_data SET last_used_us=CASE WHEN account_id=(SELECT id FROM upstream_accounts WHERE name='fixture') THEN 20 END").rowcount == 2
                    assert db.execute("""INSERT OR REPLACE INTO account_session_samples(account_id,observed_us,start_us,end_us,status)
                        SELECT id,unixepoch()*1000000,(unixepoch()-3600)*1000000,
                        (unixepoch()+CASE WHEN name='fixture' THEN 3600 ELSE 7200 END)*1000000,'allowed' FROM upstream_accounts""").rowcount == 2
                docker('start',name)
                exercise('soonest')
                docker('stop',name)
                with sqlite3.connect(file) as db:
                    assert db.execute("UPDATE upstream_account_data SET last_used_us=30 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='routed-count')").rowcount == 1
                    assert db.execute("UPDATE account_session_samples SET end_us=(unixepoch()-1)*1000000 WHERE account_id=(SELECT id FROM upstream_accounts WHERE name='fixture')").rowcount == 1
                docker('start',name)
                exercise('expired')
                docker('stop',name)
                with sqlite3.connect(file.as_uri()+'?mode=ro',uri=True) as db:
                    assert db.execute("SELECT count(*) FROM message_calls").fetchone()==(3,)
                    assert db.execute("SELECT count(*) FROM wallet_usage_debits").fetchone()==(2,)
        finally:
            for argv in [('rm','-f',name+'-test',name+'-check',name+'-browser',name),('image','rm',name)]:
                subprocess.run(['docker',*argv],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    print('PASS: isolated metered messages, no double dispatch, wallet/Key reconciliation, SIGKILL, two restarts')


if __name__=='__main__':
    main()
