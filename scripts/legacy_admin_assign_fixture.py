"""Exercise manual assignment on the isolated post-quota recovery branch."""
import secrets
from datetime import timedelta
from legacy_admin_subscription_fixture import PATH, instant
from legacy_reset_card_fixture import BULK_MISSING


def exercise(docker, start, ready, login, tag, call, token, step, previous):
    name = tag + '-quota-restore'
    users = '/api/v1/admin/users?search=disabled%40example.test'
    user, = call(users, 200, token=token)['data']['items']
    assert user['email'] == 'disabled@example.test' and user['status'] == 'disabled'
    uid, gid = user['id'], previous['group_id']
    query = '?user_id=' + uid
    pending = PATH + '/pending' + query
    assert call(PATH + query, 200, token=token)['data']['total'] == 0
    assert call(pending, 200, token=token)['data'] == []
    payload = dict(user_id=uid, group_id=gid, validity_days=13, notes='synthetic manual assignment')
    direct = call(PATH + '/assign', 200, payload, token)['data']
    term = direct['subscription']
    assert direct['activation_status'] == 'active' and 'pending_subscription' not in direct
    assert term['User']['Status'] == 'disabled' and term['AssignedBy'] == call('/api/v1/auth/me', 200, token=token)['data']['id']
    receipt = call(PATH + '/assign', 200, payload, token)['data']
    queued = receipt['pending_subscription']
    assert receipt['activation_status'] == 'pending' and queued['blocked_by_subscription_id'] == term['ID']
    assert queued['expected_activation_at'] == term['ExpiresAt'] and queued['source_type'] == 'admin_assignment'
    assert call(PATH + '/assign', 409, payload, token)['reason'] == 'SUBSCRIPTION_PLATFORM_PENDING_EXISTS'

    # The imported owner already has an active and queued OpenAI term. A
    # second owner tests the independent bulk path without another provider.
    extra_group = call('/api/v1/admin/groups', 200, dict(name='Bulk rehearsal', subscription_type='subscription'), token)['data']
    assert extra_group['platform'] == 'openai'
    extra = extra_group['id']
    # This disposable recovery branch imports duplicate signup grants. Prevent
    # automatic issuance to the new test owner before exercising bulk issuance.
    settings = call('/api/v1/admin/settings', 200, {'default_subscriptions': []}, token, method='PUT')['data']
    assert settings['default_subscriptions'] == []
    bulk_user = call('/api/v1/admin/users', 200, dict(email='bulk-rehearsal@example.test', password=secrets.token_urlsafe(24)), token)['data']['id']
    assert bulk_user != uid
    call('/api/v1/admin/users/'+bulk_user, 200, {'status':'disabled'}, token, method='PUT')
    assert call(PATH + '?user_id=' + bulk_user, 200, token=token)['data']['total'] == 0
    assert call(PATH + '/pending?user_id=' + bulk_user, 200, token=token)['data'] == []
    batch = call(PATH + '/bulk-assign', 200, dict(user_ids=[bulk_user, bulk_user, bulk_user], group_id=extra, validity_days=9), token)['data']
    counts = [batch[k] for k in ('success_count','created_count','failed_count','reused_count')]
    assert counts == [2,1,1,0], counts
    assert batch['statuses'] == {bulk_user:'failed'} and len(batch['errors']) == 1
    granted, = batch['subscriptions']
    assert granted['user']['status'] == 'disabled' and granted['assigned_by'] == term['AssignedBy']
    assert granted['user_id'] == bulk_user
    extra_query = '?user_id=' + bulk_user + '&group_id=' + extra
    second, = call(PATH + '/pending' + extra_query, 200, token=token)['data']
    assert second['source_type'] == 'admin_bulk_assignment' and 'source_id' not in second
    assert second['blocked_by_subscription_id'] == granted['id'] and second['expected_activation_at'] == granted['expires_at']

    def check(c, t):
        row, = c(PATH + query + '&group_id=' + gid, 200, token=t)['data']['items']
        assert (row['id'], row['user_id'], row['group_id'], row['assigned_by'], row['expires_at']) == (term['ID'], uid, gid, term['AssignedBy'], term['ExpiresAt'])
        assert row['reset_cards']['available_count'] == 0 and row['notes'] == payload['notes']
        waiting, = c(pending + '&group_id=' + gid, 200, token=t)['data']
        assert all(waiting[k] == v for k, v in queued.items()) and waiting['reset_card_count'] == 0
        stored = c(PATH + '/' + previous['id'], 200, token=t)['data']
        for k in ('daily_window_start','weekly_window_start','monthly_window_start','expires_at','reset_cards'):
            assert stored[k] == previous[k], k
        assert c(users, 200, token=t)['data']['items'][0]['status'] == 'disabled'
        stored_bulk, = c(PATH + extra_query, 200, token=t)['data']['items']
        for k in ('id','group_id','user_id','assigned_by','starts_at','expires_at','reset_cards'):
            assert stored_bulk[k] == granted[k], k
        assert c(PATH + '/pending' + extra_query, 200, token=t)['data'] == [second]

    docker('kill', '-s', 'KILL', name)
    docker('start', name)
    check(ready(name), token)
    docker('exec', name, 'easyapi', 'backup', '/data/assign.sqlite')
    docker('exec', name, 'easyapi', 'restore', '/data/assign.sqlite', '/data/assign-restored')
    restored = start(tag + '-assign-restore', '/data/assign-restored', 'archive-key')
    restored(PATH + query, 401, token=token)
    fresh, barrier = login(restored, step)
    check(restored, fresh)
    print('PASS: PG manual assignment kept imported user disabled, one real term, one queue, original quota/card ledger, SIGKILL and fresh-login restore', flush=True)
    print('PASS: PG bulk assignment preserved the direct term, source-tagged queue and earlier rights across SIGKILL and new-directory MFA restore', flush=True)

    def action_request(sid):
        return dict(subscription_ids=[sid,BULK_MISSING],action='extend',days=2)

    def receipt(sid):
        return dict(success_count=1,failed_count=1,results=[dict(subscription_id=sid,success=True),dict(subscription_id=BULK_MISSING,success=False,error='subscription not found')])

    bulk_path=PATH+'/bulk-action'
    imported=action_request(previous['id'])
    for key in ('ba-busy','ba-corrupt'):
        assert restored(bulk_path,503,imported,fresh,idempotency_key=key)['reason']=='IDEMPOTENCY_STORE_UNAVAILABLE'
    assert restored(bulk_path,409,{**imported,'days':3},fresh,idempotency_key='ba-old')['reason']=='IDEMPOTENCY_KEY_CONFLICT'
    assert restored(bulk_path,200,imported,fresh,idempotency_key='ba-old')['data']==receipt(previous['id'])
    check(restored,fresh)
    new=action_request(granted['id'])
    assert restored(bulk_path,200,new,fresh,idempotency_key='ba-new')['data']==receipt(granted['id'])

    def check_actions(c,t):
        for body,key in ((imported,'ba-old'),(new,'ba-new')):
            assert c(bulk_path,200,body,t,idempotency_key=key)['data']==receipt(body['subscription_ids'][0])
        term_after=c(PATH+'/'+granted['id'],200,token=t)['data']
        assert instant(term_after['expires_at'])==instant(granted['expires_at'])+timedelta(days=2)
        assert term_after['reset_cards']==granted['reset_cards']
        pending_after,=c(PATH+'/pending'+extra_query,200,token=t)['data']
        assert pending_after['id']==second['id'] and pending_after['expected_activation_at']==term_after['expires_at']
        original=c(PATH+'/'+previous['id'],200,token=t)['data']
        for k in ('expires_at','daily_window_start','monthly_window_start','weekly_window_start','reset_cards'):
            assert original[k]==previous[k],k

    name=tag+'-assign-restore'
    docker('kill','-s','KILL',name)
    docker('start',name)
    check_actions(ready(name),fresh)
    docker('exec',name,'easyapi','backup','/data/bulk-action.sqlite')
    docker('exec',name,'easyapi','restore','/data/bulk-action.sqlite','/data/bulk-action-restored')
    recovered=start(tag+'-bulk-action-restore','/data/bulk-action-restored','archive-key')
    recovered(PATH+query,401,token=fresh)
    t,_=login(recovered,barrier)
    check_actions(recovered,t)
    print('PASS: PG bulk action: sanitized old receipt, reserved invalid keys, mixed new batch, exact expiry, blocking queue and card ledger after SIGKILL and fresh MFA restore',flush=True)
