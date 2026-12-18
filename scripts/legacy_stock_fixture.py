"""Synthetic PG-only fixtures. Keep anomalous reservations; never repair them in the import."""
import json
from uuid import uuid4


def seed(sql, owner, released, reserved):
    plans = [str(uuid4()) for _ in range(4)]
    extra = [str(uuid4()) for _ in range(3)]
    group = sql('SELECT id FROM groups ORDER BY id LIMIT 1')
    for plan, quantity, frozen in zip(plans, ('4', 'NULL', '0', '5'), (1, 0, 0, 2)):
        sql(f"INSERT INTO subscription_plans(id,group_id,name,price,stock_quantity,stock_frozen) VALUES('{plan}','{group}','stock fixture',1,{quantity},{frozen})")
    sql(f"UPDATE subscription_plans SET price=123456789012345678.12,original_price=0,currency='CNY',"
        f"for_sale=false,reset_card_count=2,sort_order=-1 WHERE id='{plans[0]}'")
    sql(f"UPDATE payment_orders SET plan_id='{plans[0]}',inventory_reserved_at='2021-01-01T00:00:00.123456Z' WHERE id='{reserved}'")
    sql(f"UPDATE payment_orders SET plan_id='{plans[0]}',inventory_released_at='2021-01-01T00:00:01.654321Z' WHERE id='{released}'")
    for oid, status, plan in zip(extra, ('RESERVED', 'RESERVED', 'CONSUMED'), ('NULL', f"'{uuid4()}'", f"'{plans[1]}'")):
        sql(f"INSERT INTO payment_orders(id,user_id,order_type,plan_id,out_trade_no,amount,pay_amount,status,inventory_status,expires_at,deleted_at) VALUES('{oid}','{owner}','subscription',{plan},'{oid}',1,1,'CANCELLED','{status}',now(),now())")
    sql(f"UPDATE payment_orders SET inventory_consumed_at='2021-01-01T00:00:02.000001Z' WHERE id='{extra[2]}'")
    def cleanup():
        sql('DELETE FROM payment_orders WHERE id IN (' + ','.join(f"'{i}'" for i in extra) + ')')
        sql('DELETE FROM subscription_plans WHERE id IN (' + ','.join(f"'{i}'" for i in plans) + ')')
    return cleanup


def source_rows(sql):
    return [json.loads(sql(f'SELECT json_agg(row_to_json(x) ORDER BY id)::text FROM ({query}) x')) for query in (
        'SELECT id,stock_quantity,stock_frozen FROM subscription_plans',
        'SELECT id,plan_id,inventory_status,(extract(epoch FROM inventory_reserved_at)*1000000)::bigint reserved_us,'
        '(extract(epoch FROM inventory_consumed_at)*1000000)::bigint consumed_us,'
        '(extract(epoch FROM inventory_released_at)*1000000)::bigint released_us FROM payment_orders',
        'SELECT id,group_id,name,description,price::text,original_price::text,currency,validity_days,validity_unit,'
        'reset_card_count,reset_card_validity_days,features,product_name,for_sale::integer,sort_order,'
        '(extract(epoch FROM created_at)*1000000)::bigint created_us,'
        '(extract(epoch FROM updated_at)*1000000)::bigint updated_us FROM subscription_plans')]


def verify(db, expected, audit):
    for table, fields, source in zip(('legacy_plan_stock','legacy_order_inventory','payment_plan_details'),
            ('id,stock_quantity,stock_frozen','id,plan_id,inventory_status,reserved_us,consumed_us,released_us',
             'id,group_id,name,description,price,original_price,currency,validity_days,validity_unit,'
             'reset_card_count,reset_card_validity_days,features,product_name,for_sale,sort_order,created_us,updated_us'), expected, strict=True):
        assert db.execute(f'SELECT {fields} FROM {table} ORDER BY id').fetchall() == [tuple(row[k] for k in fields.split(',')) for row in source], table
    fields=('plans','orders','reserved','orphan_reservations','plans_with_difference')
    manifest=db.execute('SELECT s.plans,s.orders,s.reserved,s.orphan_reservations,s.plans_with_difference '
                        'FROM legacy_stock_manifest s JOIN legacy_payment_order_manifest o USING(singleton,source_id)').fetchone()
    assert manifest == tuple(audit[k] for k in fields)
