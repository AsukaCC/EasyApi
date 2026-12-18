"""Synthetic pending entitlements. A reset-card quantity is not an issued card."""
import json
from datetime import datetime, timezone
from uuid import uuid4


AUDIT = dict(records=4, pending=2, activated=1, cancelled=1, reset_card_count=5)
FIELDS = ('id,user_id,group_id,platform,validity_days,source_type,source_id,blocked_by,'
          'expected_activation_us,status,activated_subscription_id,activation_mode,forfeited_subscription_ids,'
          'activated_at_us,cancelled_at_us,last_error,assigned_by,notes,created_at_us,updated_at_us,'
          'reset_card_count,reset_card_validity_days')


def seed(sql, invoke, command, env, source_digest, target_digest, admin, owner, access):
    plan, queued = access['plan'], access['queued']
    ordinary_sub, admin_sub = [sql(f"SELECT id FROM user_subscriptions WHERE user_id='{uid}' AND group_id='{plan}' AND deleted_at IS NULL") for uid in (owner, admin)]
    archived_sub = sql(f"SELECT id FROM user_subscriptions WHERE user_id='{admin}' AND group_id='{plan}' AND deleted_at IS NOT NULL")
    ids = [str(uuid4()) for _ in range(4)]
    platform = sql(f"SELECT platform FROM groups WHERE id='{plan}'")
    sql(f"""INSERT INTO pending_subscriptions(id,user_id,group_id,platform,validity_days,source_type,source_id,status,reset_card_count,reset_card_validity_days,created_at,updated_at) VALUES
        ('{ids[0]}','{owner}','{queued}','{platform}',7,'default_subscription','{owner}:{queued}','PENDING',0,19,'2019-12-31T23:59:59.999999Z','2020-01-01T00:00:00.000001Z'),
        ('{ids[1]}','{admin}','{queued}','{platform}',5,'payment','receipt-pending','PENDING',3,12,now(),now()),
        ('{ids[2]}','{owner}','{plan}','{platform}',9,'manual','','ACTIVATED',2,30,now(),now()),
        ('{ids[3]}','{admin}','{plan}','{platform}',1,'manual','','CANCELLED',0,30,now(),now());
        UPDATE pending_subscriptions SET blocked_by_subscription_id='{ordinary_sub}',expected_activation_at='2070-01-01T01:02:03.000007Z',assigned_by='{admin}',last_error='fixture-retry',notes='pending-migration-note' WHERE id='{ids[0]}';
        UPDATE pending_subscriptions SET blocked_by_subscription_id='{archived_sub}',expected_activation_at='2070-01-01T01:02:03.000008Z' WHERE id='{ids[1]}';
        UPDATE pending_subscriptions SET activated_subscription_id='{ordinary_sub}',activated_at=updated_at,activation_mode='immediate',forfeited_subscription_ids=jsonb_build_array('{ordinary_sub}'::text) WHERE id='{ids[2]}';
        UPDATE pending_subscriptions SET cancelled_at=updated_at,forfeited_subscription_ids='[]' WHERE id='{ids[3]}';""")
    dest = command[-1]
    for index, field, bad in [(0,'blocked_by_subscription_id',f"'{admin_sub}'"),
                              (2,'activated_subscription_id',f"'{admin_sub}'"),
                              (2,'group_id',f"'{queued}'"),
                              (2,'forfeited_subscription_ids',f"jsonb_build_array('{admin_sub}'::text)"),
                              (2,'forfeited_subscription_ids',"'{}'::jsonb")]:
        old = sql(f"SELECT quote_nullable({field}) FROM pending_subscriptions WHERE id='{ids[index]}'")
        sql(f"UPDATE pending_subscriptions SET {field}={bad} WHERE id='{ids[index]}'")
        before = source_digest(), target_digest()
        failure = invoke(1,*command,'--include-admins',settings=env)
        assert 'invalid pending subscription linkage or snapshot' in failure and 'pending-migration-note' not in failure
        assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
        assert before == (source_digest(), target_digest())
        sql(f"UPDATE pending_subscriptions SET {field}={old} WHERE id='{ids[index]}'")
    # Take a source-side extraction independent of the Rust projector.
    rows = [json.loads(raw) for raw in sql('SELECT row_to_json(p) FROM pending_subscriptions p ORDER BY id').splitlines()]
    time_fields = dict(expected_activation_us='expected_activation_at',activated_at_us='activated_at',cancelled_at_us='cancelled_at',created_at_us='created_at',updated_at_us='updated_at')
    epoch = datetime(1970,1,1,tzinfo=timezone.utc)
    for row in rows:
        row['blocked_by'] = row.pop('blocked_by_subscription_id')
        for dst, src in time_fields.items():
            value = row.pop(src)
            row[dst] = None
            if value is not None:
                delta = datetime.fromisoformat(value) - epoch
                row[dst] = (delta.days*86400+delta.seconds)*1000000+delta.microseconds
        assert set(row) == set(FIELDS.split(','))
    return rows


def verify(db, source, rows):
    counts = db.execute('SELECT source_id,records,pending,activated,cancelled,reset_card_count FROM legacy_pending_manifest').fetchall()
    assert counts == [(source,4,2,1,1,5)]
    for expected in rows:
        (values,) = db.execute(f'SELECT {FIELDS} FROM pending_subscriptions WHERE id=?',(expected['id'],)).fetchall()
        actual = dict(zip(FIELDS.split(','), values))
        if actual['forfeited_subscription_ids'] is not None:
            actual['forfeited_subscription_ids'] = json.loads(actual['forfeited_subscription_ids'])
        assert expected == actual
        assert db.execute('SELECT count(*) FROM default_subscription_jobs WHERE user_id=?',(expected['user_id'],)).fetchone() == (0,)
