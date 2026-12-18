"""Run only against the stopped, disposable native smoke container's volume."""
import sqlite3
import sys
from uuid import uuid4

mode, owner = sys.argv[1:]
a = 'aa000000-0000-4000-8000-000000000001'
b = 'bb000000-0000-4000-8000-000000000002'
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    assert db.execute('SELECT email FROM users WHERE id=?', (owner,)).fetchone() == ('recover-grant@example.test',)
    if mode == 'prepare':
        for group in [a,b]:
            assert db.execute("""INSERT INTO groups(id,name,platform,subscription_type,admin_config,model_forwarding)
                SELECT ?,?,platform,'subscription',admin_config,model_forwarding FROM groups
                WHERE name='default' AND admin_config IS NOT NULL AND model_forwarding IS NOT NULL""",(group,group)).rowcount == 1
        db.executemany('INSERT INTO default_subscription_jobs(user_id,ordinal,group_id,validity_days) VALUES(?,?,?,?)',[(owner,0,a,3),(owner,1,b,5),(owner,2,b,10)])
    elif mode == 'expire':
        assert list(db.execute('SELECT outcome FROM default_subscription_jobs WHERE user_id=? ORDER BY ordinal',(owner,))) == [('direct',),('pending',),('reused',)]
        assert db.execute("SELECT count(*) FROM pending_subscriptions WHERE user_id=? AND status='PENDING'",(owner,)).fetchone() == (1,)
        db.execute('UPDATE user_subscriptions SET starts_at_us=1,expires_at_us=2 WHERE user_id=? AND group_id=?',(owner,a))
        db.execute("UPDATE pending_subscriptions SET expected_activation_us=2 WHERE user_id=? AND status='PENDING'",(owner,))
    elif mode == 'verify':
        assert list(db.execute('SELECT group_id,activation_mode FROM pending_subscriptions WHERE user_id=? ORDER BY group_id',(owner,))) == [(a,'direct'),(b,'scheduled')]
        assert list(db.execute('SELECT expires_at_us-starts_at_us FROM user_subscriptions WHERE user_id=? ORDER BY group_id',(owner,))) == [(1,),(5*86400000000,)]
        assert db.execute('SELECT count(*) FROM admin_wallet_events WHERE user_id=?',(owner,)).fetchone() == (1,)
    elif mode == 'revoked':
        db.execute("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,deleted_at) VALUES(?,?,?,1,100,2)",(str(uuid4()),owner,a))
        db.execute("UPDATE groups SET config=json_set(config,'$.weekly_limit_usd',10) WHERE id=?",(b,))
        db.execute("UPDATE user_subscriptions SET weekly_usage='7.0000000001',daily_usage='1.0000000001',monthly_usage='2.0000000002' WHERE user_id=? AND group_id=?",(owner,b))
    else:
        raise ValueError('unsupported fixture mode')
