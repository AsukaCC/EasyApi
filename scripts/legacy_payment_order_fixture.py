"""Order history fixtures for the disposable upstream database only."""
from decimal import Decimal
from urllib.parse import urlencode
from uuid import uuid4

EXPECTED = dict(orders=3, archived_orders=1, audit_logs=4, unlinked_audit_logs=1, recharge_orders=1, paid_recharge_orders=1)
PRIVATE = 'fixture-order-envelope-'
TRADE = 'Case-42_%[A]'


def seed(invoke, sql, check, command, env, dest, archived, ordinary):
    sub = sql('SELECT DISTINCT order_id FROM payment_refunds')
    sql(f"UPDATE payment_orders SET pay_amount=999999999999999999.99,fee_rate=1.0001 WHERE id='{sub}'")
    balance, hidden, absent = (str(uuid4()) for _ in range(3))
    sql(f"""INSERT INTO payment_orders(id,user_id,user_email,user_name,user_notes,amount,credited_points,bonus_points,pay_amount,currency,
        expires_at,created_at,out_trade_no,payment_type,status,provider_snapshot,qr_code,bonus_tier_snapshot)
        VALUES('{balance}','{archived}','reused@example.test','Original buyer','',.00000001,.00000001,.00000001,0,'CNY',now(),
        '2021-02-03T04:05:06.123450Z','{TRADE}','alipay','COMPLETED','{{"private":"{PRIVATE}provider"}}','{PRIVATE}qr','{{"tier":1}}');
        INSERT INTO payment_orders(id,user_id,order_type,amount,pay_amount,expires_at,status,deleted_at) VALUES
        ('{hidden}','{ordinary}','subscription',1,1,now(),'CANCELLED',now())""")
    sql(f"UPDATE payment_orders SET paid_at='2021-02-03T04:05:07.123450Z' WHERE id='{balance}'")
    ids = [str(uuid4()) for _ in range(4)]
    for i, (owner, date, action, detail) in enumerate([
        (balance, '2021-01-01 00:00:00.000002Z', 'SECOND', PRIVATE+'audit'),
        (balance, '2021-01-01 00:00:00.000001Z', 'FIRST', ''),
        (hidden, '2020-01-01Z', 'ARCHIVED', ''), (absent, '2020-01-01Z', 'UNLINKED', ''),
    ]):
        sql(f"INSERT INTO payment_audit_logs(id,order_id,created_at,action,detail) VALUES('{ids[i]}','{owner}','{date}','{action}','{detail}')")
    sql('ALTER TABLE payment_orders ALTER COLUMN fee_rate TYPE numeric(11,4)')
    assert 'unsupported payment_orders schema at fee_rate' in invoke(1,*check,settings=env)
    sql('ALTER TABLE payment_orders ALTER COLUMN fee_rate TYPE numeric(10,4)')
    sql(f"UPDATE payment_orders SET user_id='{absent}' WHERE id='{hidden}'")
    assert 'payment history owner mismatch' in invoke(1,*command,'--include-admins',settings=env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    sql(f"UPDATE payment_orders SET user_id='{ordinary}' WHERE id='{hidden}'")
    def cleanup():
        audits=','.join(f"'{i}'" for i in ids)
        sql(f"BEGIN; DELETE FROM payment_audit_logs WHERE id IN ({audits}); DELETE FROM payment_orders WHERE id IN ('{balance}','{hidden}'); COMMIT")
    return (sub,balance,hidden,absent,archived),cleanup


def snapshot(db, source, balance_order):
    assert db.execute('SELECT source_id,orders,archived_orders,audit_logs,unlinked_audit_logs FROM legacy_payment_order_manifest').fetchone()==(source, EXPECTED["orders"], EXPECTED["archived_orders"], EXPECTED["audit_logs"], EXPECTED["unlinked_audit_logs"])
    paid = db.execute("SELECT ready,paid_us FROM payment_report_dates WHERE order_id=?", (balance_order,)).fetchone()
    assert paid == (1, 1612325107123450)
    assert PRIVATE.encode() not in db.serialize()


def verify(call, token, normal, fixture):
    sub,balance,hidden,absent,archived=fixture
    path='/api/v1/admin/payment/orders'
    def listing(**params): return call(path+'?'+urlencode(params),200,token=token)['data']
    call(path+'/'+balance,403,token=normal)
    call(path,401)
    assert call(path+'/bad',400,token=token)['message']=='Invalid id'
    for oid in (hidden,absent): assert call(path+'/'+oid,404,token=token)['reason']=='NOT_FOUND'
    first=listing(page_size=1); second=listing(page_size=1,page=2)
    assert (first['total'],first['pages'])==(2,2) and [first['items'][0]['id'],second['items'][0]['id']]==[sub,balance]
    assert listing(user_id='bad')['total']==2 and listing(keyword='no-match')['total']==0
    for keyword in ('case-42_%[a]', 'REUSED@', 'ORIGINAL BUYER'):
        selected=listing(user_id=archived,status='COMPLETED',payment_type='alipay',order_type='balance',keyword=keyword)
        assert [r['id'] for r in selected['items']]==[balance]
    assert listing(keyword='Case-42X')['total']==0 and listing(status='completed')['total']==0
    doc=call(path+'/'+balance,200,token=token)['data']; order=doc['order']
    assert order==second['items'][0] and order['user_id']==archived and order['user_name']=='Original buyer'
    assert order['currency']=='CNY' and order['wallet_only'] is False and order['user_notes']=='' and order['bonus_tier_snapshot']=={'tier':1}
    assert order['amount']==Decimal('.00000001') and order['qr_code']==PRIVATE+'qr' and order['created_at']=='2021-02-03T04:05:06.12345Z'
    assert not {'provider_snapshot','snapshot_currency','deleted_at','force_refund','subscription_reset_card_count','pay_url'} & order.keys()
    logs=doc['auditLogs']; assert [r['action'] for r in logs]==['FIRST','SECOND'] and 'detail' not in logs[0] and logs[1]['detail']==PRIVATE+'audit'
    subscription=call(path+'/'+sub,200,token=token)['data']
    assert subscription['auditLogs']==[] and subscription['order']==first['items'][0]
    row=subscription['order']; assert row['currency']=='' and row['subscription_reset_card_count']==0 and row['subscription_reset_card_validity_days']==30
    assert row['pay_amount']==Decimal('999999999999999999.99') and row['fee_rate']==Decimal('1.0001')
    return doc,subscription
