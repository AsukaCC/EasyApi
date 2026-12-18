"""Synthetic accounting records for the fixed upstream PG, never production orders."""
from uuid import uuid4


def seed(invoke, sql, check, command, env, dest, admin, user, archived, recovered):
    def reject(message):
        assert message in invoke(1, *command, '--include-admins', settings=env)
        assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))

    sql('ALTER TABLE payment_refunds ALTER COLUMN refund_fee_amount TYPE numeric(21,2)')
    reject('unsupported payment_refunds accounting schema')
    sql('ALTER TABLE payment_refunds ALTER COLUMN refund_fee_amount TYPE numeric(20,2)')
    rid=str(uuid4())
    order=sql(f"INSERT INTO payment_orders(user_id,order_type,amount,pay_amount,expires_at) VALUES('{admin}','subscription',1,1,now()) RETURNING id")
    a,b=(u['id'] for u in recovered)
    holds=[str(uuid4()) for _ in range(6)]
    for hid,(owner,purpose,ref,status,bonus,recharge,ret_b,ret_r) in zip(holds,[
            (admin,'payment_refund',rid,'held','.25','.00000001',0,0),
            (a,'subscription','fixture-a','held','.00000002',0,0,0),
            (b,'subscription','fixture-b','released','.00000002',1,0,0),
            (archived,'subscription','fixture-partial','partially_refunded','.2','.8','.03','.12'),
            (user,'subscription','fixture-done','refunded',0,8,0,8),
            (user,'subscription','fixture-paid','captured',0,2,0,0)]):
        sql(f"""INSERT INTO wallet_holds(id,user_id,purpose,reference_id,status,amount,bonus_amount,recharge_amount,refunded_amount,refunded_bonus_amount,refunded_recharge_amount,request_fingerprint)
            VALUES('{hid}','{owner}','{purpose}','{ref}','{status}',{bonus}+{recharge},{bonus},{recharge},{ret_b}+{ret_r},{ret_b},{ret_r},'fixture-private-fingerprint')""")
    def grant(owner): return sql(f"SELECT id FROM wallet_bonus_grants WHERE user_id='{owner}' ORDER BY source_id LIMIT 1")
    grants=[grant(o) for o in (admin,a,b,archived)]
    for hid,gid,n,ret in zip(holds,grants,['.24','.00000002','.00000002','.2'],[0,0,0,'.03']):
        sql(f"INSERT INTO wallet_hold_allocations(hold_id,bonus_grant_id,amount,refunded_amount) VALUES('{hid}','{gid}',{n},{ret})")
    # Full precision CNY, persisted fee split and a legitimately unassigned hold on a failed request.
    sql(f"""INSERT INTO payment_refunds(id,order_id,user_id,status,source,idempotency_key,provider_request_id,reason,principal_amount,fee_amount,refund_fee_amount,refund_fee_rate,gateway_amount,base_points,bonus_points,wallet_hold_id,submitted_at)
        VALUES('{rid}','{order}','{admin}','RESERVED','SELF_SERVICE','fixture-private-first','fixture-private-provider','fixture-private-reason',1,0.01,0.03,3,0.98,0.00000001,0.25,'{holds[0]}','2020-01-01 00:00:00.123456Z');
        INSERT INTO payment_refunds(order_id,user_id,status,source,idempotency_key,provider_request_id,requested_principal_amount,settled_at)
        VALUES('{order}','{admin}','FAILED','ADMIN','fixture-private-second','fixture-private-other',999999999999999999.99,'2020-02-03 01:02:03.000001Z')""")
    sql(f"UPDATE payment_refunds SET requested_by='{user}' WHERE order_id='{order}' AND source='ADMIN'")
    sql(f"UPDATE wallet_hold_allocations SET bonus_grant_id='{grants[2]}' WHERE hold_id='{holds[0]}'")
    reject('wallet hold allocation owner mismatch')
    sql(f"UPDATE wallet_hold_allocations SET bonus_grant_id='{grants[0]}' WHERE hold_id='{holds[0]}'")
    sql(f"UPDATE payment_refunds SET wallet_hold_id='{holds[1]}' WHERE id='{rid}'")
    reject('payment refund wallet hold reference mismatch')
    sql(f"UPDATE payment_refunds SET wallet_hold_id='{holds[0]}' WHERE id='{rid}'")
    sql(f"UPDATE payment_refunds SET bonus_points=0.26,bonus_expired_offset=0.02 WHERE id='{rid}'")
    reject('payment refund wallet hold bonus mismatch')
    sql(f"UPDATE payment_refunds SET bonus_expired_offset=0.01,base_points=0.00000002 WHERE id='{rid}'")
    reject('payment refund wallet hold principal mismatch')
    sql(f"UPDATE payment_refunds SET base_points=0.00000001 WHERE id='{rid}'")
    sql(f"UPDATE payment_orders SET user_id='{user}' WHERE id='{order}'")
    assert 'payment refund order owner mismatch' in invoke(1,*check,settings=env)
    sql(f"UPDATE payment_orders SET user_id='{admin}' WHERE id='{order}'")
    sql(f"UPDATE wallet_holds SET refunded_bonus_amount=0 WHERE id='{holds[3]}'")
    reject('invalid wallet hold split or state')
    sql(f"UPDATE wallet_holds SET refunded_bonus_amount=0.03 WHERE id='{holds[3]}'")
    def cleanup():
        ids=','.join(f"'{h}'" for h in holds)
        sql(f"BEGIN; DELETE FROM payment_refunds WHERE order_id='{order}'; DELETE FROM wallet_hold_allocations WHERE hold_id IN ({ids}); DELETE FROM wallet_holds WHERE id IN ({ids}); DELETE FROM payment_orders WHERE id='{order}'; COMMIT;")
    return cleanup


EXPECTED={'holds':6,'allocations':4,'payment_refunds':2,'owners_with_difference':1,
          'grants_with_difference':2,'held_refunds_with_unallocated_bonus':1}


def verify(db, sql, source, recovered):
    assert db.execute('SELECT count(requested_by),count(*) FROM legacy_payment_refunds').fetchone() == (1, 2)
    for pg,lite in [('wallet_holds','legacy_wallet_holds'),('wallet_hold_allocations','legacy_hold_allocations'),('payment_refunds','legacy_payment_refunds')]:
        cols=[r[1] for r in db.execute(f'PRAGMA table_info({lite})')]
        fields=','.join(f'(extract(epoch FROM {c[:-3]})*1000000)::bigint' if c.endswith('_us') else c for c in cols)
        expected={tuple(r.split('|')) for r in sql(f'SELECT {fields} FROM {pg}').splitlines()}
        actual={tuple('' if x is None else str(x) for x in row) for row in db.execute(f'SELECT * FROM {lite}')}
        assert actual==expected
    assert db.execute('SELECT source_id,holds,allocations,payment_refunds,owners_with_difference,grants_with_difference,held_refunds_with_unallocated_bonus FROM legacy_hold_manifest').fetchone()==(source,*EXPECTED.values())
    assert db.execute('SELECT user_id,opening_bonus,held_bonus FROM legacy_hold_openings WHERE NOT matches_opening').fetchall()==[(recovered[1]['id'],'0.00000002','0.00000000')]
    assert set(db.execute('SELECT frozen_amount,held_allocated FROM legacy_hold_grant_differences'))=={('0.25000000','0.24000000'),('0.00000002','0.00000000')}
    assert b'fixture-private-' not in db.serialize()
