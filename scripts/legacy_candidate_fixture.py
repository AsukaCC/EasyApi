"""Exercise only synthetic panel data, using private local Docker volumes and ephemeral ports."""
from decimal import Decimal
from datetime import datetime, timezone
import hashlib
import base64
import hmac
import http.client
import json
from pathlib import Path
import secrets
import sqlite3
import stat
import subprocess
import tempfile
import time
import uuid
from urllib.parse import urlencode

from group_copy_fixture import exercise_copy, verify_copy_http, verify_copy_snapshot
import composite_route_fixture as route_fixture
from legacy_access_fixture import check_access, check_level_profiles
from legacy_key_fixture import check_admin_key_directory, check_key_access
from legacy_error_fixture import seed_errors, verify_errors
from legacy_restore_fixture import seed_recoverable, verify_recoverable
import legacy_grant_fixture as grant_fixture
import legacy_hold_fixture as hold_fixture
import legacy_payment_order_fixture as order_fixture
import legacy_payment_config_fixture as payment_config
import legacy_mixed_history_fixture as mixed_history
import legacy_order_archive_fixture as archive_fixture
import legacy_admin_subscription_fixture as admin_subs
import legacy_scheduled_fixture as scheduled_fixture
import legacy_definition_fixture as definition_fixture
import legacy_pending_fixture as pending_fixture
import legacy_reset_card_fixture as cards_fixture


def check_live_cache(docker, invoke, sql, command, env, source_row, live_account, shadow_account):
    # A paired PostgreSQL / Redis snapshot on an isolated synthetic gateway.
    name = 'easyapi-live-' + secrets.token_hex(8)
    def redis(*args):
        return docker('exec', name, 'redis-cli', *args)

    states = ('closed', 'proxy', 'pending', 'observer', 'closed', 'closed', 'closed', 'closed', 'closed', 'pending', 'pending', 'pending')
    call_ids = [secrets.token_hex(24) for _ in states]
    hashes = [hashlib.sha256(call.encode()).hexdigest() for call in call_ids]
    user, key, account, group = json.loads(sql(
        f"SELECT json_build_array(user_id,api_key_id,account_id,group_id) FROM usage_logs WHERE id='{source_row}'"))
    assert all((user, key, account, group))
    key = sql(f"SELECT id FROM api_keys WHERE user_id='{user}' AND name='legacy-personal-budget'")
    key_owner, bound_group, removed = json.loads(sql(
        f"SELECT json_build_array(user_id,group_id,deleted_at IS NOT NULL) FROM api_keys WHERE id='{key}'"))
    assert key_owner == user and bound_group and not removed
    binding = bound_group or ''
    entry_group = str(uuid.uuid4())
    prior_group = sql(f"SELECT id FROM groups WHERE id<>'{bound_group}' AND deleted_at IS NULL ORDER BY id LIMIT 1")
    assert prior_group
    entries = (binding, entry_group, binding, binding, entry_group, binding, None, 'malformed', binding, binding, prior_group, binding)
    wallet = dict(GroupID=group, SubscriptionID='', BillingType=0)
    candidates = [{'rule_id': 'unused', 'quota_key': 'fixture-window', 'discount_coefficient': 0.9},
                  {'rule_id': 'winner', 'quota_key': 'fixture-window', 'discount_coefficient': 0.75}]
    selected_plan = dict(group_id=group, dynamic_candidates=candidates, selected_dynamic_rule_id='winner',
                         non_dynamic_multiplier=1, peak_multiplier=1)
    snapshots = ({**wallet, 'AccountRateMultiplier': 1.23455, 'RealtimePricePerMin': None, 'RateMultiplier': 2.5,
                  'RatePlan': {'dynamic_candidates': candidates}}, wallet, '{', None,
                 {**wallet, 'GroupID': entry_group, 'AccountRateMultiplier': 0},
                 {**wallet, 'SubscriptionID': str(uuid.uuid4()), 'BillingType': 1, 'AccountRateMultiplier': 1.75},
                 {**wallet,'RealtimePricePerMin': 0,'RateMultiplier': 1}, {**wallet, 'AccountRateMultiplier': 'invalid'},
                 {**wallet, 'AccountRateMultiplier': 1,'RealtimePricePerMin': 60,'RateMultiplier': 1,'RatePlan': selected_plan}, wallet, None, None)
    docker('run', '--rm', '-d', '--name', name, '-p', '127.0.0.1::6379',
           'redis:7.4-alpine', 'redis-server', '--save', '', '--appendonly', 'no')
    try:
        for attempt in range(40):
            try:
                if docker('exec', name, 'redis-cli', 'PING').stdout.strip() == 'PONG':
                    break
            except subprocess.CalledProcessError:
                pass
            time.sleep(0.25)
        else:
            raise RuntimeError('synthetic Redis did not start')
        now = int(docker('exec', name, 'redis-cli', '--raw', 'TIME').stdout.splitlines()[0])
        future_deadline = (now + 86400) * 1000
        controller_owner = str(uuid.uuid4())
        archived_agent = 'fixture-live-' + secrets.token_hex(12)
        for i, (state, digest, snapshot, ingress) in enumerate(zip(states, hashes, snapshots, entries)):
            row_key = str(uuid.uuid4()) if i == 2 else key
            row_user = str(uuid.uuid4()) if i == 3 else user
            if i == 8:
                row_user = uuid.UUID(user).hex  # Same UUID for billing, different control identity.
            ends_at = '102000' if i in (0,6,7,8) else '101000'
            starts_at = '100000'
            if state == 'proxy':
                # The old observer can still wait for expiry with an unreadable creation time.
                starts_at, ends_at = 'invalid', str(future_deadline)
            elif state == 'observer':
                ends_at = 'invalid'
            elif i == 9:
                starts_at, ends_at = str((now - 60) * 1000), str((now - 5) * 1000)
            elif i in (10, 11):
                starts_at, ends_at = str((now - 5) * 1000), str((now + 1800) * 1000)
            call_key = 'live:call:' + digest
            docker('exec', name, 'redis-cli', 'HSET', call_key, 'controller', state,
                   'user_id', row_user, 'api_key_id', row_key, 'account_id', account,
                   'created_at', starts_at, 'expires_at', ends_at,
                   'call_id', call_ids[i] if i != 8 else 'mismatched-fixture',
                   'model', 'fixture-live', 'inbound_endpoint', '/v1/live',
                   'user_agent', archived_agent, 'ip_address', '192.0.2.18')
            if i < 5 or i in (10, 11):
                owner = controller_owner if i in (1, 4) else ''
                docker('exec', name, 'redis-cli', 'HSET', call_key, 'controller_owner', owner)
            if i in (0, 1, 3, 4, 10, 11):
                docker('exec', name, 'redis-cli', 'EXPIRE', call_key, '3600')
            if i == 9:
                docker('exec', name, 'redis-cli', 'PEXPIREAT', call_key, str((now + 240) * 1000))
            if ingress is not None:
                docker('exec', name, 'redis-cli', 'HSET', call_key, 'group_id', ingress)
            if i < 5 or i == 10:
                lease = secrets.token_hex(12)
                docker('exec', name, 'redis-cli', 'HSET', call_key, 'lease_id', lease)
                dimensions = (('account', account), ('user', row_user), ('api_key', row_key))
                for j, (dimension, ident) in enumerate(dimensions):
                    if i == 0 or (i == 1 and j == 2):
                        continue
                    score = now if i == 10 else now - 120 + (j if i == 4 else 0)
                    docker('exec', name, 'redis-cli', 'ZADD', f'concurrency:live:{dimension}:{ident}', str(score), lease)
            if snapshot is not None:
                docker('exec', name, 'redis-cli', 'HSET', 'live:call:' + digest, 'billing_snapshot',
                       snapshot if isinstance(snapshot, str) else json.dumps(snapshot))
        # A lease acquired without a saved call can occupy all three dimensions.
        # A second copy of an otherwise visible lease under the wrong owner is also unmatched.
        orphan = secrets.token_hex(12)
        for dimension, owner, score in [('account', account, now), ('user', user, now - 120),
                                        ('api_key', key, now - 120)]:
            docker('exec', name, 'redis-cli', 'ZADD', f'concurrency:live:{dimension}:{owner}', str(score), orphan)
        docker('exec', name, 'redis-cli', 'ZADD', 'concurrency:live:user:' + str(uuid.uuid4()),
               '1.5', lease)
        # A valid request hash on the second row points at a different session.
        sql(f"""INSERT INTO usage_logs(user_id,api_key_id,account_id,group_id,model,request_type,
            request_id,session_id,duration_ms,inbound_endpoint,upstream_endpoint,account_rate_multiplier)
            SELECT u.user_id,'{key}',u.account_id,u.group_id,'fixture-live',5,v.req,v.session_id,
            1200,'/v1/live','/backend-api/codex/realtime/calls',v.rate FROM usage_logs u CROSS JOIN
            (VALUES ('{hashes[0]}','{hashes[0]}',1.2346),('{hashes[1]}','{hashes[2]}',1),
                    ('{hashes[4]}','{hashes[4]}',0),('{hashes[5]}','{hashes[5]}',1),
                    ('{hashes[6]}','{hashes[6]}',NULL),('{hashes[7]}','{hashes[7]}',NULL),
                    ('{hashes[8]}','{hashes[8]}',NULL)) v(req,session_id,rate)
            WHERE u.id='{source_row}'""")
        native_account = None
        try:
            # The fixed usage index permits the same request under distinct API keys.
            # Keep the legitimate closed receipt and add a foreign receipt to the
            # observer with an archived billing key but no usage on its own key.
            second_key = sql(f"""SELECT id FROM api_keys WHERE user_id='{user}' AND id<>'{key}'
                AND deleted_at IS NULL ORDER BY id LIMIT 1""")
            assert second_key
            sql(f"""INSERT INTO usage_logs(user_id,api_key_id,account_id,group_id,model,request_type,
                request_id,session_id,duration_ms,total_cost,actual_cost)
                SELECT u.user_id,'{second_key}',u.account_id,u.group_id,'fixture-live',5,
                    v.hash,v.hash,55000,99,99 FROM usage_logs u CROSS JOIN
                    (VALUES ('{hashes[0]}'),('{hashes[3]}')) v(hash) WHERE u.id='{source_row}'""")
            # A synchronous request can occupy the source's unique (request_id, api_key_id)
            # without being the missing Live receipt, even on the same user's key.
            sql(f"""INSERT INTO usage_logs(user_id,api_key_id,account_id,group_id,model,request_type,request_id)
                SELECT user_id,'{key}',account_id,group_id,'fixture-live',1,'{hashes[9]}'
                FROM usage_logs WHERE id='{source_row}'""")
            # Usage duration truncates to 1200 ms. Keep an example with real sub-ms usage.
            sql(f"""UPDATE usage_logs SET total_cost=v.base,actual_cost=v.paid FROM
                (VALUES ('{hashes[0]}',0.0010005,0.00250125),('{hashes[6]}',0,0.01),
                        ('{hashes[8]}',1.4,2)) v(req,base,paid)
                WHERE model='fixture-live' AND api_key_id='{key}' AND request_id=v.req""")
            # A monetary component can contradict duration billing even with zero tokens.
            sql(f"""UPDATE usage_logs SET cache_read_cost=0.0000000001
                WHERE api_key_id='{key}' AND request_id='{hashes[6]}'""")
            # A duplicated hot/cold billing key counts once. An archived key can
            # survive after the associated usage row is no longer available.
            sql(f"""INSERT INTO usage_billing_dedup(api_key_id,request_id,request_fingerprint)
                VALUES ('{key}','{hashes[0]}','fixture-live');
                INSERT INTO usage_billing_dedup_archive(api_key_id,request_id,request_fingerprint,created_at)
                VALUES ('{key}','{hashes[0]}','fixture-live',now()),
                       ('{key}','{hashes[1]}','fixture-live',now()),
                       ('{key}','{hashes[3]}','fixture-live',now());
                INSERT INTO usage_billing_dedup(api_key_id,request_id,request_fingerprint)
                VALUES ('{key}','{hashes[1]}','fixture-live'),('{key}','{hashes[4]}','fixture-live');""")
            native_account = sql("INSERT INTO accounts(name,platform,type) VALUES('capacity fixture','anthropic','oauth') RETURNING id")
            bucket = f'session_limit:account:{native_account}'
            sessions = [str(uuid.uuid4()) for _ in range(18)]
            redis('ZADD', bucket, *(v for session in sessions for v in (str(now), session)))
            redis('EXPIRE', bucket, '3600')
            redis('SET', f'sticky_session:{group}:{sessions[0]}', native_account, 'EX', '3600')
            redis('SET', f'sticky_session::{sessions[0]}', native_account, 'EX', '3600')
            rpm_minute = int(redis('--raw', 'TIME').stdout.splitlines()[0]) // 60
            redis('SET', f'rpm:{native_account}:{rpm_minute}', '7', 'EX', '120')
            # Sample the fresh lease at invocation, after preparing the SQL fixtures.
            score = int(redis('--raw', 'TIME').stdout.splitlines()[0])
            for dimension, ident in [('account', account), ('user', user), ('api_key', key)]:
                redis('ZADD', f'concurrency:live:{dimension}:{ident}', str(score), lease)
            redis('SET', f'scheduling:last_selected:{live_account}', str(score), 'EX', '5184000')
            redis('SET', f'scheduling:last_selected:{uuid.uuid4()}', str(score), 'EX', '5184000')
            members = [f'{key}:{uuid.uuid4()}' for _ in range(2)]
            redis('ZADD', f'scheduling:key_leases:{live_account}', str(score), members[0], str(score - 90), members[1])
            address = docker('port', name, '6379/tcp').stdout.strip()
            assert address.startswith('127.0.0.1:')
            with tempfile.NamedTemporaryFile(mode='w') as url:
                url.write(f'redis://{address}/0')
                url.flush()
                settings = {**env, 'EASYAPI_LEGACY_REDIS_URL_FILE': url.name}
                report = invoke(0, *command, settings=settings)
                selections = report['openai_selection_audit']
                assert selections['redis_supplied'] and selections['accounts_checked'] >= 1
                assert selections['selected_accounts'] == 1
                assert selections['fresh_request_leases'] == int(score > selections['sampled_at'] - 90)
                assert all(member not in json.dumps(report) for member in members)
                capacity = report['anthropic_capacity_audit']
                assert capacity['redis_supplied'] and capacity['source_accounts'] >= 1
                assert capacity['minute_counters'] == int(capacity['redis_minute'] == rpm_minute)
                assert (capacity['session_buckets'], capacity['session_members'], capacity['group_bindings']) == (1, len(sessions), 2)
                assert all(session not in json.dumps(report) for session in sessions)
                audit = report['live_cache_audit']
                assert audit['closed']['matched'] == sum(audit['closed'].values()) == 6
                for state, expected in [('proxy', 'identity_mismatch'),
                                        ('pending', 'without_usage'), ('observer', 'without_usage')]:
                    count = 4 if state == 'pending' else 1
                    assert audit[state][expected] == sum(audit[state].values()) == count
                assert audit['calls_with_other_key_usage'] == 2
                assert audit['calls_with_non_live_usage_on_same_key'] == 1
                assert audit['matched_usage_with_token_or_image_costs'] == 1
                assert audit['invalid_records'] == audit['missing_fields_or_expired'] == 0
                assert audit['closed_identities'] == dict(invalid_call_id=1, invalid_window=3,
                    missing_entry_group=0, staged=2, unavailable_target_binding=1,
                    expired_before_install=0, installed=1, installed_after_key_group_change=0)
                assert audit['ended_identities'] == dict(invalid_call_id=0, invalid_window=1,
                    missing_entry_group=0, staged=1, unavailable_target_binding=0,
                    expired_before_install=0, installed=1, installed_after_key_group_change=0)
                assert audit['active_identities'] == dict(invalid_call_id=0, invalid_window=1,
                    missing_entry_group=0, staged=2, unavailable_target_binding=0,
                    expired_before_install=0, installed=2, installed_after_key_group_change=1)
                assert audit['installed_source_controllers'] == dict(pending=3, observer=0, proxy=0, closed=1)
                evidence = audit['installed_lease_evidence']
                assert sum(evidence.values()) == 2
                assert evidence['mappings_without_slot'] >= 1
                assert evidence['mappings_with_current_slot'] + evidence['mappings_with_expired_slot'] == audit['concurrency_leases']['open']['fresh']
                expiry = audit['open_call_expiry']
                assert now * 1000 <= expiry['redis_sample_ms'] < future_deadline
                assert expiry['latest_unexpired_deadline_ms'] == future_deadline
                for bucket, evidence, keyed in [
                    ('unexpired', 'identity_mismatch', 'key_with_conflicting_usage'),
                    ('expired', 'without_usage', None),
                    ('unknown_deadline', 'without_usage', 'key_without_usage'),
                ]:
                    nonzero = {k: v for k, v in expiry[bucket].items() if v}
                    expected = {evidence: 2 if bucket == 'expired' else 1}
                    if bucket == 'unexpired':
                        expected['without_usage'] = 2
                    if keyed:
                        expected[keyed] = 1
                    assert nonzero == expected
                assert audit['control_binding'] == dict(same_binding=4, different_user=2, different_group=3,
                    missing_or_deleted_key=1, unknown_entry_group=2)
                assert audit['controller_owner'] == dict(consistent=5, missing_field=5,
                    active_without_owner=1, inactive_with_owner=1)
                assert audit['mapping_expiry'] == dict(closed_with_ttl=2, closed_without_ttl=4,
                    open_without_ttl=1, open_unknown_deadline=1, open_expires_before_deadline=1,
                    open_reaches_deadline=3)
                closed = audit['concurrency_leases']['closed']
                assert closed == dict(missing_lease_id=4, changed_or_expired_call=0, absent=1, partial=0,
                                      stale=0, fresh=0, inconsistent_scores=1)
                leases = audit['concurrency_leases']['open']
                assert leases['fresh'] + leases['stale'] == 3 and leases['stale'] >= 1
                assert (leases['absent'], leases['partial'], leases['inconsistent_scores'],
                        leases['missing_lease_id'], leases['changed_or_expired_call']) == (0, 1, 0, 2, 0)
                slots = audit['slot_inventory']
                assert slots['staged_memberships'] == sum(slots[k] for k in
                    ('installed_memberships', 'expired_before_install', 'unavailable_target'))
                assert slots['staged_memberships'] >= slots['unreferenced_fresh']
                assert slots['observed_memberships'] == 18 and slots['referenced_memberships'] == 14
                assert slots['unreferenced_fresh'] + slots['unreferenced_stale'] == 3 and slots['unreferenced_stale'] >= 2
                assert slots['distinct_leases_with_unreferenced_slots'] == 2 and slots['unreferenced_invalid_score'] == 1
                # Two closed calls exceed their window; the other four have matching billing routes.
                assert audit['duration'] == dict(within_session_limit=4, outside_session_limit=2,
                    missing_duration=0, unavailable_session_window=0)
                assert audit['billing'] == dict(current_table_present=True, archive_table_present=True,
                    matched_usage_with_billing_key=2, matched_usage_without_observed_key=4,
                    unmatched_usage_with_billing_key=2, unmatched_usage_without_observed_key=4)
                assert audit['billing_route'] == dict(valid_snapshots=8, missing_snapshots=3,
                    invalid_snapshots=1, matched_usage_same_route=4, matched_usage_different_route=2,
                    matched_usage_same_legacy_route=0, matched_usage_different_legacy_route=0)
                assert audit['account_rate'] == dict(matched_usage_same_rate=3, matched_usage_different_rate=2,
                    matched_usage_without_snapshot_rate=0, matched_usage_invalid_snapshot_rate=1)
                assert audit['group_tariff'] == dict(unverified_billing_route=2,
                    unavailable_price_or_duration=1,base_within_group_tariff=2,base_outside_group_tariff=1,
                    paid_within_snapshot_tariff=1,paid_outside_snapshot_tariff=1,
                    paid_with_dynamic_plan=1,paid_without_pricing_inputs=0,
                    dynamic_amount_matches_logged_multiplier=0,dynamic_amount_differs_from_logged_multiplier=0,
                    dynamic_multiplier_unverified=1)
                assert audit['billing_fingerprints'] == dict(only_current=1, only_archive=1, both_equal=2, both_conflict=0)
                assert all(h not in json.dumps(report) for h in [*hashes, *call_ids, orphan, lease, controller_owner, entry_group, snapshots[5]['SubscriptionID'], archived_agent])
                assert audit['pending_billing_inputs'] == dict(none_observed=2, observed=3, unknown=1)
                no_account_quotes = dict(custom_price_quotes=0, total_cost_quotes=0,
                                         missing_inputs=0, amount='0.00000000')
                no_customer_quotes = dict(fixed_quotes=0, dynamic_quotes=0, missing_inputs=0,
                                          amount='0.00000000', personal_quota_usage='0.00000000')
                empty_totals = dict.fromkeys(('wallet', 'subscription', 'key_quota', 'key_rate_windows', 'account_quota'),
                                             '0.00000000')
                no_postings = dict(projected_quotes=0, unavailable_quotes=0, totals=empty_totals)
                no_simple_postings = dict(projected_quotes=0, unavailable_quotes=0, key_rate_windows_if_enabled='0.00000000')
                no_closures = dict(staged=0, installed=0, installed_before_media_deadline=0, released_memberships=0,
                                   installed_without_control_mapping=0, installed_with_zero_actual_cost=0)
                assert audit['calls_with_other_key_billing_receipt'] == 0
                assert audit['pending_price_preview'] == dict(receipt_or_uncertain=4, candidate_usage_without_receipt=0, media_unexpired=2,
                    missing_inputs=0, group_quotes=0, channel_quotes=0, hydrated_quotes=0,
                    before_dynamic_discounts='0.00000000', billing_routes={}, account_usage=no_account_quotes,
                    candidate_customer_price=no_customer_quotes, normal_mode_postings=no_postings,
                    simple_mode_postings=no_simple_postings)
                assert audit['finalized_after_source_billing'] == no_closures
                # Use a minute of expired media with a frozen OpenAI tariff. The
                # call is owned by a shadow and has no financial receipt in either catalog.
                price_group = sql("SELECT id FROM groups WHERE name='live-shadow-tariff'")
                shadow_parent = sql(f"SELECT parent_account_id FROM accounts WHERE id='{shadow_account}'")
                call_key = 'live:call:' + hashes[11]
                saved = redis('--raw', 'HMGET', call_key, 'account_id', 'created_at', 'expires_at').stdout.splitlines()
                try:
                    redis('HSET', call_key, 'account_id', shadow_account,
                          'created_at', str((now - 65) * 1000), 'expires_at', str((now - 5) * 1000),
                          'billing_snapshot', json.dumps({**wallet, 'GroupID': price_group, 'Platform': 'openai',
                                                         'RateMultiplier': 1.5, 'RealtimePricePerMin': 0.125,
                                                         'AccountRateMultiplier': 2}))
                    quote = invoke(0, *command, settings=settings)['live_cache_audit']
                    assert quote['pending_price_preview'] == dict(receipt_or_uncertain=4, candidate_usage_without_receipt=0, media_unexpired=1,
                        missing_inputs=0, group_quotes=1, channel_quotes=0, hydrated_quotes=0,
                        before_dynamic_discounts='0.18750000',
                        candidate_customer_price={**no_customer_quotes, 'fixed_quotes': 1, 'amount': '0.18750000'},
                        account_usage={**no_account_quotes, 'total_cost_quotes': 1, 'amount': '0.25000000'},
                        billing_routes={'wallet': dict(quotes=1, before_dynamic_discounts='0.18750000')},
                        normal_mode_postings=dict(no_postings, projected_quotes=1, totals=dict(empty_totals, wallet='0.18750000')),
                        simple_mode_postings=dict(no_simple_postings, projected_quotes=1))
                    # An archived charge on another key can survive even without a usage row.
                    sql(f"""INSERT INTO usage_billing_dedup_archive(api_key_id,request_id,request_fingerprint,created_at)
                        VALUES ('{second_key}','{hashes[11]}','fixture-foreign',now())""")
                    try:
                        foreign = invoke(0, *command, settings=settings)['live_cache_audit']
                        assert foreign['calls_with_other_key_billing_receipt'] == 1
                        assert foreign['calls_with_other_key_usage'] == quote['calls_with_other_key_usage']
                        counts = quote['pending_billing_inputs']
                        assert foreign['pending_billing_inputs'] == dict(counts, none_observed=counts['none_observed'] - 1,
                                                                        unknown=counts['unknown'] + 1)
                        assert foreign['pending_price_preview']['group_quotes'] == 0
                        assert foreign['pending_price_preview']['receipt_or_uncertain'] == quote['pending_price_preview']['receipt_or_uncertain'] + 1
                    finally:
                        sql(f"DELETE FROM usage_billing_dedup_archive WHERE api_key_id='{second_key}' AND request_id='{hashes[11]}'")
                    # Frozen rates alone cannot resolve a broken shadow relationship.
                    sql(f"UPDATE accounts SET type='apikey' WHERE id='{shadow_parent}'")
                    rejected = invoke(0, *command, settings=settings)['live_cache_audit']['pending_price_preview']
                    assert rejected == {**quote['pending_price_preview'], 'missing_inputs': 1,
                                        'group_quotes': 0, 'before_dynamic_discounts': '0.00000000',
                                        'billing_routes': {}, 'account_usage': no_account_quotes,
                                        'candidate_customer_price': no_customer_quotes, 'normal_mode_postings': no_postings,
                                        'simple_mode_postings': no_simple_postings}
                finally:
                    sql(f"UPDATE accounts SET type='oauth' WHERE id='{shadow_parent}'")
                    redis('HDEL', call_key, 'billing_snapshot')
                    redis('HSET', call_key, 'account_id', saved[0], 'created_at', saved[1], 'expires_at', saved[2])
                # Reuse the expired call after checking its conflicting non-Live receipt above.
                # The archived receipt and the Live usage now agree, while Redis still says pending.
                sub = sql(f"SELECT id FROM user_subscriptions WHERE user_id='{user}' AND deleted_at IS NULL ORDER BY id LIMIT 1")
                assert sub
                billed_lease = secrets.token_hex(12)
                redis('HSET', 'live:call:' + hashes[9], 'lease_id', billed_lease, 'account_id', live_account)
                redis('HSET', 'live:call:' + hashes[9], 'billing_snapshot', json.dumps(
                    {**wallet, 'SubscriptionType': 'standard', 'SubscriptionID': sub, 'BillingType': 1,
                     'RealtimePricePerMin': 1.2, 'RateMultiplier': 1,
                     'AccountRateMultiplier': 0.43215, 'RatePlan': selected_plan}))
                redis('EXPIRE', 'live:call:' + hashes[9], '300')
                sql(f"""UPDATE usage_logs SET request_type=5,session_id=request_id,duration_ms=55000,
                    billing_type=0,subscription_id='{sub}',account_id='{live_account}',group_id='{group}',created_at=now(),
                    inbound_endpoint='/v1/live',upstream_endpoint='/backend-api/codex/realtime/calls',
                    model='fixture-other-live',total_cost=1.10,actual_cost=0.825,rate_multiplier=0.75
                    WHERE api_key_id='{key}' AND request_id='{hashes[9]}';
                    INSERT INTO usage_billing_dedup_archive(api_key_id,request_id,request_fingerprint,created_at)
                    VALUES ('{key}','{hashes[9]}','fixture-settled',now());
                    INSERT INTO usage_billing_dedup(api_key_id,request_id,request_fingerprint)
                    VALUES ('{key}','{hashes[9]}','  fixture-settled　')""")
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user), ('api_key', key)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                conflicting = invoke(0, *command, settings=settings)['live_cache_audit']
                assert conflicting['calls_with_conflicting_usage_details'] == 1
                assert conflicting['group_tariff']['dynamic_multiplier_unverified'] == 2
                assert conflicting['finalized_after_source_billing']['installed'] == 0
                assert conflicting['finalized_after_source_billing']['released_memberships'] == 0
                sql(f"UPDATE usage_logs SET model='fixture-live' WHERE api_key_id='{key}' AND request_id='{hashes[9]}'")
                mismatch = invoke(0, *command, settings=settings)['live_cache_audit']
                assert mismatch['calls_with_conflicting_usage_details'] == 0
                assert mismatch['account_rate']['matched_usage_different_rate'] == conflicting['account_rate']['matched_usage_different_rate']
                assert mismatch['finalized_after_source_billing']['installed'] == 0
                assert mismatch['finalized_after_source_billing']['released_memberships'] == 0
                assert mismatch['pending_billing_inputs']['observed'] == conflicting['pending_billing_inputs']['observed']
                # Matching the stored BillingType alone does not prove the debit.
                sql(f"UPDATE usage_logs SET billing_type=1,account_rate_multiplier=0.4322 WHERE api_key_id='{key}' AND request_id='{hashes[9]}'")
                wrong_route = invoke(0, *command, settings=settings)['live_cache_audit']
                assert wrong_route['finalized_after_source_billing']['installed'] == 0
                assert wrong_route['finalized_after_source_billing']['released_memberships'] == 0
                assert wrong_route['billing_route']['matched_usage_different_route'] == mismatch['billing_route']['matched_usage_different_route'] + 1
                sql(f"UPDATE usage_logs SET billing_type=0 WHERE api_key_id='{key}' AND request_id='{hashes[9]}'")
                sql(f"""INSERT INTO usage_billing_dedup(api_key_id,request_id,request_fingerprint)
                    VALUES ('{second_key}','{hashes[9]}','fixture-foreign')""")
                try:
                    foreign = invoke(0, *command, settings=settings)['live_cache_audit']
                    assert foreign['calls_with_other_key_billing_receipt'] == 1
                    assert foreign['finalized_after_source_billing'] == no_closures
                    assert foreign['pending_billing_inputs'] == wrong_route['pending_billing_inputs']
                finally:
                    sql(f"DELETE FROM usage_billing_dedup WHERE api_key_id='{second_key}' AND request_id='{hashes[9]}'")
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user), ('api_key', key)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                settled = invoke(0, *command, settings=settings)['live_cache_audit']
                assert settled['account_rate']['matched_usage_different_rate'] == mismatch['account_rate']['matched_usage_different_rate'] - 1
                assert settled['calls_with_conflicting_usage_details'] == 0
                assert settled['group_tariff']['dynamic_amount_matches_logged_multiplier'] == 1
                assert settled['pending_billing_inputs'] == dict(none_observed=2, observed=2, unknown=1)
                assert settled['finalized_after_source_billing'] == dict(no_closures, staged=1, installed=1, installed_before_media_deadline=0, released_memberships=3)
                # The financial join still finds the paid usage by Redis key.
                # It cannot establish ownership when the mapping lost its call ID.
                damaged_key = 'live:call:' + hashes[9]
                redis('HDEL', damaged_key, 'call_id')
                damaged = invoke(0, *command, settings=settings)['live_cache_audit']
                assert damaged['pending_with_unverified_call_id'] == 1
                assert damaged['pending_billing_inputs'] == dict(none_observed=2, observed=2, unknown=2)
                assert damaged['pending_price_preview']['receipt_or_uncertain'] == settled['pending_price_preview']['receipt_or_uncertain'] + 1
                assert damaged['source_billed_awaiting_close'] == 0
                assert damaged['finalized_after_source_billing'] == no_closures
                redis('HSET', damaged_key, 'call_id', call_ids[9])
                # The usage and billing identities survive the loss of the control group.
                redis('HDEL', 'live:call:' + hashes[9], 'group_id')
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user), ('api_key', key)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                no_ingress = invoke(0, *command, settings=settings)['live_cache_audit']
                assert settled['source_billed_awaiting_close'] == no_ingress['source_billed_awaiting_close'] == 0
                assert no_ingress['ended_identities']['missing_entry_group'] == settled['ended_identities']['missing_entry_group'] + 1
                assert no_ingress['finalized_after_source_billing'] == dict(settled['finalized_after_source_billing'],
                                                                            installed_without_control_mapping=1)
                assert no_ingress['pending_billing_inputs'] == settled['pending_billing_inputs']
                assert no_ingress['pending_price_preview'] == settled['pending_price_preview']
                # Earlier records have no frozen snapshot. The key's billing group can
                # differ from the original ingress group, even for an early terminal receipt.
                redis('HDEL', 'live:call:' + hashes[9], 'billing_snapshot')
                redis('HSET', 'live:call:' + hashes[9], 'expires_at', str(future_deadline), 'group_id', prior_group)
                sql(f"UPDATE usage_logs SET subscription_id=NULL,group_id='{prior_group}' WHERE api_key_id='{key}' AND request_id='{hashes[9]}'")
                mismatch = invoke(0, *command, settings=settings)['live_cache_audit']
                assert mismatch['billing_route']['matched_usage_different_legacy_route'] == 1
                assert mismatch['finalized_after_source_billing']['installed'] == 0
                sql(f"UPDATE usage_logs SET group_id='{bound_group}' WHERE api_key_id='{key}' AND request_id='{hashes[9]}'")
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user), ('api_key', key)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                early = invoke(0, *command, settings=settings)['live_cache_audit']
                assert early['billing_route']['matched_usage_same_legacy_route'] == 1
                assert early['finalized_after_source_billing'] == dict(no_closures, staged=1, installed=1,
                    installed_before_media_deadline=1, released_memberships=3)
                # Redis still owns the source mapping. A second call using the same lease
                # makes the membership ambiguous, even if the second call cannot be imported.
                redis('HSET', 'live:call:' + hashes[9], 'subscription_id', sub)
                sql(f"""UPDATE usage_logs u SET subscription_id='{sub}',
                        billing_type=CASE WHEN g.subscription_type='subscription' THEN 1 ELSE 0 END
                        FROM groups g WHERE g.id=u.group_id AND u.api_key_id='{key}' AND u.request_id='{hashes[9]}'""")
                redis('HSET', 'live:call:' + hashes[2], 'lease_id', billed_lease)
                shared = invoke(0, *command, settings=settings)['live_cache_audit']
                assert shared['billing_route']['matched_usage_same_legacy_route'] == 1
                assert shared['finalized_after_source_billing'] == dict(no_closures, staged=1, installed=1, installed_before_media_deadline=1, released_memberships=0)
                assert redis('--raw', 'HGET', 'live:call:' + hashes[9], 'controller').stdout.strip() == 'pending'
                # Simulate a source stop after closing the call and removing only the key slot.
                closed_key = 'live:call:' + hashes[9]
                redis('HSET', closed_key, 'controller', 'closed', 'controller_owner', '')
                redis('EXPIRE', closed_key, '86400')
                redis('ZREM', f'concurrency:live:api_key:{key}', billed_lease)
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                shared_close = invoke(0, *command, settings=settings)['live_cache_audit']
                assert shared_close['slot_inventory']['released_after_source_close'] == 0
                redis('HDEL', 'live:call:' + hashes[2], 'lease_id')
                score = redis('--raw', 'TIME').stdout.splitlines()[0]
                for dimension, ident in [('account', live_account), ('user', user)]:
                    redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                closed_call = invoke(0, *command, settings=settings)['live_cache_audit']
                assert closed_call['slot_inventory']['released_after_source_close'] == 2
                assert closed_call['finalized_after_source_billing']['installed'] == 0
                assert redis('--raw','ZSCORE',f'concurrency:live:user:{user}',billed_lease).stdout.strip() == score
                # ReleaseLiveLease addresses the account, user and key. The source has
                # already closed the call even if its original group cannot be installed.
                for source_group, counter in [(None, 'missing_entry_group'), (str(uuid.uuid4()), 'unavailable_target_binding')]:
                    if source_group is None:
                        redis('HDEL', closed_key, 'group_id')
                    else:
                        redis('HSET', closed_key, 'group_id', source_group)
                    score = redis('--raw', 'TIME').stdout.splitlines()[0]
                    for dimension, ident in [('account', live_account), ('user', user)]:
                        redis('ZADD', f'concurrency:live:{dimension}:{ident}', score, billed_lease)
                    detached = invoke(0, *command, settings=settings)['live_cache_audit']
                    assert detached['closed_identities'][counter] == closed_call['closed_identities'][counter] + 1
                    assert detached['closed_identities']['installed'] == closed_call['closed_identities']['installed'] - 1
                    assert detached['slot_inventory']['released_after_source_close'] == 2
                    assert detached['finalized_after_source_billing']['installed'] == 0
                    assert redis('--raw','ZSCORE',f'concurrency:live:user:{user}',billed_lease).stdout.strip() == score
                sql(f"UPDATE usage_billing_dedup_archive SET request_fingerprint='fixture-conflict' WHERE request_id='{hashes[1]}' AND api_key_id='{key}'")
                assert 'conflicting historical billing fingerprints' in invoke(1, *command, settings={**env, 'EASYAPI_LEGACY_REDIS_URL_FILE': url.name})
        finally:
            if native_account:
                sql(f"DELETE FROM accounts WHERE id='{native_account}'")
            for table in ('usage_billing_dedup','usage_billing_dedup_archive'):
                sql(f"DELETE FROM {table} WHERE api_key_id='{key}' AND request_id IN ('{hashes[0]}','{hashes[3]}','{hashes[1]}','{hashes[4]}','{hashes[9]}')")
            sql(f"""DELETE FROM usage_logs WHERE model='fixture-live'
                    AND request_id IN ('{hashes[0]}','{hashes[1]}','{hashes[3]}','{hashes[4]}','{hashes[5]}','{hashes[6]}','{hashes[7]}','{hashes[8]}','{hashes[9]}')""")
    finally:
        docker('rm', '-f', name)


def verify_candidate(docker, invoke, sql, target, source, env, seed, passwords,
                     admin_id, ordinary_id, access, keys, old_session, root, browser, mixed_browser=False, orders_browser=False, attributes_browser=False, creation_browser=False, subscriptions_browser=False, proxy_go_test=None, candidate_image=None, *, account_rates=False, admin_user_keys=False, email_blacklist=False, announcement_browser=False, panel_rate_browser=False):
    dest = target.parent / 'panel-candidate'
    rule_id = sql("""INSERT INTO error_passthrough_rules(name, enabled, priority, error_codes,
        keywords, platforms, skip_monitoring, created_at, updated_at)
        VALUES ('fixture disabled rule', false, -3, '[429]', NULL, '["anthropic"]', true,
        '2025-01-01 00:00:00.123456+00', '2025-01-02 00:00:00.654321+00') RETURNING id""")
    source_origin_proxy = sql("""INSERT INTO proxies(name,protocol,host,port)
        VALUES('source origin','http','origin.example.invalid',3128) RETURNING id""")
    reserved_proxy = sql("""INSERT INTO proxies(name,protocol,host,port,expiry_warn_days)
        VALUES('reserved','http','reserved.example.invalid',3128,4) RETURNING id""")
    source_backup_proxy = sql(f"""INSERT INTO proxies(name,protocol,host,port,expires_at,fallback_mode,backup_proxy_id)
        VALUES('source backup','http','backup.example.invalid',3128,to_timestamp(4102444800.75),'none','{reserved_proxy}') RETURNING id""")
    source_primary = sql(f"""INSERT INTO proxies(name,protocol,host,port,fallback_mode,backup_proxy_id,expiry_warn_days)
        VALUES('assigned primary','http','primary.example.invalid',3128,'proxy','{source_backup_proxy}',0) RETURNING id""")
    routed_account = sql(f"""INSERT INTO accounts(name,platform,type,proxy_id,extra,created_at,updated_at)
        VALUES('assigned route fixture','openai','oauth','{source_primary}',
        jsonb_build_object('codex_7d_used_percent',23),'2020-02-28T23:59:59.123000Z',
        '2023-04-05T10:12:13.654321+08:00') RETURNING id""")
    copy_secret = secrets.token_hex(24)
    copy_source = sql(f"""INSERT INTO accounts(name,platform,type,credentials)
        VALUES('copy migration source','openai','apikey',jsonb_build_object('api_key','{copy_secret}')) RETURNING id""")
    copy_key = 'copy-migration-fixture'
    copy_op = hashlib.sha256(f'admin.accounts.duplicate\0admin:{admin_id}\0{copy_source}\0{copy_key}'.encode()).hexdigest()
    copy_target = sql(f"""INSERT INTO accounts(name,platform,type,credentials,extra,schedulable)
        VALUES('copy migration source (Copy)','openai','apikey',jsonb_build_object('api_key','{copy_secret}'),
               jsonb_build_object('duplicate_operation_id','{copy_op}'),false) RETURNING id""")
    source_account_notes = '  existing account note  '
    profit_owner = sql(f"""INSERT INTO accounts(name,platform,type,proxy_id,proxy_fallback_origin_id,notes,expires_at)
        VALUES('Profit history fixture','openai','oauth','{source_backup_proxy}','{source_origin_proxy}',
            '{source_account_notes}',to_timestamp(0)) RETURNING id""")
    membership_group = sql(f"""INSERT INTO account_groups(account_id,group_id,priority,created_at)
        SELECT '{profit_owner}',id,17,'2020-02-29T10:11:12.345678Z' FROM groups
        WHERE deleted_at IS NULL ORDER BY id LIMIT 1 RETURNING group_id""")
    assert membership_group
    test_output = 'synthetic-scheduled-' + secrets.token_hex(12)
    test_plan = sql(f"""INSERT INTO scheduled_test_plans(account_id,model_id,cron_expression,enabled,max_results,auto_recover,next_run_at)
        VALUES('{profit_owner}','fixture-model','0 3 * * *',false,1,true,NULL) RETURNING id""")
    test_result = sql(f"""INSERT INTO scheduled_test_results(plan_id,status,response_text,error_message,latency_ms,started_at,finished_at)
        VALUES('{test_plan}','failed','{test_output}','fixture failure',123,'2024-01-01 04:00:00.123456+04',
        '2024-01-01 00:00:00.246456+00') RETURNING id""")
    sql("""INSERT INTO settings(key,value) VALUES
        ('backup_monthly_archive_checkpoint','2026-10-31'),
        ('backup_schedule','{"enabled":false,"cron_expr":"15 2 * * *","retain_days":9,"retain_count":6}'),
        ('backup_records','[{"id":"feedba01","status":"completed","backup_type":"postgres",
          "started_at":"2025-01-01T00:01:00Z","s3_key":"fixture/catalog.gz",
          "monthly_archive":{"dates":["2025-01-01"],"retain_count":0}}]')
        ON CONFLICT(key) DO UPDATE SET value=EXCLUDED.value""")
    fingerprint_model = 'fixture-fingerprint-' + secrets.token_hex(12)
    fingerprint_run = sql(f"""WITH sample AS (SELECT gen_random_uuid() id, now() started)
        INSERT INTO model_fingerprint_runs(id,account_id,started_at,snapshot)
        SELECT id,'{profit_owner}',started,jsonb_build_object('id',id,'model','{fingerprint_model}',
            'status','completed','sampling_mode','independent','started_at',started,
            'finished_at',started,'expires_at',started+interval '1 hour') FROM sample RETURNING id""")
    sql(f"""INSERT INTO model_fingerprint_schedules(account_id,user_id,enabled,options,next_run_at)
        VALUES('{profit_owner}','{admin_id}',false,jsonb_build_object('model_id','{fingerprint_model}',
            'tests_per_day',3,'time_window',jsonb_build_object('start_hour',9,'end_hour',12,'timezone','Asia/Shanghai')),
            '2024-01-02 01:00:00.123456Z')""")
    handle_a, handle_b, credential_id = [secrets.token_hex(32) for _ in range(3)]
    marker = secrets.token_hex(24)
    def synthetic_passkey(operation, **params):
        run = subprocess.run(['node',root/'scripts/legacy-passkey-fixture.cjs'],
                             input=json.dumps(dict(operation=operation,**params)),
                             text=True,capture_output=True,check=True)
        return json.loads(run.stdout)
    passkey_pair = synthetic_passkey('generate')
    search_key = secrets.token_hex(32)
    search_config = dict(enabled=False, providers=[dict(type='brave', api_key=search_key, quota_limit=11)])
    sql(f"""INSERT INTO settings(key,value) VALUES('web_search_emulation_config','{json.dumps(search_config)}')
        ON CONFLICT(key) DO UPDATE SET value=EXCLUDED.value""")
    captcha_secret = secrets.token_hex(32)
    smtp_secret = secrets.token_hex(32)
    unsubscribe_secret = secrets.token_hex(32)
    captcha_admin_id = secrets.token_hex(16)
    sql("""INSERT INTO settings(key,value) VALUES
        ('openai_ttft_mode',' semantic '),
        ('openai_low_upstream_rate_priority_enabled',' True '),
        ('openai_advanced_scheduler_enabled','false'),
        ('openai_advanced_scheduler_lb_top_k',' 04 '),
        ('openai_advanced_scheduler_sticky_weighted_enabled',' True '),
        ('openai_advanced_scheduler_weight_reset',' 3.0 '),
        ('openai_advanced_scheduler_weight_queue',''),
        ('openai_advanced_scheduler_subscription_priority_enabled',' True '),
        ('openai_oauth_scheduling_rate_multiplier',' 0.25 '),
        ('min_codex_version','0.9.0'),
        ('max_codex_version',''),
        ('codex_cli_only_allow_app_server_clients',' true '),
        ('codex_cli_only_whitelist','[{"originator":"fixture","ua_contains":["fixture/"]}]'),
        ('codex_cli_only_blacklist','null'),
        ('codex_cli_only_engine_fingerprint_signals',' [] '),
        ('upstream_billing_probe_settings','{"Enabled":false,"interval_minutes":65}'),
        ('openai_fast_policy_settings','{"rules":[{"service_tier":"priority","scope":"all","action":"filter"}]}'),
        ('auth_source_default_email_balance','1.12345678'),
        ('auth_source_default_email_grant_on_first_bind','true'),
        ('auth_source_default_email_platform_quotas','{"openai":{"weekly":0}}'),
        ('session_binding_enabled','false'),
        ('auth_source_default_linuxdo_concurrency','27'),
        ('registration_enabled','false'),
        ('default_concurrency','17'),
        ('default_user_rpm_limit','24'),
        ('default_platform_quotas','{"openai":{"daily":2.125,"weekly":null}}'),
        ('notification_email_template:auth.verify_code:zh','{"subject":"合成 {{site_name}}","html":"<p>{{verification_code}}</p>","updated_at":"2025-01-01T00:00:00Z"}'),
        ('notification_email_template:ops.alert:en',''),
        ('notification_email_locale:user:fixture','zh-CN'),
        ('notification_email_locale:email:fixture',''),
        ('notification_email_preference:v2:fixture',' subscribed '),
        ('notification_email_preference:subscription.expiry_reminder:fixture','unsubscribed'),
        ('notification_email_delivery:v2:fixture',''),
        ('notification_email_delivery:subscription.expiry_reminder:user_subscription:fixture:fixture:1d','2025-01-01T00:00:00Z'),
        ('affiliate_inviter_binding_reward_points','1.23456789'),
        ('affiliate_rebate_rate','12.50000000'),
        ('affiliate_transfer_validity_days',' 54 '),
        ('affiliate_rebate_duration_days','45'),
        ('affiliate_rebate_per_invitee_cap','7.50000000'),
        ('audit_log_retention_days','0'),
        ('api_key_acl_trust_forwarded_ip','false'),
        ('forwarded_client_ip_headers','[" x-cdn-ip ","X-CDN-IP","True-Client-IP"]'),
        ('bonus_balance_default_validity_days','117'),
        ('email_verify_enabled','true'),
        ('password_reset_enabled','true'),
        ('registration_email_suffix_whitelist','["Example.test","@example.test","*.EDU.test","bad_domain"]'),
        ('force_email_on_third_party_signup','true'),
        ('auth_source_default_oidc_subscriptions','')
        ON CONFLICT(key) DO UPDATE SET value=excluded.value""")
    sql(f"""INSERT INTO settings(key,value) VALUES
        ('notification_email_unsubscribe_secret','{unsubscribe_secret}'),
        ('smtp_host','mail.example.test'),('smtp_port','465'),('smtp_username','mailer'),
        ('github_oauth_enabled','true'),('github_oauth_client_id','fixture-client'),
        ('github_oauth_client_secret','synthetic-oauth-only'),('google_oauth_enabled','false'),
        ('google_oauth_client_secret',''),
        ('smtp_password','{smtp_secret}'),('smtp_from','noreply@example.test'),
        ('smtp_from_name','Example Mail'),('smtp_use_tls','true'),
        ('turnstile_enabled','false'),('turnstile_site_key','synthetic-site'),
        ('turnstile_secret_key','{captcha_secret}'),('tencent_captcha_region','intl'),
        ('tencent_captcha_cloud_secret_key',''),('aliyun_captcha_access_key_id','{captcha_admin_id}'),
        ('aliyun_captcha_region','sgp')
        ON CONFLICT(key) DO UPDATE SET value=excluded.value""")
    sql(f"""INSERT INTO passkey_user_handles(user_id,user_handle) VALUES
        ('{admin_id}',decode('{handle_a}','hex')),('{ordinary_id}',decode('{handle_b}','hex'))""")
    passkey_id = sql(f"""INSERT INTO passkey_credentials(user_id,credential_id,name,credential_data,last_used_at)
        VALUES('{ordinary_id}',decode('{credential_id}','hex'),'Synthetic passkey',
        jsonb_build_object('fixture','{marker}','id',encode(decode('{credential_id}','hex'),'base64'),
        'publicKey','{passkey_pair["cose"]}','authenticator',jsonb_build_object('signCount',1),
        'flags',jsonb_build_object('userVerified',true,'backupEligible',true,'backupState',true)),'2020-01-02T03:04:05.123456Z') RETURNING id""")
    def verify_passkey_archive(db):
        counts = tuple(map(int, sql("SELECT (SELECT count(*) FROM passkey_user_handles),(SELECT count(*) FROM passkey_credentials)").split('|')))
        assert db.execute("SELECT source_id,handles,credentials FROM legacy_passkey_manifest").fetchall()==[(source,*counts)]
        for kind, row_id, owner, secret in [('handle',admin_id,admin_id,handle_a),('handle',ordinary_id,ordinary_id,handle_b),('credential',passkey_id,ordinary_id,credential_id)]:
            record=db.execute("SELECT user_id,lookup,envelope FROM legacy_passkey_archive WHERE kind=? AND id=?",(kind,row_id)).fetchone()
            assert record and record[0]==owner and len(record[1])==32 and len(record[2])>40
            assert bytes.fromhex(secret) not in record[2] and secret.encode() not in record[2] and marker.encode() not in record[2]
    quota_id = sql(f"""INSERT INTO user_platform_quotas(user_id,platform,weekly_limit_usd,monthly_limit_usd,daily_usage_usd,weekly_window_start)
        VALUES('{ordinary_id}','gemini',0,9999999999.9999999999,0.0000000001,'2020-01-02T03:04:05.123456Z') RETURNING id""")
    archived_quota_id = sql(f"""INSERT INTO user_platform_quotas(user_id,platform,deleted_at)
        VALUES('{ordinary_id}','gemini','2020-01-02T03:04:05.123456Z') RETURNING id""")
    assert profit_owner
    deleted_account = sql("""INSERT INTO accounts(name,platform,type,deleted_at)
        VALUES('removed before migration','anthropic','apikey','2020-01-02T03:04:05.123456Z') RETURNING id""")
    tls_profile = sql("""INSERT INTO tls_fingerprint_profiles(name,description,curves)
        VALUES('Candidate synthetic TLS profile','fixture','[2,1,2]'::jsonb) RETURNING id""")
    spark_parent = sql("""INSERT INTO accounts(name,platform,type) VALUES('fixture parent','openai','oauth') RETURNING id""")
    spark_child = sql(f"""INSERT INTO accounts(name,platform,type,parent_account_id,quota_dimension,notes,schedulable,rate_multiplier,credentials)
        VALUES('fixture child','openai','oauth','{spark_parent}','spark','{marker}',false,0.4321,
        jsonb_build_object('model_mapping',jsonb_build_object('fixture','mapped'))) RETURNING id""")
    usage_account = sql("""INSERT INTO accounts(name,platform,type,credentials,extra)
        VALUES('disabled usage refresh','openai','apikey',
        jsonb_build_object('base_url','https://ollama.com','api_key',gen_random_uuid()::text),
        '{"ollama_cloud_usage_auto_refresh":false,"upstream_billing_probe_enabled":true,"upstream_billing_rate_sync_enabled":false}') RETURNING id""")
    sql(f"""UPDATE accounts SET created_at='2020-02-28T23:59:59.123456Z',
        updated_at='2021-06-01T03:04:05.678901Z' WHERE id='{profit_owner}'""")
    sql(f"""INSERT INTO account_profit_daily_rollups(account_id,account_name_snapshot,bucket_date,
        request_count,total_tokens,revenue_points,cost_usd,profit_points,computed_at,created_at,updated_at)
        SELECT id,'Same historical name',DATE '2020-02-29',3,17,9999999999.0000000001,9999999999.0000000002,
        -0.0000000001,'2020-03-01T00:00:00.123456Z','2020-03-01T00:00:00.123457Z','2020-03-01T00:00:00.123458Z'
        FROM (VALUES ('{profit_owner}'),('42')) ids(id);
        INSERT INTO account_profit_settings(account_id,subscription_cost_points,created_at,updated_at)
        VALUES('42',0,'2020-03-01T00:00:00.123457Z','2020-03-01T00:00:00.123458Z')""")
    def verify_profit(db):
        assert db.execute('SELECT operation_id FROM legacy_account_duplicates WHERE account_id=?',(copy_target,)).fetchone()==(copy_op,)
        assert db.execute('SELECT count(*) FROM legacy_account_duplicates').fetchone()==db.execute(
            'SELECT copies FROM legacy_account_duplicate_manifest WHERE source_id=?',(source,)).fetchone()

        assert db.execute('SELECT deleted_us FROM legacy_account_deletions WHERE account_id=?',
                          (deleted_account,)).fetchone() == (1577934245123456,)
        assert db.execute('SELECT length(envelope)>40 FROM legacy_ollama_usage WHERE account_id=?',
                          (usage_account,)).fetchone() == (1,)
        assert db.execute('SELECT length(envelope)>40 FROM legacy_account_billing_probes WHERE account_id=?',
                          (usage_account,)).fetchone() == (1,)
        assert db.execute('SELECT enabled,interval_minutes FROM billing_probe_settings WHERE singleton=1').fetchone() == (0,65)
        template = db.execute("SELECT document FROM tls_fingerprint_profile_documents WHERE id=?",(tls_profile,)).fetchone()
        assert template and json.loads(template[0])["curves"] == [2,1,2]
        count = int(sql("SELECT count(*) FROM accounts WHERE parent_account_id IS NOT NULL AND deleted_at IS NULL"))
        assert db.execute("SELECT source_id,active_shadows FROM legacy_spark_shadow_manifest").fetchone() == (source, count)
        archived = db.execute("SELECT envelope FROM legacy_spark_shadows WHERE source_account_id=? AND source_parent_id=?",
                              (spark_child, spark_parent)).fetchone()
        assert archived and len(archived[0]) > 40 and marker.encode() not in archived[0]
        active_fallbacks = sql("SELECT id::text FROM accounts WHERE deleted_at IS NULL AND parent_account_id IS NULL AND proxy_fallback_origin_id IS NOT NULL ORDER BY id")
        assert [r[0] for r in db.execute('SELECT source_account_id FROM legacy_account_fallback_origins ORDER BY source_account_id')] == active_fallbacks.splitlines()
        expected_routes = sql("""SELECT id::text,CASE WHEN proxy_id IS NULL THEN 'direct' ELSE 'proxy' END
            FROM accounts WHERE parent_account_id IS NULL AND deleted_at IS NULL AND proxy_fallback_origin_id IS NULL ORDER BY id""")
        actual_routes = db.execute("""SELECT account_id,CASE WHEN length(assigned_route)=0 THEN 'direct' ELSE 'proxy' END
            FROM legacy_account_kinds WHERE assigned_route IS NOT NULL ORDER BY account_id""").fetchall()
        assert actual_routes == [tuple(line.split('|')) for line in expected_routes.splitlines()]
        source_times = sql("SELECT id::text,(extract(epoch FROM created_at)*1000000)::bigint FROM accounts ORDER BY id")
        expected_times = [(key, int(us)) for key, us in (line.split('|') for line in source_times.splitlines())]
        assert db.execute('SELECT account_id,created_us FROM legacy_account_creation_times ORDER BY account_id').fetchall() == expected_times
        expected_settings = json.loads(sql("""SELECT json_agg(json_build_array(id,concurrency,priority,
            rate_multiplier::text,floor(extract(epoch FROM expires_at))::bigint,auto_pause_on_expired::int)
            ORDER BY id) FROM accounts WHERE deleted_at IS NULL"""))
        assert db.execute("""SELECT account_id,concurrency,priority,rate_multiplier,expires_at,auto_pause
            FROM legacy_account_export_settings ORDER BY account_id""").fetchall() == list(map(tuple, expected_settings))
        assert db.execute('SELECT accounts FROM legacy_account_export_manifest').fetchone() == (len(expected_settings),)
        kinds = json.loads(sql("SELECT json_agg(json_build_array(id,platform,type,parent_account_id,(extract(epoch FROM updated_at)*1000000)::bigint) ORDER BY id) FROM accounts"))
        assert db.execute('SELECT account_id,platform,account_type,parent_account_id,updated_us FROM legacy_account_kinds ORDER BY account_id').fetchall() == list(map(tuple, kinds))
        assert db.execute('SELECT source_id,accounts FROM legacy_account_creation_manifest').fetchall() == [(source,len(expected_times))]
        assert db.execute('SELECT source_id,stored_days,settings FROM legacy_account_profit_manifest').fetchall()==[(source,2,1)]
        daily=db.execute('SELECT account_id,account_name_snapshot,bucket_date,request_count,total_tokens,revenue_points,cost_usd,profit_points,computed_us,created_us,updated_us FROM legacy_account_profit_days').fetchall()
        assert sorted(daily)==sorted((owner,'Same historical name','2020-02-29',3,17,'9999999999.0000000001','9999999999.0000000002','-0.0000000001',1583020800123456,1583020800123457,1583020800123458) for owner in (profit_owner,'42'))
        assert db.execute('SELECT account_id,subscription_cost_points,created_us,updated_us FROM legacy_account_profit_settings').fetchall()==[('42','0.0000000000',1583020800123457,1583020800123458)]
    def verify_platform_quotas(db):
        assert db.execute('SELECT source_id,records FROM legacy_platform_quota_manifest').fetchall()==[(source,int(sql("SELECT count(*) FROM user_platform_quotas")))]
        assert db.execute('SELECT user_id,platform,daily_limit_usd,weekly_limit_usd,monthly_limit_usd,daily_usage_usd,weekly_window_start FROM user_platform_quotas WHERE id=?',(quota_id,)).fetchone()==(ordinary_id,'gemini',None,'0.0000000000','9999999999.9999999999','0.0000000001',1577934245123456)
        assert db.execute('SELECT deleted_at FROM user_platform_quotas WHERE id=?',(archived_quota_id,)).fetchone()==(1577934245123456,)
    command = ('build-candidate', target, source, dest)
    def digest():
        with sqlite3.connect(target.as_uri()+'?mode=ro', uri=True) as db:
            return hashlib.sha256(db.serialize()).digest()

    def source_digest():
        tables = ('users', 'groups', 'user_allowed_groups', 'user_subscriptions', 'pending_subscriptions', 'subscription_reset_cards', 'idempotency_records', 'api_keys', 'audit_logs',
                  'user_attribute_definitions', 'user_attribute_values', 'mcp_oauth_grants', 'mcp_oauth_codes', 'mcp_oauth_credentials', 'security_secrets', 'user_avatars',
                  'user_level_rules', 'user_level_rule_tiers', 'user_level_rule_assignments',
                  'usage_logs', 'usage_billing_dedup', 'usage_billing_dedup_archive', 'user_dynamic_rate_usage', 'wallet_transactions','wallet_bonus_grants','wallet_holds','wallet_hold_allocations','payment_refunds','payment_orders','payment_audit_logs','payment_provider_instances','subscription_plans', 'settings','ops_error_logs','auth_identities','user_group_rate_multipliers','composite_model_routes','announcements','announcement_reads')
        return sql(' UNION ALL '.join(
            f"SELECT '{t}:' || md5(coalesce(string_agg(h,'' ORDER BY h),'')) FROM "
            f"(SELECT md5(to_jsonb(r)::text) h FROM {t} r) rows" for t in (*tables,'accounts','account_profit_daily_rollups','account_profit_settings')))

    # Free archived stream: distinguish a genuine zero from absent history; keep rate inputs unchanged.
    free_id=sql(f"""INSERT INTO usage_logs(user_id,api_key_id,account_id,group_id,model,requested_model,upstream_model,
        stream,request_type,billing_mode,input_tokens,output_tokens,cache_creation_tokens,cache_read_tokens,total_cost,actual_cost,inbound_endpoint,image_size_breakdown,created_at)
        SELECT user_id,api_key_id,account_id,'{access['priced']}','compat-model','client-alias','internal-only-model',true,0,'token',3,7,4,6,0.0000000001,0,'/v1/messages','{{"unexpected":{{"internal":"fixture"}}}}'::jsonb,now()
        FROM usage_logs WHERE user_id='{ordinary_id}' LIMIT 1 RETURNING id""")
    sql(f"""UPDATE usage_logs SET upstream_response_model='fixture-returned',upstream_model_mismatch=true,
        upstream_endpoint='/fixture/messages',upstream_request_id='fixture-request',account_stats_cost=0.1234567891,
        account_rate_multiplier=0.4321,image_input_tokens=11,image_output_tokens=13 WHERE id='{free_id}'""")
    check=('check-history',target,source,'--include-admins')
    recoverable=seed_recoverable(sql,root,env)
    priced=access['priced']
    tier=sql("SELECT id FROM user_level_rule_tiers WHERE name='too-old'")
    targeting=json.dumps({'any_of':[{'all_of':[{'level_tier_ids':[tier,tier]}]},{'all_of':None}]})
    announcement=sql(f"INSERT INTO announcements(title,content,targeting) VALUES('migration-level','synthetic','{targeting}') RETURNING id")
    notice=sql(f"INSERT INTO announcements(title,content,status,notify_mode,created_by,updated_by) VALUES('Migrated notice','Migration fixture','active','silent','{admin_id}','{admin_id}') RETURNING id")
    receipt=sql(f"INSERT INTO announcement_reads(announcement_id,user_id,read_at,created_at) VALUES('{notice}','{ordinary_id}','2025-01-01T00:00:00.123456Z','2025-01-01T00:00:00.123457Z') RETURNING id")
    tier_start=sql(f"SELECT to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS.US') FROM user_level_rule_tiers WHERE id='{tier}'")
    route_seed=sql(f"INSERT INTO composite_model_routes(group_id,public_model,target_platform) VALUES ('{access['composite']}','legacy-admin-route','kimi') RETURNING id")
    # Include disabled and previously archived routes; deletion must preserve the first tombstone.
    sql(f"""INSERT INTO composite_model_routes(group_id,public_model,target_platform,enabled,notes,deleted_at) VALUES
        ('{priced}','fixture-route','anthropic',true,NULL,NULL),('{access['plan']}','fixture-route','openai',false,'synthetic route',NULL),
        ('{priced}','fixture-route','gemini',false,NULL,'2020-01-01T00:00:00.123456Z')""")
    other=next(g for g in sorted(access['active']) if g!=priced)
    archived_id=sql("SELECT id FROM users WHERE deleted_at IS NOT NULL AND email='reused@example.test'")
    sql(f"""INSERT INTO user_affiliates(user_id,aff_code,aff_count,aff_quota,aff_frozen_quota,
        aff_history_quota,aff_rebate_rate_percent,aff_code_custom,aff_code_regeneration_period_start,aff_code_regeneration_count)
        VALUES('{ordinary_id}','SyntheticOwner',1,1.12345678,0.00000001,2.34567891,12.34,true,'2025-01-01T00:00:00Z',2)""")
    sql(f"""INSERT INTO user_affiliates(user_id,aff_code,inviter_id)
        VALUES('{archived_id}','SyntheticArchived','{ordinary_id}')""")
    promo_id=sql("INSERT INTO promo_codes(code,bonus_amount,bonus_validity_days,max_uses,used_count) VALUES('CandidatePromo','1.12345678',17,2,1) RETURNING id")
    redeem_id=sql(f"""INSERT INTO redeem_codes(code,type,value,status,used_by,used_at,group_id,notes)
        VALUES('FixtureRedeem','balance',0.12345678,'used','{archived_id}','2025-01-01T00:00:00.123456Z','{priced}','synthetic') RETURNING id""")
    unused_voucher=sql("INSERT INTO redeem_codes(code,type,value,status) VALUES('FixtureUnusedBalance','balance',0.00000001,'unused') RETURNING id")
    scoped_id=secrets.token_hex(12)
    audit_id=sql(f"""INSERT INTO audit_logs(created_at,actor_user_id,action,method,path,status_code,request_body,extra)
        VALUES('2025-01-01T00:00:00.123456Z','{admin_id}','fixture.audit_read','GET','/api/v1/admin/groups',200,'{{"test":"***"}}','{{"source":"fixture"}}') RETURNING id""")
    scoped_hash=secrets.token_hex(32)
    sql(f"""INSERT INTO scoped_admin_api_keys(id,name,key_prefix,key_hash,enabled,allowed_ips,policy,created_by,revoked_at)
        VALUES('{scoped_id}','synthetic restricted key','adm_sc_{scoped_id}','{scoped_hash}',false,
        '["192.0.2.1"]','{{"global_permissions":["promo.read"]}}','{admin_id}','2025-01-01T00:00:00.123456Z')""")
    sql(f"INSERT INTO promo_code_usages(promo_code_id,user_id,bonus_amount,used_at) VALUES('{promo_id}','{archived_id}',0.11111111,'2025-01-01T00:00:00.123456Z')")
    sql(f"""INSERT INTO user_group_rate_multipliers(user_id,group_id,rate_multiplier,rpm_override) VALUES
        ('{ordinary_id}','{priced}',0.1234,NULL),('{ordinary_id}','{other}',NULL,0),
        ('{admin_id}','{priced}',0,13),('{archived_id}','{priced}',1.2345,NULL)""")
    for action in ('stage','prepare-wallets'):
        invoke(0,action,target,source,'--include-admins',settings=env)
    email_identity=sql(f"""INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject,metadata)
        VALUES('{ordinary_id}','email','email','prior@example.test','{{"email":"display@example.test","source":"auth_service_dual_write"}}') RETURNING id""")
    ding_subject = 'fixture-union-' + secrets.token_hex(16)
    ding_rows = []
    for owner, key, union, year in [
        (ordinary_id, 'dingtalk', ding_subject, 2025),
        (ordinary_id, 'old-app', ding_subject, 2024),
        (archived_id, 'dingtalk', ding_subject.upper(), 2023),
    ]:
        identity = sql(f"""INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject,verified_at,metadata)
            VALUES('{owner}','dingtalk','{key}','{union}','{year}-06-01T00:00:00Z','{{"display_name":"Fixture Staff","internal":"private-dept"}}') RETURNING id""")
        ding_rows.append((identity, owner, key))
    oauth_bindings = [
        (ordinary_id,'github','github','SyntheticSubject'),
        (archived_id,'google','google','SyntheticSubject'),
        (archived_id,'github','github-alt','SyntheticSubject'),
        (ordinary_id,'github','github','syntheticsubject'),
    ]
    oauth_ids = []
    for owner, provider, key, subject in oauth_bindings:
        identity = sql(f"""INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject,metadata)
            VALUES('{owner}','{provider}','{key}','{subject}','{{"display_name":"Fixture Name","email_verified":true,"extra":"fixture"}}') RETURNING id""")
        oauth_ids.append(identity)
    sql(f"""INSERT INTO user_provider_default_grants(user_id,provider_type,grant_reason,granted_at,created_at)
        VALUES('{ordinary_id}','email','first_bind','2024-05-06T10:20:30.123456Z','2024-05-06T10:20:30.123457Z'),
              ('{ordinary_id}','email','signup',now(),now()),('{archived_id}','github','first_bind',now(),now())""")
    assert invoke(2,*check,settings=env)['issues']['candidate_conflicts']>0
    invoke(0,'stage-identities',target,source,'--include-admins',settings=env)
    # A stable source ID and tuple must still belong to the original user.
    first_ding_id = ding_rows[0][0]
    sql(f"UPDATE auth_identities SET user_id='{admin_id}' WHERE id='{first_ding_id}'")
    try:
        assert invoke(2,*check,settings=env)['issues']['candidate_conflicts'] > 0
    finally:
        sql(f"UPDATE auth_identities SET user_id='{ordinary_id}' WHERE id='{first_ding_id}'")

    # Re-read a channel from the same source snapshot even when its ID and owner still match.
    wechat_channel = sql("SELECT id FROM auth_identity_channels WHERE provider_type='wechat' ORDER BY id LIMIT 1")
    original_app = sql(f"SELECT quote_literal(channel_app_id) FROM auth_identity_channels WHERE id='{wechat_channel}'")
    sql(f"UPDATE auth_identity_channels SET channel_app_id='fixture-changed-app' WHERE id='{wechat_channel}'")
    try:
        assert invoke(2,*check,settings=env)['issues']['candidate_conflicts'] > 0
    finally:
        sql(f"UPDATE auth_identity_channels SET channel_app_id={original_app} WHERE id='{wechat_channel}'")

    sql('ALTER TABLE user_group_rate_multipliers ALTER COLUMN rate_multiplier TYPE numeric(11,4)')
    assert 'unsupported user group override schema' in invoke(1,*check,settings=env)
    sql('ALTER TABLE user_group_rate_multipliers ALTER COLUMN rate_multiplier TYPE numeric(10,4)')
    sql('ALTER TABLE usage_logs ALTER COLUMN account_rate_multiplier TYPE numeric(11,4)')
    assert 'unsupported administrative usage accounting schema' in invoke(1,*check,settings=env)
    sql('ALTER TABLE usage_logs ALTER COLUMN account_rate_multiplier TYPE numeric(10,4)')
    empty=invoke(0,*check,settings=env)
    assert empty['live_cache_audit'] is None
    assert not empty['anthropic_capacity_audit']['redis_supplied']
    assert not empty['openai_selection_audit']['redis_supplied']
    check_live_cache(docker, invoke, sql, check, env, free_id, routed_account, spark_child)
    assert empty['usage_audit']['alpha_search'] == dict(records=0, via_responses=0, base_e10='0', paid_e10='0')
    old_request = sql(f"SELECT quote_nullable(request_id) FROM usage_logs WHERE id='{free_id}'")
    old_type = int(sql(f"SELECT request_type FROM usage_logs WHERE id='{free_id}'"))
    probe_tokens = sql(f"SELECT input_tokens+output_tokens+cache_creation_tokens+cache_read_tokens FROM usage_logs WHERE id='{free_id}'")
    sql(f"UPDATE usage_logs SET request_type=6,request_id='fingerprint:fixture-run:1' WHERE id='{free_id}'")
    try:
        for price, zero_cost, paid in [('0', 1, '0'), ('0.0000000002', 0, '2')]:
            sql(f"UPDATE usage_logs SET actual_cost={price} WHERE id='{free_id}'")
            preview = invoke(0, *check, settings=env)
            assert preview['usage_audit']['fingerprint'] == dict(records=1, zero_cost_records=zero_cost,
                tokens=probe_tokens, base_e10='1', paid_e10=paid)
    finally:
        sql(f"UPDATE usage_logs SET request_type={old_type},request_id={old_request},actual_cost=0 WHERE id='{free_id}'")
    # Preserve both the public tool endpoint and the actual Responses upstream in an old receipt.
    sql(f"""UPDATE usage_logs SET inbound_endpoint='/v1/alpha/search',upstream_endpoint='/v1/responses',
        billing_mode='per_request',actual_cost=0.0000000002 WHERE id='{free_id}'""")
    try:
        search_preview = invoke(0, *check, settings=env)
        assert search_preview['usage_audit']['alpha_search'] == dict(records=1, via_responses=1, base_e10='1', paid_e10='2')
        for path, web_count, x_count in [('/web_search', 1, 0), ('/v1/x_search', 0, 1)]:
            sql(f"UPDATE usage_logs SET inbound_endpoint='{path}' WHERE id='{free_id}'")
            preview = invoke(0, *check, settings=env)
            assert preview['usage_audit']['grok_search'] == dict(web_records=web_count, x_records=x_count, base_e10='1', paid_e10='2')
            assert preview['usage_audit']['alpha_search']['records'] == 0
    finally:
        sql(f"""UPDATE usage_logs SET inbound_endpoint='/v1/messages',upstream_endpoint='/fixture/messages',
            billing_mode='token',actual_cost=0 WHERE id='{free_id}'""")
    # One HTTP identity can appear in all three source tables. The same ID on a different key is distinct.
    voice_key = sql(f"SELECT api_key_id FROM usage_logs WHERE id='{free_id}'")
    other_key = sql(f"SELECT id FROM api_keys WHERE id<>'{voice_key}' ORDER BY id LIMIT 1")
    old_request = sql(f"SELECT quote_nullable(request_id) FROM usage_logs WHERE id='{free_id}'")
    voice_id = 'grok_audio:fixture-migration-voice'
    rt_id = 'grok_realtime:fixture-migration-session'
    for table, key_id, request_id in [('usage_billing_dedup', voice_key, voice_id),
                                      ('usage_billing_dedup_archive', voice_key, voice_id),
                                      ('usage_billing_dedup_archive', other_key, voice_id),
                                      ('usage_billing_dedup_archive', voice_key, rt_id)]:
        sql(f"INSERT INTO {table}(api_key_id,request_id,request_fingerprint,created_at) VALUES('{key_id}','{request_id}','fixture-money-fingerprint','2024-01-01T00:00:00Z')")
    general_id='client:fixture-generic-charge'
    general_fp='fixture-generic-fingerprint'
    general_live_id=sql(f"""INSERT INTO usage_billing_dedup(api_key_id,request_id,request_fingerprint,created_at)
        VALUES('{voice_key}','{general_id}','{general_fp}','2024-01-01T00:00:00Z') RETURNING id""")
    sql(f"""INSERT INTO usage_billing_dedup_archive(api_key_id,request_id,request_fingerprint,created_at,archived_at)
        VALUES('{voice_key}','{general_id}','{general_fp}','2024-01-02T00:00:00Z','2025-01-01T00:00:00Z'),
              ('{other_key}','{general_id}','{general_fp}','2024-02-01T00:00:00Z','2025-02-01T00:00:00Z')""")
    sql(f"UPDATE usage_billing_dedup SET request_fingerprint='fixture-other' WHERE id='{general_live_id}'")
    try:
        assert 'conflicting historical billing fingerprints' in invoke(1,*check,settings=env)
    finally:
        sql(f"UPDATE usage_billing_dedup SET request_fingerprint='{general_fp}' WHERE id='{general_live_id}'")
    baseline_voice = dict(identities=3, http=2, realtime=1, with_usage=0, live=1, archived=3,
                          source_tables=['public.usage_billing_dedup', 'public.usage_billing_dedup_archive'])
    sql(f"UPDATE usage_logs SET inbound_endpoint='/v1/tts', request_id='{voice_id}' WHERE id='{free_id}'")
    try:
        voice_preview = invoke(0, *check, settings=env)
        assert voice_preview['voice_charge_audit'] == {**baseline_voice, 'with_usage': 1}
        assert voice_preview['usage_audit']['grok_voice'] == {'tts': dict(records=1, base_e10='1', paid_e10='0')}
        assert voice_id not in json.dumps(voice_preview)
        sql(f"UPDATE usage_billing_dedup SET request_fingerprint='fixture-conflict' WHERE api_key_id='{voice_key}' AND request_id='{voice_id}'")
        # The global ledger checks all identifiers before the voice-specific audit.
        assert 'conflicting historical billing fingerprints' in invoke(1, *check, settings=env)
    finally:
        sql(f"UPDATE usage_billing_dedup SET request_fingerprint='fixture-money-fingerprint' WHERE api_key_id='{voice_key}' AND request_id='{voice_id}'")
        sql(f"UPDATE usage_logs SET inbound_endpoint='/v1/messages',request_id={old_request} WHERE id='{free_id}'")
    assert empty['linked_rows']['backup_records'] == 1
    for table in ('scheduled_test_plans', 'scheduled_test_results', 'model_fingerprint_runs', 'model_fingerprint_schedules'):
        assert empty['linked_rows'][table] == int(sql(f'SELECT count(*) FROM {table}'))
    assert test_output not in json.dumps(empty)
    memberships = empty['linked_rows']
    owners = ('live_parents', 'live_children', 'deleted_accounts')
    assert memberships['account_group_memberships'] == sum(
        memberships[f'account_group_memberships_on_{owner}'] for owner in owners)
    for category, predicate in [('live_parents', 'a.deleted_at IS NULL AND a.parent_account_id IS NULL'),
                                ('live_children', 'a.deleted_at IS NULL AND a.parent_account_id IS NOT NULL'),
                                ('deleted_accounts', 'a.deleted_at IS NOT NULL'),
                                ('deleted_groups', 'g.deleted_at IS NOT NULL')]:
        expected = sql(f'SELECT count(*) FROM account_groups m JOIN accounts a ON a.id=m.account_id JOIN groups g ON g.id=m.group_id WHERE {predicate}')
        assert memberships[f'account_group_memberships_on_{category}'] == int(expected)
    assert empty['linked_rows']['account_export_settings'] == int(sql("SELECT count(*) FROM accounts WHERE deleted_at IS NULL"))
    assert empty['linked_rows']['soft_deleted_accounts'] == int(sql("SELECT count(deleted_at) FROM accounts"))
    assert empty['linked_rows']['account_billing_probes'] == int(sql("SELECT count(*) FROM accounts WHERE deleted_at IS NULL AND extra ?| ARRAY['upstream_billing_probe','upstream_billing_probe_enabled','upstream_billing_rate_sync_enabled']"))
    assert empty['linked_rows']['ollama_account_usage'] == int(sql("SELECT count(*) FROM accounts WHERE deleted_at IS NULL AND extra ?| ARRAY['ollama_cloud_usage_session','ollama_cloud_usage_auto_refresh','ollama_cloud_usage_snapshot']"))
    assert empty['pending_subscription_audit']==dict.fromkeys(pending_fixture.AUDIT,0)
    assert empty['reset_card_audit']==dict.fromkeys(cards_fixture.AUDIT,0)
    assert empty['reset_replay_audit']==dict.fromkeys(cards_fixture.REPLAY_AUDIT,0)
    assert empty['admin_weekly_replay_audit']==dict(records=0,replayable=0)
    assert empty['admin_issue_replay_audit']==dict(records=0,replayable=0)
    assert empty['admin_extend_replay_audit']==dict(records=0,replayable=0)
    assert empty['scoped_admin_replay_audit']==dict(records=0,replayable=0)
    assert empty['admin_bulk_action_replay_audit']==dict(records=0,replayable=0)
    sql('ALTER TABLE subscription_reset_cards ALTER COLUMN grant_index TYPE bigint')
    assert 'unsupported reset card schema' in invoke(1,*check,settings=env)
    sql('ALTER TABLE subscription_reset_cards ALTER COLUMN grant_index TYPE integer')
    sql('ALTER TABLE pending_subscriptions ALTER COLUMN reset_card_count TYPE bigint')
    assert 'unsupported pending subscription schema' in invoke(1,*check,settings=env)
    sql('ALTER TABLE pending_subscriptions ALTER COLUMN reset_card_count TYPE integer')
    pending_rows=pending_fixture.seed(sql,invoke,command,env,source_digest,digest,admin_id,ordinary_id,access)
    card_rows=cards_fixture.seed(sql,invoke,command,env,source_digest,digest,admin_id,ordinary_id,access)
    assert empty['creation_defaults_audit']==dict(balance_origin='missing_deployment',subscriptions=0,creation_enabled=False)
    assert empty['stock_inventory_audit']==dict(plans=0,orders=0,reserved=0,orphan_reservations=0,plans_with_difference=0)
    sql('ALTER TABLE subscription_plans ALTER COLUMN stock_quantity TYPE bigint')
    assert 'unsupported subscription inventory schema' in invoke(1,*command,'--include-admins',settings=env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    sql('ALTER TABLE subscription_plans ALTER COLUMN stock_quantity TYPE integer')
    assert empty['error_audit']['source_rows']==0 and empty['error_audit']['first_us'] is None and not empty['published']
    assert empty['wallet_history_audit']=={'records':0,'amount_sum':'0.00000000','point_rows':0,'recharge_sum':'0.00000000','bonus_sum':'0.00000000'}
    assert empty['wallet_grant_audit']['records']==0 and empty['wallet_grant_audit']['owners']==6
    assert all(empty['wallet_hold_audit'][k]==0 for k in ('holds','allocations','payment_refunds'))
    grant_fixture.seed_and_check(invoke,sql,check,command,env,dest,admin_id,ordinary_id,archived_id,recoverable)
    cleanup_holds=hold_fixture.seed(invoke,sql,check,command,env,dest,admin_id,ordinary_id,archived_id,recoverable)
    assert all(v==0 for v in empty['payment_order_audit'].values())
    orders,cleanup_orders=order_fixture.seed(invoke,sql,check,command,env,dest,archived_id,ordinary_id)
    active_run=sql(f"""INSERT INTO affiliate_reward_backfill_runs(status,preview_token,created_by,
        inviter_points,invitee_points,eligible_relations,processed_relations,inviter_grants,
        inviter_points_granted,started_at) VALUES ('running','fixture-active','{admin_id}',
        1.23456789,0.00000001,3,1,1,1.23456789,'2025-01-01T00:00:00.123456Z') RETURNING id""")
    failed_run=sql("""INSERT INTO affiliate_reward_backfill_runs(status,preview_token,error_message,completed_at)
        VALUES ('failed','fixture-failed','synthetic batch error','2025-01-01T00:00:00.123457Z') RETURNING id""")
    rebate_id=sql(f"""INSERT INTO user_affiliate_ledger(user_id,action,amount,source_user_id,source_order_id,
        frozen_until,reserved_reversal_amount,reversed_amount) VALUES ('{ordinary_id}','accrue',
        1.23456789,'{archived_id}','{orders[1]}','2025-01-01T00:00:00.123456Z',0.00000001,0.11111111) RETURNING id""")
    transfer_id=sql(f"""INSERT INTO user_affiliate_ledger(user_id,action,amount,balance_after,aff_quota_after,
        aff_frozen_quota_after,aff_history_quota_after) VALUES ('{ordinary_id}','transfer',1.00000001,
        2.00000001,0,0.00000001,3.14159265) RETURNING id""")
    sql('ALTER TABLE wallet_transactions ALTER COLUMN amount TYPE numeric(21,8)')
    assert 'unsupported wallet transaction schema' in invoke(1,*command,'--include-admins',settings=env)
    assert not dest.exists()
    sql('ALTER TABLE wallet_transactions ALTER COLUMN amount TYPE numeric(20,8)')
    sql('ALTER TABLE wallet_transactions ALTER COLUMN bonus_before TYPE numeric(20,7)')
    assert 'unsupported wallet transaction schema' in invoke(1,*check,settings=env)
    sql('ALTER TABLE wallet_transactions ALTER COLUMN bonus_before TYPE numeric(20,8)')
    sql(f"""INSERT INTO wallet_transactions(user_id,action,amount,balance_before,balance_after,bonus_before,bonus_after,source_type,source_id,idempotency_key,notes,metadata,created_at)
        SELECT CASE WHEN i=18 THEN '{archived_id}'::uuid ELSE '{ordinary_id}'::uuid END,
        CASE WHEN i=1 THEN 'capture' WHEN i=2 THEN 'debit' ELSE 'credit' END,
        CASE WHEN i=1 THEN -2.12345678 WHEN i=2 THEN -0.00000001 ELSE 1 END,0,0,0,0,'fixture',
        CASE WHEN i=1 THEN '' ELSE 'fixture-'||i END,'private-wallet-key-'||i,'wallet-row-'||i,
        '{{"internal":"private-wallet-metadata"}}'::jsonb,'2020-01-01T00:00:00.000001Z'::timestamptz + interval '1 second' * (20-i) FROM generate_series(1,18) i""")
    sql("""UPDATE wallet_transactions SET recharge_amount=CASE action WHEN 'capture' THEN -2 WHEN 'debit' THEN amount ELSE 0.75 END,
        bonus_amount=CASE action WHEN 'capture' THEN -0.12345678 WHEN 'debit' THEN 0 ELSE 0.25 END,
        snapshot_version=CASE WHEN notes='wallet-row-4' THEN 0 ELSE 1 END;
        UPDATE wallet_transactions SET balance_after=CASE WHEN action='capture' THEN 0 ELSE recharge_amount END,
        bonus_after=CASE WHEN action='capture' OR notes='wallet-row-5' THEN 0 ELSE bonus_amount END""")
    for side, row in [('inviter', 17), ('invitee', 18)]:
        sql(f"""UPDATE wallet_transactions SET idempotency_key='wallet-credit:affiliate_binding_{side}_reward:{archived_id}'
            WHERE notes='wallet-row-{row}'""")
    orig_key=sql(f"SELECT api_key_id FROM usage_logs WHERE id='{free_id}'")
    errors,marker=seed_errors(sql,ordinary_id,admin_id,orig_key,access['priced'])
    cleanup_config=payment_config.seed(sql,invoke,command,env,dest)
    off=target.parent/'panel-payment-off'
    attr_id=sql("INSERT INTO user_attribute_definitions(key,name,type) VALUES('fixture_region','Fixture region','text') RETURNING id")
    attr_row_id,attr_created_us=sql(f"INSERT INTO user_attribute_values(user_id,attribute_id,value) VALUES('{ordinary_id}','{attr_id}','North Fixture') RETURNING id,(extract(epoch FROM created_at)*1000000)::bigint").split('|')
    attr_counts={'definitions':int(sql('SELECT count(*) FROM user_attribute_definitions')), 'values':int(sql('SELECT count(*) FROM user_attribute_values'))}
    proof=target.parent/'effective-creation-defaults.json'
    fallback_env={**env,'EASYAPI_LEGACY_CREATION_DEFAULTS_FILE':str(proof)}
    payment_config.put(sql,{'default_balance':'invalid'})
    proof.write_text(json.dumps(dict(source_id='unrelated',user_balance='2.12345678')))
    assert 'configuration source mismatch' in invoke(1,*command,'--include-admins',settings=fallback_env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    # A valid PG value takes precedence even when an unrelated fallback was supplied.
    payment_config.put(sql,{'default_balance':'1.00000001'})
    assert invoke(0,*check,settings=fallback_env)['creation_defaults_audit']==dict(balance_origin='pg',subscriptions=0,creation_enabled=True)
    payment_config.put(sql,{'default_balance':'invalid'})
    proof.write_text(json.dumps(dict(source_id=source,user_balance='2.12345678')))
    payment_config.put(sql, {'usage_guide_enabled':'false','usage_guide_content_md':''})
    rate_key='panel_rate_limit_settings'
    payment_config.put(sql,{rate_key:''})
    sql("UPDATE settings SET value=repeat('x',1048577) WHERE key='panel_rate_limit_settings'")
    assert 'panel rate limit setting exceeds' in invoke(1,'build-candidate',target,source,off,'--include-admins',settings=fallback_env)
    assert not off.exists()
    sql("DELETE FROM settings WHERE key='panel_rate_limit_settings'")
    sql("UPDATE settings SET value=repeat('a',1048577) WHERE key='usage_guide_content_md'")
    assert 'usage guide exceeds 1 MiB' in invoke(1,'build-candidate',target,source,off,'--include-admins',settings=fallback_env)
    assert not off.exists()
    sql("UPDATE settings SET value=repeat('a',1048576) WHERE key='usage_guide_content_md'")
    invoke(0,*check,settings=fallback_env)
    payment_config.put(sql, {'usage_guide_content_md':''})
    payment_config.put(sql, {'balance_low_notify_enabled':'TRUE','balance_low_notify_threshold':'-1','balance_low_notify_recharge_url':''})
    sql("UPDATE settings SET value=repeat('a',1048577) WHERE key='balance_low_notify_recharge_url'")
    assert 'balance notice setting exceeds' in invoke(1,'build-candidate',target,source,off,'--include-admins',settings=fallback_env)
    assert not off.exists()
    payment_config.put(sql, {'balance_low_notify_recharge_url':''})
    quota_enabled = 'account_quota_notify_enabled'
    quota_emails = 'account_quota_notify_emails'
    payment_config.put(sql,{quota_emails:'["synthetic@example.test",{}]'})
    assert 'invalid account quota notification recipients' in invoke(1,*check,settings=fallback_env)
    assert not off.exists()
    old_recipient = dict(email='old@example.test',disabled=False,verified=False)
    expiry_switch = 'subscription_expiry_notify_enabled'
    payment_config.put(sql,{expiry_switch:'  DiSaBlEd  '})
    payment_config.put(sql,{quota_enabled:'TRUE',quota_emails:json.dumps([' old@example.test ',' ', 'old@example.test'])})
    payment_config.put(sql,{'oidc_connect_enabled':'TRUE','oidc_connect_provider_name':''})
    payment_config.put(sql, {'totp_enabled':' TRUE ', 'step_up_enabled':'true'})
    off_before=digest(),source_digest()
    off_report=invoke(0,'build-candidate',target,source,off,'--include-admins',settings=fallback_env)
    assert off_report['creation_defaults_audit']==dict(balance_origin='deployment',subscriptions=0,creation_enabled=True)
    assert off_before==(digest(),source_digest())
    assert off_report['security_settings_audit']['two_factor_policy']==dict(source_rows=2,totp_enabled=False,step_up_enabled=True)
    with sqlite3.connect((off/'data/easyapi.sqlite').as_uri()+'?mode=ro',uri=True) as db:
        assert db.execute("SELECT panel_rate_limit_settings FROM panel_settings").fetchone()==(None,)
        assert db.execute("SELECT totp_enabled,step_up_enabled FROM panel_settings").fetchone()==(0,1)
        assert db.execute("SELECT usage_guide_enabled,usage_guide_content_md,guide_updated_at IS NOT NULL FROM panel_settings").fetchone()==(0,'',1)
        assert db.execute("SELECT balance_low_notify_enabled,balance_low_notify_threshold,balance_low_notify_recharge_url FROM panel_settings").fetchone()==(0,'-1','')
        assert db.execute("SELECT oidc_connect_enabled,oidc_connect_provider_name FROM panel_settings").fetchone()==(0,'')
        off_enabled,off_emails = db.execute("SELECT account_quota_notify_enabled,account_quota_notify_emails FROM panel_settings").fetchone()
        assert off_enabled==0 and json.loads(off_emails)==[old_recipient,old_recipient]
        assert db.execute("SELECT subscription_expiry_notify_enabled FROM panel_settings").fetchone()==(0,)
    payment_config.put(sql, {'totp_enabled':'true', 'step_up_enabled':'false'})
    assert off_report['payment_config_audit']=={**payment_config.AUDIT,'admin_enabled':False,'source_admin_only':True}
    payment_config.put(sql,{'payment_enabled':'true','payment_user_visible':'false','backend_mode_enabled':'false'})
    # Preserve entry order and duplicates; a nonempty plan cannot be silently discarded.
    subs=[{'group_id':gid,'validity_days':days} for gid,days in [(access['plan'],5),(priced,68200),(access['plan'],20),(access['queued'],9)]]
    payment_config.put(sql,{'default_balance':'1.12345678','default_subscriptions':json.dumps([{},*subs])})
    if email_blacklist:
        payment_config.put(sql,{'registration_email_blacklist':json.dumps([' Normal+hold@Example.Test. ','invalid','normal+hold@example.test','review@example.test'])})
    expected_subs=[subs[0],{**subs[1],'validity_days':36500},*subs[2:]]
    sql(f"""INSERT INTO mcp_oauth_grants(id,client_id,client_name,user_id,token_version,resource,scope,read_only,created_at,expires_at,last_used_at,revoked_at)
        VALUES ('dir-live','client-a','Current','{admin_id}',71,'https://example.test/mcp','admin',false,'2025-06-01 00:00:00.123456+00','2099-06-01+00',NULL,NULL),
               ('dir-revoked','client-b','Revoked','{ordinary_id}',17,'https://example.test/mcp','user',true,'2025-01-01+00','2099-06-01+00','2025-03-04 01:02:03.654321+00','2025-04-05 00:00:00.000001+00'),
               ('dir-expired','client-c','Expired','{ordinary_id}',18,'https://example.test/other','user',true,'2024-01-01+00','2024-04-01+00',NULL,NULL)""")
    # Only insert fixtures into the disposable source. Never replace an existing signing key.
    fixture_mcp_key = not sql("SELECT 1 FROM security_secrets WHERE key='mcp_oauth_client_id_key'")
    if fixture_mcp_key:
        sql("INSERT INTO security_secrets(key,value) VALUES('mcp_oauth_client_id_key',repeat('fixture-',8))")
    code_digest = hashlib.sha256(b'fixture-code').hexdigest()
    refresh_digest = hashlib.sha256(b'fixture-refresh').hexdigest()
    sql(f"""INSERT INTO mcp_oauth_codes(code_hash,grant_id,client_id,redirect_uri,resource,code_challenge,expires_at,consumed_at)
        VALUES('{code_digest}','dir-live','client-a','https://example.test/callback','https://example.test/mcp',repeat('A',43),'2098-01-01+00',NULL)""")
    sql(f"""INSERT INTO mcp_oauth_credentials(key_hash,grant_id,kind,expires_at,used_at)
        VALUES('{refresh_digest}','dir-live','refresh','2098-01-01+00','2025-04-05 00:00:00.000001+00')""")
    payment_config.put(sql, {'frontend_url':'https://panel.example.test:443/old%20site/'})
    notice_keys = ('balance_low_notify_enabled','balance_low_notify_threshold','balance_low_notify_recharge_url')
    payment_config.put(sql, dict(zip(notice_keys, ('true','17.0000000100','https://panel.example.test/credit?from=low%20balance'), strict=True)))
    notice_source = tuple(sql(f"SELECT value FROM settings WHERE key='{key}'") for key in notice_keys)
    quota_recipients = [dict(email='active@example.test',verified=True,disabled=False),
                        dict(email='disabled@example.test',verified=True,disabled=True),old_recipient]
    payment_config.put(sql,{quota_enabled:'true',quota_emails:json.dumps(quota_recipients)})
    sql("DELETE FROM settings WHERE key='subscription_expiry_notify_enabled'")
    dingtalk_secret = secrets.token_hex(24)
    payment_config.put(sql, {
        'dingtalk_connect_enabled': 'TRUE', 'dingtalk_connect_client_secret': dingtalk_secret,
        'dingtalk_connect_corp_restriction_policy': 'whitelist', 'dingtalk_connect_internal_corp_id': '',
        'dingtalk_connect_sync_display_name': 'true',
    })
    payment_config.put(sql,{'oidc_connect_enabled':'true','oidc_connect_provider_name':'  Example Identity  '})
    payment_config.put(sql, {'usage_guide_enabled':'true','usage_guide_content_md':'# Migrated guide\n\nOriginal Markdown.'})
    # Migration 240 hides tickets on fresh installations. This scenario explicitly publishes them.
    payment_config.put(sql, {'support_tickets_enabled':'true','support_tickets_user_visible':'true','support_ticket_account_enabled':' off ','support_ticket_refund_enabled':'1'})
    ticket_id = sql(f"INSERT INTO support_tickets(user_id,category,title,status,origin,refund_decision,last_admin_activity_at) VALUES('{ordinary_id}','ACCOUNT','Synthetic history','PENDING_USER','USER','NONE','2025-05-14T07:16:17Z') RETURNING id")
    sql(f"INSERT INTO support_ticket_reads(ticket_id,reader_id,read_at) VALUES('{ticket_id}','{ordinary_id}','2025-05-14T07:16:17Z')")
    sql(f"INSERT INTO support_ticket_messages(ticket_id,author_id,author_role,kind,body,created_at) VALUES('{ticket_id}','{ordinary_id}','USER','COMMENT','Synthetic question','2025-05-14T07:16:16Z')")
    rate_settings=dict(enabled=False,user_rpm=73,heavy_rpm=9,exempt_admin=False,public_ip_rpm=17)
    source_rate=json.dumps(rate_settings,indent=2)
    payment_config.put(sql,{rate_key:source_rate})
    sql("UPDATE settings SET updated_at='2025-05-14 15:16:17.543210+08' WHERE key='usage_guide_content_md'")
    source_frontend = sql("SELECT value FROM settings WHERE key='frontend_url'")
    avatar_fields = 'storage_provider,storage_key,url,content_type,byte_size,sha256'
    sql(f"""INSERT INTO user_avatars(user_id,{avatar_fields},created_at,updated_at) VALUES
        ('{ordinary_id}','inline','','data:image/png;base64,YWJj','image/png',3,'{hashlib.sha256(b'abc').hexdigest()}','2025-01-02 01:02:03.123456+08','2025-02-03 02:03:04.654321+08'),
        ('{admin_id}','remote_url','','https://avatar.example.test/admin','','0','','2025-01-03+00','2025-02-04+00'),
        ('{archived_id}','database','archive/object','https://avatar.example.test/archive','','0','','2024-01-03+00','2024-02-04+00')""")
    avatar_stamp = """'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'"""
    source_avatars = json.loads(sql(f"""SELECT json_agg(json_build_array(id::text,user_id::text,{avatar_fields},
        to_char(created_at AT TIME ZONE 'UTC',{avatar_stamp}),to_char(updated_at AT TIME ZONE 'UTC',{avatar_stamp})) ORDER BY id::text) FROM user_avatars"""))
    fields='id,client_id,client_name,user_id,token_version,resource,scope'
    times=['created_at','expires_at','last_used_at','revoked_at']
    pg_times=','.join(f'(extract(epoch FROM {col})*1000000)::bigint' for col in times)
    source_grants=json.loads(sql(f'SELECT json_agg(r ORDER BY id) FROM (SELECT id,json_build_array({fields},read_only::int,{pg_times}) AS row FROM mcp_oauth_grants) r'))
    cleanup_filters = dict(start_time="2025-01-01T00:00:00+08:00",end_time="2025-01-01T23:59:59.999999999+08:00",request_type=3,stream=False)
    cleanup_id = sql(f"""INSERT INTO usage_cleanup_tasks(status,filters,created_by,deleted_rows,error_message)
        VALUES('failed','{json.dumps(cleanup_filters)}'::jsonb,'{admin_id}',7,'synthetic cleanup failure') RETURNING id""").splitlines()[0]
    reset_operation = hashlib.sha256(f'claude-reset:{ordinary_id}:fixture-confirmation'.encode()).hexdigest()
    reset_key = hashlib.sha256(reset_operation.encode()).hexdigest()
    reset_actor = json.dumps({'account_id': ordinary_id}, separators=(',', ':'))
    reset_fp = hashlib.sha256(f'POST\n/admin/accounts/:id/claude/reset-credits/redeem\naccount:{ordinary_id}\n{reset_actor}'.encode()).hexdigest()
    reset_org = hashlib.sha256(b'claude-org:fixture-organization').hexdigest()
    reset_outcome = dict(outcome='unknown', reason='claim_unconfirmed', replayed=False)
    truncated_reset_key = hashlib.sha256(b'fixture-truncated-reset').hexdigest()
    reset_fence = dict(operation=reset_operation, outcome='unknown', reason='claim_unconfirmed', at='2026-01-01T00:00:00Z')
    sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,expires_at) VALUES
        ('claude_reset_redeem','{reset_key}','{reset_fp}','succeeded',200,'{json.dumps(reset_outcome)}',now()+interval '2 days'),
        ('claude_reset_redeem','{truncated_reset_key}','{reset_fp}','succeeded',200,'...(truncated)',now()+interval '2 days'),
        ('claude_reset_org_fence','{reset_org}','{reset_org}','succeeded',200,'{json.dumps(reset_fence)}',now()+interval '2 days')""")
    payment_config.put(sql, {'claude_code_client_version': '2.1.333', 'claude_code_client_version_synced': '2.1.334',
                             'claude_code_version_auto_sync_enabled': 'false'})
    version_synced_at = int(sql("SELECT floor(extract(epoch FROM updated_at))::bigint FROM settings WHERE key='claude_code_client_version_synced'"))
    # Encode the pinned Go struct field order; the HTTP request omits zero-valued fields.
    copy_wire = json.dumps(dict(account_id=copy_source),separators=(',',':'))
    copy_fp = hashlib.sha256(f'POST\n/api/v1/admin/accounts/:id/duplicate\nadmin:{admin_id}\n{copy_wire}'.encode()).hexdigest()
    copy_snapshot = dict(id=copy_target,name='name at duplication',platform='anthropic',schedulable=False,
                         credentials_status={'has_api_key': True},credentials={'api_key':copy_secret})
    for label, state, body, until in [
        ('historical', 'succeeded', json.dumps(copy_snapshot), '1 day'),
        ('broken', 'succeeded', '...(truncated)', '1 day'),
        ('pending', 'processing', '', '-1 minute'),
        ('backoff', 'failed_retryable', '', '1 day'),
        ('retry', 'failed_retryable', '', '-1 minute')
    ]:
        hashed = hashlib.sha256(('copy-receipt-'+label).encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,locked_until,expires_at)
            VALUES('admin.accounts.duplicate','{hashed}','{copy_fp}','{state}',200,'{body}',now()+interval '{until}',now()+interval '2 days')""")
    import_route = '/api/v1/admin/accounts/data'
    import_key = 'fixture-import-confirmation'
    import_hash = hashlib.sha256(import_key.encode()).hexdigest()
    import_account = dict(name='fixture-old-import', platform='openai', type='apikey',
                          credentials={'api_key': secrets.token_hex(16)})
    import_body = {'data': {'proxies': [], 'accounts': [import_account]}}
    import_wire = dict(data=dict(exported_at='', proxies=[], accounts=[
        dict(**import_account, concurrency=0, priority=0)]), skip_default_group_bind=None)
    import_json = json.dumps(import_wire, separators=(',', ':'))
    import_fp = hashlib.sha256(f'POST\n{import_route}\nadmin:{admin_id}\n{import_json}'.encode()).hexdigest()
    import_marker = secrets.token_hex(16)
    import_result = dict(proxy_created=0, proxy_reused=0, proxy_failed=0, account_created=0,
                         account_failed=1, errors=[dict(kind='account', name=import_marker,
                                                        message=import_marker)])
    sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
        response_status,response_body,expires_at) VALUES('admin.accounts.import_data','{import_hash}',
        '{import_fp}','succeeded',200,'{json.dumps(import_result)}',now()+interval '2 days')""")
    unreadable_import_hash = hashlib.sha256(b'fixture-import-truncated').hexdigest()
    sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
        response_status,response_body,expires_at) VALUES('admin.accounts.import_data','{unreadable_import_hash}',
        '{import_fp}','succeeded',200,'...(truncated)',now()+interval '2 days')""")
    # A structurally valid Go result can still contradict the fingerprinted request.
    no_errors = {k: v for k, v in import_result.items() if k != 'errors'}
    extra_account = dict(no_errors, account_failed=0, account_created=2)
    proxy = dict(proxy_key='', name='fixture-warning', protocol='http', host='warning.example.test',
                 port=8080, status='', backup_proxy_name='fixture-missing-backup')
    proxy_body = dict(data=dict(proxies=[proxy], accounts=[]))
    proxy_wire = dict(data=dict(exported_at='', **proxy_body['data']), skip_default_group_bind=None)
    proxy_json = json.dumps(proxy_wire, separators=(',', ':'))
    proxy_fp = hashlib.sha256(f'POST\n{import_route}\nadmin:{admin_id}\n{proxy_json}'.encode()).hexdigest()
    warning = dict(no_errors, account_failed=0, proxy_created=1,
                   errors=[dict(kind='proxy', name=import_marker, message=import_marker, proxy_key=import_marker)])
    for label, fp, body in [('missing-error', import_fp, no_errors), ('extra-account', import_fp, extra_account),
                            ('warning', proxy_fp, warning), ('empty-result', import_fp, {})]:
        hashed = hashlib.sha256(f'fixture-import-{label}'.encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
            response_status,response_body,expires_at) VALUES('admin.accounts.import_data','{hashed}',
            '{fp}','succeeded',200,'{json.dumps(body)}',now()+interval '2 days')""")
    retry_import = dict(data=dict(proxies=[], accounts=[]))
    empty_wire = '{"data":{"exported_at":"","proxies":[],"accounts":[]},"skip_default_group_bind":null}'
    empty_fp = hashlib.sha256(f'POST\n{import_route}\nadmin:{admin_id}\n{empty_wire}'.encode()).hexdigest()
    for label, state, lock in [('pending', 'processing', '1 day'), ('backoff', 'failed_retryable', '1 day'),
                               ('retry', 'failed_retryable', '-1 minute')]:
        import_key_hash = hashlib.sha256(f'fixture-import-{label}'.encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
                locked_until,expires_at) VALUES('admin.accounts.import_data','{import_key_hash}','{empty_fp}','{state}',
                now()+interval '{lock}',now()+interval '2 days')""")
    balance_body = dict(balance=1.25,operation='add',balance_type='',bonus_validity_days=0,notes='')
    balance_note = 'fixture-previous-wallet-'+secrets.token_hex(8)
    balance_snapshot = dict(id=ordinary_id,role='user',notes=balance_note,
                            recharge_balance=8.125,available_balance=9.125,
                            allowed_groups=None,balance_notify_extra_emails=[])
    for label,state,body,lock in [('success','succeeded',json.dumps(balance_snapshot),'1 day'),
                                  ('invalid','succeeded','...(truncated)','1 day'),
                                  ('busy','processing','','1 day'),('backoff','failed_retryable','','1 day'),
                                  ('retry','failed_retryable','','-1 minute')]:
        wire = {**balance_body,'balance_type':'bonus'} if label=='retry' else balance_body
        payload = json.dumps(dict(user_id=ordinary_id,body=wire),separators=(',',':'))
        fingerprint = hashlib.sha256(f'POST\n/api/v1/admin/users/:id/balance\nadmin:{admin_id}\n{payload}'.encode()).hexdigest()
        key_digest = hashlib.sha256(('fixture-adjust-'+label).encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,response_status,response_body,locked_until,expires_at)
            VALUES('admin.users.balance.update','{key_digest}','{fingerprint}','{state}',200,'{body}',now()+interval '{lock}',now()+interval '2 days')""")
    cleanup_scope = 'admin.usage.cleanup_tasks.create'
    cleanup_key_hash = hashlib.sha256(b'fixture-cleanup-confirmation').hexdigest()
    cleanup_input = dict(start_date='2025-01-01', end_date='2025-01-01', user_id=None,
                         api_key_id=None, account_id=None, group_id=None, model=None,
                         request_type='ws_v2', stream=False, billing_type=None, timezone='Asia/Shanghai')
    payload = json.dumps(dict(operator_id=admin_id, body=cleanup_input), separators=(',', ':'))
    cleanup_fp = hashlib.sha256(f'POST\n/api/v1/admin/usage/cleanup-tasks\nadmin:{admin_id}\n{payload}'.encode()).hexdigest()
    cleanup_confirmation = dict(id=cleanup_id, created_by=admin_id, status='pending', deleted_rows=0,
                   created_at='2025-01-02T00:00:00Z', updated_at='2025-01-02T00:00:00Z',
                   filters=dict(start_time=cleanup_filters['start_time'], end_time=cleanup_filters['end_time'],
                                request_type='ws_v2'))
    sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
        response_status,response_body,expires_at) VALUES('{cleanup_scope}','{cleanup_key_hash}',
        '{cleanup_fp}','succeeded',200,'{json.dumps(cleanup_confirmation)}',now()+interval '2 days')""")
    for state in ('processing','failed_retryable'):
        key_hash = hashlib.sha256(f'fixture-cleanup-{state}'.encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
                locked_until,expires_at) VALUES('{cleanup_scope}','{key_hash}','{cleanup_fp}','{state}',
                now()+interval '1 day',now()+interval '2 days')""")
    retry_input = {**cleanup_input, 'model':'no-usage-for-this-fixture-model'}
    retry_payload = json.dumps(dict(operator_id=admin_id, body=retry_input), separators=(',', ':'))
    retry_fp = hashlib.sha256(f'POST\n/api/v1/admin/usage/cleanup-tasks\nadmin:{admin_id}\n{retry_payload}'.encode()).hexdigest()
    retry_hash = hashlib.sha256(b'fixture-cleanup-adopt').hexdigest()
    sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
            locked_until,expires_at) VALUES('{cleanup_scope}','{retry_hash}','{retry_fp}','failed_retryable',
            now()-interval '1 minute',now()+interval '2 days')""")
    # Use fixed-upstream fingerprints for both installation operations. A truncated
    # success must reserve its key even though there is no result to replay.
    install_rows = []
    install_http = []
    for key, operation, version, message in [
        ('install-current', 'update', None, 'Already up to date'),
        ('install-new', 'update', None, 'Update completed. Please restart the service.'),
        ('install-local', 'rollback', '', 'Rollback completed. Please restart the service.'),
        ('install-version', 'rollback', 'v0.0.7', 'Rollback completed. Please restart the service.'),
        ('install-incomplete', 'update', None, None),
    ]:
        path = '/api/v1/admin/system/' + operation
        name = f'rollback:{version}' if version else operation
        actor = f'admin:{admin_id}'
        op_id = 'sysop-' + hashlib.sha256(f'{name}|{actor}|{path}|{key}'.encode()).hexdigest()[:24]
        args = dict(operation_id=op_id)
        if version is not None:
            args['version'] = version
        raw = json.dumps(args, sort_keys=True, separators=(',', ':'))
        fp = hashlib.sha256(f'POST\n{path}\n{actor}\n{raw}'.encode()).hexdigest()
        body = dict(args, message=message)
        if message == 'Already up to date':
            body.update(already_up_to_date=True, current_version='0.1.0', latest_version='0.1.0')
        else:
            body['need_restart'] = True
        response = json.dumps(body) if message else '...(truncated)'
        scope = 'admin.system.' + operation
        key_hash = hashlib.sha256(key.encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
            response_status,response_body,expires_at) VALUES('{scope}','{key_hash}','{fp}','succeeded',
            200,'{response}',now()+interval '2 days')""")
        install_rows.append((scope, key_hash, fp, op_id, message is not None))
        install_http.append((path, key, version, body if message else None))

    install_states = {}
    for state, ttl in [('processing', '2 days'), ('failed_retryable', '2 days'), ('succeeded', '-1 day')]:
        key_hash = hashlib.sha256(f'install-state-{state}'.encode()).hexdigest()
        sql(f"""INSERT INTO idempotency_records(scope,idempotency_key_hash,request_fingerprint,status,
            locked_until,expires_at) VALUES('admin.system.update','{key_hash}','{fp}','{state}',
            now()+interval '1 day',now()+interval '{ttl}')""")
        install_states[key_hash] = (state, ttl)

    def verify_install_receipts(db):
        counts = db.execute("""SELECT operation,receipts,unreadable_successes FROM legacy_system_install_manifest
            JOIN legacy_usage_manifest USING(source_id) ORDER BY operation""").fetchall()
        assert counts == [('rollback', 2, 0), ('update', 5, 1)]
        for key_hash, (state, ttl) in install_states.items():
            row = db.execute("SELECT status,locked_us IS NOT NULL,envelope FROM system_install_receipts WHERE key_hash=?",
                             (key_hash,)).fetchone()
            assert row == (None if ttl == '-1 day' else (state, 1, None))
        for scope, key_hash, fp, op_id, valid in install_rows:
            stored_fp, status, envelope = db.execute("""SELECT fingerprint,status,envelope
                FROM system_install_receipts WHERE scope=? AND key_hash=?""", (scope, key_hash)).fetchone()
            assert stored_fp == fp and status == 'succeeded'
            if valid:
                assert envelope and op_id.encode() not in envelope
            else:
                assert envelope is None

    # The dashboard retains daily totals even after the associated raw requests expire.
    sql(f"""INSERT INTO usage_dashboard_daily(bucket_date,total_requests,admin_requests,total_cost,admin_total_cost,active_users,admin_active_users)
        VALUES('2000-10-17',5,2,2.0000000001,1.0000000000,2,1);
        INSERT INTO usage_dashboard_daily_users(bucket_date,user_id) VALUES('2000-10-17','{ordinary_id}'),('2000-10-17','{admin_id}')""")
    def verify_grants(db):
        verify_install_receipts(db)
        cleanup = db.execute("SELECT id,created_by,status,deleted_rows,filters,error_envelope FROM usage_cleanup_tasks WHERE id=?", (cleanup_id,)).fetchone()
        assert cleanup[:4] == (cleanup_id,admin_id,'failed',7)
        saved_filters = json.loads(cleanup[4])
        assert saved_filters['request_type'] == 3 and saved_filters['stream'] is False
        assert saved_filters['end_time'] == cleanup_filters['end_time']
        assert cleanup[5] and b'synthetic cleanup failure' not in cleanup[5]
        replay = db.execute("SELECT fingerprint,status,envelope FROM legacy_cleanup_replays WHERE scope=? AND key_hash=?",
                            (cleanup_scope,cleanup_key_hash)).fetchone()
        assert replay[:2] == (cleanup_fp,'succeeded') and replay[2] and cleanup_id.encode() not in replay[2]
        assert db.execute("SELECT replay_records FROM legacy_usage_cleanup_manifest").fetchone() == (4,)
        migrated = db.execute("SELECT admin,requests,base_e10,active_users FROM dashboard_rollups WHERE period='day' AND requests>0 AND bucket_us BETWEEN unixepoch('2000-10-16')*1000000 AND unixepoch('2000-10-18')*1000000 ORDER BY admin").fetchall()
        assert migrated == [(0,3,'10000000001',1),(1,2,'10000000000',1)]
        enabled,emails = db.execute("SELECT account_quota_notify_enabled,account_quota_notify_emails FROM panel_settings").fetchone()
        assert enabled==1 and json.loads(emails)==quota_recipients
        assert db.execute("SELECT panel_rate_limit_settings FROM panel_settings").fetchone()==(source_rate,)
        avatars = db.execute(f'SELECT source_id,user_id,{avatar_fields},created_at,updated_at FROM user_avatars ORDER BY source_id').fetchall()
        assert [list(row) for row in avatars] == source_avatars
        assert db.execute('SELECT '+','.join(notice_keys)+' FROM panel_settings WHERE singleton=1').fetchone() == (notice_source[0]=='true', *notice_source[1:])
        assert db.execute('SELECT usage_guide_enabled,usage_guide_content_md,guide_updated_at FROM panel_settings WHERE singleton=1').fetchone() == (1,'# Migrated guide\n\nOriginal Markdown.','2025-05-14T07:16:17Z')
        assert db.execute('SELECT support_tickets_enabled,support_tickets_user_visible,support_ticket_account_enabled,support_ticket_refund_enabled FROM panel_settings WHERE singleton=1').fetchone() == (1,1,0,1)
        assert db.execute("SELECT t.user_id,t.admin_activity_us=r.read_us FROM support_tickets t JOIN support_ticket_reads r ON r.ticket_id=t.id WHERE t.id=? AND r.reader_id=?", (ticket_id,ordinary_id)).fetchone() == (ordinary_id,1)
        assert db.execute("SELECT document->>'body',document->>'author_id' FROM support_ticket_messages WHERE ticket_id=?", (ticket_id,)).fetchone() == ('Synthetic question',ordinary_id)
        assert db.execute("SELECT json_type(document,'$.event_data'),document->>'event_data' FROM support_ticket_messages WHERE ticket_id=?", (ticket_id,)).fetchone() == ('text','{}')
        assert db.execute('SELECT frontend_url FROM panel_settings WHERE singleton=1').fetchone() == (source_frontend,)
        columns=','.join(t+'_us' for t in times)
        rows=db.execute(f'SELECT {fields},read_only,{columns} FROM mcp_oauth_grants ORDER BY id').fetchall()
        assert [list(row) for row in rows]==[r['row'] for r in source_grants]
        assert db.execute("SELECT grant_id,code_challenge,consumed_at_us FROM mcp_oauth_codes WHERE code_hash=?", (code_digest,)).fetchone() == ('dir-live','A'*43,None)
        assert db.execute("SELECT receipts,fences FROM legacy_claude_reset_manifest").fetchone() == (2, 1)
        assert db.execute("SELECT status,envelope FROM claude_reset_receipts WHERE key_hash=?", (truncated_reset_key,)).fetchone() == ('succeeded', None)
        assert db.execute("SELECT fingerprint,status,length(envelope)>40 FROM claude_reset_receipts WHERE key_hash=?", (reset_key,)).fetchone() == (reset_fp, 'succeeded', 1)
        assert db.execute("SELECT operation,reason FROM claude_reset_org_fences WHERE org_hash=?", (reset_org,)).fetchone() == (reset_operation, 'claim_unconfirmed')
        assert db.execute("SELECT synced_at FROM anthropic_gateway_settings WHERE name='claude_code_client_version_synced'").fetchone() == (version_synced_at,)
        assert db.execute("SELECT value FROM anthropic_gateway_settings WHERE name='claude_code_version_auto_sync_enabled'").fetchone() == ('false',)
        assert dict(db.execute("SELECT name,value FROM anthropic_gateway_settings WHERE name LIKE 'claude_code_client_version%'")) == {'claude_code_client_version': '2.1.333', 'claude_code_client_version_synced': '2.1.334'}
        assert db.execute("SELECT grant_id,kind,used_at_us FROM mcp_oauth_credentials WHERE key_hash=?", (refresh_digest,)).fetchone() == ('dir-live','refresh',1743811200000001)
        assert db.execute("SELECT length(envelope)>40 FROM mcp_client_signing_secret").fetchone() == (1,)
    sql(f"""UPDATE usage_group_rollup_state SET timezone_name='Asia/Shanghai',
        retained_from='1970-01-01T00:00:00Z',closed_before='2001-01-02';
        INSERT INTO usage_group_daily_rollups(bucket_date,group_id,actual_cost)
        VALUES('2001-01-01','{priced}',123.4567890123)""")
    before = digest(), source_digest()
    assert invoke(2,*command,settings=env)['issues']=={'admins_not_acknowledged':1}
    assert not dest.exists()
    wrong = target.parent/'other.key'
    wrong.touch(mode=0o600)
    wrong.write_bytes(secrets.token_bytes(32))
    assert 'does not match' in invoke(1,*command,'--include-admins',settings={**env,'EASYAPI_SIGNING_KEY_FILE':str(wrong)})
    assert not dest.exists()
    bad = target.parent/'damaged-stage.sqlite'
    with sqlite3.connect(target.as_uri()+'?mode=ro',uri=True) as src, sqlite3.connect(bad) as db:
        src.backup(db)
        db.execute('UPDATE legacy_personal_key_stage SET envelope=zeroblob(length(envelope))')
    invoke(1,'build-candidate',bad,source,dest,'--include-admins',settings=env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    # A valid FK to another user's Key must still invalidate the whole unpublished copy.
    sql(f"UPDATE usage_logs SET api_key_id=(SELECT api_key_id FROM usage_logs WHERE user_id='{admin_id}' LIMIT 1) WHERE id='{free_id}'")
    assert 'historical usage key owner mismatch' in invoke(1,*check,settings=env)
    assert 'historical usage key owner mismatch' in invoke(1,*command,'--include-admins',settings=env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    sql(f"UPDATE usage_logs SET api_key_id='{orig_key}' WHERE id='{free_id}'")
    sql(f"UPDATE ops_error_logs SET api_key_id=(SELECT api_key_id FROM usage_logs WHERE user_id='{admin_id}' LIMIT 1) WHERE id='{errors['provider']}'")
    for args in (check,(*command,'--include-admins')):
        assert 'historical error key owner mismatch' in invoke(1,*args,settings=env)
    assert not dest.exists() and not list(dest.parent.glob('.easyapi-candidate-*'))
    sql(f"UPDATE ops_error_logs SET api_key_id='{orig_key}' WHERE id='{errors['provider']}'")
    preview=invoke(0,*check,settings=env)
    assert not preview['published'] and preview['inputs_written']==0 and not dest.exists()
    result=invoke(0,*command,'--include-admins',settings=env)
    for report in (preview, result):
        assert report['linked_rows']['dingtalk_oauth_identities'] == len(ding_rows)
        assert report['linked_rows']['system_update_replays'] == 5
        assert report['linked_rows']['admin_balance_receipts'] == 5
        assert report['linked_rows']['account_duplicate_replays'] == 5
        assert report['account_import_replay_audit'] == dict(succeeded_with_result=4, succeeded_without_result=2,
                                                           processing=1, failed_retryable=2)
        assert import_marker not in json.dumps(report)
        assert report['admin_balance_replay_audit'] == dict(replayable=1,unreadable=1,processing=1,failed_retryable=2)
        assert balance_note not in json.dumps(report)
        assert report['linked_rows']['system_rollback_replays'] == 2
    assert preview['avatar_records'] == result['avatar_records'] == 3
    assert result['mcp_grant_records']==preview['mcp_grant_records']==len(source_grants)
    assert result['pending_subscription_audit']==preview['pending_subscription_audit']==pending_fixture.AUDIT
    assert result['reset_card_audit']==preview['reset_card_audit']==cards_fixture.AUDIT
    assert result['reset_replay_audit']==preview['reset_replay_audit']==cards_fixture.REPLAY_AUDIT
    assert result['admin_weekly_replay_audit']==preview['admin_weekly_replay_audit']==dict(records=3,replayable=1)
    assert result['admin_issue_replay_audit']==preview['admin_issue_replay_audit']==dict(records=3,replayable=1)
    assert result['admin_extend_replay_audit']==preview['admin_extend_replay_audit']==dict(records=5,replayable=1)
    assert result['scoped_admin_replay_audit']==preview['scoped_admin_replay_audit']==dict(records=3,replayable=1)
    assert result['admin_bulk_action_replay_audit']==preview['admin_bulk_action_replay_audit']==dict(records=3,replayable=1)
    assert all('pending-migration-note' not in json.dumps(report) for report in (preview,result))
    assert result['creation_defaults_audit']==preview['creation_defaults_audit']==dict(balance_origin='pg',subscriptions=4,creation_enabled=True)
    assert preview['attribute_audit']==result['attribute_audit']==attr_counts
    assert result['published'] and (result['users'],result['personal_keys'],result['inputs_written'])==(6,7,0)
    assert result.get('usage_records')==6, 'candidate must reconcile the entire read-only usage snapshot'
    assert result['voice_charge_audit'] == preview['voice_charge_audit'] == baseline_voice
    assert result['usage_audit']==preview['usage_audit']
    assert result['wallet_history_audit']==preview['wallet_history_audit']=={'records':18,'amount_sum':'13.87654321','point_rows':35,'recharge_sum':'9.99999999','bonus_sum':'3.87654322'}
    assert result['wallet_grant_audit']==preview['wallet_grant_audit']=={'records':6,'owners':6,'owners_with_difference':3,'setting_rows':3}
    assert result['wallet_hold_audit']==preview['wallet_hold_audit']==hold_fixture.EXPECTED
    assert result['payment_order_audit']==preview['payment_order_audit']==order_fixture.EXPECTED
    assert result['payment_config_audit']==preview['payment_config_audit']==payment_config.AUDIT
    audit=result['error_audit']
    assert audit==preview['error_audit'] and audit['first_us']<audit['last_us']
    assert [audit[k] for k in ('source_rows','unowned','owned','listed','count_tokens','recovered','owners')]==[7,1,6,4,1,1,2]
    key=dest/'secrets/session-key'
    dbfile=dest/'data/easyapi.sqlite'
    assert key.read_bytes()!=Path(env['EASYAPI_SIGNING_KEY_FILE']).read_bytes()
    assert all(stat.S_IMODE(p.stat().st_mode)==0o700 for p in (dest, key.parent, dbfile.parent))
    assert all(stat.S_IMODE(p.stat().st_mode)==0o600 for p in (key,dbfile))
    buckets='recharge_balance,bonus_balance,frozen_recharge_balance,frozen_bonus_balance,total_recharged'
    wallets={tuple(row.split('|')) for row in sql('SELECT id,'+buckets+' FROM users').splitlines()}
    with sqlite3.connect(dbfile.as_uri()+'?mode=ro',uri=True) as db:
        import_saved, = db.execute("SELECT outcome FROM legacy_account_import_receipts WHERE key_hash=?",
                                   (import_hash,)).fetchone()
        assert import_marker not in import_saved and json.loads(import_saved)['account_failed'] == 1
        for label in ['truncated', 'missing-error']:
            hashed = hashlib.sha256(f'fixture-import-{label}'.encode()).hexdigest()
            assert db.execute("SELECT status,outcome FROM legacy_account_import_receipts WHERE key_hash=?",
                              (hashed,)).fetchone() == ('succeeded', None)
        payment_config.verify_instances(db,sql)
        assert dict(db.execute('SELECT name,value FROM codex_client_settings')) == {
            'min_codex_version': '0.9.0', 'max_codex_version': '',
            'codex_cli_only_allow_app_server_clients': ' true ',
            'codex_cli_only_whitelist': '[{"originator":"fixture","ua_contains":["fixture/"]}]',
            'codex_cli_only_blacklist': 'null', 'codex_cli_only_engine_fingerprint_signals': ' [] ',
        }
        fast_rules = db.execute('SELECT openai_fast_policy_settings FROM panel_settings WHERE singleton=1').fetchone()
        assert json.loads(fast_rules[0])['rules'] == [dict(service_tier='priority',scope='all',action='filter')]
        assert db.execute('SELECT openai_oauth_scheduling_rate_multiplier FROM panel_settings WHERE singleton=1').fetchone() == (' 0.25 ',)
        assert db.execute('SELECT openai_low_upstream_rate_priority_enabled,openai_advanced_scheduler_enabled FROM panel_settings WHERE singleton=1').fetchone() == (' True ', 'false')
        assert dict(db.execute('SELECT name,value FROM openai_scheduler_weights')) == {
            'openai_advanced_scheduler_weight_reset':' 3.0 ', 'openai_advanced_scheduler_weight_queue':''}
        assert db.execute('SELECT openai_advanced_scheduler_sticky_weighted_enabled FROM panel_settings WHERE singleton=1').fetchone() == (' True ',)
        assert db.execute('SELECT openai_advanced_scheduler_lb_top_k FROM panel_settings WHERE singleton=1').fetchone() == (' 04 ',)
        assert db.execute('SELECT openai_advanced_scheduler_subscription_priority_enabled FROM panel_settings WHERE singleton=1').fetchone() == (' True ',)
        assert db.execute('SELECT openai_ttft_mode FROM panel_settings WHERE singleton=1').fetchone() == (' semantic ',)
        assert db.execute('SELECT totp_enabled,step_up_enabled FROM panel_settings').fetchone()==(1,0)
        assert db.execute("SELECT value FROM session_security_settings WHERE name='session_binding_enabled'").fetchone()==('false',)
        assert db.execute("SELECT value FROM auth_source_default_settings WHERE name='auth_source_default_linuxdo_concurrency'").fetchone()==('27',)
        assert db.execute("SELECT value FROM auth_source_default_settings WHERE name='auth_source_default_oidc_subscriptions'").fetchone()==('',)
        source_logins = json.loads(sql("SELECT COALESCE(json_object_agg(id,last_login_at),'{}') FROM users"))
        def instant(value):
            return datetime.fromisoformat(value).astimezone(timezone.utc) if value else None
        config, created, updated = db.execute(
            'SELECT config,created_at,updated_at FROM error_passthrough_rules WHERE id=?',
            (rule_id,)).fetchone()
        assert json.loads(config) == {
            'name':'fixture disabled rule', 'enabled':False, 'priority':-3,
            'error_codes':[429], 'keywords':[], 'match_mode':'any', 'platforms':['anthropic'],
            'passthrough_code':True, 'response_code':None, 'passthrough_body':True,
            'custom_message':None, 'skip_monitoring':True, 'description':None}
        assert instant(created) == instant('2025-01-01T00:00:00.123456+00:00')
        assert instant(updated) == instant('2025-01-02T00:00:00.654321+00:00')
        assert {user:instant(stamp) for user,stamp in db.execute('SELECT id,last_login_at FROM users')} == {
            user:instant(stamp) for user,stamp in source_logins.items()}
        assert db.execute('SELECT source_id,read_at_us,source_created_at_us FROM announcement_reads WHERE user_id=? AND announcement_id=?',(ordinary_id,notice)).fetchone()==(receipt,1735689600123456,1735689600123457)
        orig,balance,raw=db.execute('SELECT source_id,default_balance,subscriptions FROM legacy_user_creation_defaults').fetchone()
        assert orig==source and balance=='1.12345678' and json.loads(raw)==expected_subs
        grant_fixture.verify(db,sql,source,archived_id,recoverable)
        hold_fixture.verify(db,sql,source,recoverable)
        order_fixture.snapshot(db,source,orders[1])
        pending_fixture.verify(db,source,pending_rows)
        cards_fixture.verify(db,source,card_rows)
        assert db.execute('SELECT source_id,records,amount_sum FROM legacy_wallet_history_manifest').fetchone()==(source,18,'13.87654321')
        assert db.execute('SELECT source_id,records,point_rows,recharge_sum,bonus_sum FROM legacy_point_manifest').fetchone()==(source,18,35,'9.99999999','3.87654322')
        assert db.execute("SELECT amount FROM legacy_wallet_history WHERE action='capture'").fetchone()==('-2.12345678',)
        assert all(x not in db.serialize() for x in (b'private-wallet-key-',b'private-wallet-metadata'))
        assert db.execute('SELECT source_id,source_rows FROM legacy_level_ref_manifest').fetchall()==[(source,2)]
        assert set(db.execute('SELECT tier_id,consumer,owner_id FROM legacy_level_tier_refs'))=={(tier,'announcement',announcement),(tier,'dynamic_group',priced)}
        stamp=db.execute('SELECT created_at FROM user_level_tiers WHERE id=?',(tier,)).fetchone()[0]
        assert datetime.fromisoformat(stamp).astimezone(timezone.utc).replace(tzinfo=None)==datetime.fromisoformat(tier_start)
        assert db.execute('SELECT source_id,source_rows FROM legacy_composite_route_manifest').fetchall()==[(source,int(sql('SELECT count(*) FROM composite_model_routes')))]
        assert db.execute("SELECT enabled,notes FROM composite_model_routes WHERE group_id=? AND public_model='fixture-route' AND deleted_at IS NULL",(access['plan'],)).fetchone()==(0,'synthetic route')
        assert db.execute('SELECT default_validity_days FROM groups WHERE id=?',(priced,)).fetchone()==(91,)
        assert db.execute('SELECT source_id,source_rows FROM legacy_group_override_manifest').fetchall()==[(source,4)]
        assert set(db.execute('SELECT user_id,group_id,rate_units,rpm_override FROM user_group_overrides'))=={(ordinary_id,priced,1234,None),(ordinary_id,other,None,0),(admin_id,priced,0,13),(archived_id,priced,12345,None)}
        assert dingtalk_secret.encode() not in db.serialize()
        assert db.execute("SELECT length(envelope) FROM dingtalk_connect_settings WHERE name='dingtalk_connect_internal_corp_id'").fetchone() == (40,)
        assert db.execute("""SELECT i.identity_id,p.user_id,p.provider_key FROM dingtalk_oauth_identities i
            JOIN profile_identity_sources p USING(identity_id) ORDER BY i.identity_id""").fetchall() == sorted(ding_rows)
        assert db.execute('SELECT source_id,identity_rows FROM legacy_dingtalk_identity_manifest').fetchall() == [(source,len(ding_rows))]
        assert ding_subject.encode() not in db.serialize() and ding_subject.upper().encode() not in db.serialize()
        oidc_ids = json.loads(sql("""SELECT coalesce(json_agg(json_build_array(id,user_id,provider_key)
            ORDER BY id),'[]') FROM auth_identities WHERE provider_type='oidc'"""))
        assert oidc_ids
        assert db.execute("""SELECT i.identity_id,p.user_id,p.provider_key FROM oidc_oauth_identities i
            JOIN profile_identity_sources p USING(identity_id) ORDER BY i.identity_id""").fetchall() == list(map(tuple,oidc_ids))
        assert db.execute('SELECT source_id,identity_rows FROM legacy_oidc_identity_manifest').fetchall() == [(source,len(oidc_ids))]
        wechat_ids = json.loads(sql("""SELECT coalesce(json_agg(json_build_array(id,user_id,provider_key)
            ORDER BY id),'[]') FROM auth_identities WHERE provider_type='wechat'"""))
        wechat_channels = json.loads(sql("""SELECT coalesce(json_agg(json_build_array(id,identity_id,provider_key)
            ORDER BY id),'[]') FROM auth_identity_channels WHERE provider_type='wechat'"""))
        assert wechat_ids and wechat_channels
        assert db.execute("""SELECT i.identity_id,p.user_id,i.provider_key FROM wechat_oauth_identities i
            JOIN profile_identity_sources p USING(identity_id) ORDER BY i.identity_id""").fetchall() == list(map(tuple,wechat_ids))
        assert db.execute("""SELECT channel_id,identity_id,provider_key FROM wechat_oauth_channels
            ORDER BY channel_id""").fetchall() == list(map(tuple,wechat_channels))
        assert db.execute('SELECT source_id,identity_rows,channel_rows FROM legacy_wechat_identity_manifest').fetchall() == [
            (source,len(wechat_ids),len(wechat_channels))]
        assert db.execute('SELECT source_id,source_rows FROM legacy_email_identity_manifest').fetchall()==[(source,3)]
        assert db.execute("SELECT source FROM email_login_identities WHERE identity_id=?",(email_identity,)).fetchone()==('auth_service_dual_write',)
        for identity, binding in zip(oauth_ids, oauth_bindings):
            assert db.execute("SELECT user_id,provider_type,provider_key,provider_subject FROM email_oauth_identities WHERE identity_id=?",(identity,)).fetchone() == binding
            assert json.loads(db.execute("SELECT metadata FROM email_oauth_identities WHERE identity_id=?",(identity,)).fetchone()[0]) == {"display_name":"Fixture Name","email_verified":True}
        assert db.execute("SELECT oauth_source_rows=(SELECT count(*) FROM email_oauth_identities) FROM legacy_email_identity_manifest").fetchone() == (1,)
        receipts = json.loads(sql("""SELECT json_agg(json_build_array(id,user_id,provider_type,grant_reason,
            (extract(epoch FROM granted_at)*1000000)::bigint,(extract(epoch FROM created_at)*1000000)::bigint)
            ORDER BY id) FROM user_provider_default_grants"""))
        assert list(db.execute("SELECT id,user_id,provider_type,grant_reason,granted_us,created_us FROM user_provider_default_grants ORDER BY id"))==list(map(tuple,receipts))
        assert db.execute("SELECT source_id,records FROM legacy_provider_grant_manifest").fetchall()==[(source,len(receipts))]
        assert result['provider_default_grant_records']==len(receipts)
        assert db.execute('SELECT key_hash,enabled,created_by,revoked_us FROM scoped_admin_api_keys WHERE id=?',(scoped_id,)).fetchone()==(scoped_hash,0,admin_id,1735689600123456)
        assert scoped_hash not in json.dumps(result)
        assert db.execute("SELECT value FROM affiliate_reward_settings WHERE name='affiliate_inviter_binding_reward_points'").fetchone()==('1.23456789',)
        assert db.execute("SELECT value FROM affiliate_reward_settings WHERE name='affiliate_rebate_rate'").fetchone()==('12.50000000',)
        assert db.execute("SELECT value FROM affiliate_reward_settings WHERE name='affiliate_rebate_duration_days'").fetchone()==('45',)
        assert db.execute("SELECT value FROM affiliate_reward_settings WHERE name='affiliate_rebate_per_invitee_cap'").fetchone()==('7.50000000',)
        assert db.execute("SELECT source_id,policy_rows,profiles,ledger_rows FROM certified_affiliate_rebate_import").fetchone()==(
            source,3,db.execute("SELECT count(*) FROM user_affiliates").fetchone()[0],
            db.execute("SELECT count(*) FROM user_affiliate_ledger").fetchone()[0])
        templates = dict(db.execute("SELECT name,value FROM notification_email_templates"))
        assert json.loads(templates['notification_email_template:auth.verify_code:zh']) == {
            'subject':'合成 {{site_name}}','html':'<p>{{verification_code}}</p>','updated_at':'2025-01-01T00:00:00Z'}
        assert templates['notification_email_template:ops.alert:en'] == ''
        assert db.execute("SELECT value FROM registration_settings WHERE name='default_platform_quotas'").fetchone() == ('{"openai":{"daily":2.125,"weekly":null}}',)
        assert dict(db.execute("SELECT name,value FROM registration_settings WHERE name IN ('default_user_rpm_limit','default_concurrency')")) == {
            'default_concurrency':'17', 'default_user_rpm_limit':'24'}
        assert 'notification_email_template:auth.verify_code:en' not in templates
        assert db.execute("SELECT enabled,client_id,secret_configured,redirect_url FROM email_oauth_settings WHERE provider='github'").fetchone()==('true','fixture-client',1,None)
        assert db.execute("SELECT enabled,secret_configured,length(secret_envelope) FROM email_oauth_settings WHERE provider='google'").fetchone()==('false',0,40)
        assert b'synthetic-oauth-only' not in db.execute("SELECT secret_envelope FROM email_oauth_settings WHERE provider='github'").fetchone()[0]
        locales = dict(db.execute("SELECT name,value FROM notification_email_locales"))
        assert locales['notification_email_locale:user:fixture'] == 'zh-CN'
        assert locales['notification_email_locale:email:fixture'] == ''
        envelope=db.execute('SELECT envelope FROM email_unsubscribe_secret WHERE singleton=1').fetchone()[0]
        assert len(envelope)==len(unsubscribe_secret)+40 and unsubscribe_secret.encode() not in envelope
        email_history = dict(db.execute("SELECT name,value FROM notification_email_history"))
        assert email_history['notification_email_preference:v2:fixture']==' subscribed '
        assert email_history['notification_email_preference:subscription.expiry_reminder:fixture']=='unsubscribed'
        assert email_history['notification_email_delivery:v2:fixture']==''
        assert email_history['notification_email_delivery:subscription.expiry_reminder:user_subscription:fixture:fixture:1d']=='2025-01-01T00:00:00Z'
        assert db.execute("SELECT host,port,username,from_email,from_name,use_tls FROM smtp_settings").fetchone()==('mail.example.test',465,'mailer','noreply@example.test','Example Mail',1)
        envelope=db.execute("SELECT password_envelope FROM smtp_settings").fetchone()[0]
        assert len(envelope)==len(smtp_secret)+40 and smtp_secret.encode() not in envelope
        for side, owner in [('inviter', ordinary_id), ('invitee', archived_id)]:
            digest_bytes = hashlib.sha256(f'wallet-credit:affiliate_binding_{side}_reward:{archived_id}'.encode()).digest()
            assert db.execute('SELECT h.user_id FROM legacy_wallet_idempotency k JOIN legacy_wallet_history h ON h.id=k.transaction_id WHERE k.digest=?',(digest_bytes,)).fetchone()==(owner,)
        assert db.execute('SELECT count(*) FROM legacy_wallet_idempotency').fetchone()==(result['wallet_history_audit']['records'],)
        assert db.execute('SELECT code,bonus_amount,bonus_validity_days,used_count FROM promo_codes WHERE id=?',(promo_id,)).fetchone()==('CandidatePromo','1.12345678',17,1)
        assert db.execute('SELECT value,used_by,used_us,group_id,expires_us FROM redeem_codes WHERE id=?',(redeem_id,)).fetchone()==('0.12345678',archived_id,1735689600123456,priced,None)
        assert db.execute('SELECT count(*) FROM consumed_redeem_ids WHERE id=?',(redeem_id,)).fetchone()==(1,)
        assert db.execute('SELECT count(*) FROM redeem_wallet_events WHERE source_id=?',(redeem_id,)).fetchone()==(0,)
        assert db.execute('SELECT aff_code,aff_count,aff_quota,aff_frozen_quota,aff_history_quota,aff_rebate_rate_percent,aff_code_custom,regeneration_period_us,aff_code_regeneration_count FROM user_affiliates WHERE user_id=?',(ordinary_id,)).fetchone()==('SyntheticOwner',1,'1.12345678','0.00000001','2.34567891','12.34',1,1735689600000000,2)
        assert db.execute('SELECT inviter_id,inviter_bound_us,binding_reward_version FROM user_affiliates WHERE user_id=?',(archived_id,)).fetchone()==(ordinary_id,None,0)
        assert db.execute('SELECT status,created_by,inviter_points,invitee_points,eligible_relations,processed_relations,inviter_grants,inviter_points_granted,started_us,completed_us FROM affiliate_reward_backfill_runs WHERE id=?',(active_run,)).fetchone()==('running',admin_id,'1.23456789','0.00000001',3,1,1,'1.23456789',1735689600123456,None)
        assert db.execute('SELECT status,created_by,error_message,completed_us FROM affiliate_reward_backfill_runs WHERE id=?',(failed_run,)).fetchone()==('failed',None,'synthetic batch error',1735689600123457)
        assert db.execute('SELECT source_order_id,source_user_id,amount,frozen_until_us,reserved_reversal_amount,reversed_amount,balance_after FROM user_affiliate_ledger WHERE id=?',(rebate_id,)).fetchone()==(orders[1],archived_id,'1.23456789',1735689600123456,'0.00000001','0.11111111',None)
        assert db.execute('SELECT source_order_id,frozen_until_us,balance_after,aff_quota_after,aff_frozen_quota_after,aff_history_quota_after FROM user_affiliate_ledger WHERE id=?',(transfer_id,)).fetchone()==(None,None,'2.00000001','0.00000000','0.00000001','3.14159265')
        assert db.execute('SELECT user_id,bonus_amount,used_us FROM promo_code_usages WHERE promo_code_id=?',(promo_id,)).fetchone()==(archived_id,'0.11111111',1735689600123456)
        assert set(db.execute('SELECT subject,user_id,identity_id,verified_at FROM email_login_identities'))=={('prior@example.test',ordinary_id,email_identity,None),*((u['email'],u['id'],u['identity_id'],None) for u in recoverable)}
        assert set(db.execute('SELECT user_id,'+buckets+' FROM wallet_balances'))==wallets
        assert db.execute('SELECT count(*) FROM auth_sessions').fetchone()==(0,)
        assert db.execute('SELECT count(*) FROM totp_logins').fetchone()==(0,)
        assert db.execute("SELECT id FROM users WHERE role='admin'").fetchall()==[(admin_id,)]
        assert db.execute('SELECT count(*) FROM legacy_user_stage').fetchone()==(0,)
        assert db.execute('SELECT records,tokens,base_e10,paid_e10 FROM legacy_usage_manifest').fetchone()==(6,'20','1','1050000000000')
        assert db.execute('SELECT records FROM legacy_admin_usage_manifest').fetchone()==(6,)
        for table in ('message_calls','wallet_usage_debits'):
            assert db.execute(f'SELECT count(*) FROM {table}').fetchone()==(0,)
        assert all(secret.encode() not in db.serialize() for _,secret in keys['rows'].values())
        assert marker.encode() not in db.serialize()
    assert 'already exists' in invoke(1,*command,'--include-admins',settings=env)
    repeat=target.parent/'panel-candidate-repeat'
    rebuilt=invoke(0,'build-candidate',target,source,repeat,'--include-admins',settings=env)
    assert rebuilt['pending_subscription_audit']==result['pending_subscription_audit']
    assert rebuilt['reset_card_audit']==result['reset_card_audit']
    assert rebuilt['reset_replay_audit']==result['reset_replay_audit']
    assert rebuilt['admin_weekly_replay_audit']==result['admin_weekly_replay_audit']
    assert rebuilt['admin_issue_replay_audit']==result['admin_issue_replay_audit']
    assert rebuilt['admin_balance_replay_audit']==result['admin_balance_replay_audit']
    assert rebuilt['admin_extend_replay_audit']==result['admin_extend_replay_audit']
    assert rebuilt['scoped_admin_replay_audit']==result['scoped_admin_replay_audit']
    assert rebuilt['admin_bulk_action_replay_audit']==result['admin_bulk_action_replay_audit']
    assert rebuilt['payment_config_audit']==payment_config.AUDIT
    for report in (preview, result, rebuilt):
        assert report['security_settings_audit']['two_factor_policy']==dict(source_rows=2,totp_enabled=True,step_up_enabled=False)
    for report in [preview,result,rebuilt,off_report]:
        assert report['verified_personal_keys'] == int(sql("SELECT count(*) FROM api_keys"))
        assert report['verified_totp_bindings'] == int(sql("SELECT count(*) FROM users WHERE totp_enabled"))
        assert all(s not in json.dumps(report) for s in [payment_config.PK,payment_config.MARKER,test_output,fingerprint_model,search_key])
    for path in [target,dbfile,repeat/'data/easyapi.sqlite',off/'data/easyapi.sqlite']:
        assert fingerprint_model.encode() not in path.read_bytes()
        assert test_output.encode() not in path.read_bytes()
        assert payment_config.MARKER.encode() not in path.read_bytes()
        assert search_key.encode() not in path.read_bytes()
    assert rebuilt['voice_charge_audit'] == baseline_voice
    for filename in [dbfile, repeat/'data/easyapi.sqlite']:
        root_key = (filename.parents[1]/'secrets/session-key').read_bytes()
        prk = hmac.digest(bytes(32), root_key, 'sha256')
        index = hmac.digest(prk, b'EasyApi/key-index/v1\x01', 'sha256')
        def voice_tag(value):
            return hmac.digest(index, b'grok-voice/billing/v1\x00' + value.encode(), 'sha256')
        with sqlite3.connect(filename.as_uri()+'?mode=ro', uri=True) as db:
            assert db.execute('SELECT account_id,enabled FROM pending_scheduled_test_plans WHERE id=?',(test_plan,)).fetchone()==(profit_owner,0)
            assert db.execute('SELECT plan_id,latency_ms FROM pending_scheduled_test_results WHERE id=?',(test_result,)).fetchone()==(test_plan,123)
            assert db.execute('SELECT count(*) FROM scheduled_test_plans WHERE id=?',(test_plan,)).fetchone()==(0,)
            search_row = db.execute("SELECT kind,quota_limit,key_envelope FROM web_search_providers").fetchone()
            assert search_row[:2] == ('brave', 11) and search_key.encode() not in search_row[2]
            meta = db.execute('SELECT envelope FROM backup_records WHERE id=?',('feedba01',)).fetchone()[0]
            assert b'fixture/catalog.gz' not in meta
            assert db.execute('SELECT archive_checkpoint,last_minute FROM backup_schedule_runtime WHERE singleton=1').fetchone() == ('2026-10-31', None)
            backup_schedule = json.loads(db.execute('SELECT config FROM backup_schedule WHERE singleton=1').fetchone()[0])
            assert backup_schedule == dict(enabled=False, cron_expr='15 2 * * *', retain_days=9, retain_count=6)
            assert db.execute('SELECT source_account_id,account_id FROM model_fingerprint_runs WHERE id=?',
                              (fingerprint_run,)).fetchone() == (profit_owner,None)
            assert db.execute('SELECT account_id,user_id,enabled FROM model_fingerprint_schedules WHERE source_account_id=?',
                              (profit_owner,)).fetchone() == (None,admin_id,0)
            general_tag=hmac.digest(index,b'usage-billing/request/v1\x00'+general_id.encode(),'sha256')
            protected_fp=hmac.digest(index,b'usage-billing/legacy-fingerprint/v1\x00'+general_fp.encode(),'sha256')
            general=db.execute("SELECT key_id,source_row_id,live_us,archive_created_us,archived_us FROM usage_billing_keys WHERE request_tag=? AND fingerprint=?",
                               (general_tag,protected_fp)).fetchall()
            assert set(general)=={(voice_key,general_live_id,1704067200000000,1704153600000000,1735689600000000),
                                  (other_key,None,None,1706745600000000,1738368000000000)}
            reconciled=db.execute("SELECT identities,live_rows,archived_rows FROM legacy_usage_billing_manifest").fetchone()
            billing_keys = result["usage_billing_key_audit"]
            assert tuple(billing_keys[k] for k in ("identities", "live", "cold")) == reconciled
            live_usage = billing_keys["live_usage"]
            states = ("current_only", "archive_only", "current_and_archive", "no_observed_key", "invalid_call_identity")
            assert sum(live_usage[k] for k in states) == int(sql("SELECT count(*) FROM usage_logs WHERE request_type=5"))
            # The pinned source has a unique index for request ID and API key.
            assert live_usage["repeated_usage_identities"] == live_usage["excess_usage_rows"] == 0
            assert reconciled==(result['linked_rows']['usage_billing_identities'],
                                int(sql('SELECT count(*) FROM usage_billing_dedup')),int(sql('SELECT count(*) FROM usage_billing_dedup_archive')))
            restored = set(db.execute('SELECT key_id,request_tag,mode,has_usage,has_live_debit,has_archived_debit FROM legacy_grok_voice_charges'))
            assert restored == {(voice_key, voice_tag(voice_id), 'http', 0, 1, 1),
                                (other_key, voice_tag(voice_id), 'http', 0, 0, 1),
                                (voice_key, voice_tag(rt_id), 'realtime', 0, 0, 1)}
            fp = hmac.digest(index, b'grok-voice/legacy-fingerprint/v1\x00fixture-money-fingerprint', 'sha256')
            assert set(db.execute('SELECT DISTINCT fingerprint_tag FROM legacy_grok_voice_charges')) == {(fp,)}
        catalog=filename.read_bytes()
        assert all(marker not in catalog for marker in [b'fixture-money-fingerprint',general_id.encode(),general_fp.encode()])
        del catalog
    assert rebuilt['usage_audit']==result['usage_audit'] and rebuilt['payment_order_audit']==result['payment_order_audit']
    assert (repeat/'secrets/session-key').read_bytes()!=key.read_bytes()
    with sqlite3.connect((repeat/'data/easyapi.sqlite').as_uri()+'?mode=ro',uri=True) as db:
        verify_install_receipts(db)
        payment_config.verify_instances(db,sql)
        order_fixture.snapshot(db,source,orders[1])
        pending_fixture.verify(db,source,pending_rows)
        cards_fixture.verify(db,source,card_rows)
    def snapshot(file):
        with sqlite3.connect(file.as_uri()+'?mode=ro',uri=True) as db:
            return [db.execute(q).fetchall() for q in (
                'SELECT * FROM legacy_usage_manifest', 'SELECT id,doc,admin_doc,source_account_platform FROM legacy_usage_history ORDER BY id',
                'SELECT * FROM promo_codes ORDER BY id','SELECT * FROM promo_code_usages ORDER BY id',
                'SELECT * FROM redeem_codes ORDER BY id',
                'SELECT * FROM email_oauth_identities ORDER BY identity_id',
                'SELECT identity_id,provider_key FROM wechat_oauth_identities ORDER BY identity_id',
                'SELECT channel_id,identity_id,provider_key FROM wechat_oauth_channels ORDER BY channel_id',
                'SELECT identity_id FROM oidc_oauth_identities ORDER BY identity_id',
                'SELECT * FROM legacy_oidc_identity_manifest',
                'SELECT identity_id FROM dingtalk_oauth_identities ORDER BY identity_id',
                'SELECT * FROM legacy_dingtalk_identity_manifest',
                'SELECT * FROM legacy_wechat_identity_manifest',
                'SELECT * FROM user_affiliates ORDER BY user_id',
                'SELECT * FROM user_affiliate_ledger ORDER BY id',
                'SELECT * FROM certified_affiliate_rebate_import',
                'SELECT * FROM affiliate_reward_backfill_runs ORDER BY id',
                'SELECT * FROM legacy_wallet_idempotency ORDER BY transaction_id',
                'SELECT * FROM usage_cost_events ORDER BY id', 'SELECT * FROM wallet_usage_debits ORDER BY key_id,request_tag',
                'SELECT id,user_id,quota_used,usage_5h,usage_1d,usage_7d FROM personal_keys ORDER BY id',
                'SELECT user_id,'+buckets+' FROM wallet_balances ORDER BY user_id',
                'SELECT * FROM legacy_error_manifest','SELECT * FROM user_error_events ORDER BY id','SELECT * FROM legacy_admin_usage_manifest',
                'SELECT * FROM legacy_wallet_history ORDER BY id','SELECT * FROM legacy_wallet_history_manifest',
                'SELECT * FROM legacy_point_details ORDER BY id','SELECT * FROM legacy_point_manifest','SELECT * FROM wallet_bonus_grants ORDER BY id',
                'SELECT * FROM legacy_grant_openings ORDER BY user_id','SELECT * FROM legacy_grant_manifest','SELECT * FROM wallet_recharge_policy',
                'SELECT * FROM legacy_wallet_holds ORDER BY id','SELECT * FROM legacy_hold_allocations ORDER BY id','SELECT * FROM legacy_payment_refunds ORDER BY id',
                'SELECT * FROM legacy_hold_openings ORDER BY user_id','SELECT * FROM legacy_hold_grant_differences ORDER BY grant_id','SELECT * FROM legacy_hold_manifest', 'SELECT * FROM certified_payment_config','SELECT * FROM legacy_user_creation_defaults')]
    first=snapshot(dbfile)
    for copy in [dbfile,repeat/'data/easyapi.sqlite']:
        with sqlite3.connect(copy.as_uri()+'?mode=ro',uri=True) as db:
            assert not db.execute('PRAGMA foreign_key_check').fetchall()
            assert {uid for uid, in db.execute('SELECT id FROM users')} == {w[0] for w in wallets}
            verify_profit(db)
            verify_platform_quotas(db)
            verify_passkey_archive(db)
            refunds = db.execute('SELECT count(*) FROM legacy_payment_refunds').fetchone()[0]
            saved, exposed = db.execute("""
                SELECT count(*),count(*) FILTER (WHERE instr(envelope,cast('fixture-private-' AS blob))>0)
                FROM refund_recovery_records""").fetchone()
            assert (saved, exposed) == (refunds, 0)
            verify_grants(db)
    print('PASS: all twelve PG MCP grant fields reconciled twice in independent candidates',flush=True)
    # Slots 2 and 3 contain promo codes and their redemption records.
    for rows, table in zip(first[2:4], ('promo_codes', 'promo_code_usages'), strict=True):
        assert len(rows) == int(sql(f'SELECT count(*) FROM {table}')), table
    second = snapshot(repeat/'data/easyapi.sqlite')
    for index, (left, right) in enumerate(zip(first, second, strict=True)):
        assert left == right, f'candidate snapshot mismatch at query {index}'
    assert before==(digest(),source_digest())
    archive_branch=archive_fixture.build(sql,invoke,target,source,env,ordinary_id,source_digest)
    expected_terms=admin_subs.source_rows(sql)

    image = (docker('image','inspect','--format','{{.Id}}',candidate_image).stdout.strip() if candidate_image
             else docker('build','-q',str(root)).stdout.strip().splitlines()[-1])
    print('Candidate Docker image',image,flush=True)
    tag='easyapi-candidate-'+secrets.token_hex(6)
    data,secrets_vol=tag+'-data',tag+'-key'
    mounts=['-v',data+':/data','-v',secrets_vol+':/secrets:ro']
    def clean(*args):
        subprocess.run(['docker',*args],capture_output=True,check=False)
    def start(name, directory, key_file='session-key'):
        webauthn = ['-e','WEBAUTHN_ENABLED=true','-e','WEBAUTHN_RP_ID=localhost',
                    '-e','WEBAUTHN_RP_ORIGINS=http://localhost'] if name == tag else []
        probe_hosts = ['--add-host','ip-api.com:192.0.2.1','--add-host','api64.ipify.org:192.0.2.2'] if proxy_go_test else []
        # Compare the same historical rows before and after restore, independent of wall-clock age.
        docker('run','-d','--name',name,'-e','DASHBOARD_AGGREGATION_ENABLED=false','--read-only','--cap-drop=ALL','--security-opt','no-new-privileges',
               '-p','127.0.0.1::8080',*probe_hosts,*webauthn,*mounts,'-e','EASYAPI_SIGNING_KEY_FILE=/secrets/'+key_file,'-e','EASYAPI_PAID_MESSAGES=1','-e','EASYAPI_DATA_DIR='+directory,image)
        return ready(name)
    def ready(name):
        addr=docker('port',name,'8080/tcp').stdout.strip()
        assert addr.startswith('127.0.0.1:')
        def call(route,status,body=None,token=None,*,method=None,idempotency_key=None,replayed=None):
            client=http.client.HTTPConnection(addr, timeout=30)
            headers={'Content-Type':'application/json'}
            if token: headers['Authorization']='Bearer '+token
            if idempotency_key: headers['Idempotency-Key']=idempotency_key
            try:
                client.request(method or ('GET' if body is None else 'POST'),route,None if body is None else json.dumps(body),headers)
                res=client.getresponse()
                assert res.status==status, f'{route.partition("?")[0]}: expected {status}, received {res.status}'
                if replayed is not None:
                    assert res.getheader('X-Idempotency-Replayed') == ('true' if replayed else None)
                if res.getheader('Content-Type','').startswith('text/html'):
                    return res.read().decode()
                payload=res.read()
                if status==404 and not payload:
                    return None
                return json.loads(payload,parse_float=Decimal)
            finally:
                client.close()
        for _ in range(100):
            try:
                if call('/health',200)=={'status':'ok'}: return call
            except (OSError,http.client.HTTPException): pass
            time.sleep(.15)
        raise RuntimeError('candidate HTTP health check timed out')

    def admin_login(call, barrier, *, fresh=False, ui=None):
        login='/api/v1/auth/login'
        prompt=call(login,200,{'email':'reused@example.test','password':passwords['admin']})['data']
        assert prompt['requires_2fa'] and 'access_token' not in prompt
        time.sleep(max(0,(barrier+1)*30-time.time()+.1))
        step=int(time.time())//30
        raw=hmac.digest(seed,step.to_bytes(8,'big'),'sha1')
        offset=raw[-1]&15
        code=f'{(int.from_bytes(raw[offset:offset+4],"big") & 0x7fffffff)%1000000:06}'
        admin=call(login+'/2fa',200,{'temp_token':prompt['temp_token'],'totp_code':code})['data']['access_token']
        route='/api/v1/admin/compliance'
        status=call(route,200,token=admin)['data']
        assert status['required'] is fresh
        if fresh:
            assert 'acknowledgement' not in status
            assert call('/api/v1/admin/payment/orders',423,token=admin)['code']=='ADMIN_COMPLIANCE_ACK_REQUIRED'
            assert call(route+'/accept',400,{'phrase':'wrong'},admin)['reason']=='ADMIN_COMPLIANCE_INVALID_PHRASE'
            if ui:
                name,width=ui
                base='http://'+docker('port',name,'8080/tcp').stdout.strip()
                who=call('/api/v1/auth/me',200,token=admin)['data']
                subprocess.run(['node',root/'scripts/check-admin-compliance.cjs'],text=True,check=True,timeout=60,
                    input=json.dumps(dict(base=base,token=admin,user={k:who[k] for k in ('id','email','role')},width=width)))
            else:
                call(route+'/accept',200,{'phrase':status['ack_phrase_en'],'language':'en'},admin)
        receipt=call(route,200,token=admin)['data']['acknowledgement']
        assert receipt['admin_user_id']==admin_id and receipt['version']==status['version']
        return admin,step

    def verify_key_usage(call, member, administrator):
        days = 30
        daily = call(f'/api/v1/user/api-keys/{orig_key}/usage/daily?days={days}&timezone=UTC',
                     200, token=member)['data']
        today = sql("SELECT (now() AT TIME ZONE 'UTC')::date")
        first = sql(f"SELECT date '{today}' - {days - 1}")
        assert (daily['days'], daily['start_date'], daily['end_date']) == (days, first, today)
        rows = sql(f"""SELECT (created_at AT TIME ZONE 'Asia/Shanghai')::date, count(*),
                     sum(input_tokens), sum(output_tokens), sum(cache_read_tokens),
                     sum(cache_creation_tokens), sum(total_cost), sum(actual_cost)
                 FROM usage_logs WHERE user_id='{ordinary_id}' AND api_key_id='{orig_key}'
                 AND created_at >= date '{first}' AT TIME ZONE 'UTC'
                 AND created_at < (date '{today}' + 1)::timestamp AT TIME ZONE 'UTC'
                 GROUP BY 1 ORDER BY 1""")
        expected = []
        for line in rows.splitlines():
            date, requests, inputs, outputs, reads, writes, cost, paid = line.split('|')
            expected.append(dict(date=date, requests=int(requests), input_tokens=int(inputs),
                                 output_tokens=int(outputs), cache_read_tokens=int(reads),
                                 cache_write_tokens=int(writes),
                                 total_tokens=sum(map(int, (inputs, outputs, reads, writes))),
                                 cost=Decimal(cost), actual_cost=Decimal(paid)))
        assert sum(row['requests'] for row in expected) == 4
        assert sum(row['cost'] for row in expected) == Decimal('0.0000000001')
        assert daily['items'] == expected
        call(f'/api/v1/user/api-keys/{orig_key}/usage/daily', 403, token=administrator)

    def group_stats(call, admin, ids):
        return {gid:call('/api/v1/admin/groups/'+gid+'/stats',200,token=admin)['data'] for gid in ids}

    def pg_group_stats():
        source_stats=json.loads(sql("""SELECT json_agg(row_to_json(s)) FROM (
            SELECT g.id,k.total_api_keys,k.active_api_keys,h.total_requests,h.total_cost
            FROM groups g CROSS JOIN LATERAL (
              SELECT count(*) total_api_keys,count(*) FILTER (WHERE status='active') active_api_keys
              FROM api_keys WHERE group_id=g.id AND deleted_at IS NULL
            ) k CROSS JOIN LATERAL (
              SELECT count(*) total_requests,coalesce(sum(total_cost),0) total_cost
              FROM usage_logs WHERE group_id=g.id
            ) h WHERE g.deleted_at IS NULL) s"""),parse_float=Decimal)
        assert any(row['total_requests'] and row['total_cost'] for row in source_stats)
        return {row.pop('id'):row for row in source_stats}

    def verify_redeem(call, admin, member):
        used=call('/api/v1/redeem',409,{'code':'FixtureRedeem'},member)
        assert used['reason']=='REDEEM_CODE_USED'
        path='/api/v1/admin/redeem-codes'
        detail=call(f'{path}/{redeem_id}',200,token=admin)['data']
        page=call(path+'?type=balance&status=used&search=FixtureRedeem',200,token=admin)['data']
        assert page['total']==1
        row,=page['items']
        for item in (detail,row):
            assert item['id']==redeem_id and item['used_by']==archived_id and item['group_id']==priced
            assert item['code']=='FixtureRedeem' and item['type']=='balance' and item['status']=='used'
            assert item['value']==Decimal('0.12345678') and item['notes']=='synthetic'
            assert item['used_at']=='2025-01-01T00:00:00.123456Z' and 'expires_at' not in item
            assert 'user' not in item
        assert 'group' not in detail and row['group']['id']==priced
        unused=call(f'{path}/{unused_voucher}',200,token=admin)['data']
        assert unused['status']=='unused' and unused['used_by'] is None
        assert unused['value']==Decimal('0.00000001')

    def verify(call, barrier, *, fresh=False):
        def url64(raw):
            return base64.urlsafe_b64encode(raw).decode().rstrip('=')
        payload=url64(json.dumps(dict(email='archive@example.test',event='balance.low',exp=int(time.time())+3600)).encode())
        signature=url64(hmac.digest(unsubscribe_secret.encode(),payload.encode(),'sha256'))
        page=call('/api/v1/settings/email-unsubscribe?token='+payload+'.'+signature,200)
        assert '<strong>archive@example.test</strong>' in page and '<strong>balance.low</strong>' in page
        public = call('/api/v1/settings/public',200)['data']
        assert public['turnstile_enabled'] is False and public['turnstile_site_key']=='synthetic-site'
        assert public['tencent_captcha_region']=='intl' and public['aliyun_captcha_region']=='sgp'
        assert all(k not in public for k in ('turnstile_secret_key','turnstile_secret_key_configured','aliyun_captcha_access_key_id'))
        assert public['dingtalk_oauth_enabled'] is False
        assert 'dingtalk_connect_client_id' not in public and 'dingtalk_connect_client_secret' not in public
        assert public['oidc_oauth_enabled'] and public['oidc_oauth_provider_name']=='Example Identity'
        assert tuple(public[k] for k in notice_keys) == (True,Decimal(notice_source[1]),notice_source[2])
        assert not call('/setup/status',200)['data']['needs_setup']
        call('/setup/install',403,{'admin':{'email':'extra@example.test','password':secrets.token_hex(20)}})
        login='/api/v1/auth/login'
        call(login,401,{'email':'reused@example.test','password':passwords['archived']})
        call(login,403,{'email':'disabled@example.test','password':passwords['disabled']})
        normal=call(login,200,{'email':'normal@example.test','password':passwords['normal']})['data']['access_token']
        assert call('/api/v1/usage-guide',200,token=normal)['data']=={'content_md':'# Migrated guide\n\nOriginal Markdown.','updated_at':'2025-05-14T07:16:17Z'}
        admin,step=admin_login(call,barrier,fresh=fresh)
        balance_path = '/api/v1/admin/users/'+ordinary_id+'/balance'
        history_path = balance_path+'-history'
        old_total = call(history_path,200,token=admin)['data']['total']
        adjustment = {'operation':'add','balance':1.25}
        replay = call(balance_path,200,adjustment,admin,idempotency_key='fixture-adjust-success',replayed=True)
        assert replay['data'] == balance_snapshot
        assert call(balance_path,409,{**adjustment,'balance':2},admin,idempotency_key='fixture-adjust-success')['reason']=='IDEMPOTENCY_KEY_CONFLICT'
        for label,status,reason in [('invalid',503,'IDEMPOTENCY_STORE_UNAVAILABLE'),('busy',409,'IDEMPOTENCY_IN_PROGRESS'),('backoff',409,'IDEMPOTENCY_RETRY_BACKOFF')]:
            assert call(balance_path,status,adjustment,admin,idempotency_key='fixture-adjust-'+label)['reason']==reason
        assert call(history_path,200,token=admin)['data']['total']==old_total
        for path, key, version, confirmation in install_http:
            payload = {'version': version} if version is not None else {}
            reply = call(path, 200 if confirmation else 503, payload, admin, idempotency_key=key)
            if confirmation:
                assert reply['data'] == confirmation
            else:
                assert reply['reason'] == 'IDEMPOTENCY_STORE_UNAVAILABLE'
        changed = call('/api/v1/admin/system/rollback', 409, {'version': '0.0.8'}, admin, idempotency_key='install-version')
        assert changed['reason'] == 'IDEMPOTENCY_KEY_CONFLICT'
        cleanup_path = '/api/v1/admin/usage/cleanup-tasks'
        original_total = call(cleanup_path,200,token=admin)['data']['total']
        for _ in range(2):
            replay = call(cleanup_path,200,cleanup_input,admin,idempotency_key='fixture-cleanup-confirmation')
            assert replay['data'] == cleanup_confirmation
        conflict = call(cleanup_path,409,{**cleanup_input,'model':'changed'},admin,idempotency_key='fixture-cleanup-confirmation')
        assert conflict['reason'] == 'IDEMPOTENCY_KEY_CONFLICT'
        for state,reason in [('processing','IDEMPOTENCY_IN_PROGRESS'),('failed_retryable','IDEMPOTENCY_RETRY_BACKOFF')]:
            reply = call(cleanup_path,409,cleanup_input,admin,idempotency_key=f'fixture-cleanup-{state}')
            assert reply['reason'] == reason
        assert call(cleanup_path,200,token=admin)['data']['total'] == original_total
        if fresh:
            adopted = call(cleanup_path,200,retry_input,admin,idempotency_key='fixture-cleanup-adopt')['data']
            assert adopted['id'] != cleanup_id and adopted['status'] == 'pending'
            assert call(cleanup_path,200,retry_input,admin,idempotency_key='fixture-cleanup-adopt')['data'] == adopted
            assert call(cleanup_path,200,token=admin)['data']['total'] == original_total+1
        assert public[quota_enabled] is True and quota_emails not in public
        assert expiry_switch not in public
        assert call('/api/v1/admin/settings',200,token=admin)['data'][expiry_switch] is True
        assert call('/api/v1/admin/settings',200,token=admin)['data'][quota_emails]==quota_recipients
        audit_path='/api/v1/admin/audit-logs'
        call(f'{audit_path}/{audit_id}',403,token=normal)
        audit_page=call(f'{audit_path}?action=fixture.audit_read&success=true&method=get',200,token=admin)['data']
        assert audit_page['total']==1 and audit_page['items'][0]['id']==audit_id
        assert 'request_body' not in audit_page['items'][0]
        entry=call(f'{audit_path}/{audit_id}',200,token=admin)['data']
        assert entry['actor_user_id']==admin_id and entry['created_at']=='2025-01-01T00:00:00.123456Z'
        assert json.loads(entry['request_body'])=={'test':'***'} and entry['extra']=={'source':'fixture'}
        scoped_list=call('/api/v1/admin/settings/admin-api-keys',200,token=admin)['data']
        scoped_item=next(item for item in scoped_list['items'] if item['id']==scoped_id)
        assert scoped_item['policy']['global_permissions']==['promo.read'] and scoped_item['allowed_ips']==['192.0.2.1']
        assert scoped_item['revoked_at']=='2025-01-01T00:00:00.123456Z' and not scoped_item['enabled']
        assert scoped_hash not in json.dumps(scoped_list)
        usage_page=call(f'/api/v1/admin/promo-codes/{promo_id}/usages',200,token=admin)['data']
        assert usage_page['total']==1 and len(usage_page['items'])==1
        promo_usage=usage_page['items'][0]
        assert promo_usage['user_id']==archived_id and 'user' not in promo_usage
        assert promo_usage['bonus_amount']==Decimal('0.11111111') and promo_usage['used_at']=='2025-01-01T00:00:00.123456Z'
        search = call('/api/v1/admin/settings/web-search-emulation',200,token=admin)['data']
        assert search['enabled'] is False and len(search['providers']) == 1
        assert search['providers'][0]['api_key_configured'] and search['providers'][0]['api_key'] == search_key
        captcha_settings=call('/api/v1/admin/settings',200,token=admin)['data']
        assert captcha_settings['dingtalk_connect_corp_restriction_policy'] == 'none'
        assert captcha_settings['dingtalk_connect_sync_display_name'] is False
        assert captcha_settings['dingtalk_connect_client_secret_configured'] is True
        assert 'dingtalk_connect_client_secret' not in captcha_settings and dingtalk_secret not in json.dumps(result)
        assert captcha_settings['smtp_from_email']=='noreply@example.test'
        assert captcha_settings['smtp_password_configured'] and 'smtp_password' not in captcha_settings
        assert captcha_settings['github_oauth_client_secret_configured'] and 'github_oauth_client_secret' not in captcha_settings
        assert 'smtp_username' not in public and smtp_secret not in json.dumps(result)
        assert captcha_settings['audit_log_retention_days']==0 and 'audit_log_retention_days' not in public
        assert captcha_settings['session_binding_enabled'] is False and 'session_binding_enabled' not in public
        assert public['totp_enabled'] is True and captcha_settings['step_up_enabled'] is False
        assert captcha_settings['totp_encryption_key_configured'] is False
        assert 'totp_encryption_key_configured' not in public
        saved = call('/api/v1/admin/settings',200,{'totp_enabled':True},admin,method='PUT')['data']
        assert saved['totp_enabled'] is True and saved['totp_encryption_key_configured'] is False
        assert captcha_settings['api_key_acl_trust_forwarded_ip'] is False
        assert captcha_settings['forwarded_client_ip_headers']==['X-Cdn-Ip','True-Client-Ip']
        assert 'api_key_acl_trust_forwarded_ip' not in public and 'forwarded_client_ip_headers' not in public
        assert captcha_settings['auth_source_default_email_balance']==Decimal('1.12345678')
        assert captcha_settings['auth_source_default_email_grant_on_first_bind'] is True
        assert captcha_settings['auth_source_default_email_platform_quotas']=={'openai':{'daily':None,'weekly':0,'monthly':None}}
        assert 'auth_source_default_linuxdo_concurrency' not in captcha_settings
        assert 'auth_source_default_email_balance' not in public
        assert captcha_settings['bonus_balance_default_validity_days']==117
        assert captcha_settings['affiliate_transfer_validity_days']==54
        assert captcha_settings['affiliate_admin_recharge_enabled'] is True
        assert 'affiliate_transfer_validity_days' not in public and 'affiliate_admin_recharge_enabled' not in public
        assert 'bonus_balance_default_validity_days' not in public
        assert public['force_email_on_third_party_signup'] is True
        assert public['registration_enabled'] is False
        assert public['password_reset_enabled'] is True
        assert public['registration_email_suffix_whitelist']==['@example.test','*.edu.test']
        assert captcha_settings['force_email_on_third_party_signup'] is True
        assert captcha_settings['auth_source_default_oidc_subscriptions']==[]
        assert captcha_settings['turnstile_secret_key_configured'] is True
        assert captcha_settings['tencent_captcha_cloud_secret_key_configured'] is False
        assert captcha_settings['aliyun_captcha_access_key_id']==captcha_admin_id
        assert 'turnstile_secret_key' not in captcha_settings
        check_level_profiles(sql, call, normal, admin, ordinary_id, admin_id)
        print('PASS: migrated level rules, tiers and rolling spend match PostgreSQL on ' +
              ('candidate' if fresh else 'restore'), flush=True)
        rate_summary=call(f'/api/v1/admin/groups/{priced}/dynamic-rate-usage',200,token=admin)['data']
        assert [row['status'] for row in rate_summary]==['active','legacy']
        assert all(row['personal_quota_amount']==10 and row['discount_coefficient']==Decimal('0.75')
                   and row['shared_used_amount']==0 and row['shared_remaining_amount'] is None for row in rate_summary)
        print('PASS: migrated dynamic rate rules preserve legacy levels on '+('candidate' if fresh else 'restore'),flush=True)
        expected = pg_group_stats() if fresh else before_backup_stats
        observed = group_stats(call, admin, expected)
        summary=call('/api/v1/admin/groups/usage-summary',200,token=admin)['data']
        source_rows=json.loads(sql("""SELECT json_agg(row_to_json(s) ORDER BY group_id) FROM (
            SELECT g.id group_id,coalesce(sum(u.actual_cost),0)+coalesce((
                SELECT sum(actual_cost) FROM usage_group_daily_rollups WHERE group_id=g.id AND bucket_date<'2001-01-02'),0) total_cost,
                coalesce(sum(u.actual_cost) FILTER (WHERE u.created_at>=b.today),0) today_cost,
                coalesce(sum(u.actual_cost) FILTER (WHERE u.created_at>=b.today-interval '24 hours' AND u.created_at<b.today),0) yesterday_cost
            FROM groups g CROSS JOIN (SELECT date_trunc('day',now() AT TIME ZONE 'Asia/Shanghai') AT TIME ZONE 'Asia/Shanghai' today) b
            LEFT JOIN usage_logs u ON u.group_id=g.id AND u.created_at>='2001-01-02T00:00:00+08'
            GROUP BY g.id) s"""),parse_float=Decimal)
        assert summary==source_rows
        for gid, fields in expected.items():
            assert observed[gid] == fields, (gid, fields, observed[gid])
        print('PASS: group statistics match PostgreSQL' if fresh else 'PASS: group statistics match the pre-backup snapshot',flush=True)
        verify_key_usage(call, normal, admin)
        print('PASS: migrated daily key usage matches PostgreSQL dates, tokens and exact costs on ' +
              ('candidate' if fresh else 'restore'), flush=True)
        assert call('/api/v1/admin/settings/panel-rate-limit',200,token=admin)['data']==rate_settings
        member_notices=call('/api/v1/announcements',200,token=normal)['data']
        assert next(row for row in member_notices if row['id']==notice)['read_at']=='2025-01-01T00:00:00.123456Z'
        assert notice not in {row['id'] for row in call('/api/v1/announcements?unread_only=true',200,token=normal)['data']}
        assert notice in {row['id'] for row in call('/api/v1/announcements?unread_only=true',200,token=admin)['data']}
        assert call('/api/v1/user/profile',200,token=normal)['data']['avatar_url']=='data:image/png;base64,YWJj'
        member_profile = call('/api/v1/user/profile',200,token=normal)['data']
        binding = member_profile['identities']['email']
        assert binding == member_profile['auth_bindings']['email'] == member_profile['identity_bindings']['email']
        assert member_profile['email_bound'] and binding['bound_count']==2
        assert binding['display_name']=='normal@example.test' and binding['subject_hint']=='n***l@example.test'
        assert binding['verified_at']
        admin_profile=call('/api/v1/auth/me',200,token=admin)['data']
        assert admin_profile['avatar_url']=='https://avatar.example.test/admin'
        assert admin_profile['avatar_source']==admin_profile['profile_sources']['avatar']=={'provider':'oidc','source':'oidc'}
        oidc_binding = admin_profile['identities']['oidc']
        assert admin_profile['oidc_bound'] and oidc_binding['bound_count'] == 1
        assert oidc_binding == admin_profile['auth_bindings']['oidc'] == admin_profile['identity_bindings']['oidc']
        assert oidc_binding['provider_key'] == 'fixture' and oidc_binding['verified_at']
        assert oidc_binding['subject_hint'].endswith(oidc_binding['display_name'][-3:])
        ding = member_profile['identities']['dingtalk']
        assert ding == member_profile['auth_bindings']['dingtalk'] == member_profile['identity_bindings']['dingtalk']
        assert member_profile['dingtalk_bound'] and ding['bound_count'] == 2 and ding['provider_key'] == 'dingtalk'
        assert ding['display_name'] == 'Fixture Staff' and ding['verified_at'] == '2025-06-01T00:00:00Z'
        assert ding['can_unbind'] and not ding['can_bind'] and ding['subject_hint'] == 'fix***' + ding_subject[-3:]
        assert not admin_profile['dingtalk_bound'] and not admin_profile['identities']['dingtalk']['can_bind']
        # The decoded balance is a Decimal. Serialize only for the redaction check.
        profile_text = json.dumps(member_profile, default=str, ensure_ascii=False)
        assert ding_subject not in profile_text and 'private-dept' not in profile_text
        assert not member_profile['oidc_bound']
        assert 'avatar_source' not in member_profile
        if email_blacklist:
            directory=call('/api/v1/admin/settings/registration-email-blacklist',200,token=admin)['data']
            assert directory['emails']==['normal+hold@example.test','review@example.test']
            matches=call('/api/v1/admin/users/blacklist-matches',200,{'emails':directory['emails']},admin)['data']
            assert [row['id'] for row in matches['items']]==[ordinary_id]
            call('/api/v1/admin/settings/registration-email-blacklist',403,token=normal)
            print('PASS: migrated blacklist order, alias matches, original login and administrator scope; '+('candidate' if fresh else 'restored'),flush=True)
        if admin_user_keys:
            check_admin_key_directory(call,admin,normal,ordinary_id,admin_id,keys)
            print('PASS: migrated admin key directory, owner isolation, archived entries and original credentials; '+('candidate' if fresh else 'restored'),flush=True)
        users='/api/v1/admin/users'
        groups='/api/v1/admin/groups'
        call(groups+'/all',403,token=normal)
        assert [g['id'] for g in call(groups+'/all',200,token=admin)['data']]==sql("SELECT id FROM groups WHERE platform='openai' AND deleted_at IS NULL AND status='active' ORDER BY sort_order,id").splitlines()
        assert [g['id'] for g in call(groups+'/all?include_inactive=true&platform=nope',200,token=admin)['data']]==sql("SELECT id FROM groups WHERE platform='openai' AND deleted_at IS NULL ORDER BY sort_order,id LIMIT 1000").splitlines()
        page=call(groups+'?search=migration-catalog&page_size=1',200,token=admin)['data']
        assert page['total']==1 and page['items'][0]['id']==priced
        g=page['items'][0]; assert g['profit_control_enabled'] and g['profit_min_margin']==Decimal('0.1234')
        price,=g['model_pricing']; assert price['input_price']==Decimal('0.0000000123') and price['reasoning_effort_multipliers']=={'high':Decimal('1.125')} and 'ignored_field' not in price
        assert g['models_list_config']=={'enabled':True,'models':['fixture-model']}
        call(groups+'/'+priced,403,token=normal)
        assert call(groups+'/'+priced,200,token=admin)['data']==g
        own=next(g for g in call('/api/v1/groups/available',200,token=normal)['data'] if g['id']==priced)
        assert not {'model_pricing','model_routing','profit_min_margin','models_list_config'}.intersection(own)
        call(users,403,token=normal)
        attrs='/api/v1/admin/user-attributes'
        call(attrs,403,token=normal)
        assert any(d['id']==attr_id and d['key']=='fixture_region' for d in call(attrs+'?enabled=true',200,token=admin)['data'])
        batch=call(attrs+'/batch',200,{'user_ids':[ordinary_id]},token=admin)['data']['attributes']
        assert batch[ordinary_id][attr_id]=='North Fixture'
        filtered=call(users+'?'+urlencode({f'attr[{attr_id}]':'north'}),200,token=admin)['data']
        assert filtered['total']==1 and filtered['items'][0]['id']==ordinary_id
        denied=call(users,409,{'email':'normal@example.test','password':passwords['normal'],'balance':1},token=admin)
        assert denied['reason']=='EMAIL_EXISTS'
        current=call(users+'?include_subscriptions=true',200,token=admin)['data']
        assert current['total']==3 and all('deleted_at' not in u for u in current['items'])
        assert sum(u['status']=='disabled' for u in current['items'])==1
        owners=[u['id'] for u in current['items']]
        spend=call('/api/v1/admin/dashboard/users-usage',200,{'user_ids':owners},token=admin)['data']['stats']
        expected={uid:{'user_id':uid,'total_actual_cost':0,'today_actual_cost':0} for uid in owners}
        by_user=sql("""SELECT l.user_id,CASE WHEN g.platform='composite' THEN a.platform ELSE coalesce(nullif(g.platform,''),a.platform) END,
            sum(l.actual_cost),coalesce(sum(l.actual_cost) FILTER (WHERE l.created_at >= date_trunc('day',now(),'Asia/Shanghai')),0)
            FROM usage_logs l LEFT JOIN groups g ON g.id=l.group_id LEFT JOIN accounts a ON a.id=l.account_id
            WHERE l.actual_cost>0 AND l.created_at>=now()-interval '30 days' AND l.created_at<now() GROUP BY 1,2 ORDER BY 1,2""")
        for line in by_user.splitlines():
            uid,platform,total,today=line.split('|')
            amounts=dict(total_actual_cost=Decimal(total),today_actual_cost=Decimal(today))
            for k,v in amounts.items(): expected[uid][k]+=v
            if platform: expected[uid].setdefault('by_platform',[]).append(dict(platform=platform,**amounts))
        assert spend==expected and (spend[ordinary_id]['total_actual_cost'],spend[admin_id]['total_actual_cost'])==(5,1)
        # The PG predicate accepts aliases but emits canonical UUID text. The Go result map
        # is initialized with the original request strings, not their PG-normalized forms.
        assert sql("SELECT data_type FROM information_schema.columns WHERE table_schema='public' AND table_name='usage_logs' AND column_name='user_id'")=='uuid'
        alias='{'+ordinary_id.replace('-','').upper()+'}'
        assert sql(f"PREPARE usage_id_lookup AS SELECT DISTINCT user_id FROM usage_logs WHERE user_id=ANY($1); EXECUTE usage_id_lookup(ARRAY['{alias}']::uuid[]);")==ordinary_id
        expected_alias={'user_id':alias,'today_actual_cost':0,'total_actual_cost':0}
        path='/api/v1/admin/dashboard/users-usage'
        assert call(path,200,{'user_ids':[alias]},token=admin)['data']['stats']=={alias:expected_alias}
        assert call(path,200,{'user_ids':[alias,ordinary_id]},token=admin)['data']['stats']=={alias:expected_alias,ordinary_id:expected[ordinary_id]}
        sql(f"""DO $$ BEGIN PERFORM user_id FROM usage_logs WHERE user_id=ANY(ARRAY['{ordinary_id}','not-a-uuid']::uuid[]);
            RAISE EXCEPTION 'expected invalid uuid'; EXCEPTION WHEN invalid_text_representation THEN NULL; END $$;""")
        assert call(path,500,{'user_ids':[ordinary_id,'not-a-uuid']},token=admin)=={'code':500,'message':'Failed to get user usage stats'}
        print('PASS: directory UUID alias and mixed invalid batch checked against source PG and the candidate API',flush=True)
        for column in ('usage_total','usage_anthropic_total'):
            rows=call(users+'?sort_by='+column+'&sort_order=desc&page_size=1&page=2',200,token=admin)['data']
            assert rows['total']==len(owners) and rows['items'][0]['id']==admin_id
        live=call(users+'?search=reused%40example.test',200,token=admin)['data']['items']
        archived=call(users+'/archived?search=reused%40example.test',200,token=admin)['data']['items']
        assert len(live)==len(archived)==1 and live[0]['id']==admin_id
        assert archived[0]['id']==archived_id and archived[0]['group_rates']=={priced:Decimal('1.2345')}
        assert live[0]['group_rates']=={priced:0}
        assert archived[0]['id']!=admin_id and archived[0]['email']==live[0]['email']
        for uid,expected_rate in [(admin_id,0),(ordinary_id,Decimal('0.1234'))]:
            details=users+'/'+uid
            full=call(details,200,token=admin)['data']
            if uid==ordinary_id:
                assert full['balance_notify_extra_emails'] is None
            latest=sql(f"SELECT max(created_at) FROM usage_logs WHERE user_id='{uid}'")
            assert datetime.fromisoformat(full['last_used_at'].replace('Z','+00:00'))==datetime.fromisoformat(latest)
            assert full['id']==uid and full['group_rates']=={priced:expected_rate} and 'current_concurrency' not in full
            shallow=call(details+'?include_deleted=true',200,token=admin)['data']
            assert shallow['id']==uid and shallow['last_used_at'] is None and 'group_rates' not in shallow
        assert call(users+'/'+archived[0]['id'],404,token=admin)['reason']=='USER_NOT_FOUND'
        old_detail=call(users+'/'+archived[0]['id']+'?include_deleted=true',200,token=admin)['data']
        assert old_detail['id']==archived[0]['id'] and old_detail['overdraft_amount']==Decimal('2.00000002') and 'group_rates' not in old_detail
        assert call(users+'/'+archived[0]['id']+'/restore',409,{},admin)['reason']=='EMAIL_EXISTS'
        assert archived[0]['overdraft_amount']==Decimal('2.00000002') and 'subscriptions' not in archived[0]
        assert live[0]['total_recharged']==0 and live[0]['recharge_balance']==Decimal('999999999999.99999999')
        assert live[0]['balance_notify_extra_emails']==[
            {'email':name+'@example.test','verified':False,'disabled':False}
            for name in ('old','second','third','fourth')]
        assert archived[0]['balance_notify_extra_emails']==[{'email':'new@example.test','verified':False,'disabled':True}]
        assert all('password_hash' not in u and 'totp_secret_encrypted' not in u for u in live+archived)
        receipt='/api/v1/admin/usage/reconciliation'
        call(receipt,403,token=normal)
        assert call(receipt,503,token=admin)['reason']=='NATIVE_RECEIPTS_UNAVAILABLE'
        wide='?start_date=2000-01-01&end_date=2099-01-01'
        account_cost=Decimal('0.1234567891')*Decimal('0.4321')
        for path,scope,n,actual in [('usage','all',6,105),('usage','regular',5,104),('usage','admin',1,1),('accounts/admin-usage','regular',1,1)]:
            path='/api/v1/admin/'+path
            suffix=wide+'&scope='+scope
            for tail in ('','/stats'): call(path+tail+suffix,403,token=normal)
            page=call(path+suffix+'&page_size=1&exact_total=true',200,token=admin)['data']
            assert page['total']==n and len(page['items'])==1
            totals=call(path+'/stats'+suffix,200,token=admin)['data']
            assert (totals['total_requests'],totals['total_actual_cost'])==(n,actual)
            forced=path.endswith('admin-usage')
            if not forced:
                uri='/api/v1/admin/dashboard/user-breakdown'+suffix
                call(uri,403,token=normal)
                users=call(uri,200,token=admin)['data']['users']
                ids={'all':[ordinary_id,admin_id],'regular':[ordinary_id],'admin':[admin_id]}
                assert [r['user_id'] for r in users]==ids[scope]
                for k,t in [('requests','total_requests'),('total_tokens','total_tokens'),('cost','total_cost'),('actual_cost','total_actual_cost'),('account_cost','total_account_cost')]:
                    assert sum(r[k] for r in users)==totals[t]
            charts=path if forced else '/api/v1/admin/dashboard'
            snapshot=charts+('/snapshot' if forced else '/snapshot-v2')
            snap=call(snapshot+suffix+'&include_stats=false&include_group_stats=true',200,token=admin)['data']
            for dim in ('trend','models','groups'):
                rows=call(charts+'/'+dim+suffix,200,token=admin)['data'][dim]
                assert rows==snap[dim]
                for chart_key,stats_key in [('requests','total_requests'),('total_tokens','total_tokens'),('cost','total_cost'),('actual_cost','total_actual_cost')]:
                    assert sum(r[chart_key] for r in rows)==totals[stats_key]
                if dim!='trend': assert sum(r['account_cost'] for r in rows)==totals['total_account_cost']
        filt=wide+'&scope=all&model=client-alias&upstream_model_mismatch=true'
        match=call('/api/v1/admin/usage'+filt,200,token=admin)['data']['items']
        assert len(match)==1 and match[0]['id']==free_id
        rec=match[0]
        assert rec['user']['id']==ordinary_id and rec['upstream_response_model']=='fixture-returned'
        assert rec['upstream_request_id']=='fixture-request' and rec['upstream_endpoint']=='/fixture/messages'
        assert rec['upstream_model']=='internal-only-model' and rec['account_billed_points']==account_cost
        assert rec['account_stats_cost']==Decimal('0.1234567891') and rec['account_rate_multiplier']==Decimal('0.4321')
        totals=call('/api/v1/admin/usage/stats'+filt,200,token=admin)['data']
        assert totals['total_requests']==1 and totals['total_account_cost']==account_cost
        assert totals['upstream_endpoints'][0]['account_cost']==account_cost
        charts='/api/v1/admin/dashboard/'
        # Compare with the fixed PG source, not with another Rust endpoint. Bound the dense series.
        lo,hi=sql("SELECT to_char(min(created_at) AT TIME ZONE 'UTC' - interval '1 day','YYYY-MM-DD'),to_char(max(created_at) AT TIME ZONE 'UTC' + interval '1 day','YYYY-MM-DD') FROM usage_logs").split('|')
        period=f'?timezone=UTC&start_date={lo}&end_date={hi}&limit=1'
        for scope in ('regular','admin','all'):
            cond={'regular':"u.role<>'admin'",'admin':"u.role='admin'",'all':'true'}[scope]
            query=f' FROM usage_logs l JOIN users u ON u.id=l.user_id WHERE {cond}'
            text='input_tokens+output_tokens+cache_creation_tokens+cache_read_tokens'
            pg=sql(f'SELECT count(*),sum(actual_cost),sum({text})'+query).split('|')
            args=period+'&scope='+scope
            overview=call(charts+'snapshot-v2'+args+'&model=absent&include_trend=false&include_model_stats=false',200,token=admin)['data']['stats']
            # With aggregation disabled, the regular cards use the last 90 days of
            # receipts. The pinned service still reads daily projections for admin/all,
            # including the retained day whose underlying receipts have expired.
            if scope=='regular':
                costs=sql('SELECT sum(total_cost),sum(coalesce(account_stats_cost,total_cost)*coalesce(account_rate_multiplier,1))'+query).split('|')
                expected=list(map(Decimal,pg+costs))
            else:
                fields=('total_requests','actual_cost',text,'total_cost','account_cost')
                if scope=='admin':
                    fields=('admin_requests','admin_actual_cost',
                            'admin_input_tokens+admin_output_tokens+admin_cache_creation_tokens+admin_cache_read_tokens',
                            'admin_total_cost','admin_account_cost')
                sums=','.join(f'coalesce(sum({field}),0)' for field in fields)
                expected=list(map(Decimal,sql(f'SELECT {sums} FROM usage_dashboard_daily').split('|')))
            for field,value in zip(('total_requests','total_actual_cost','total_tokens','total_cost','total_account_cost'),expected,strict=True):
                assert overview[field]==value,(scope,field,overview[field],value)
            if scope=='regular':
                standalone=call(charts+'stats?scope=admin',200,token=admin)['data']
                assert standalone['total_requests']==overview['total_requests'] and 'total_account_cost' not in standalone
            r=call(charts+'users-ranking'+args,200,token=admin)['data']
            assert [r[k] for k in ('total_requests','total_actual_cost','total_tokens')]==list(map(Decimal,pg))
            assert len(r['ranking'])==1
            if scope=='all': assert r['ranking'][0]['actual_cost']==104 and r['total_actual_cost']==105
            for metric in ('tokens','actual_cost'):
                order=text+'+image_input_tokens+image_output_tokens' if metric=='tokens' else 'actual_cost'
                top=sql('SELECT l.user_id'+query+f' GROUP BY l.user_id ORDER BY sum({order}) DESC,l.user_id LIMIT 1')
                rows=call(charts+'users-trend'+args+'&metric='+metric,200,token=admin)['data']['trend']
                assert all(x['user_id']==top for x in rows) and rows[0]['date']==lo and rows[-1]['date']==hi
                assert rows[0]['requests']==rows[-1]['requests']==0
                active=sql(f"SELECT to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD'),count(*),sum({text}+image_input_tokens+image_output_tokens),sum(total_cost),sum(actual_cost) FROM usage_logs WHERE user_id='{top}' GROUP BY 1 ORDER BY 1")
                assert [[x['date'],*[x[k] for k in ('requests','tokens','cost','actual_cost')]] for x in rows if x['requests']]==[[d,*map(Decimal,nums)] for d,*nums in (line.split('|') for line in active.splitlines())]
                if metric=='tokens':
                    assert sum(x['tokens'] for x in rows)==(0 if scope=='admin' else 44)
                    snap=call(charts+'snapshot-v2'+args+'&include_stats=false&include_model_stats=false&include_trend=false&include_users_trend=true&users_trend_limit=1',200,token=admin)['data']
                    assert snap['users_trend']==rows
        for mode,label in [('requested','client-alias'),('upstream','internal-only-model'),('mapping','client-alias -> internal-only-model')]:
            items=call(charts+'models'+filt+'&model_source='+mode,200,token=admin)['data']['models']
            assert len(items)==1 and (items[0]['model'],items[0]['requests'],items[0]['account_cost'])==(label,1,account_cost)
        snap=call(charts+'snapshot-v2'+filt+'&include_stats=false&include_group_stats=true',200,token=admin)['data']
        assert 'trend' not in snap and snap['models'][0]['requests']==snap['groups'][0]['requests']==1
        by_ids=wide+f'&user_id={ordinary_id}&api_key_id={orig_key}&group_id={access["priced"]}&account_id={rec["account_id"]}&request_type=stream&billing_mode=token'
        drill=charts+'user-breakdown'+by_ids
        expected={'user_id':ordinary_id,'email':'normal@example.test','requests':1,'input_tokens':3,'output_tokens':7,'cache_tokens':10,'total_tokens':20,'cost':Decimal('1e-10'),'actual_cost':0,'account_cost':account_cost}
        for source,model in [('requested','client-alias'),('upstream','internal-only-model'),('mapping','client-alias -> internal-only-model')]:
            for kind,endpoint in [('inbound','/v1/messages'),('upstream','/fixture/messages'),('path','/v1/messages -> /fixture/messages')]:
                args=urlencode({'model_source':source,'model':model,'endpoint_type':kind,'endpoint':endpoint,'stream':'true'})
                assert call(drill+'&'+args,200,token=admin)['data']['users']==[expected]
        for extra in ['&stream=false','&model_source=upstream&model=fixture-returned','&endpoint=unknown','&scope=admin']:
            assert call(drill+extra,200,token=admin)['data']['users']==[]
        for args,expected in [(by_ids,1),(by_ids.replace(ordinary_id,admin_id),0)]:
            picked=call(charts+'snapshot-v2'+args+'&include_stats=false&include_group_stats=true',200,token=admin)['data']
            assert all(sum(r['requests'] for r in picked.get(k,[]))==expected for k in ('models','trend','groups'))
        trend=call(charts+'trend'+wide+'&scope=all&model=compat-model&upstream_model_mismatch=true',200,token=admin)['data']['trend']
        assert len(trend)==1 and (trend[0]['requests'],trend[0]['total_tokens'],trend[0]['actual_cost'])==(1,20,0)
        for who,token,uid in [('normal',normal,ordinary_id),('admin',admin,admin_id)]:
            me=call('/api/v1/auth/me',200,token=token)['data']
            assert me['id']==uid and me['role']==('user' if who=='normal' else 'admin')
            assert tuple(me[k] for k in buckets.split(','))==next(tuple(map(Decimal,w[1:])) for w in wallets if w[0]==uid)
            check_access(call,token,access,who)
            check_key_access(call,token,keys,admin=who=='admin')
            wide='?start_date=2000-01-01&end_date=2099-01-01'
            assert call('/api/v1/settings/public',200)['data']['allow_user_view_error_requests'] is True
            verify_errors(call,token,who=='normal',errors,marker)
            counts,cost,tokens=(5,104,20) if who=='normal' else (1,1,0)
            page=call('/api/v1/usage'+wide+'&limit=2',200,token=token)['data']
            assert page['total']==counts and len(page['items'])==min(2,counts)
            stats=call('/api/v1/usage/stats'+wide,200,token=token)['data']
            assert (stats['total_requests'],stats['total_actual_cost'],stats['total_tokens'])==(counts,cost,tokens)
            models=call('/api/v1/usage/dashboard/models'+wide,200,token=token)['data']['models']
            snap=call('/api/v1/usage/dashboard/snapshot-v2'+wide+'&include_group_stats=true',200,token=token)['data']
            assert models==snap['models']
            for dim in (models,snap['trend'],snap['groups']):
                assert sum(r['requests'] for r in dim)==counts and sum(r['actual_cost'] for r in dim)==cost and sum(r['total_tokens'] for r in dim)==tokens
            if who=='normal':
                rec=call('/api/v1/usage/'+free_id,200,token=token)['data']
                assert (rec['id'],rec['model'],rec['total_cost'],rec['request_type'],rec['cache_read_tokens'])==(free_id,'client-alias',Decimal('1e-10'),'stream',6)
                assert 'internal-only-model' not in str(rec) and 'upstream_model' not in rec
                assert not {'upstream_response_model','upstream_model_mismatch','upstream_request_id','upstream_endpoint','account_stats_cost','account_rate_multiplier','account'}.intersection(rec)
                assert rec['image_size_breakdown'] is None
                picked=call('/api/v1/usage?request_type=stream&billing_mode=token&model=client-alias',200,token=token)['data']
                assert picked['total']==1 and picked['items'][0]['id']==free_id
            else: call('/api/v1/usage/'+free_id,403,token=token)
        rows=keys['rows']
        # Exercise owner-bound envelopes on the candidate and on its restored copy.
        for route, owners in [
            ('/api/v1/admin/usage/search-users', {ordinary_id, admin_id, archived_id}),
            ('/api/v1/admin/accounts/admin-usage/search-users', {admin_id}),
        ]:
            picked=call(route+'?q=SK-FIXTURE-',200,token=admin)['data']
            assert len(picked)==len(owners) and {u['id'] for u in picked}==owners
            assert all(set(u)=={'id','email','deleted'} and u['deleted']==(u['id']==archived_id) for u in picked)
            assert picked==sorted(picked,key=lambda u:(u['email'],u['id']))
            removed_fragment=rows['legacy-removed'][1][-24:]
            assert call(route+'?q='+removed_fragment,200,token=admin)['data']==[]
        assert call('/v1/usage',403,token=rows['legacy-personal-budget'][1])['code']=='ACCESS_DENIED'
        assert call('/v1/usage',401,token=rows['legacy-paused'][1])['code']=='API_KEY_DISABLED'
        assert call('/v1/usage',401,token=rows['legacy-removed'][1])['code']=='INVALID_API_KEY'
        usage=call('/v1/usage',200,token=rows['legacy-expired'][1])
        assert usage['mode']=='unrestricted' and usage['balance']==Decimal('0.00000001')
        assert call('/v1/models',403,token=rows['legacy-expired'][1])['code']=='API_KEY_EXPIRED'
        panel_key=call('/api/v1/keys',200,{'name':'catalog-test','group_id':access['priced']},normal)['data']['key']
        # The migrated allowlist contains only fixture-model, absent from the OpenAI catalog.
        catalog=call('/v1/models',200,token=panel_key)
        assert catalog==call('/models',200,token=panel_key)=={'object':'list','data':[]}
        for path in ('/antigravity/v1/usage','/antigravity/models','/antigravity/v1/models',
                     '/v1beta/models','/v1beta/models/fixture-model','/antigravity/v1beta/models',
                     '/antigravity/v1beta/models/gemini-2.5-flash'):
            assert call(path,404,token=panel_key) is None
        assert call('/v1/usage',200,token=panel_key)['balance']==Decimal('0.00000001')
        # The source group has Messages dispatch off, so permission precedes balance checks.
        paid={'model':'gpt-4.1-mini','messages':[{'role':'user','content':'fixture'}],'max_tokens':1}
        for path in ('/v1/messages/count_tokens','/v1/messages'):
            assert call(path,403,paid,panel_key)['error']['type']=='permission_error'
        assert call('/v1/usage',200,token=panel_key)['balance']==Decimal('0.00000001')
        return normal,step,admin

    try:
        docker('volume','create',data)
        docker('volume','create',secrets_vol)
        docker('create','--name',tag+'-seed','--network','none','--user','0:0','-v',data+':/data','-v',secrets_vol+':/secrets',
               '--entrypoint','sh',image,'-ec','install -o 10001 -g 10001 -m 600 /tmp/input.sqlite /data/easyapi.sqlite; '
               'install -o 10001 -g 10001 -m 600 /tmp/input.key /secrets/session-key; '
               'install -d -o 10001 -g 10001 -m 700 /data/repeat; '
               'install -o 10001 -g 10001 -m 600 /tmp/repeat.sqlite /data/repeat/easyapi.sqlite; '
               'install -o 10001 -g 10001 -m 600 /tmp/repeat.key /secrets/repeat-key; '
               'install -d -o 10001 -g 10001 -m 700 /data/off; '
               'install -o 10001 -g 10001 -m 600 /tmp/off.sqlite /data/off/easyapi.sqlite; '
               'install -o 10001 -g 10001 -m 600 /tmp/off.key /secrets/off-key; '
               'install -d -o 10001 -g 10001 -m 700 /data/archive; '
               'install -d -o 10001 -g 10001 -m 700 /data/scheduled; '
               'install -o 10001 -g 10001 -m 600 /tmp/scheduled.sqlite /data/scheduled/easyapi.sqlite; '
               'install -o 10001 -g 10001 -m 600 /tmp/archive.sqlite /data/archive/easyapi.sqlite; '
               'install -o 10001 -g 10001 -m 600 /tmp/archive.key /secrets/archive-key')
        docker('cp',str(archive_branch[0]/'data/easyapi.sqlite'),tag+'-seed:/tmp/archive.sqlite')
        docker('cp',str(archive_branch[0]/'secrets/session-key'),tag+'-seed:/tmp/archive.key')
        docker('cp',str(dbfile),tag+'-seed:/tmp/input.sqlite')
        docker('cp',str(key),tag+'-seed:/tmp/input.key')
        docker('cp',str(repeat/'data/easyapi.sqlite'),tag+'-seed:/tmp/repeat.sqlite')
        docker('cp',str(repeat/'secrets/session-key'),tag+'-seed:/tmp/repeat.key')
        docker('cp',str(off/'data/easyapi.sqlite'),tag+'-seed:/tmp/off.sqlite')
        docker('cp',str(off/'secrets/session-key'),tag+'-seed:/tmp/off.key')
        copy=target.parent/'scheduled-input.sqlite'
        blocker=scheduled_fixture.prepare(archive_branch[0]/'data/easyapi.sqlite',copy,ordinary_id,admin_id)
        docker('cp',str(copy),tag+'-seed:/tmp/scheduled.sqlite')
        docker('start','-a',tag+'-seed')
        scheduled_fixture.exercise(docker,start,ready,admin_login,tag,archive_branch,admin_id,root,passwords['normal'],browser or subscriptions_browser,blocker)
        archive_fixture.exercise(docker,start,ready,admin_login,tag,archive_branch,admin_id,root,browser or orders_browser,passwords['normal'],expected_terms,browser or subscriptions_browser)
        def order_browser(name,call,token,enabled,normal=None):
            addr=docker('port',name,'8080/tcp').stdout.strip()
            profile=call('/api/v1/auth/me',200,token=token)['data']
            member=None
            if normal:
                who=call('/api/v1/auth/me',200,token=normal)['data']
                member=dict(user={k:who[k] for k in ('id','email','role')},token=normal)
            subprocess.run(['node',root/'scripts/check-order-history.cjs'],check=True,text=True,timeout=150,
                input=json.dumps(dict(base='http://'+addr,user={k:profile[k] for k in ('id','email','role')},token=token,id=orders[1],trade=order_fixture.TRADE,enabled=enabled,member=member)))
        off_call=start(tag+'-off','/data/off','off-key')
        off_token,_=admin_login(off_call,off_report['last_step'],fresh=True,ui=(tag+'-off',390) if browser or orders_browser else None)
        off_settings = off_call('/api/v1/settings/public',200)['data']
        assert expiry_switch not in off_settings
        assert off_settings['totp_enabled'] is False and 'step_up_enabled' not in off_settings
        assert off_call('/api/v1/admin/settings',200,token=off_token)['data']['step_up_enabled'] is True
        factor=off_call('/api/v1/user/totp/status',200,token=off_token)['data']
        assert factor['enabled'] is True and factor['feature_enabled'] is False
        assert off_call('/api/v1/admin/accounts/data',403,token=off_token)['code']=='STEP_UP_REQUIRED'
        assert off_call('/api/v1/admin/settings',200,token=off_token)['data'][expiry_switch] is False
        assert tuple(off_settings[k] for k in notice_keys) == (False,0,'')
        payment_config.verify(off_call,off_token,False)
        who=off_call('/api/v1/auth/me',200,token=off_token)['data']
        if creation_browser or browser:
            base='http://'+docker('port',tag+'-off','8080/tcp').stdout.strip()
            run=subprocess.run(['node',root/'scripts/check-user-create.cjs'],text=True,check=True,stdout=subprocess.PIPE,timeout=90,
                input=json.dumps(dict(base=base,user={k:who[k] for k in ('id','email','role')},token=off_token,password=passwords['normal'],defaultBalance=2.12345678)))
            ids=json.loads(run.stdout)
        else:
            ids=[off_call('/api/v1/admin/users',200,{'email':f'created-{width}@example.test','password':passwords['normal'],**extras},off_token)['data']['id'] for width,extras in [(1280,{}),(390,{'balance':4.25})]]
        docker('restart',tag+'-off'); off_call=ready(tag+'-off')
        for width,id,amount in zip((1280,390),ids,('2.12345678','4.25'),strict=True):
            created=off_call('/api/v1/auth/login',200,{'email':f'created-{width}@example.test','password':passwords['normal']})['data']['user']
            assert created['id']==id and created['bonus_balance']==Decimal(amount) and not created['total_recharged']
            history=off_call('/api/v1/admin/users/'+id+'/balance-history',200,token=off_token)['data']
            assert history['total']==1 and history['items'][0]['value']==Decimal(amount) and history['total_recharged']==0
        print('PASS: migrated creation after restart, deployment default and explicit override credited once; original Vue desktop/mobile: '+str(bool(creation_browser or browser)),flush=True)
        settings_path = '/api/v1/admin/settings'
        original = off_call(settings_path,200,token=off_token)['data']
        assert original['default_balance'] == Decimal('2.12345678') and original['default_subscriptions'] == []
        grant = {'group_id': access['plan'], 'validity_days': 45}
        invalid = {'default_balance': 3.25, 'default_subscriptions': [grant, grant]}
        assert off_call(settings_path,400,invalid,off_token,method='PUT')['reason'] == 'DEFAULT_SUBSCRIPTION_GROUP_DUPLICATE'
        assert off_call(settings_path,200,token=off_token)['data']['default_balance'] == original['default_balance']
        saved = off_call(settings_path,200,{'default_balance': 3.25, 'default_subscriptions': [grant]},off_token,method='PUT')['data']
        assert saved['default_subscriptions'] == [grant] and saved['default_balance'] == Decimal('3.25')
        docker('exec',tag+'-off','easyapi','backup','/data/created-backup.sqlite')
        docker('exec',tag+'-off','easyapi','restore','/data/created-backup.sqlite','/data/created-restored')
        restored_creation=start(tag+'-created','/data/created-restored','off-key')
        restored_creation('/api/v1/auth/me',401,token=off_token)
        for width,uid,amount in zip((1280,390),ids,('2.12345678','4.25'),strict=True):
            profile=restored_creation('/api/v1/auth/login',200,{'email':f'created-{width}@example.test','password':passwords['normal']})['data']['user']
            assert profile['id']==uid and profile['available_balance']==Decimal(amount)
        backup=target.parent/'after-creation.sqlite'
        docker('cp',tag+'-off:/data/created-backup.sqlite',str(backup))
        with sqlite3.connect(backup.as_uri()+'?mode=ro',uri=True) as db:
            assert db.execute('SELECT source_id,balance_origin,default_balance,subscriptions FROM legacy_user_creation_defaults').fetchone()==(source,'deployment','2.12345678','[]')
            balance, plans = db.execute('SELECT default_balance,subscriptions FROM effective_user_creation_policy').fetchone()
            assert balance == '3.25000000' and json.loads(plans) == [grant]
            assert dict(db.execute('SELECT user_id,bonus_after FROM admin_wallet_point_events WHERE source_type=\'user_initial_balance\''))==dict(zip(ids,('2.12345678','4.25000000'),strict=True))
            assert set(db.execute('SELECT user_id,'+buckets+' FROM wallet_balances WHERE user_id NOT IN (?,?)',ids))==wallets
        clean('rm','-f',tag+'-created')
        print('PASS: restored both new users with original passwords and balances, matched two opening credits, unchanged imported wallets and source-bound defaults',flush=True)
        ordinary_off=off_call('/api/v1/auth/login',200,{'email':'normal@example.test','password':passwords['normal']})['data']['access_token']
        assert 'self-service is disabled' in off_call('/api/v1/payment/orders/my',403,token=ordinary_off)['message']
        if browser or orders_browser: order_browser(tag+'-off',off_call,off_token,False)
        clean('rm','-f',tag+'-off')
        call=start(tag,'/data')
        begin_login = '/api/v1/auth/passkey/login/begin'
        challenge = call(begin_login,200,{},method='POST')['data']
        options = challenge['options']['publicKey']
        assert options['rpId']=='localhost' and options['userVerification']=='required'
        assert not options.get('allowCredentials') and len(challenge['session_token'])==43
        second = call(begin_login,200,{},method='POST')['data']
        assert second['session_token']!=challenge['session_token']
        assert second['options']['publicKey']['challenge']!=options['challenge']
        finish_login = '/api/v1/auth/passkey/login/finish'
        invalid = {'session_token': challenge['session_token'], 'credential': {}}
        assert call(finish_login,401,invalid)['reason']=='PASSKEY_VERIFICATION_FAILED'
        assert call(finish_login,400,invalid)['reason']=='PASSKEY_SESSION_INVALID'
        call('/api/v1/auth/me',401,token=old_session)
        token=call('/api/v1/auth/login',200,{'email':'normal@example.test','password':passwords['normal']})['data']['access_token']
        passkeys = '/api/v1/user/passkeys'
        credential = passkeys+'/'+passkey_id
        listed = call(passkeys,200,token=token)['data']
        item = next(row for row in listed if row['id']==passkey_id)
        assert set(item)=={'id','name','created_at','last_used_at','backup'}
        assert item['name']=='Synthetic passkey' and item['backup'] is True
        assert item['last_used_at']=='2020-01-02T03:04:05.123456Z'
        signed = synthetic_passkey('sign',key=passkey_pair['key'],id=credential_id,handle=handle_b,
                                   challenge=second['options']['publicKey']['challenge'],counter=2)
        login_body = {'credential':signed,'session_token':second['session_token']}
        signed_login = call(finish_login,200,login_body)['data']
        assert signed_login['user']['id']==ordinary_id and signed_login['token_type']=='Bearer'
        assert call('/api/v1/auth/me',200,token=signed_login['access_token'])['data']['id']==ordinary_id
        updated = next(row for row in call(passkeys,200,token=token)['data'] if row['id']==passkey_id)
        assert updated['backup'] is True and updated['last_used_at']!=item['last_used_at']
        assert call(finish_login,400,login_body)['reason']=='PASSKEY_SESSION_INVALID'
        import base64
        start_registration = passkeys+'/register/begin'
        finish_registration = passkeys+'/register/finish'
        assert call(start_registration,400,{},token)['reason']=='PASSWORD_REQUIRED'
        began = call(start_registration,200,{'password':passwords['normal']},token)['data']
        options = began['options']['publicKey']
        def encoded_id(value):
            return base64.urlsafe_b64encode(bytes.fromhex(value)).rstrip(b'=').decode('ascii')
        assert options['user']['id']==encoded_id(handle_b)
        assert options['authenticatorSelection']['residentKey']=='required'
        assert options['authenticatorSelection']['userVerification']=='required'
        assert encoded_id(credential_id) in [key['id'] for key in options['excludeCredentials']]
        invalid = {'session_token':began['session_token'],'credential':{}}
        assert call(finish_registration,401,invalid,token)['reason']=='PASSKEY_VERIFICATION_FAILED'
        assert call(finish_registration,400,invalid,token)['reason']=='PASSKEY_SESSION_INVALID'
        call(credential,200,{'name':'  '+'密'*103+'  '},token,method='PATCH')
        assert next(row for row in call(passkeys,200,token=token)['data'] if row['id']==passkey_id)['name']=='密'*100
        assert call(credential,400,{},token,method='DELETE')['reason']=='PASSWORD_REQUIRED'
        assert call(credential,400,{'password':secrets.token_hex(30)},token,method='DELETE')['reason']=='PASSWORD_INCORRECT'
        assert call(credential,200,{'password':passwords['normal']},token,method='DELETE')['data']=={'success':True}
        docker('restart',tag)
        call=ready(tag)
        call('/api/v1/auth/me',200,token=token)
        assert all(row['id']!=passkey_id for row in call(passkeys,200,token=token)['data'])
        assert call(credential,404,{'name':'revoked'},token,method='PATCH')['reason']=='PASSKEY_NOT_FOUND'
        token,step,first_admin=verify(call,result['last_step'],fresh=True)
        def inspect_notice(name, token, width):
            addr=docker('port',name,'8080/tcp').stdout.strip()
            subprocess.run(['node',root/'scripts/check-announcement-inbox.cjs','--migrated'],check=True,text=True,timeout=90,
                input=json.dumps(dict(base='http://'+addr,token=token,width=width,id=notice)))
        if announcement_browser or browser: inspect_notice(tag,first_admin,1280)
        def inspect_rate(name, token, width):
            addr=docker('port',name,'8080/tcp').stdout.strip()
            subprocess.run(['node',root/'scripts/check-panel-rate-settings.cjs','--migrated'],check=True,text=True,timeout=90,
                input=json.dumps(dict(base='http://'+addr,token=token,width=width,expected=rate_settings)))
        if panel_rate_browser or browser: inspect_rate(tag,first_admin,1280)
        ack_path='/api/v1/admin/compliance'
        receipt_before=call(ack_path,200,token=first_admin)['data']['acknowledgement']
        verify_redeem(call,first_admin,token)
        first_orders=order_fixture.verify(call,first_admin,token,orders)
        cfg=payment_config.verify(call,first_admin,True)
        call('/api/v1/admin/payment/config',403,token=token)
        again=start(tag+'-repeat','/data/repeat','repeat-key')
        again_admin,again_step=admin_login(again,rebuilt['last_step'],fresh=True,ui=(tag+'-repeat',1280) if browser or orders_browser else None)
        again_user=again('/api/v1/auth/login',200,{'email':'normal@example.test','password':passwords['normal']})['data']['access_token']
        verify_redeem(again,again_admin,again_user)
        assert first_orders==order_fixture.verify(again,again_admin,again_user,orders)
        assert cfg==payment_config.verify(again,again_admin,True)
        profile=again('/api/v1/auth/me',200,token=again_admin)['data']
        directory='/api/v1/admin/users'
        if creation_browser or browser:
            base='http://'+docker('port',tag+'-repeat','8080/tcp').stdout.strip()
            ids=json.loads(subprocess.run(['node',root/'scripts/check-user-create.cjs'],text=True,check=True,stdout=subprocess.PIPE,timeout=90,input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=again_admin,password=passwords['normal'],defaultBalance=1.12345678,activePlan=access['plan']))).stdout)
        else:
            ids=[again(directory,200,{'email':f'created-{width}@example.test','password':passwords['normal'],**extras},again_admin)['data']['id'] for width,extras in [(1280,{}),(390,{'balance':4.25})]]
        docker('restart',tag+'-repeat'); again=ready(tag+'-repeat')
        for width,uid,amount in zip((1280,390),ids,('1.12345678','4.25'),strict=True):
            login=again('/api/v1/auth/login',200,{'email':f'created-{width}@example.test','password':passwords['normal']})['data']
            assert login['user']['id']==uid and login['user']['bonus_balance']==Decimal(amount)
            visible={g['id'] for g in again('/api/v1/groups/available',200,token=login['access_token'])['data']}
            assert access['plan'] in visible and access['queued'] not in visible
            row=again(directory+f'?include_subscriptions=true&search=created-{width}',200,token=again_admin)['data']['items'][0]
            assert row['id']==uid and [s['group_id'] for s in row['subscriptions']]==[access['plan']]
        # Exercise the imported unused voucher only on the independent repeat candidate.
        claimant=again('/api/v1/auth/login',200,{'email':'created-390@example.test','password':passwords['normal']})['data']
        token390=claimant['access_token']
        opening=claimant['user']['bonus_balance']
        voucher=again('/api/v1/redeem',200,{'code':'FixtureUnusedBalance'},token390)['data']
        assert voucher['id']==unused_voucher and voucher['used_by']==ids[1]
        assert again('/api/v1/redeem',409,{'code':'FixtureUnusedBalance'},token390)['reason']=='REDEEM_CODE_USED'
        assert again('/api/v1/auth/me',200,token=token390)['data']['bonus_balance']==opening+Decimal('0.00000001')
        history=again(directory+'/'+ids[1]+'/balance-history',200,token=again_admin)['data']['items']
        entries=[entry for entry in history if entry['code']==unused_voucher]
        assert len(entries)==1 and entries[0]['type']=='credit' and entries[0]['value']==Decimal('0.00000001')
        if proxy_go_test:
            import legacy_proxy_candidate_fixture as proxy_fixture
            combined = proxy_fixture.seed(proxy_go_test,again,again_admin,again_user,ordinary_id,keys)
            proxy_fixture.verify(combined,again,again_admin,again_user,ordinary_id,keys)
            if account_rates:
                proxy_fixture.verify_rates(combined,again,again_admin,again_user,ordinary_id,keys,restored=False)
        docker('exec',tag+'-repeat','easyapi','backup','/data/repeat-grants.sqlite')
        if proxy_go_test:
            docker('exec',tag+'-repeat','easyapi','restore','/data/repeat-grants.sqlite','/data/proxy-restore')
            restored_proxy=start(tag+'-proxy-restore','/data/proxy-restore','repeat-key')
            restored_proxy('/api/v1/auth/me',401,token=again_admin)
            restored_admin,_=admin_login(restored_proxy,again_step)
            restored_member=restored_proxy('/api/v1/auth/login',200,{'email':'normal@example.test','password':passwords['normal']})['data']['access_token']
            proxy_fixture.verify(combined,restored_proxy,restored_admin,restored_member,ordinary_id,keys,restored=True)
            if account_rates:
                proxy_fixture.verify_rates(combined,restored_proxy,restored_admin,restored_member,ordinary_id,keys,restored=True)
            clean('rm','-f',tag+'-proxy-restore')
            print('PASS: pinned Go account and proxy files imported by original PG admin with MFA, UUID links, credential equality, archived reserve, original wallet, panel users and personal keys survived fresh-directory restore',flush=True)
        grants_backup=target.parent/'repeat-grants.sqlite'
        docker('cp',tag+'-repeat:/data/repeat-grants.sqlite',str(grants_backup))
        with sqlite3.connect(grants_backup.as_uri()+'?mode=ro',uri=True) as db:
            for uid in ids:
                assert [r[0] for r in db.execute('SELECT outcome FROM default_subscription_jobs WHERE user_id=? ORDER BY ordinal',(uid,))]==['direct','standard_group','reused','pending']
                term,wait,days=db.execute("SELECT s.expires_at_us-s.starts_at_us,p.expected_activation_us-s.expires_at_us,p.validity_days FROM pending_subscriptions p JOIN user_subscriptions s ON p.blocked_by=s.id WHERE p.user_id=? AND p.status='PENDING'",(uid,)).fetchone()
                assert (term,wait,days)==(5*86400000000,0,9)
                assert db.execute('SELECT count(*) FROM admin_wallet_events WHERE user_id=?',(uid,)).fetchone()==(1,)
            assert set(db.execute('SELECT user_id,'+buckets+' FROM wallet_balances WHERE user_id NOT IN (?,?)',ids))==wallets
        print('PASS: nonempty PG defaults on repeat candidate, active + queued, original client, two owners, one opening credit each, restart and unchanged legacy wallets; browser='+str(bool(creation_browser or browser)),flush=True)
        verify_migrated_password(docker, again, start, tag, ordinary_id, passwords['normal'])
        verify_migrated_mfa_password(docker, again, start, tag, admin_id, passwords['admin'], again_admin, seed, again_step)
        clean('rm','-f',tag+'-repeat')
        print('PASS: independent candidate keys decrypted identical order and audit DTOs after a second build',flush=True)
        before_backup_stats = group_stats(call, first_admin, pg_group_stats())
        docker('exec',tag,'easyapi','backup','/data/snapshot.sqlite')
        docker('exec',tag,'easyapi','restore','/data/snapshot.sqlite','/data/restored')
        docker('stop',tag)
        call=start(tag+'-restored','/data/restored')
        call('/api/v1/auth/me',401,token=token)
        normal_token,_,admin_token=verify(call,step)
        restored_result = call(import_route, 200, import_body, admin_token, idempotency_key=import_key, replayed=True)['data']
        assert restored_result == json.loads(import_saved)
        for label in ['truncated', 'missing-error', 'extra-account']:
            assert call(import_route, 503, import_body, admin_token,
                        idempotency_key='fixture-import-'+label)['reason'] == 'IDEMPOTENCY_STORE_UNAVAILABLE'
        proxy_result = call(import_route, 200, proxy_body, admin_token,
                            idempotency_key='fixture-import-warning', replayed=True)['data']
        assert proxy_result['proxy_created'] == 1 and proxy_result['proxy_failed'] == 0
        assert proxy_result['errors'] == [dict(kind='proxy', message='See the original import report for details')]
        assert call(import_route, 200, import_body, admin_token,
                    idempotency_key='fixture-import-empty-result', replayed=True)['data'] == {}
        for label, reason in [('pending', 'IDEMPOTENCY_IN_PROGRESS'), ('backoff', 'IDEMPOTENCY_RETRY_BACKOFF')]:
            assert call(import_route, 409, retry_import, admin_token,
                        idempotency_key='fixture-import-'+label)['reason'] == reason
        retried = call(import_route, 200, retry_import, admin_token, idempotency_key='fixture-import-retry', replayed=False)['data']
        assert retried['account_created'] == 0
        assert call(import_route, 200, retry_import, admin_token, idempotency_key='fixture-import-retry', replayed=True)['data'] == retried
        changed_import = dict(**import_body, skip_default_group_bind=False)
        assert call(import_route, 409, changed_import, admin_token,
                    idempotency_key=import_key)['reason'] == 'IDEMPOTENCY_KEY_CONFLICT'
        assert call('/api/v1/admin/accounts?search=fixture-old-import', 200, token=admin_token)['data']['total'] == 0

        if announcement_browser or browser: inspect_notice(tag+'-restored',admin_token,390)
        if panel_rate_browser or browser: inspect_rate(tag+'-restored',admin_token,390)
        assert call('/api/v1/settings/public',200)['data']['subscription_enabled'] is False
        for path in ('subscriptions','subscriptions/pending'):
            call('/api/v1/'+path,404,token=normal_token)
            own=call('/api/v1/'+path,200,token=admin_token)['data']
            assert own and all(r['user_id']==admin_id for r in own)
        filt=call('/api/v1/admin/subscriptions/pending?'+urlencode({'user_id':ordinary_id,'platform':pending_rows[0]['platform'].upper()}),200,token=admin_token)['data']
        assert [r['id'] for r in filt]==[r['id'] for r in pending_rows if r['user_id']==ordinary_id and r['status']=='PENDING']
        assert call(ack_path,200,token=admin_token)['data']['acknowledgement']==receipt_before
        print('PASS: candidate rebuild requires its own acknowledgement; backup restore kept original receipt, not old session',flush=True)
        verify_redeem(call,admin_token,normal_token)
        assert order_fixture.verify(call,admin_token,normal_token,orders)==first_orders
        assert cfg==payment_config.verify(call,admin_token,True)
        if browser or orders_browser: order_browser(tag+'-restored',call,admin_token,True,normal_token)
        history_path=f'/api/v1/admin/users/{ordinary_id}/balance-history'
        # Only the administrator has a mismatched frozen grant allocation.
        # The mixed-history restore checks successful credit and replay for the reconciled owner.
        wallet_path=f'/api/v1/admin/users/{admin_id}/balance'
        def opening_balances():
            return [call('/api/v1/admin/users/'+uid,200,token=admin_token)['data']
                    for uid in (admin_id,ordinary_id)]
        opening=opening_balances()
        for op in ('add','set','subtract'):
            command={'operation':op,'balance_type':'bonus','balance':1}
            call(wallet_path,403,command,normal_token,idempotency_key='synthetic-'+op)
            assert call(wallet_path,503,command,admin_token,idempotency_key='synthetic-'+op)['reason']=='WALLET_POLICY_UNAVAILABLE'
        assert opening_balances()==opening
        print('PASS: mismatched frozen allocation blocks adjustments, with both original balances unchanged',flush=True)
        call(history_path,403,token=normal_token)
        call(f'/api/v1/admin/users/{archived_id}/balance-history',404,token=admin_token)
        balance_page=call(history_path,200,token=admin_token)['data']
        assert balance_page['total']==17 and balance_page['items'][0]['value']==0 and balance_page['items'][0]['code']=='capture'
        assert balance_page['items'][1]['value']==Decimal('-0.00000001')
        points_path='/api/v1/admin/users/point-changes'
        call(points_path,403,token=normal_token)
        points=call(points_path+'?page_size=100',200,token=admin_token)['data']
        assert points['total']==35 and len(points['items'])==35
        source_rows=json.loads(sql("""SELECT json_agg(x ORDER BY created_at DESC,transaction_id DESC,point_type) FROM (
            SELECT t.id::text||':'||p.kind id,t.id transaction_id,t.user_id,u.email,coalesce(u.username,'') username,
            p.kind point_type,d.delta amount,CASE t.action WHEN 'hold' THEN -p.raw WHEN 'release' THEN -p.raw WHEN 'capture' THEN p.raw ELSE 0 END frozen_amount,
            CASE WHEN t.snapshot_version>0 AND p.a-p.b=d.delta THEN balance_before+bonus_before END balance_before,
            CASE WHEN t.snapshot_version>0 AND p.a-p.b=d.delta THEN balance_after+bonus_after END balance_after,
            t.action,t.source_type,t.source_id,t.notes,t.created_at
            FROM wallet_transactions t JOIN users u ON t.user_id=u.id CROSS JOIN LATERAL (VALUES ('recharge',t.recharge_amount,t.balance_before,t.balance_after),('bonus',t.bonus_amount,t.bonus_before,t.bonus_after)) p(kind,raw,b,a)
            CROSS JOIN LATERAL (SELECT CASE WHEN t.action='capture' THEN 0 ELSE p.raw END delta) d WHERE p.raw<>0) x"""),parse_float=Decimal)
        for row,expected_row in zip(points['items'],source_rows,strict=True):
            assert datetime.fromisoformat(row['created_at'])==datetime.fromisoformat(expected_row['created_at'])
            assert row==dict(expected_row,created_at=row['created_at'])
        for user_id in (ordinary_id,archived_id):
            expected_rows=[r for r in points['items'] if r['user_id']==user_id]
            assert call(points_path+'?'+urlencode({'user_id':user_id,'page_size':50}),200,token=admin_token)['data']['items']==expected_rows
        historical=call('/api/v1/admin/groups/'+access['historical_source']+'/duplicate',200,token=admin_token,
                        method='POST',idempotency_key='fixture-historical-copy')['data']
        assert historical['id']==priced and historical['name']=='migration-catalog'
        print('PASS: historical PG duplicate operation recovered the original group UUID',flush=True)
        if browser:
            addr=docker('port',tag+'-restored','8080/tcp').stdout.strip()
            me=call('/api/v1/auth/me',200,token=admin_token)['data']
            subprocess.run(['node',root/'scripts/check-point-changes.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token,owner=ordinary_id)))
            subprocess.run(['node',root/'scripts/check-balance-history.cjs'],check=True,text=True,timeout=130,
                           input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token,owner=ordinary_id,count=17)))
            subprocess.run(['node',root/'scripts/check-legacy-breakdown.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps({'base':'http://'+addr,'adminToken':admin_token,'profile':{'id':me['id'],'email':me['email'],'role':me['role']},'groupId':access['priced'],'ordinaryId':ordinary_id,'archivedId':archived_id}))
            subprocess.run(['node',root/'scripts/check-legacy-login.cjs'],check=True,text=True,timeout=80,
                           input=json.dumps({'endpoint':'http://'+addr,'id':ordinary_id,'password':passwords['normal'],'access':True,'keys':True,'usage':True}))
            subprocess.run(['node',root/'scripts/check-user-grants.cjs'],check=True,text=True,timeout=120,
                           input=json.dumps({'base':'http://'+addr,'adminToken':admin_token,'normalToken':normal_token,
                                             'admin':{'id':me['id'],'email':me['email'],'role':me['role']},'owner':ordinary_id}))
            def ranks():
                return [(g['id'],g['sort_order']) for g in call('/api/v1/admin/groups/all?include_inactive=true',200,token=admin_token)['data']]
            source_ranks = [line.split('|') for line in sql('SELECT id,sort_order FROM groups WHERE deleted_at IS NULL ORDER BY sort_order,id LIMIT 1000').splitlines()]
            assert ranks() == [(gid,int(rank)) for gid,rank in source_ranks]
            subprocess.run(['node',root/'scripts/check-group-sort.cjs'],check=True,text=True,timeout=90,
                           input=json.dumps({'base':'http://'+addr,'token':admin_token,'user':{'id':me['id'],'email':me['email'],'role':me['role']}}))
            saved_ranks = ranks()
            assert saved_ranks != [(gid,int(rank)) for gid,rank in source_ranks]
            # User migration retains the routing UUID, but a separate account JSON import gets a new ID.
            accounts='/api/v1/admin/accounts'
            imported=call(accounts+'/data',200,{'data':{'accounts':[{'name':'rate-fixture','type':'apikey','platform':'openai','credentials':{'api_key':secrets.token_urlsafe(32)}}],'proxies':[]}},admin_token)
            assert imported['data']['account_created']==1
            row,=call(accounts+'?search=rate-fixture',200,token=admin_token)['data']['items']
            assert row['id']!=access['routing_account'] and call(accounts+'/'+row['id'],200,token=admin_token)['data']['name']=='rate-fixture'
            subprocess.run(['node',root/'scripts/check-group-edit-read.cjs'],check=True,text=True,timeout=90,
                           input=json.dumps({'base':'http://'+addr,'user':{'id':me['id'],'email':me['email'],'role':me['role']},'token':admin_token,'id':priced,'references':[{'id':access['routing_account']}],'savePrices':True}))
            edit_path='/api/v1/admin/groups/'+access['plan']
            subprocess.run(['node',root/'scripts/check-group-edit-read.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps({'base':'http://'+addr,'user':{'id':me['id'],'email':me['email'],'role':me['role']},'token':admin_token,'id':access['plan'],'saveLimits':True}))
            copy_links=exercise_copy(root,tag+'-restored','/data/restored','http://'+addr,call,
                                     {k:me[k] for k in ('id','email','role')},admin_token,access['plan'])
            saved_edit=call(edit_path,200,token=admin_token)['data']
            assert saved_edit['description']=='subscription edit 390' and saved_edit['daily_limit_points']==0
        addr=docker('port',tag+'-restored','8080/tcp').stdout.strip()
        verify_recoverable(call,'http://'+addr,admin_token,recoverable,root,browser)
        attr_path=f'/api/v1/admin/users/{ordinary_id}/attributes'
        prior_attr,=call(attr_path,200,token=admin_token)['data']
        assert (prior_attr['id'],prior_attr['attribute_id'],prior_attr['value'])==(attr_row_id,attr_id,'North Fixture')
        if browser or attributes_browser:
            admin=call('/api/v1/auth/me',200,token=admin_token)['data']
            subprocess.run(['node',root/'scripts/check-user-attributes.cjs'],check=True,text=True,timeout=110,
                input=json.dumps(dict(base='http://'+addr,user={k:admin[k] for k in ('id','email','role')},token=admin_token,
                                      owner=ordinary_id,attribute=attr_id,initial='North Fixture')))
            edited_value='region-390'
        else:
            edited_value='updated fixture'
            call(attr_path,200,{'values':{attr_id:edited_value}},admin_token,method='PUT')
        if browser:
            subprocess.run(['node',root/'scripts/check-user-levels.cjs'],check=True,text=True,timeout=120,
                input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token)))
            saved_levels=call('/api/v1/admin/users/level-rules',200,token=admin_token)['data']
            old_rule=next(r for r in saved_levels if r['name']=='last-14-days')
            assert old_rule['reference_count']==old_rule['assigned_user_count']+2
            path='/api/v1/admin/users/level-rules/'+old_rule['id']
            kept=[{'id':t['id'],'name':t['name'],'sort_order':t['sort_order'],'min_spend':int(t['min_spend'])} for t in old_rule['tiers'] if t['id']!=tier]
            assert call(path,409,{'tiers':kept},admin_token,method='PUT')['reason']=='USER_LEVEL_RULE_REFERENCED'
            assert call(path,200,token=admin_token)['data']==old_rule
            subprocess.run(['node',root/'scripts/check-user-edit.cjs'],check=True,text=True,timeout=100,
                input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token,owner=recoverable[0]['id'])))
            directory='/api/v1/admin/users'
            def directory_limits():
                page=call(directory+'?page_size=100',200,token=admin_token)['data']
                assert len(page['items'])==page['total']
                return {row['id']:(row['concurrency'],row['rpm_limit']) for row in page['items']}
            prior_limits=directory_limits()
            call(directory+'/batch-limits',403,{'all':True,'rpm_limit':777},normal_token)
            assert directory_limits()==prior_limits
            selected=[ordinary_id,admin_id]
            expected_limits={**prior_limits,**{uid:(13,0) for uid in selected}}
            subprocess.run(['node',root/'scripts/check-bulk-limits.cjs'],check=True,text=True,timeout=100,
                input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token,targets=selected)))
        docker('restart',tag+'-restored')
        call=ready(tag+'-restored')
        edited_attr,=call(attr_path,200,token=admin_token)['data']
        assert edited_attr=={**prior_attr,'value':edited_value,'updated_at':edited_attr['updated_at']}
        verify_redeem(call,admin_token,normal_token)
        assert order_fixture.verify(call,admin_token,normal_token,orders)==first_orders
        print('PASS: two visible orders, one tombstone, four audit events, exact precision and owners matched after restore and restart',flush=True)
        assert cfg==payment_config.verify(call,admin_token,True)
        print('PASS: payment read configuration, separate public/admin flags, no provider private data, repeat build, restore and restart',flush=True)
        assert call(history_path,200,token=admin_token)['data']==balance_page
        assert call(points_path+'?page_size=100',200,token=admin_token)['data']==points
        print('PASS: point changes, 35 split rows from 18 transactions matched source fields, archived owner and restart',flush=True)
        print('PASS: wallet history reconciled 18 PG records, capture display, owner isolation, restore and restart',flush=True)
        if browser:
            assert directory_limits()==expected_limits
            for uid,jwt in ((ordinary_id,normal_token),(admin_id,admin_token)):
                profile=call('/api/v1/auth/me',200,token=jwt)['data']
                assert (profile['id'],profile['concurrency'],profile['rpm_limit'])==(uid,13,0)
            print('PASS: both original sessions read updated limits after restart; unselected users, wallet and points unchanged',flush=True)
            assert call('/api/v1/admin/users/level-rules',200,token=admin_token)['data']==saved_levels
            created_ids = copy_links.keys() - dict(saved_ranks).keys()
            assert len(created_ids) == 4
            current_ranks = ranks()
            assert [(g,r) for g,r in current_ranks if g not in created_ids] == saved_ranks
            catalog = call('/api/v1/admin/groups/all?include_inactive=true',200,token=admin_token)['data']
            old_by_name = {g['name']:g for g in catalog if g['id'] not in created_ids}
            new_rows = [g for g in catalog if g['id'] in created_ids]
            assert sum(g['status']=='inactive' for g in new_rows)==2
            for g in new_rows:
                assert g['sort_order'] == (old_by_name[g['name'].rsplit(' (Copy',1)[0]]['sort_order'] if g['status']=='inactive' else 0)
            verify_copy_http(call,admin_token,copy_links)
            assert call(edit_path,200,token=admin_token)['data']==saved_edit
            price,=call('/api/v1/admin/groups/'+priced,200,token=admin_token)['data']['model_pricing']
            assert price['input_price']==Decimal('0.00000000125') and price['reasoning_effort_multipliers']=={'high':Decimal('1.125')}
        for user in recoverable:
            profile=call('/api/v1/auth/me',200,token=user['session'])['data']
            assert profile['id']==user['id'] and profile['bonus_balance']==Decimal('1.00000003')
        if browser:
            addr=docker('port',tag+'-restored','8080/tcp').stdout.strip()
            routes=route_fixture.exercise_routes(root,'http://'+addr,admin_token,{k:me[k] for k in ('id','email','role')},
                access['composite'],'disabled-access-fixture',route_seed)
        def route_request(source_account, proxy, credential, extra_proxies=()):
            row = dict(name='ordinary route fixture',platform='openai',type='oauth',credentials={'access_token':credential})
            if source_account == routed_account:
                row['extra'] = {'codex_7d_used_percent':23}
            if proxy is not None:
                row['proxy_key'] = proxy['proxy_key']
            bundle = {'accounts':[row],'proxies':([proxy] if proxy is not None else []) + list(extra_proxies)}
            return dict(data=bundle,migration_origin=dict(source_id=source,source_account_id=source_account,
                        sha256=hashlib.sha256(json.dumps(bundle).encode()).hexdigest()))

        backup_proxy = dict(name='source backup',protocol='http',host='backup.example.invalid',port=3128,proxy_key='fixture-backup',
                            expires_at=4102444800,expiry_warn_days=7)
        pack = {'proxies': [backup_proxy], 'accounts': [{'name':'Profit history fixture','platform':'openai','type':'oauth',
                'proxy_key':'fixture-backup','notes':source_account_notes,'expires_at':0,
                'credentials':{'access_token':secrets.token_hex(24)}}]}
        origin = dict(source_id=source, source_account_id=profit_owner,
                      sha256=hashlib.sha256(json.dumps(pack).encode()).hexdigest())
        preflight_path = '/api/v1/admin/accounts/data/preflight'
        request = {'data': pack, 'migration_origin': origin}
        reserved = call('/api/v1/admin/proxies',200,dict(name='reserved',protocol='http',
            host='reserved.example.invalid',port=3128,expiry_warn_days=4),admin_token,
            idempotency_key='fixture-reserved-proxy')['data']
        primary = dict(name='assigned primary',protocol='http',host='primary.example.invalid',port=3128,
                       fallback_mode='proxy',expiry_warn_days=0)
        route_token = secrets.token_hex(24)
        exported_primary = {**primary,'proxy_key':'fixture-primary'}
        routed = route_request(routed_account,exported_primary,route_token)
        # The primary cannot be created with a dangling backup or another endpoint of the same name.
        for path in (preflight_path,'/api/v1/admin/accounts/data'):
            assert call(path,409,routed,admin_token)['reason']=='MIGRATION_PROXY_CONFLICT'
        bundled = route_request(routed_account,exported_primary,route_token,[backup_proxy])
        assert call(preflight_path,200,bundled,admin_token)['data']['already_bound'] is False
        ambiguous = route_request(routed_account,exported_primary,route_token,[backup_proxy,backup_proxy])
        assert call(preflight_path,409,ambiguous,admin_token)['reason']=='MIGRATION_PROXY_CONFLICT'
        # Preflight rolls back both proxies. The later import should still create the backup.
        call(preflight_path, 403, request, normal_token)
        mismatch = {**pack, 'accounts': [{**pack['accounts'][0], 'type': 'apikey'}]}
        wrong = {'data': mismatch, 'migration_origin': {**origin, 'sha256': hashlib.sha256(json.dumps(mismatch).encode()).hexdigest()}}
        assert call(preflight_path, 409, wrong, admin_token)['reason']=='MIGRATION_ACCOUNT_KIND_MISMATCH'
        assert call(preflight_path,409,request,admin_token)['reason']=='MIGRATION_ACCOUNT_FALLBACK_CONFLICT'
        original_proxy = dict(name='local origin', protocol='http', host='origin.example.invalid', port=3128, expiry_warn_days=7)
        proxy_import = call('/api/v1/admin/proxies/data',200,{'data':{'accounts':[],'proxies':[original_proxy]}},admin_token)
        assert proxy_import['data']['proxy_created']==1
        duplicate = call('/api/v1/admin/proxies',200,{**original_proxy,'name':'second origin'},admin_token,
                         idempotency_key='fixture-second-fallback-origin')['data']
        assert call(preflight_path,409,request,admin_token)['reason']=='MIGRATION_ACCOUNT_FALLBACK_CONFLICT'
        call('/api/v1/admin/proxies/'+duplicate['id'],200,token=admin_token,method='DELETE')
        direct_pack = {**pack,'accounts':[{k:v for k,v in pack['accounts'][0].items() if k!='proxy_key'}]}
        direct = dict(data=direct_pack,migration_origin={**origin,'sha256':hashlib.sha256(json.dumps(direct_pack).encode()).hexdigest()})
        assert call(preflight_path,409,direct,admin_token)['reason']=='MIGRATION_ACCOUNT_FALLBACK_CONFLICT'
        stale_pack = {**pack, 'accounts': [{**pack['accounts'][0], 'rate_multiplier':0}]}
        stale_request = dict(data=stale_pack,migration_origin={**origin,'sha256':hashlib.sha256(json.dumps(stale_pack).encode()).hexdigest()})
        for path in (preflight_path,'/api/v1/admin/accounts/data'):
            assert call(path,409,stale_request,admin_token)['reason']=='MIGRATION_ACCOUNT_SETTINGS_CONFLICT'
        memberships = int(sql(f"SELECT count(*) FROM account_groups WHERE account_id='{profit_owner}'"))
        matched_proxy = dict(endpoint=True,fallback_mode=True,status=True,expires_at=True,
                             expiry_warn_days=True,backup_endpoint=True)
        matched_standby = dict(matched_proxy,backup_status=True,backup_expires_at=True,backup_expiry_warn_days=True)
        expected_check = {'proxy_routes':dict(current=matched_standby,fallback_origin=matched_proxy),
                          'source_id':source,'source_account_id':profit_owner,'preflight':True,'already_bound':False,
                          'group_memberships':dict(source=memberships,destination=memberships,missing=0,additional=0,
                                                  priority_changed=0,created_at_changed=0,group_state_changed=0),
                          'export_setting_differences':[]}
        assert call(preflight_path, 200, request, admin_token)['data']==expected_check
        assert call(preflight_path, 200, request, admin_token)['data']==expected_check
        receipt = call('/api/v1/admin/accounts/data',200,request,admin_token)['data']
        assert call(preflight_path, 200, request, admin_token)['data']=={**expected_check,'already_bound':True}
        account = receipt['migration_binding']['account_id']
        detail_path = '/api/v1/admin/accounts/'+account
        detail = call(detail_path,200,token=admin_token)['data']
        link = next(entry for entry in detail['account_groups'] if entry['group_id'] == membership_group)
        assert link['created_at'] == '2020-02-29T10:11:12.345678Z' and link['priority'] == 17
        assert link['account_id'] == account and link['group']['id'] == membership_group
        assert detail['proxy']['name']=='source backup' and detail['proxy_fallback_origin_name']=='local origin'
        assert detail['notes']==source_account_notes and detail['expires_at']==0
        assert detail['created_at']=='2020-02-28T23:59:59.123456Z' and detail['updated_at']=='2021-06-01T03:04:05.678901Z'
        assert receipt['proxy_created']==1
        correct_backup_id = detail['proxy_id']
        configured = call('/api/v1/admin/proxies/'+correct_backup_id,200,token=admin_token)['data']
        assert configured['fallback_mode']=='none' and configured['backup_proxy_id']==reserved['id']
        original_id = detail['proxy_fallback_origin_id']
        call(detail_path+'/revert-proxy-fallback',200,{},admin_token)
        edited_time = call(detail_path,200,token=admin_token)['data']['updated_at']
        assert edited_time != detail['updated_at']
        after_revert = call(preflight_path,200,request,admin_token)['data']
        assert after_revert=={**expected_check,'already_bound':True,'proxy_routes':{
            'current':{'endpoint':False},'fallback_origin':{'endpoint':False}}}
        repeated = call('/api/v1/admin/accounts/data',200,{'data':pack,'migration_origin':origin},admin_token)['data']
        assert repeated['migration_binding']==receipt['migration_binding']
        detail = call(detail_path,200,token=admin_token)['data']
        assert detail['proxy_id']==original_id and detail['proxy_fallback_origin_id'] is None
        assert detail['updated_at']==edited_time
        def copy_bundle(old_id, name, extra):
            bundle = dict(proxies=[],accounts=[dict(name=name,platform='openai',type='apikey',
                credentials=dict(api_key=copy_secret),extra=extra)])
            origin = dict(source_id=source,source_account_id=old_id,sha256=hashlib.sha256(json.dumps(bundle).encode()).hexdigest())
            return dict(data=bundle,migration_origin=origin,confirm_existing_credentials=True)

        def retry_copy(source_id, status, replayed=None):
            return call('/api/v1/admin/accounts/'+source_id+'/duplicate',status,token=admin_token,
                        method='POST',idempotency_key=copy_key,replayed=replayed)

        assert retry_copy(copy_source,409)['reason']=='MIGRATION_DUPLICATE_CONFLICT'
        copy_data_path = '/api/v1/admin/accounts/data'
        source_binding = call(copy_data_path,200,copy_bundle(copy_source,'copy migration source',{}),admin_token)['data']['migration_binding']
        assert retry_copy(source_binding['account_id'],409)['reason']=='MIGRATION_DUPLICATE_CONFLICT'
        for path in (preflight_path,copy_data_path):
            wrong_copy = copy_bundle(copy_target,'copy migration source (Copy)',{})
            assert call(path,409,wrong_copy,admin_token)['reason']=='MIGRATION_DUPLICATE_CONFLICT'
        correct_copy = copy_bundle(copy_target,'copy migration source (Copy)',{'duplicate_operation_id':copy_op})
        assert call(preflight_path,200,correct_copy,admin_token)['data']['already_bound'] is False
        copy_binding = call(copy_data_path,200,correct_copy,admin_token)['data']['migration_binding']
        recovered = retry_copy(copy_source,200,False)['data']
        assert recovered['id']==copy_binding['account_id'] and recovered['schedulable'] is False
        assert retry_copy(source_binding['account_id'],200,True)['data']==recovered
        other_proxy = {**original_proxy,'proxy_key':'fixture-other-route'}
        for source_account, proxy in [(routed_account,None),(routed_account,other_proxy),(spark_parent,backup_proxy)]:
            wrong_route = route_request(source_account,proxy,route_token)
            for path in (preflight_path,'/api/v1/admin/accounts/data'):
                assert call(path,409,wrong_route,admin_token)['reason']=='MIGRATION_ACCOUNT_ROUTE_CONFLICT'
        assert call(preflight_path,200,route_request(spark_parent,None,route_token),admin_token)['data']['already_bound'] is False
        primary_id = call('/api/v1/admin/proxies',200,{**primary,'backup_proxy_id':original_id},admin_token,
                          idempotency_key='fixture-primary-route')['data']['id']
        # The pinned single-account export omits the backup name outside the selection.
        primary_path = '/api/v1/admin/proxies/'+primary_id
        for path in (preflight_path,'/api/v1/admin/accounts/data'):
            assert call(path,409,routed,admin_token)['reason']=='MIGRATION_ACCOUNT_ROUTE_CONFLICT'
        assert call(primary_path,200,token=admin_token)['data']['backup_proxy_id']==original_id
        call(primary_path,200,{'backup_proxy_id':correct_backup_id},admin_token,method='PUT')
        assert call(preflight_path,200,routed,admin_token)['data']['already_bound'] is False
        call(primary_path,200,token=admin_token,method='DELETE')
        backup_path = '/api/v1/admin/proxies/'+correct_backup_id
        for changed,original in [({'expiry_warn_days':2},{'expiry_warn_days':7}),
                                 ({'expires_at':4102444801},{'expires_at':4102444800}),
                                 ({'status':'inactive'},{'status':'active'})]:
            call(backup_path,200,changed,admin_token,method='PUT')
            for path in (preflight_path,'/api/v1/admin/accounts/data'):
                assert call(path,409,routed,admin_token)['reason']=='MIGRATION_ACCOUNT_ROUTE_CONFLICT'
            call(backup_path,200,original,admin_token,method='PUT')
        decoy = call('/api/v1/admin/proxies',200,dict(name=backup_proxy['name'],protocol='http',
            host='other-backup.example.invalid',port=3128),admin_token,idempotency_key='fixture-decoy-backup')['data']
        receipt = call('/api/v1/admin/accounts/data',200,routed,admin_token)['data']
        assert receipt['proxy_created']==1
        binding = receipt['migration_binding']
        routed_detail = call('/api/v1/admin/accounts/'+binding['account_id'],200,token=admin_token)['data']
        restored_primary = call('/api/v1/admin/proxies/'+routed_detail['proxy_id'],200,token=admin_token)['data']
        assert restored_primary['id']!=primary_id and restored_primary['backup_proxy_id']==correct_backup_id
        assert routed_detail['proxy_fallback_origin_id'] is None
        call('/api/v1/admin/proxies/'+decoy['id'],200,token=admin_token,method='DELETE')
        assert routed_detail['updated_at']=='2023-04-05T02:12:13.654321Z'
        assert call('/api/v1/admin/accounts/data',200,routed,admin_token)['data']['migration_binding']==binding
        call(backup_path,200,{'expiry_warn_days':2},admin_token,method='PUT')
        # An administrator can create another row for either bound endpoint.
        # Its independent policy must not affect the assigned pair's audit.
        duplicates = [
            call('/api/v1/admin/proxies',200,dict(name='also '+p['name'],host=p['host'],
                 port=p['port'],protocol=p['protocol']),admin_token,
                 idempotency_key='fixture-bound-copy-'+label)['data']['id']
            for label,p in [('primary',primary),('backup',backup_proxy)]
        ]
        audit = call(preflight_path,200,routed,admin_token)['data']
        assert audit['already_bound'] is True
        assert audit['proxy_routes']==dict(current=dict(matched_proxy,backup_endpoint=True,backup_status=True,
            backup_expires_at=True,backup_expiry_warn_days=False),fallback_origin={'endpoint':True})
        assert call('/api/v1/admin/accounts/data',200,routed,admin_token)['data']['migration_binding']==binding
        assert call(backup_path,200,token=admin_token)['data']['expiry_warn_days']==2
        for duplicate_id in duplicates:
            call('/api/v1/admin/proxies/'+duplicate_id,200,token=admin_token,method='DELETE')
        call(backup_path,200,{'expiry_warn_days':7},admin_token,method='PUT')
        def legacy_copy(account_id, label, status, replayed=None):
            return call('/api/v1/admin/accounts/'+account_id+'/duplicate',status,token=admin_token,method='POST',
                        idempotency_key='copy-receipt-'+label,replayed=replayed)
        for path_id in (copy_source, source_binding['account_id']):
            saved = legacy_copy(path_id,'historical',200,True)['data']
            assert (saved['name'],saved['id'])==(copy_snapshot['name'],copy_target)
            assert saved['credentials_status']=={'has_api_key':True} and copy_secret not in json.dumps(saved, default=str)
        assert legacy_copy(account,'historical',409)['reason']=='IDEMPOTENCY_KEY_CONFLICT'
        assert legacy_copy(copy_source,'broken',503)['reason']=='IDEMPOTENCY_STORE_UNAVAILABLE'
        assert legacy_copy(copy_source,'pending',409)['reason']=='IDEMPOTENCY_IN_PROGRESS'
        assert legacy_copy(copy_source,'backoff',409)['reason']=='IDEMPOTENCY_RETRY_BACKOFF'
        adopted = legacy_copy(copy_source,'retry',200,False)['data']
        assert adopted['id']!=copy_binding['account_id'] and adopted['schedulable'] is False
        assert legacy_copy(source_binding['account_id'],'retry',200,True)['data']==adopted
        fp_path = '/api/v1/admin/accounts/'+account+'/model-fingerprint/history?page_size=100'
        call(fp_path,403,token=normal_token)
        fp_history = call(fp_path,200,token=admin_token)['data']['items']
        fp_row, = [f for f in fp_history if f['id']==fingerprint_run]
        assert (fp_row['model'],fp_row['status']) == (fingerprint_model,'completed')
        schedule_path = '/api/v1/admin/accounts/'+account+'/model-fingerprint/schedule'
        call(schedule_path,403,token=normal_token)
        schedule = call(schedule_path,200,token=admin_token)['data']
        assert schedule['enabled'] is False and schedule['account_id']==account and schedule['tests_per_day']==3
        assert schedule['time_window']==dict(start_hour=9,end_hour=12,timezone='Asia/Shanghai')
        assert schedule['options']['model_id']==fingerprint_model and schedule['next_run_at']=='2024-01-02T01:00:00.123456Z'
        assert 'user_id' not in schedule
        plans = call('/api/v1/admin/accounts/'+account+'/scheduled-test-plans',200,token=admin_token)
        plan, = [p for p in plans if p['id']==test_plan]
        assert plan['account_id']==account and plan['next_run_at'] is None and plan['enabled'] is False
        assert plan['auto_recover'] is True and plan['max_results']==1 and plan['model_id']=='fixture-model'
        test_path = '/api/v1/admin/scheduled-test-plans/'+test_plan+'/results'
        call(test_path,403,token=normal_token)
        row, = call(test_path,200,token=admin_token)
        assert row['id']==test_result and row['plan_id']==test_plan and row['status']=='failed'
        assert (row['response_text'],row['error_message'],row['latency_ms']) == (test_output,'fixture failure',123)
        assert row['started_at']=='2024-01-01T00:00:00.123456Z' and row['finished_at']=='2024-01-01T00:00:00.246456Z'
        listed = call('/api/v1/admin/accounts/profit?search='+account,200,token=admin_token)['data']['items']
        assert len(listed)==1 and listed[0]['created_at']=='2020-02-28T23:59:59.123456Z'
        # The application timezone is Asia/Shanghai, so the source account was created on Feb 29.
        history = call('/api/v1/admin/accounts/'+account+'/profit?to=2020-02-29',200,token=admin_token)['data']
        assert history['total']==1 and history['history'][0]['date']=='2020-02-29'
        assert history['history'][0]['profit_points']==Decimal('-0.0000000001')
        print('PASS: restored PG account creation time, local start date and historical profit through bound account import', flush=True)
        docker('exec',tag+'-restored','easyapi','backup','/data/after-user-restore.sqlite')
        docker('cp',tag+'-restored:/data/after-user-restore.sqlite',str(target.parent/'after-user-restore.sqlite'))
        restored_bytes = (target.parent/'after-user-restore.sqlite').read_bytes()
        assert copy_secret.encode() not in restored_bytes
        assert balance_note.encode() not in restored_bytes
        assert payment_config.MARKER.encode() not in restored_bytes and test_output.encode() not in restored_bytes
        del restored_bytes
        # Group edits and user restores must not reprice archived usage, costs or wallet debits.
        assert snapshot(target.parent/'after-user-restore.sqlite')[:4] == first[:4]
        with sqlite3.connect((target.parent/'after-user-restore.sqlite').as_uri()+'?mode=ro',uri=True) as db:
            verify_profit(db)
            observed = db.execute("""SELECT json_extract(sample.value,'$.observed') FROM upstream_account_data d,
                json_each(d.quota_projection,'$.samples') sample WHERE d.account_id=?
                AND json_extract(sample.value,'$.source')='openai_passive'""",(binding['account_id'],)).fetchall()
            assert observed==[(int(sql(f"SELECT (extract(epoch FROM updated_at)*1000000)::bigint FROM accounts WHERE id='{routed_account}'")),)]
            verify_platform_quotas(db)
            verify_passkey_archive(db)
            print('PASS: two source profit days and zero subscription cost retained IDs, decimals and timestamps after restore',flush=True)
            verify_grants(db)
            print('PASS: MCP grant owners, read-only flags, expiry and microsecond revocations match PG after restore',flush=True)
            assert db.execute('SELECT id,created_us,value FROM user_attribute_values WHERE user_id=? AND attribute_id=?',(ordinary_id,attr_id)).fetchall()==[(attr_row_id,int(attr_created_us),edited_value)]
            print('PASS: updated migrated attribute retained original PG UUID and microsecond creation time after candidate restore, restart and backup',flush=True)
            grant_fixture.verify(db,sql,source,archived_id,recoverable)
            pending_fixture.verify(db,source,pending_rows)
            cards_fixture.verify(db,source,card_rows)
            print('PASS: issued ledger matches PostgreSQL in all 16 fields after two builds and restore; old disabled user switch and admin scope verified',flush=True)
            print('PASS: pending records in all three states match PG in every field after candidate restore/restart, with no grant replay',flush=True)
            hold_fixture.verify(db,sql,source,recoverable)
            order_fixture.snapshot(db,source,orders[1])
            print('PASS: restored 6 holds, 4 allocations and 2 payment refunds field-for-field; held debt, owner and grant differences preserved without changing balances',flush=True)
            print('PASS: restored six PG grants field-for-field, three owner-level differences and exact recharge policy; no grant replay',flush=True)
            if browser: verify_copy_snapshot(db,copy_links)
            if browser:
                assert {uid:(c,r) for uid,c,r in db.execute('SELECT id,concurrency,rpm_limit FROM users WHERE deleted_at IS NULL')}==expected_limits
                edited, delta = db.execute('SELECT username,(SELECT sum(concurrency_delta) FROM user_admin_edit_events WHERE user_id=u.id) FROM users u WHERE id=?',(recoverable[0]['id'],)).fetchone()
                assert edited=='reader-390' and delta==3
            assert db.execute('SELECT count(*) FROM user_restore_audit').fetchone()==(2,)
            for u in recoverable:
                row=db.execute('SELECT i.identity_id,i.verified_at,i.source,a.actor_id,u.deleted_at,f.last_step FROM users u JOIN email_login_identities i ON i.user_id=u.id JOIN user_restore_audit a ON a.user_id=u.id JOIN totp_factors f ON f.user_id=u.id WHERE u.id=?',(u['id'],)).fetchone()
                assert row==(u['identity_id'],None,'legacy',admin_id,None,u['used_step'])
        if browser:
            addr=docker('port',tag+'-restored','8080/tcp').stdout.strip()
            subprocess.run(['node',root/'scripts/check-group-delete.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps(dict(base='http://'+addr,user={k:me[k] for k in ('id','email','role')},token=admin_token,targets=[priced,access['plan']])))
            docker('restart',tag+'-restored');call=ready(tag+'-restored')
            route_fixture.verify_http(call,admin_token,routes)
            for gid in (priced,access['plan']): call('/api/v1/admin/groups/'+gid,404,token=admin_token)
            docker('exec',tag+'-restored','easyapi','backup','/data/after-delete.sqlite')
            after=target.parent/'after-delete.sqlite';prior=target.parent/'after-user-restore.sqlite'
            docker('cp',tag+'-restored:/data/after-delete.sqlite',str(after))
            assert snapshot(after)==snapshot(prior)
            with sqlite3.connect(after.as_uri()+'?mode=ro',uri=True) as db:
                route_fixture.verify_snapshot(db,routes)
                db.execute('ATTACH DATABASE ? AS prior',(prior.as_uri()+'?mode=ro',))
                ids=(priced,access['plan'])
                for table in ('user_allowed_groups','upstream_account_groups'):
                    assert db.execute(f'SELECT count(*) FROM {table} WHERE group_id IN (?,?)',ids).fetchone()==(0,)
                for table in ('composite_model_routes','user_subscriptions'):
                    cond='group_id IN (?,?)' if table=='composite_model_routes' else 'group_id=?'
                    args=ids if table=='composite_model_routes' else (access['plan'],)
                    assert db.execute(f'SELECT count(*) FROM prior.{table} WHERE {cond} AND deleted_at IS NULL',args).fetchone()[0]>0
                    assert db.execute(f'SELECT count(*) FROM {table} WHERE {cond} AND deleted_at IS NULL',args).fetchone()==(0,)
                    assert db.execute(f'SELECT count(*) FROM {table} a JOIN prior.{table} b USING(id) WHERE b.deleted_at IS NOT NULL AND a.deleted_at IS NOT b.deleted_at').fetchone()==(0,)
                    assert db.execute(f'SELECT count(*) FROM {table}').fetchone()==db.execute(f'SELECT count(*) FROM prior.{table}').fetchone()
                assert db.execute('SELECT count(*) FROM personal_keys a JOIN prior.personal_keys b USING(id) WHERE a.group_id IS NOT b.group_id').fetchone()==(0,)
            print('PASS: migrated group deletion retained route/subscription tombstones, key bindings, history and wallet after restart',flush=True)
        if browser or attributes_browser:
            definition_fixture.exercise(docker,ready,root,tag+'-restored',target.parent/'after-user-restore.sqlite',
                                        admin_token,admin,ordinary_id,attr_id,attr_row_id,edited_value)
        mixed_history.exercise(docker, start, ready, admin_login, tag, target.parent/'after-user-restore.sqlite',
                               admin_id, ordinary_id, root, browser or mixed_browser)
        verify_migrated_user_purge(docker, ready, tag+'-restored', admin_token, normal_token,
                                   ordinary_id, target.parent)
    finally:
        clean('rm','-f',tag+'-mfa-password-restore')
        clean('rm','-f',tag+'-password-restore')
        for suffix in ('-proxy-restore','-bulk-action-restore','-assign-restore','-quota-restore','-extend-restore','-issue-restore','-issue','-weekly-restore','-weekly','-lifecycle-restore','-scheduled-restore','-scheduled','-activation-restore','-archive-restore','-archive','-mixed','-restored','-repeat','-created','-off','','-seed'): clean('rm','-f',tag+suffix)
        clean('volume','rm',data,secrets_vol)
    assert before==(digest(),source_digest())
    sql(f"DELETE FROM user_group_rate_multipliers WHERE (user_id,group_id) IN (('{ordinary_id}','{priced}'),('{ordinary_id}','{other}'),('{admin_id}','{priced}'),('{archived_id}','{priced}'))")
    sql("DELETE FROM mcp_oauth_grants WHERE id IN ('dir-live','dir-revoked','dir-expired')")
    if fixture_mcp_key:
        sql("DELETE FROM security_secrets WHERE key='mcp_oauth_client_id_key' AND value=repeat('fixture-',8)")
    for row in card_rows: sql(f"DELETE FROM subscription_reset_cards WHERE id='{row['id']}'")
    cards_fixture.clear_keys(sql)
    for row in pending_rows: sql(f"DELETE FROM pending_subscriptions WHERE id='{row['id']}'")
    cleanup_holds()
    cleanup_orders()
    cleanup_config()
    sql("DELETE FROM settings WHERE key IN ('default_balance','default_subscriptions')")
    if email_blacklist:
        sql("DELETE FROM settings WHERE key='registration_email_blacklist'")
    sql(f"DELETE FROM auth_identities WHERE id='{email_identity}'")
    for identity, _, _ in ding_rows:
        sql(f"DELETE FROM auth_identities WHERE id='{identity}'")
    for identity in oauth_ids: sql(f"DELETE FROM auth_identities WHERE id='{identity}'")
    for u in recoverable: sql(f"DELETE FROM users WHERE id='{u['id']}'")
    print('PASS: two PG-derived archived users restored with original password and distinct MFA; replay denied, restart retained access, wallet, original identity and audit reconciled',flush=True)
    print('PASS: persistent panel candidate, email ownership projection and archive conflict, admin scopes 6/5/1, exact account pricing, private user history, unchanged inputs, restart and restore', flush=True)


def verify_migrated_password(docker, call, start, tag, owner_id, original):
    login = '/api/v1/auth/login'
    me = '/api/v1/auth/me'
    refresh = '/api/v1/auth/refresh'
    account = {'email':'normal@example.test','password':original}
    replacement = secrets.token_urlsafe(24)
    sessions = [call(login,200,account)['data'] for _ in range(2)]
    profile = call(me,200,token=sessions[0]['access_token'])['data']
    assert profile['id'] == owner_id
    reply = call('/api/v1/user/password',200,{'old_password':original,'new_password':replacement},
                 sessions[0]['access_token'],method='PUT')
    assert reply['data'] == {'message':'Password changed successfully'}
    for session in sessions:
        call(me,401,token=session['access_token'])
        call(refresh,401,{'refresh_token':session['refresh_token']})
    call(login,401,account)
    new_account = {**account,'password':replacement}
    renewed = call(login,200,new_account)['data']
    docker('exec',tag+'-repeat','easyapi','backup','/data/password-change.sqlite')
    docker('exec',tag+'-repeat','easyapi','restore','/data/password-change.sqlite','/data/password-restore')
    restored = start(tag+'-password-restore','/data/password-restore','repeat-key')
    restored(me,401,token=renewed['access_token'])
    restored(refresh,401,{'refresh_token':renewed['refresh_token']})
    restored(login,401,account)
    restored_session = restored(login,200,new_account)['data']
    restored_profile = restored(me,200,token=restored_session['access_token'])['data']
    for field in ('id','email','role','status','recharge_balance','bonus_balance'):
        assert restored_profile[field] == profile[field]
    print('PASS: imported bcrypt password changed once, both prior sessions revoked, new password and original wallet verified after fresh-directory restore',flush=True)


def verify_migrated_user_purge(docker, ready, name, admin, member, owner, scratch):
    def snapshot(label):
        path = '/data/purge-' + label + '.sqlite'
        docker('exec', name, 'easyapi', 'backup', path)
        dest = scratch / ('purge-' + label + '.sqlite')
        docker('cp', name + ':' + path, str(dest))
        return dest.as_uri() + '?mode=ro'

    call = ready(name)
    call('/api/v1/auth/me', 200, token=member)
    before = snapshot('before')
    path = '/api/v1/admin/users/' + owner
    call(path, 200, token=admin, method='DELETE')
    docker('restart', name)
    call = ready(name)
    call('/api/v1/auth/me', 401, token=member)
    call(path, 404, token=admin)
    with sqlite3.connect(snapshot('after'), uri=True) as db:
        db.execute('ATTACH DATABASE ? AS prior', (before,))
        assert not db.execute('PRAGMA foreign_key_check').fetchall()
        for table in ('wallet_balances', 'legacy_wallet_holds', 'legacy_wallet_history',
                      'personal_keys', 'legacy_usage_history', 'payment_history_records'):
            predicate = 'user_id=?'
            if table == 'payment_history_records':
                predicate = """(kind='order' AND parent=?1) OR (kind='audit' AND parent IN
                    (SELECT id FROM prior.payment_history_records WHERE kind='order' AND parent=?1))"""
            assert db.execute(f'SELECT count(*) FROM prior.{table} WHERE {predicate}', (owner,)).fetchone()[0] > 0, table
            sort = 'user_id' if table == 'wallet_balances' else 'id'
            if table == 'payment_history_records':
                sort = 'kind,id'
            expected = db.execute(f'SELECT * FROM prior.{table} WHERE NOT ({predicate}) ORDER BY {sort}', (owner,)).fetchall()
            assert db.execute(f'SELECT * FROM {table} ORDER BY {sort}').fetchall() == expected, table
        assert db.execute('SELECT * FROM legacy_payment_refunds ORDER BY id').fetchall() == db.execute(
            'SELECT * FROM prior.legacy_payment_refunds ORDER BY id').fetchall()
        assert db.execute('SELECT count(*) FROM legacy_payment_refunds WHERE user_id<>? AND requested_by=?',
                          (owner, owner)).fetchone() == (1,)
    print('PASS: migrated member purge removed owned assets, keys, usage and orders; other owners retained their rows after restart', flush=True)


def verify_migrated_mfa_password(docker, call, start, tag, owner_id, original, admin_token, seed, last_step):
    login = '/api/v1/auth/login'
    second_factor = login + '/2fa'
    current = {'email':'reused@example.test','password':original}
    changed = {**current,'password':secrets.token_urlsafe(24)}

    def challenge(http, account):
        reply = http(login,200,account)['data']
        assert reply['requires_2fa'] and 'access_token' not in reply and 'refresh_token' not in reply
        return reply['temp_token']

    def finish(http, obsolete, valid, barrier):
        time.sleep(max(0,(barrier+1)*30-time.time()+0.2))
        step = int(time.time())//30
        digest = hmac.digest(seed,step.to_bytes(8,'big'),'sha1')
        offset = digest[-1] & 15
        code = f'{(int.from_bytes(digest[offset:offset+4],"big") & 0x7fffffff)%1000000:06}'
        denied = http(second_factor,400,{'temp_token':obsolete,'totp_code':code})
        assert denied['message'] == 'Invalid or expired 2FA session'
        session = http(second_factor,200,{'temp_token':valid,'totp_code':code})['data']
        assert session['user']['id'] == owner_id and session['user']['role'] == 'admin'
        return session, step

    pending = challenge(call,current)
    call('/api/v1/user/password',200,{'old_password':original,'new_password':changed['password']},admin_token,method='PUT')
    call('/api/v1/auth/me',401,token=admin_token)
    call(login,401,current)
    session, step = finish(call,pending,challenge(call,changed),last_step)
    pending = challenge(call,changed)
    docker('exec',tag+'-repeat','easyapi','backup','/data/mfa-password.sqlite')
    docker('exec',tag+'-repeat','easyapi','restore','/data/mfa-password.sqlite','/data/mfa-password-restore')
    restored = start(tag+'-mfa-password-restore','/data/mfa-password-restore','repeat-key')
    restored('/api/v1/auth/me',401,token=session['access_token'])
    restored('/api/v1/auth/refresh',401,{'refresh_token':session['refresh_token']})
    restored(login,401,current)
    finish(restored,pending,challenge(restored,changed),step)
    print('PASS: migrated admin password changed, old challenges rejected, original TOTP required and accepted after change and fresh-directory restore',flush=True)
