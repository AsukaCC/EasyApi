"""Only synthetic wallet records are created in the disposable source database."""
import json


def seed_and_check(invoke, sql, check, command, env, dest, admin, user, archived, recovered):
    def reject(fragment):
        assert fragment in invoke(1, *command, '--include-admins', settings=env)
        assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))

    sql('ALTER TABLE wallet_bonus_grants ALTER COLUMN frozen_amount TYPE numeric(21,8)')
    reject('unsupported wallet grant schema')
    sql('ALTER TABLE wallet_bonus_grants ALTER COLUMN frozen_amount TYPE numeric(20,8)')
    keys = ('affiliate_enabled','affiliate_admin_recharge_enabled','recharge_bonus_percent_tiers')
    for k, v in zip(keys, ('true','true','[{"min_amount":10,"bonus_percent":1},{"threshold_cny":10,"bonus_percent":2}]')):
        sql(f"INSERT INTO settings(key,value) VALUES('{k}','{v}') ON CONFLICT(key) DO UPDATE SET value=excluded.value")
    reject('invalid or conflicting recharge tier')
    sql("UPDATE settings SET value='[{\"min_amount\":12.30,\"bonus_percent\":4.56},{\"threshold_cny\":0,\"bonus_percent\":1}]' WHERE key='recharge_bonus_percent_tiers'")
    sql("UPDATE settings SET value='maybe' WHERE key='affiliate_enabled'")
    assert 'invalid wallet policy switch' in invoke(1, *check, settings=env)
    sql("UPDATE settings SET value='true' WHERE key='affiliate_enabled'")
    a,b=(u['id'] for u in recovered)
    sql(f"""INSERT INTO wallet_bonus_grants(user_id,source_type,source_id,status,original_amount,remaining_amount,frozen_amount,spent_amount,expired_amount,reversed_amount,created_at,updated_at,expires_at)
        SELECT owner::uuid,'fixture',label,status,original,remaining,frozen,spent,expired,reversed,'2020-01-01 00:00:00.000001Z','2020-01-01 04:00:00.000009Z',NULL FROM (VALUES
        ('{admin}','one','active',3,1.75,0.25,0.5,0.25,0.25),('{admin}','two','active',2,1.25,0,0.25,0,0),
        ('{user}','one','active',0.00000001,0.00000001,0,0,0,0),('{archived}','','spent',1,0,0,1,0,0),
        ('{a}','one','active',2,1.00000002,0.00000002,0,0,0),('{b}','one','active',2,1.00000004,0.00000002,0,0,0)) g(owner,label,status,original,remaining,frozen,spent,expired,reversed)""")
    # Allowed by PG NUMERIC and its ordering; not a finite, spendable quantity.
    sql(f"INSERT INTO wallet_bonus_grants(user_id,source_type,source_id,original_amount) VALUES('{user}','fixture','invalid','NaN')")
    reject('invalid grant amount')
    sql("DELETE FROM wallet_bonus_grants WHERE source_type='fixture' AND source_id='invalid'")


def verify(db, sql, source, archived, recovered):
    columns='id,user_id,original_amount,remaining_amount,frozen_amount,spent_amount,expired_amount,reversed_amount,source_type,source_id,status'
    stamps=','.join(f'(extract(epoch FROM {k}_at)*1000000)::bigint' for k in ('created','updated','expires'))
    want={tuple(r.split('|')) for r in sql(f'SELECT {columns},{stamps} FROM wallet_bonus_grants').splitlines()}
    got={tuple('' if x is None else str(x) for x in row) for row in db.execute(f'SELECT {columns},created_at_us,updated_at_us,expires_at_us FROM wallet_bonus_grants')}
    assert got==want and len(got)==6
    manifest=db.execute('SELECT source_id,records,owners,owners_with_difference,setting_rows FROM legacy_grant_manifest').fetchone()
    assert manifest==(source,6,6,3,3)
    diff=dict(db.execute('SELECT user_id,batch_remaining FROM legacy_grant_openings WHERE matches_opening=0'))
    assert diff=={archived:'0.00000000',recovered[0]['id']:'1.00000002',recovered[1]['id']:'1.00000004'}
    tiers,affiliate,rebate=db.execute('SELECT tiers,affiliate_enabled,admin_rebate_enabled FROM wallet_recharge_policy').fetchone()
    assert json.loads(tiers)==[{'threshold_cny':0,'bonus_percent':1},{'threshold_cny':12.3,'bonus_percent':4.56}] and (affiliate,rebate)==(1,1)
