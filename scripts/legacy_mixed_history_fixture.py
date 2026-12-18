"""Wallet history and adjustment rehearsal on a separate synthetic, session-free restore branch."""
from decimal import Decimal
import json
import sqlite3
import subprocess
from uuid import uuid4


def exercise(docker, start, ready, admin_login, tag, backup, admin_id, owner, root, browser):
    actor = tag + '-restored'
    mixed = backup.with_name('mixed-fixture.sqlite')
    local = str(uuid4())
    with sqlite3.connect(backup.as_uri()+'?mode=ro', uri=True) as old, sqlite3.connect(mixed) as db:
        old.backup(db)
        assert old.execute('SELECT native_dispatch FROM installation').fetchone() == (0,)
        rows = old.execute('SELECT created_at_us,id FROM legacy_wallet_history WHERE user_id=?',(owner,)).fetchall()
        assert len(rows) == 17
        us, = old.execute("SELECT created_at_us FROM legacy_wallet_history WHERE notes='wallet-row-2'").fetchone()
        last, = old.execute('SELECT last_step FROM totp_factors WHERE user_id=?',(admin_id,)).fetchone()
        assert old.execute('SELECT count(*) FROM admin_wallet_events').fetchone() == (0,)
        db.execute('PRAGMA foreign_keys=ON')
        db.execute("INSERT INTO admin_wallet_events VALUES(?,?,?,'adjust','0.00000000','-0.00000001','0.00000001','3.00000000','2.99999999','0.25000000','0.25000001','local-example','mixed-fixture',?)", (local,owner,admin_id,us))
    # Copy the disposable input, then use the real restore command and the existing test key.
    with mixed.open('rb') as stream:
        docker('exec','-i',actor,'sh','-ec','umask 077; set -C; cat > /data/mixed-input.sqlite',stdin=stream)
    docker('exec',actor,'easyapi','restore','/data/mixed-input.sqlite','/data/mixed')
    call=start(tag+'-mixed','/data/mixed')
    token,_=admin_login(call,last)
    history=f'/api/v1/admin/users/{owner}/balance-history'
    points='/api/v1/admin/users/point-changes'
    def check(call):
        order=[]
        for page in (1,2,3):
            d=call(history+f'?page={page}&page_size=7',200,token=token)['data']
            assert (d['total'],d['pages']) == (18,3)
            order.extend(row['id'] for row in d['items'])
            for row in d['items']:
                if row['id']==local: assert (row['value'],row['used_by'],row['notes'])==(0,owner,'mixed-fixture')
        assert order == [i for t,i in sorted([*rows,(us,local)],reverse=True)]
        all_points = call(points+'?limit=100',200,token=token)['data']
        assert all_points['total']==37 and len({x['id'] for x in all_points['items']})==37
        user_points=call(points+f'?user_id={owner}&limit=100',200,token=token)['data']
        assert user_points['total']==35
        pair=[x for x in user_points['items'] if x['transaction_id']==local]
        assert [(x['id'],x['amount']) for x in pair]==[(local+':bonus',Decimal('0.00000001')),(local+':recharge',Decimal('-0.00000001'))]
        assert all(x['balance_before']==x['balance_after']==Decimal('3.25') and x['source_type']=='admin_adjustment' for x in pair)
        # The source fixture has a frozen grant allocation mismatch for the administrator.
        denied = call(f'/api/v1/admin/users/{admin_id}/balance',503,{'operation':'set','balance':1},token)
        assert denied['reason'] == 'WALLET_POLICY_UNAVAILABLE'
    check(call)
    docker('restart',tag+'-mixed')
    call=ready(tag+'-mixed')
    check(call)
    if browser:
        user=call('/api/v1/auth/me',200,token=token)['data']
        addr=docker('port',tag+'-mixed','8080/tcp').stdout.strip()
        payload=dict(base='http://'+addr,owner=owner,token=token,user={k:user[k] for k in ('id','email','role')})
        subprocess.run(['node',root/'scripts/check-mixed-history.cjs'],input=json.dumps(payload),text=True,timeout=95,check=True)
    path = history.removesuffix('-history')
    adjustment = {'operation':'add','balance_type':'bonus','balance':1.25}
    before = call(history,200,token=token)['data']['total']
    saved = call(path,200,adjustment,token,idempotency_key='fixture-adjust-retry')['data']
    docker('restart',tag+'-mixed')
    call=ready(tag+'-mixed')
    assert saved==call(path,200,adjustment,token,idempotency_key='fixture-adjust-retry',replayed=True)['data']
    assert call(history,200,token=token)['data']['total']==before+1
    print('PASS: restored mixed history, reconciled wallet credit, durable replay and mismatched allocation rejection',flush=True)
