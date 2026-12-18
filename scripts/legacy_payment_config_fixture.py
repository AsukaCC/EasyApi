"""Synthetic payment read model. Never contact a provider or copy its credentials."""
import json
from decimal import Decimal
from pathlib import Path
import subprocess

PK = 'pk_test_fixturePublic123'
MARKER = 'fixture-never-copy-provider-private'
SETTINGS = {
    'payment_enabled':'true', 'payment_user_visible':'false', 'subscription_enabled':' Off ',
    'MIN_RECHARGE_AMOUNT':'+.50', 'MAX_RECHARGE_AMOUNT':'99999999999.00000001',
    'DAILY_RECHARGE_LIMIT':'75', 'ORDER_TIMEOUT_MINUTES':'12', 'MAX_PENDING_ORDERS':'5',
    'ENABLED_PAYMENT_TYPES':' link,alipay_qr,card,wxpay_v3,alipay,custom, ,wxpay ',
    'BALANCE_PAYMENT_DISABLED':'true', 'SUBSCRIPTION_USD_TO_CNY_RATE':'-1',
    'RECHARGE_FEE_RATE':'0.01', 'REFUND_FEE_RATE':'5', 'LOAD_BALANCE_STRATEGY':'fixture-strategy',
    'PRODUCT_NAME_PREFIX':'prefix', 'PRODUCT_NAME_SUFFIX':'suffix', 'PAYMENT_HELP_IMAGE_URL':'/local-fixture.svg',
    'PAYMENT_HELP_TEXT':'synthetic help', 'CANCEL_RATE_LIMIT_ENABLED':'true', 'CANCEL_RATE_LIMIT_MAX':'6',
    'CANCEL_RATE_LIMIT_WINDOW':'4', 'CANCEL_RATE_LIMIT_UNIT':'hour', 'CANCEL_RATE_LIMIT_WINDOW_MODE':'rolling',
    'payment_visible_method_alipay_source':'alipay_direct', 'payment_visible_method_alipay_enabled':'true',
    'payment_visible_method_wxpay_source':'easypay_wxpay', 'payment_visible_method_wxpay_enabled':'false',
    'ALIPAY_FORCE_QRCODE':'true', 'ALIPAY_MOBILE_PRECREATE_DEEP_LINK':'true',
}
AUDIT = dict(setting_rows=len(SETTINGS)+1, stripe_instances=2, admin_enabled=True, public_enabled=False,refund_providers=2,direct_refund_providers=1,source_admin_only=False)


def literal(s):
    return "'"+s.replace("'","''")+"'"


def put(sql, values):
    pairs=','.join('('+literal(k)+','+literal(v)+')' for k,v in values.items())
    sql('INSERT INTO settings(key,value) VALUES '+pairs+' ON CONFLICT(key) DO UPDATE SET value=excluded.value')


def seed(sql, invoke, command, env, dest):
    keys=','.join(map(literal,[*SETTINGS,'backend_mode_enabled']))
    orig=json.loads(sql(f"SELECT coalesce(json_object_agg(key,value),'{{}}'::json) FROM settings WHERE key IN ({keys})"))
    put(sql,{**SETTINGS,'payment_enabled':'false','payment_user_visible':'true','backend_mode_enabled':'true'})
    def provider(family, enabled, config):
        return sql(f"INSERT INTO payment_provider_instances(provider_key,enabled,config) VALUES ({literal(family)},{enabled},{literal(config)}) RETURNING id")
    def cfg(pk):
        return json.dumps({'publishableKey':pk,'secretKey':MARKER})
    active=provider('stripe','true',cfg('sk_test_notPublic'))
    disabled=provider('stripe','false',cfg('pk_live_ignored'))
    other=provider('alipay','true',MARKER)
    def reject(message):
        out=invoke(1,*command,'--include-admins',settings=env)
        assert message in out and MARKER not in out
        assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    reject('unrecognized Stripe publishable key')
    sql(f"UPDATE payment_provider_instances SET config='AA==:AA==:AA==' WHERE id='{active}'")
    reject('invalid encrypted Stripe configuration')
    sql(f"UPDATE payment_provider_instances SET config={literal(json.dumps({'publishableKey':PK,'secretKey':{}}))} WHERE id='{active}'")
    reject('invalid Stripe configuration')
    sql(f"UPDATE payment_provider_instances SET config={literal(cfg(PK))} WHERE id='{active}'")
    sql(f"UPDATE payment_provider_instances SET enabled=true WHERE id='{disabled}'")
    reject('ambiguous enabled Stripe publishable keys')
    sql(f"UPDATE payment_provider_instances SET enabled=false WHERE id='{disabled}'")
    wire=subprocess.check_output(['go','run',Path(__file__).parent/'fixtures/legacy-factor.go',env['EASYAPI_LEGACY_TOTP_KEY_FILE'],'--payment-config'],input=cfg(PK),text=True)
    encrypted=provider('stripe','true',wire)
    for pid,lo,hi in [(active,2,100),(encrypted,1,90)]:
        limits=json.dumps({'stripe':{'singleMin':lo,'singleMax':hi,'dailyLimit':200}})
        sql(f"UPDATE payment_provider_instances SET supported_types='card,link',sort_order={hi},payment_mode='redirect',limits={literal(limits)} WHERE id='{pid}'")
    sql(f"UPDATE payment_provider_instances SET refund_enabled=true,allow_user_refund=(id='{disabled}') WHERE id IN ('{disabled}','{other}')")
    def cleanup():
        sql(f"DELETE FROM payment_provider_instances WHERE id IN ('{active}','{disabled}','{other}','{encrypted}'); DELETE FROM settings WHERE key IN ({keys})")
        if orig: put(sql,orig)
    return cleanup


def verify_instances(db, sql):
    channels=json.loads(db.execute('SELECT channels FROM checkout_channel_snapshot').fetchone()[0])
    with_payment = db.execute("SELECT settings FROM certified_payment_config").fetchone()
    payment = json.loads(with_payment[0])
    for field in ('payment_visible_method_alipay_source','payment_visible_method_wxpay_source',
                  'payment_visible_method_alipay_enabled','payment_visible_method_wxpay_enabled'):
        assert payment[field] == SETTINGS[field]
    expected=json.loads(sql("SELECT coalesce(json_agg(json_build_object('id',id,'sort_order',sort_order,'payment_mode',payment_mode,'provider',provider_key) ORDER BY id),'[]') FROM payment_provider_instances WHERE enabled"))
    assert [{**channel['instance'],'provider':channel['provider']} for channel in channels]==expected


def verify(call, token, enabled):
    providers=call('/api/v1/admin/payment/providers',200,token=token)['data']
    stripes=[p for p in providers if p['provider_key']=='stripe']
    assert [p['sort_order'] for p in providers]==sorted(p['sort_order'] for p in providers)
    assert len(stripes)==3 and sum(p['enabled'] for p in stripes)==2
    assert all('secretkey' not in {k.lower() for k in p['config']} for p in stripes)
    assert {p['config']['publishableKey'] for p in stripes if p['enabled']}=={PK}
    assert MARKER not in json.dumps(providers)
    limits=call('/api/v1/payment/limits',200,token=token)['data']
    assert limits==dict(methods={
        'stripe':dict(payment_type='stripe',currency='CNY',fee_rate=0,single_min=1,single_max=100,daily_limit=200),
        'alipay':dict(payment_type='alipay',currency='CNY',fee_rate=0,single_min=0,single_max=0,daily_limit=0),
    },global_min=0,global_max=0)
    checkout=call('/api/v1/payment/checkout-info',200,token=token)['data']
    assert all(checkout[key]==value for key,value in limits.items())
    assert checkout['plans']==[] and checkout['subscription_enabled'] is False
    assert checkout['alipay_mobile_precreate_deep_link'] is True and checkout['stripe_publishable_key']==PK
    assert set(checkout['wallet'])=={'available_balance','recharge_balance','bonus_balance','overdraft_amount',
                                     'frozen_recharge_balance','frozen_bonus_balance','total_balance','next_expiring_bonus_amount'}
    cfg=call('/api/v1/admin/payment/config',200,token=token)['data']
    assert cfg == dict(enabled=enabled,subscription_enabled=False,min_amount=Decimal('.50'),
        max_amount=Decimal('99999999999.00000001'),daily_limit=75,order_timeout_minutes=12,max_pending_orders=5,
        enabled_payment_types=['stripe','alipay','wxpay','custom'],balance_disabled=True,balance_recharge_multiplier=1,
        recharge_bonus_tiers=[dict(threshold_cny=0,bonus_percent=1),dict(threshold_cny=Decimal('12.3'),bonus_percent=Decimal('4.56'))],
        subscription_usd_to_cny_rate=0,recharge_fee_rate=Decimal('.01'),refund_fee_rate=5,load_balance_strategy='fixture-strategy',
        product_name_prefix='prefix', product_name_suffix='suffix',help_image_url='/local-fixture.svg',help_text='synthetic help',
        stripe_publishable_key=PK,cancel_rate_limit_enabled=True,cancel_rate_limit_max=6,cancel_rate_limit_window=4,
        cancel_rate_limit_unit='hour',cancel_rate_limit_window_mode='rolling',alipay_force_qrcode=True,alipay_mobile_precreate_deep_link=True)
    admin=call('/api/v1/admin/settings',200,token=token)['data']
    assert admin['payment_enabled'] is enabled and admin['payment_user_visible'] is False
    public=call('/api/v1/settings/public',200)['data']
    assert public['payment_enabled'] is False and 'stripe_publishable_key' not in public
    return cfg
