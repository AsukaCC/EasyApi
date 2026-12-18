"""Independent source-side expectations for issued cards in disposable databases."""
import json
import hashlib
from datetime import datetime, timezone
from uuid import uuid4


AUDIT = dict(records=9, available=6, consumed=1, expired=1, revoked=1, batches=4)
REPLAY_AUDIT = dict(records=4, replayable=1)
SCOPE='user.subscriptions.consume_reset_card'
MARKER='synthetic-private-reset-field'
BULK_MISSING='00000000-0000-4000-8000-000000000069'

def sha(s): return hashlib.sha256(s.encode()).hexdigest()

def seed_keys(sql, admin, group, sub):
    window='2020-01-01T00:00:00.123456Z'
    cards=dict(available_count=0,consumed_count=7,expired_count=0,next_expiry_at=None,expiry_breakdown=[])
    r=dict(id=sub,user_id=admin,group_id=group,status='active',starts_at=window,expires_at='2100-01-01T00:00:00Z',created_at=window,updated_at=window,
           weekly_window_start=window,monthly_window_start=None,daily_window_start=None,reset_cards=cards,user={'notes':MARKER})
    for period in ('daily','weekly','monthly'):
        for unit in ('points','usd'): r[period+'_usage_'+unit]=0
    receipt=json.dumps(dict(reset_at=window,weekly_window_end='2020-01-08T00:00:00.123456Z',subscription=r,reset_cards=cards))
    fp=sha('POST\n/api/v1/subscriptions/:id/reset-card\nuser:'+admin+'\n'+json.dumps({'subscription_id':sub},separators=(',',':')))
    for key,scope,status,body,ttl in [('old-ok',SCOPE,'succeeded',receipt,2),('old-busy',SCOPE,'processing',MARKER,2),('old-truncated',SCOPE,'succeeded','...(truncated)',2),('old-mismatch',SCOPE,'succeeded',receipt.replace(sub,group),2),('old-expired',SCOPE,'succeeded',MARKER,-1),('other-scope','unrelated.scope','succeeded',MARKER,2)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('{scope}','{sha(key)}','{fp}','{status}',200,'{body}',now()+interval '{ttl} days')")

def clear_keys(sql):
    keys=','.join("'"+sha(k)+"'" for k in ('old-ok','old-busy','old-truncated','old-mismatch','old-expired','other-scope','wk-old','wk-busy','wk-corrupt','wk-expired','is-busy','is-corrupt','is-expired','ex-busy','ex-corrupt','ex-owner','ex-profile','ex-expired'))
    bulk_keys=','.join("'"+sha(k)+"'" for k in ('ba-old','ba-busy','ba-corrupt','ba-expired'))
    sql(f'DELETE FROM idempotency_records WHERE idempotency_key_hash IN ({keys},{bulk_keys})')


def seed(sql, invoke, command, env, source_digest, target_digest, admin, owner, access):
    group = access['plan']
    subs = [sql(f"SELECT id FROM user_subscriptions WHERE user_id='{uid}' AND group_id='{group}' AND deleted_at IS {deleted}NULL")
            for uid, deleted in [(owner,''),(admin,''),(admin,'NOT ')]]
    batches = [str(uuid4()) for _ in range(4)]
    ids = [str(uuid4()) for _ in range(9)]
    for i,(sub,batch,status,date) in enumerate([(0,0,'available','2100-01-01T00:00:00.000001Z'),(0,0,'available','2100-01-01T00:00:00.000001Z'),
            (0,1,'available','2100-01-01T00:00:00.000002Z'),(0,1,'available','2020-01-01Z'),(0,1,'consumed','2020-01-01Z'),
            (0,1,'expired','2100-01-01Z'),(1,2,'available','2100-01-01Z'),(2,3,'revoked','2100-01-01Z'),(1,2,'available','2100-01-02Z')]):
        who = owner if sub == 0 else admin
        date = date.replace('01-01Z','01-01T00:00:00Z')
        sql(f"""INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_at,expires_at,source_type,source_id,grant_batch_id,grant_index)
            VALUES('{ids[i]}','{subs[sub]}','{who}','{group}','{status}','2019-12-31T23:59:59.000009Z','{date}','manual','fixture-receipt','{batches[batch]}',{i*3})""")
    sql(f"UPDATE subscription_reset_cards SET consumed_at=issued_at,consumed_by='{owner}',issued_by='{admin}' WHERE status='consumed'")
    for col,bad in [('user_id',admin),('group_id',access['queued']),('source_id','different-receipt')]:
        old=sql(f"SELECT quote_nullable({col}) FROM subscription_reset_cards WHERE id='{ids[0]}'")
        sql(f"UPDATE subscription_reset_cards SET {col}='{bad}' WHERE id='{ids[0]}'")
        before=source_digest(),target_digest()
        assert 'invalid reset card ownership or batch' in invoke(1,*command,'--include-admins',settings=env)
        assert before==(source_digest(),target_digest()) and not command[-1].exists() and not list(command[-1].parent.glob('.easyapi-candidate-*'))
        sql(f"UPDATE subscription_reset_cards SET {col}={old} WHERE id='{ids[0]}'")
    rows=[json.loads(line) for line in sql('SELECT row_to_json(c) FROM subscription_reset_cards c ORDER BY id').splitlines()]
    for r in rows:
        for name in ('issued','expires','consumed','created','updated'):
            raw=r.pop(name+'_at'); value=None
            if raw is not None:
                d=datetime.fromisoformat(raw)-datetime(1970,1,1,tzinfo=timezone.utc)
                value=(d.days*86400+d.seconds)*1000000+d.microseconds
            r[name+'_us']=value
    seed_keys(sql,admin,group,subs[1])
    seed_extend(sql,admin,group,subs[1])
    seed_bulk_action(sql,admin,subs[1])
    fp=sha('POST\n/api/v1/admin/subscriptions/reset-weekly\nadmin:'+admin+'\n'+json.dumps({'subscription_ids':[subs[1]]},separators=(',',':')))
    receipt=json.dumps(dict(success_count=1,failed_count=0,items=[dict(subscription_id=subs[1],success=True,reset_at='2020-01-01T01:02:03.123456Z',weekly_window_end='2020-01-08T01:02:03.123456Z',private=MARKER)]))
    for key,status,body,ttl in [('wk-old','succeeded',receipt,1),('wk-busy','processing',MARKER,1),('wk-corrupt','succeeded',receipt[:-3],1),('wk-expired','succeeded',receipt,-1)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('admin.subscriptions.reset_weekly','{sha(key)}','{fp}','{status}',200,'{body}',now()+interval '{ttl} days')")
    payload={'subscription_ids':[subs[1]],'quantity':7,'validity_days':0}
    fp=sha('POST\n/api/v1/admin/subscriptions/reset-cards/issue\nadmin:'+admin+'\n'+json.dumps(payload,separators=(',',':')))
    receipt=dict(success_count=1,failed_count=0,total_issued=7,items=[dict(subscription_id=subs[1],success=True,issued_count=7,private=MARKER)])
    for key,status,body,ttl in [('wk-old','succeeded',receipt,1),('is-busy','processing',{},1),('is-corrupt','succeeded',{**receipt,'total_issued':8},1),('is-expired','succeeded',receipt,-1)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('admin.subscriptions.issue_reset_cards','{sha(key)}','{fp}','{status}',200,'{json.dumps(body)}',now()+interval '{ttl} days')")
    return rows


def verify(db,source,rows):
    assert db.execute('SELECT source_id,records,replayable FROM legacy_admin_bulk_action_manifest').fetchall()==[(source,3,1)]
    bulk=dict(db.execute('SELECT key_hash,receipt FROM admin_bulk_action_requests WHERE imported=1'))
    assert {k for k,v in bulk.items() if v is None}=={sha('ba-busy'),sha('ba-corrupt')}
    assert len(bulk)==3 and json.loads(bulk[sha('ba-old')])['results'][1]==dict(subscription_id=BULK_MISSING,success=False,error='subscription not found')
    assert db.execute('SELECT source_id,records,replayable FROM legacy_admin_extend_manifest').fetchall()==[(source,5,1)]
    assert db.execute('SELECT scoped_records,scoped_replayable FROM legacy_admin_extend_manifest').fetchone()==(3,1)
    assert dict(db.execute('SELECT key_hash,extend_response IS NOT NULL FROM legacy_scoped_admin_receipts'))=={sha('old-done'):1,sha('old-pending'):0,sha('old-policy'):0}
    assert db.execute('SELECT source_id,records,replayable FROM legacy_admin_issue_manifest').fetchall()==[(source,3,1)]
    assert dict(db.execute('SELECT key_hash,receipt IS NOT NULL FROM admin_issue_requests'))=={sha('wk-old'):1,sha('is-busy'):0,sha('is-corrupt'):0}
    assert db.execute('SELECT source_id,records,replayable FROM legacy_admin_weekly_manifest').fetchall()==[(source,3,1)]
    assert dict(db.execute('SELECT key_hash,receipt IS NOT NULL FROM admin_weekly_requests'))=={sha('wk-old'):1,sha('wk-busy'):0,sha('wk-corrupt'):0}
    assert db.execute('SELECT source_id,records,replayable FROM legacy_reset_replay_manifest').fetchall()==[(source,4,1)]
    keys=dict(db.execute('SELECT key_hash,response FROM reset_card_replays'))
    assert set(keys)=={sha(k) for k in ('old-ok','old-busy','old-truncated','old-mismatch')}
    assert sum(v is not None for v in keys.values())==1 and json.loads(keys[sha('old-ok')])['reset_cards']['consumed_count']==7
    assert MARKER.encode() not in db.serialize()
    assert db.execute('SELECT source_id,records,available,consumed,expired,revoked,batches FROM legacy_reset_card_manifest').fetchall()==[(source,*AUDIT.values())]
    cols=list(rows[0]); assert len(cols)==16
    assert db.execute('SELECT '+','.join(cols)+' FROM subscription_reset_cards ORDER BY id').fetchall()==[tuple(r[c] for c in cols) for r in rows]


def seed_extend(sql,admin,group,sid):
    stamp='2020-01-01T00:00:00Z'
    receipt=dict(id=sid,user_id=admin,group_id=group,assigned_at=stamp,assigned_by=None,notes='historical adjustment',status='active',
                 starts_at=stamp,updated_at=stamp,created_at=stamp,expires_at='2031-01-03T07:08:09Z',
                 reset_cards=dict(available_count=0,expired_count=0,consumed_count=0,next_expiry_at=None,expiry_breakdown=[]))
    for period in ('daily','weekly','monthly'):
        receipt[period+'_window_start']=None
        for unit in ('usd','points'): receipt[period+'_usage_'+unit]=2
    payload={'subscription_id':sid,'body':{'days':3}}
    fp=sha('POST\n/api/v1/admin/subscriptions/:id/extend\nadmin:'+admin+'\n'+json.dumps(payload,separators=(',',':')))
    key_id=sha('fixture extend reader')[:24]
    policy='{"rules":[],"global_permissions":["subscriptions.extend"]}'
    sql(f"""INSERT INTO scoped_admin_api_keys(id,name,key_prefix,key_hash,enabled,allowed_ips,policy,created_by)
        VALUES('{key_id}','fixture extend','adm_sc_{key_id}','{sha("synthetic extend credential")}',true,'[]','{policy}','{admin}')""")
    actor=f'admin-key:{key_id}:{sha(policy)}'
    scope='scoped-admin:'+sha('admin.subscriptions.extend\0'+actor)
    old_scope='scoped-admin:'+sha('earlier fixture policy')
    scoped_fp=sha('POST\n/api/v1/admin/subscriptions/:id/extend\n'+actor+'\n'+json.dumps(payload,separators=(',',':')))
    for namespace,key,state,body,ttl in [(scope,'old-done','succeeded',receipt,1),(scope,'old-pending','processing',{},1),(old_scope,'old-policy','succeeded',{'private':MARKER},1),(scope,'old-expired','succeeded',receipt,-1)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('{namespace}','{sha(key)}','{scoped_fp}','{state}',200,'{json.dumps(body)}',now()+interval '{ttl} days')")
    for key,status,body,ttl in [('wk-old','succeeded',receipt,2),('ex-busy','processing',{},2),('ex-corrupt','succeeded',{'bad':MARKER},2),
            ('ex-owner','succeeded',{**receipt,'user_id':group},2),('ex-profile','succeeded',{**receipt,'user':{'id':admin,'private':MARKER}},2),('ex-expired','succeeded',receipt,-1)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('admin.subscriptions.extend','{sha(key)}','{fp}','{status}',200,'{json.dumps(body)}',now()+interval '{ttl} days')")


def seed_bulk_action(sql,admin,sid):
    payload=dict(subscription_ids=[sid,BULK_MISSING],action='extend',days=2)
    fp=sha('POST\n/api/v1/admin/subscriptions/bulk-action\nadmin:'+admin+'\n'+json.dumps(payload,separators=(',',':')))
    success=dict(subscription_id=sid,success=True,notes=MARKER)
    missing=dict(subscription_id=BULK_MISSING,success=False,error='subscription not found')
    old=dict(success_count=1,failed_count=1,results=[success,missing])
    bad={**old,'results':[success,{**missing,'error':MARKER}]}
    for key,status,body,ttl in [('ba-old','succeeded',old,2),('ba-busy','processing',{},2),('ba-corrupt','succeeded',bad,2),('ba-expired','succeeded',old,-1)]:
        sql(f"INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES('admin.subscriptions.bulk-action','{sha(key)}','{fp}','{status}',200,'{json.dumps(body)}',now()+interval '{ttl} days')")
