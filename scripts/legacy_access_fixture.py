"""Synthetic PG permission and price inputs for the isolated migration smoke test."""
from decimal import Decimal
from datetime import datetime, timedelta
import hashlib
import json
from uuid import UUID, uuid4


def make_access_fixture(sql, user, admin, archived_group, plan):
    owner_group=sql("INSERT INTO groups(name,platform,is_exclusive,sort_order) VALUES ('reader-only','openai',true,-15) RETURNING id")
    queued=sql(f"INSERT INTO groups(name,subscription_type,platform) SELECT 'queued-plan','subscription',platform FROM groups WHERE id='{plan}' RETURNING id")
    rate_group=sql("INSERT INTO groups(name,platform,rate_multiplier,model_forwarding) VALUES ('migration-catalog','openai',2.5,jsonb_build_object('gemini-*','fixture-routing-target')) RETURNING id")
    historical_op = hashlib.sha256('\0'.join(('admin.groups.duplicate', 'admin:'+admin, owner_group, 'fixture-historical-copy')).encode()).hexdigest()
    sql(f"""UPDATE groups SET default_validity_days=91, duplicate_operation_id='{historical_op}', profit_control_enabled=true, profit_min_margin=0.1234,
        model_pricing='[{{"platform":"openai","models":["fixture-model"],"input_price":0.0000000123,"reasoning_effort_multipliers":{{"high":1.125}},"ignored_field":"not-part-of-dto"}}]'::jsonb,
        models_list_config='{{"enabled":true,"models":["fixture-model"]}}'::jsonb WHERE id='{rate_group}'""")
    inactive=sql("INSERT INTO groups(name,status,sort_order,platform) VALUES ('disabled-access-fixture','disabled',93,'composite') RETURNING id")
    deleted=sql("INSERT INTO groups(name,deleted_at) VALUES ('archived-access-fixture',now()) RETURNING id")
    discount=str(uuid4())
    start=sql("SELECT to_char((now() AT TIME ZONE 'UTC')-interval '1 day','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")
    sql(f"""UPDATE groups SET dynamic_rate_rules=jsonb_build_array(jsonb_build_object('id','{discount}','enabled',true,
        'start_at','{start}','end_at',now()+interval '1 day','activation_spend',1,'discount_coefficient',0.75,'personal_quota_amount',10)) WHERE id='{rate_group}';
        INSERT INTO user_dynamic_rate_usage(user_id,group_id,rule_id,quota_key,used_amount) VALUES('{user}','{rate_group}','{discount}','{start}',10);
        INSERT INTO user_allowed_groups(user_id,group_id) VALUES('{user}','{owner_group}'),('{user}','{plan}'),('{user}','{inactive}');
        INSERT INTO user_subscriptions(user_id,group_id,starts_at,expires_at) VALUES('{user}','{plan}',now()-interval '3 days',now()-interval '1 day');""")
    rule=sql("INSERT INTO user_level_rules(name,window_days) VALUES('last-14-days',14) RETURNING id")
    original=sql(f"SELECT rule_id FROM user_level_rule_assignments WHERE user_id='{user}'")
    sql(f"""INSERT INTO user_level_rule_tiers(rule_id,name,sort_order,min_spend,default_multiplier) VALUES
        ('{rule}','base',0,0,1.2),('{rule}','tier',1,5,0.8),('{rule}','too-old',2,20,0.5);
        UPDATE user_level_rule_assignments SET rule_id='{rule}' WHERE user_id='{user}';""")
    account=sql("INSERT INTO accounts(name,platform,type) VALUES('rate-fixture','anthropic','apikey') RETURNING id")
    # Stage the referenced policy as part of the original group snapshot. A
    # disabled offer must protect its tier ID without changing active rates.
    tier=sql(f"SELECT id FROM user_level_rule_tiers WHERE rule_id='{rule}' AND sort_order=2")
    sql(f"""UPDATE groups SET dynamic_rate_rules=dynamic_rate_rules || jsonb_build_array(
        (dynamic_rate_rules->0) || jsonb_build_object('id','{uuid4()}'::text,'enabled',false,'levels',jsonb_build_array(2),'level_tier_ids',jsonb_build_array('{tier}'::text)))
        WHERE id='{rate_group}'""")
    sql(f"UPDATE groups SET model_routing_enabled=true, model_routing=jsonb_build_object('fixture-*',jsonb_build_array('{account}'::text)) WHERE id='{rate_group}'")
    def fixture_key(uid):
        return sql(f"INSERT INTO api_keys(user_id,key,name) VALUES('{uid}',gen_random_uuid()::text,'rate-fixture') RETURNING id")
    uk,ak=fixture_key(user),fixture_key(admin)
    sql(f"""INSERT INTO usage_logs(user_id,api_key_id,account_id,model,actual_cost,created_at) VALUES
        ('{user}','{uk}','{account}','fixture',1,now()-interval '1 day'),('{user}','{uk}','{account}','fixture',3.9999999999,now()-interval '10 days'),
        ('{user}','{uk}','{account}','fixture',0.0000000001,now()-interval '10 days'),('{user}','{uk}','{account}','fixture',99,now()-interval '31 days'),
        ('{admin}','{ak}','{account}','fixture',1,now()-interval '1 day');""")
    active=set(sql("SELECT id FROM groups WHERE platform='openai' AND status='active' AND deleted_at IS NULL").splitlines())
    def visible(uid):
        return set(sql(f"""SELECT g.id FROM groups g WHERE g.platform='openai' AND g.deleted_at IS NULL AND g.status='active' AND CASE WHEN g.subscription_type='subscription' THEN
        EXISTS(SELECT 1 FROM user_subscriptions s WHERE s.user_id='{uid}' AND s.group_id=g.id AND s.status='active' AND s.expires_at>now() AND s.deleted_at IS NULL)
        ELSE NOT g.is_exclusive OR EXISTS(SELECT 1 FROM user_allowed_groups a WHERE a.user_id='{uid}' AND a.group_id=g.id) END""").splitlines())
    normal, privileged=visible(user),visible(admin)
    assert owner_group in normal and plan not in normal and archived_group not in normal
    assert owner_group not in privileged and plan in privileged and archived_group not in privileged
    assert inactive not in active and deleted not in active
    def cleanup():
        sql(f"""DELETE FROM usage_logs WHERE account_id='{account}'; DELETE FROM accounts WHERE id='{account}';
        DELETE FROM api_keys WHERE id IN ('{uk}','{ak}');
        UPDATE user_level_rule_assignments SET rule_id='{original}' WHERE user_id='{user}';
        DELETE FROM user_level_rule_tiers WHERE rule_id='{rule}'; DELETE FROM user_level_rules WHERE id='{rule}';
        DELETE FROM user_subscriptions WHERE user_id='{user}'; DELETE FROM user_allowed_groups WHERE user_id='{user}';
        DELETE FROM user_dynamic_rate_usage WHERE user_id='{user}'; DELETE FROM groups WHERE id IN ('{owner_group}','{rate_group}','{inactive}','{deleted}','{queued}');""")
    return {'normal':normal,'admin':privileged,'active':active,'priced':rate_group,'historical_source':owner_group,'routing_account':account,'plan':plan,'queued':queued,'composite':inactive}, cleanup


def check_access(call, token, expected, who):
    items=call('/api/v1/groups/available',200,token=token)['data']
    rates=call('/api/v1/groups/rates',200,token=token)['data']
    assert len(items)==len(expected[who]) and {r['id'] for r in items}==expected[who]
    assert set(rates)==expected['active']
    coeff=Decimal('0.8' if who=='normal' else '0.75')
    assert rates[expected['priced']]==coeff
    group=next(r for r in items if r['id']==expected['priced'])
    assert group['effective_rate_multiplier']==Decimal('2.5')*coeff
    assert 'model_forwarding' not in group and 'fixture-routing-target' not in str(group)


def check_level_profiles(sql, call, member_token, admin_token, member_id, admin_id):
    path = '/api/v1/admin/users/level-profiles/batch'
    request = {'user_ids': [member_id, admin_id, member_id]}
    call(path, 403, request, member_token)
    profiles = call(path, 200, request, admin_token)['data']
    assert [p['user_id'] for p in profiles] == [member_id, admin_id]
    calculated = datetime.fromisoformat(profiles[0]['calculated_at'])
    for profile in profiles:
        owner = UUID(profile['user_id'])
        at = calculated.isoformat()
        source = json.loads(sql(f"""
            SELECT json_build_object(
                'rule_id', r.id, 'rule_name', r.name, 'window_days', r.window_days, 'enabled', r.enabled,
                'tiers', (SELECT json_agg(row_to_json(t) ORDER BY t.sort_order)
                          FROM user_level_rule_tiers t WHERE t.rule_id=r.id),
                'usage_7d', coalesce(sum(u.actual_cost) FILTER
                    (WHERE u.created_at >= '{at}'::timestamptz - interval '7 days'), 0),
                'spend', coalesce(sum(u.actual_cost), 0))
            FROM user_level_rule_assignments a JOIN user_level_rules r ON r.id=a.rule_id
            LEFT JOIN usage_logs u ON u.user_id=a.user_id AND u.actual_cost>0
                AND u.created_at >= '{at}'::timestamptz - r.window_days * interval '1 day'
                AND u.created_at < '{at}'::timestamptz
            WHERE a.user_id='{owner}' GROUP BY r.id
        """), parse_float=Decimal)
        rule, = profile['rules']
        for key in ('rule_id', 'rule_name', 'window_days', 'enabled', 'spend'):
            assert rule[key] == source[key], key
        assert profile['usage_7d'] == source['usage_7d']
        assert profile['calculated_at'] == rule['calculated_at'] == profiles[0]['calculated_at']
        assert datetime.fromisoformat(profile['window_from']) == calculated - timedelta(days=7)
        assert datetime.fromisoformat(rule['window_from']) == calculated - timedelta(days=source['window_days'])
        for tier, original in zip(rule['tiers'], source['tiers'], strict=True):
            for key in ('id', 'rule_id', 'name', 'sort_order', 'min_spend', 'default_multiplier'):
                assert tier.get(key) == original[key], key
            for key in ('created_at', 'updated_at'):
                assert datetime.fromisoformat(tier[key]) == datetime.fromisoformat(original[key]), key
        current = max((t for t in source['tiers'] if t['min_spend'] <= source['spend']),
                      key=lambda t: t['min_spend'])
        assert profile['configured'] and profile['current_tier_ids'] == [current['id']]
        assert profile['level'] == current['sort_order'] + 1
        assert rule['current_tier_id'] == current['id'] and rule['current_tier_name'] == current['name']
        assert rule['current_tier_order'] == current['sort_order'] and rule['min_spend'] == current['min_spend']
        assert profile['user_level_multiplier'] == rule['default_multiplier'] == (current['default_multiplier'] or 1)
    member = profiles[0]
    assert (member['usage_7d'], member['rules'][0]['spend'], member['level']) == (1, 5, 2)
