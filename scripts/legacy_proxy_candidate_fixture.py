"""Exercise upstream JSON on a candidate authenticated by a migrated panel admin."""
from decimal import Decimal
import json
import secrets
import subprocess
import time

from legacy_key_fixture import check_key_access


def seed(binary, call, admin, member, owner, keys):
    alias = secrets.token_urlsafe(18)
    rows = [
        {'name':'Migration backup','protocol':'http','host':'127.0.0.1','port':18880},
        {'name':'Migration primary','protocol':'http','host':'127.0.0.1','port':18881,
         'proxy_key':alias,'password':secrets.token_urlsafe(24),'fallback_mode':'proxy',
         'backup_proxy_name':'Migration backup'},
    ]
    # The Go fixture emits its two files on descriptor 3. Only the Python caller
    # receives that pipe; ordinary Go test output is discarded.
    run = subprocess.run(
        ['sh','-c','exec 3>&1; exec "$1" -test.run=^TestEasyApiProxyWire$ >/dev/null','sh',str(binary)],
        input=json.dumps({'proxies':rows,'accounts':[]}).encode(), capture_output=True, timeout=60)
    if run.returncode != 0:
        raise RuntimeError('pinned Go exporters failed to build the synthetic files')
    files = json.loads(run.stdout)
    wallet = user_state(call,admin,owner)
    check_key_access(call,member,keys)
    call('/api/v1/admin/accounts/data',403,{'data':files['accountFile']},member)
    proxies = call('/api/v1/admin/proxies/data',200,{'data':files['proxyFile']},admin)['data']
    assert proxies['proxy_created'] == 2 and not proxies['proxy_failed']
    body = {'data':files['accountFile'],'skip_default_group_bind':True}
    receipt = call('/api/v1/admin/accounts/data',200,body,admin)['data']
    assert (receipt['account_created'],receipt['proxy_reused'],receipt['account_failed']) == (1,1,0)
    assert call('/api/v1/admin/accounts/data',200,body,admin)['data'] == receipt
    deadline = time.monotonic() + 10
    while True:
        proxy_rows = call('/api/v1/admin/proxies?search=Migration',200,token=admin)['data']['items']
        if len(proxy_rows) == 2 and all(r.get('latency_status') == 'failed' for r in proxy_rows):
            break
        if time.monotonic() >= deadline:
            raise AssertionError('missing background observations for Go-exported proxies')
        time.sleep(.05)
    ids = {r['name']:r['id'] for r in proxy_rows}
    primary, reserve = ids['Migration primary'], ids['Migration backup']
    linked, = call(f'/api/v1/admin/proxies/{primary}/accounts',200,token=admin)['data']
    call(f'/api/v1/admin/proxies/{primary}',409,token=admin,method='DELETE')
    call(f'/api/v1/admin/proxies/{reserve}',200,token=admin,method='DELETE')
    create = {'name':'Candidate explicit', 'protocol':'http', 'host':'127.0.0.1', 'port':1,
              'fallback_mode':'proxy','backup_proxy_id':primary,'password':secrets.token_hex(16)}
    key = secrets.token_urlsafe(20)
    new = call('/api/v1/admin/proxies',200,create,admin,idempotency_key=key)['data']
    assert new['password'] == create['password'] and new['backup_proxy_id'] == primary
    batch = {'proxies':[{**rows[1],'protocol':'https'}, {'host':'127.0.0.1','port':2,'protocol':'http'}]}
    counts = call('/api/v1/admin/proxies/batch',200,batch,admin)['data']
    assert counts == {'created':1,'skipped':1}
    file_row = files['accountFile']['accounts'][0]
    wire = '|'.join([create['protocol'], create['host'], str(create['port']), '', create['password']])
    attached = {**file_row, 'name':'Candidate expiry account',
                'credentials':{'api_key':secrets.token_urlsafe(24)}, 'proxy_key':wire}
    receipt = call('/api/v1/admin/accounts/data',200,{'data':{'proxies':[],'accounts':[attached]}},admin)['data']
    assert receipt['account_created'] == 1
    return batch, files['accountFile']['accounts'][0], primary, reserve, linked['id'], wallet, (create,key,new['id'])


def user_state(call, admin, owner):
    directory = '/api/v1/admin/users'
    user = call(f'{directory}/{owner}',200,token=admin)['data']
    return (call(directory,200,token=admin)['data']['total'],
            tuple(user[k] for k in ('id','role','recharge_balance','bonus_balance',
                                     'frozen_recharge_balance','frozen_bonus_balance','total_recharged')))


def verify(expected, call, admin, member, owner, keys, *, restored=False):
    batch, account, primary, reserve, aid, wallet, (create,key,new_id) = expected
    counts = call('/api/v1/admin/proxies/batch',200,batch,admin)['data']
    assert counts == {'created':0,'skipped':2}
    replay = call('/api/v1/admin/proxies',200,create,admin,idempotency_key=key)['data']
    assert replay['id'] == new_id and replay['password'] == '***'
    detail = call(f'/api/v1/admin/proxies/{new_id}',200,token=admin)['data']
    assert detail['password'] == create['password'] and detail['backup_proxy_id'] == primary
    path = f'/api/v1/admin/proxies/{new_id}/test'
    call(path,403,{},member)
    measured = call(path,200,{},admin)['data']
    assert measured['success'] is False and set(measured) == {'success','message'}
    assert create['password'] not in measured['message']
    observed, = call('/api/v1/admin/proxies?search=Candidate%20explicit',200,token=admin)['data']['items']
    assert observed['id'] == new_id and observed['latency_status'] == 'failed'
    quality_path = f'/api/v1/admin/proxies/{new_id}/quality-check'
    call(quality_path,403,{},member)
    report = call(quality_path,200,{},admin)['data']
    assert (report['proxy_id'],report['score'],report['grade'],report['failed_count']) == (new_id,78,'B',1)
    item, = report['items']
    assert (item['target'],item['status']) == ('base_connectivity','fail')
    assert create['password'] not in item['message']
    saved, = call('/api/v1/admin/proxies?search=Candidate%20explicit',200,token=admin)['data']['items']
    assert (saved['quality_score'],saved['quality_checked']) == (78,report['checked_at'])
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)
    proxy = call(f'/api/v1/admin/proxies/{primary}',200,token=admin)['data']
    assert proxy['backup_proxy_id'] == reserve
    persisted, = call('/api/v1/admin/proxies?search=Migration',200,token=admin)['data']['items']
    assert (persisted['id'],persisted['latency_status']) == (primary,'failed')
    call(f'/api/v1/admin/proxies/{reserve}',404,token=admin)
    item, = call(f'/api/v1/admin/proxies/{primary}/accounts',200,token=admin)['data']
    assert (item['name'],item['id']) == (account['name'],aid)
    data = call(f'/api/v1/admin/accounts/data?ids={aid}',200,token=admin)['data']
    saved, = data['accounts']
    for field in ('name','platform','type','credentials','concurrency','priority','proxy_key'):
        assert saved[field] == account[field], f'migrated account mismatch in {field}'
    assert len(data['proxies']) == 1 and data['proxies'][0]['proxy_key'] == saved['proxy_key']

    # The original export carries credentials and binding, but no scheduling flag.
    # The SQL snapshot preserves that flag for the old user on the second verification.
    assert 'schedulable' not in saved and 'schedulable' not in account
    schedule_path = f'/api/v1/admin/accounts/{aid}/schedulable'
    assert call(f'/api/v1/admin/accounts/{aid}',200,token=admin)['data']['schedulable'] is (not restored)
    call(schedule_path,403,{'schedulable':False},member)
    for enabled in (True,False):
        changed = call(schedule_path,200,{'schedulable':enabled},admin)['data']
        assert (changed['id'],changed['proxy_id'],changed['schedulable']) == (aid,primary,enabled)
        assert call(f'/api/v1/admin/accounts/{aid}',200,token=admin)['data'] == changed
    assert call(f'/api/v1/admin/accounts/data?ids={aid}',200,token=admin)['data']['accounts'] == [saved]
    print('PASS: migrated admin toggled the Go-file account, member denied, credentials and binding matched; '
          + ('snapshot preserved disabled state' if restored else 'first import used enabled default'),flush=True)

    # Runtime blocks are separate from both the Go-file credentials and the manual flag.
    account_path = f'/api/v1/admin/accounts/{aid}'
    assert call(account_path+'/temp-unschedulable',200,token=admin)['data'] == {'active':False}
    call(account_path+'/recover-state',403,{},member)
    for path in ('recover-state','clear-rate-limit','clear-error'):
        changed = call(account_path+'/'+path,200,{},admin)['data']
        assert (changed['id'],changed['schedulable'],changed['proxy_id']) == (aid,False,primary)
    assert call(account_path+'/temp-unschedulable',200,token=admin,method='DELETE')['data'] == {'message':'Temp unschedulable cleared successfully'}
    assert call(f'/api/v1/admin/accounts/data?ids={aid}',200,token=admin)['data']['accounts'] == [saved]
    print('PASS: original PG admin recovered the Go-file account, manual stop, binding and export retained; restored='+str(restored),flush=True)

    # PostgreSQL UUID input also accepts the compact uppercase form for the same record.
    batch_path = '/api/v1/admin/accounts/batch-clear-error'
    compact = aid.replace('-', '').upper()
    absent = '00000000-0000-4000-8000-000000000000'
    call(batch_path,403,{'account_ids':[aid]},member)
    reset = call(batch_path,200,{'account_ids':[aid,compact,absent]},admin)['data']
    assert (reset['total'],reset['success'],reset['failed']) == (3,2,1)
    assert reset['errors'] == [{'account_id':absent,'error':'error: code=404 reason="ACCOUNT_NOT_FOUND" message="account not found" metadata=map[]'}]
    assert call(batch_path,200,{'account_ids':[compact]},admin)['data'] == {'total':1,'success':1,'failed':0,'errors':None}
    status = call(account_path,200,token=admin)['data']
    assert (status['id'],status['schedulable'],status['proxy_id']) == (aid,False,primary)
    assert call(f'/api/v1/admin/accounts/data?ids={aid}',200,token=admin)['data']['accounts'] == [saved]
    print('PASS: migrated admin batch reset, UUID aliases, missing row, manual scheduling and original credentials; restored='+str(restored),flush=True)

    bulk_path = '/api/v1/admin/accounts/bulk-update'
    call(bulk_path,403,{'account_ids':[aid],'schedulable':True},member)
    batch_ids = [compact, absent, aid]
    enabled = call(bulk_path,200,{'account_ids':batch_ids,'schedulable':True},admin)['data']
    assert enabled == {'success':3,'failed':0,'success_ids':batch_ids,'failed_ids':[],
                       'results':[{'account_id':identifier,'success':True} for identifier in batch_ids]}
    assert call(account_path,200,token=admin)['data']['schedulable'] is True
    disabled = call(bulk_path,200,{'filters':{'search':account['name']},'schedulable':False},admin)['data']
    assert disabled['success_ids'] == [aid] and disabled['failed_ids'] == []
    assert call(account_path,200,token=admin)['data']['schedulable'] is False
    assert call('/api/v1/admin/accounts/data?ids='+aid,200,token=admin)['data']['accounts'] == [saved]
    print('PASS: migrated admin bulk toggled imported account by ID and filter, export retained; restored='+str(restored),flush=True)

    # The Go file contains no panel group IDs. Assign only groups created for this rehearsal.
    groups = [call('/api/v1/admin/groups',200,{'name':'Imported membership '+suffix+' '+str(restored),'platform':'openai'},admin)['data']['id'] for suffix in ('B','A')]
    call(bulk_path,403,{'account_ids':[aid],'group_ids':groups},member)
    grouped = call(bulk_path,200,{'account_ids':[aid,absent],'group_ids':groups},admin)['data']
    assert grouped['success_ids'] == [aid] and grouped['failed_ids'] == [absent]
    assigned = call(account_path,200,token=admin)['data']
    assert assigned['group_ids'] == groups and assigned['proxy_id'] == primary
    assert call('/api/v1/admin/accounts/data?ids='+aid,200,token=admin)['data']['accounts'] == [saved]
    cleared = call(bulk_path,200,{'filters':{'search':account['name']},'group_ids':[]},admin)['data']
    assert cleared['success_ids'] == [aid] and cleared['failed_ids'] == []
    assert call(account_path,200,token=admin)['data']['group_ids'] == []
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)
    print('PASS: migrated admin assigned ordered groups, partial error, cleared by filter; Go export, wallet and personal keys retained; restored='+str(restored),flush=True)

    before = call(account_path,200,token=admin)['data']
    assert before.get('load_factor') == (17 if restored else None)
    fields = {'account_ids':[aid],'concurrency':8,'priority':-2,'load_factor':17,'status':'inactive'}
    call(bulk_path,403,fields,member)
    assert call(bulk_path,200,fields,admin)['data']['success_ids'] == [aid]
    changed = call(account_path,200,token=admin)['data']
    assert (changed['priority'],changed['concurrency'],changed['load_factor'],changed['status']) == (-2,8,17,'inactive')
    assert (changed['proxy_id'],changed['schedulable']) == (primary,False)
    exported, = call('/api/v1/admin/accounts/data?ids='+aid,200,token=admin)['data']['accounts']
    # The native OpenAI policy mirrors concurrency in the protected envelope.
    extra = saved['extra']
    assert extra['protection_scope'] == 'generic_v1'
    policy = extra['anti_degrade']
    assert policy['enabled'] is True and policy['max_concurrency'] == saved['concurrency']
    assert exported == {**saved,'priority':-2,'concurrency':8,
                        'extra':{**extra,'anti_degrade':{**policy,'max_concurrency':8}}}
    repair = {'filters':{'search':account['name']},'priority':saved['priority'],'concurrency':saved['concurrency'],
              'status':before['status'],'load_factor':0}
    assert call(bulk_path,200,repair,admin)['data']['success_ids'] == [aid]
    assert call(account_path,200,token=admin)['data']['load_factor'] == 17
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)
    print('PASS: migrated scheduling fields, original Go account export, wallet, key scope and persistent load factor; restored='+str(restored),flush=True)

    # Delete only these two independently imported Go-format accounts. Keep the
    # original migration record for the restore, wallet and proxy checks below.
    base = '/api/v1/admin/accounts'
    names = ['Delete single '+str(restored), 'Delete batch '+str(restored)]
    copies = [{**account,'name':name,'credentials':{'api_key':secrets.token_urlsafe(24)}} for name in names]
    imported = call(base+'/data',200,{'data':{'accounts':copies,'proxies':[]},'skip_default_group_bind':True},admin)['data']
    assert (imported['account_created'],imported['account_failed']) == (2,0)
    linked = call(f'/api/v1/admin/proxies/{primary}/accounts',200,token=admin)['data']
    selected = {r['name']:r['id'] for r in linked}
    first, second = [selected[name] for name in names]
    call(base+'/'+first,403,token=member,method='DELETE')
    call(base+'/batch-delete',403,{'account_ids':[second]},member)
    assert call(base+'/'+first,200,token=admin,method='DELETE')['data'] == {'message':'Account deleted successfully'}
    result = call(base+'/batch-delete',200,{'account_ids':[second,first,second]},admin)['data']
    assert result == {'total':2,'success':1,'failed':1,'success_ids':[second],'failed_ids':[first],
                      'errors':[{'account_id':first,'error':'account not found'}]}
    for removed in (first,second):
        call(base+'/'+removed,404,token=admin)
    assert call(base+'/data?ids='+first+','+second,200,token=admin)['data']['accounts'] == []
    linked = call(f'/api/v1/admin/proxies/{primary}/accounts',200,token=admin)['data']
    assert [r['id'] for r in linked] == [aid]
    assert call(base+'/data?ids='+aid,200,token=admin)['data']['accounts'] == [saved]
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)
    print('PASS: migrated admin single and mixed batch deletion, proxy count, original account, wallet and personal keys; restored='+str(restored),flush=True)

    # Exercise the independent expiry worker under the migrated admin session.
    detail_path = '/api/v1/admin/accounts'
    target, = call(detail_path+'?search=Candidate%20expiry%20account',200,token=admin)['data']['items']
    assert target['proxy_id'] == new_id and target['proxy_fallback_origin_id'] is None
    proxy_path = f'/api/v1/admin/proxies/{new_id}'
    call(proxy_path,200,{'expires_at':1,'status':'active'},admin,method='PUT')
    target_path = detail_path+'/'+target['id']
    deadline = time.monotonic()+75
    while True:
        target = call(target_path,200,token=admin)['data']
        if target['proxy_fallback_origin_id'] == new_id:
            break
        if time.monotonic() >= deadline:
            raise AssertionError('candidate proxy expiry worker did not move the account')
        time.sleep(.5)
    assert target['proxy_id'] == primary and target['proxy_fallback_origin_name'] == create['name']
    call(target_path+'/revert-proxy-fallback',403,{},member)
    assert call(target_path+'/revert-proxy-fallback',200,{},admin)['data'] == {'message':'reverted'}
    assert call(target_path+'/revert-proxy-fallback',400,{},admin)['reason'] == 'ACCOUNT_NOT_IN_FALLBACK'
    target = call(target_path,200,token=admin)['data']
    assert target['proxy_id'] == new_id and target['proxy_fallback_origin_id'] is None
    call(proxy_path,200,{'expires_at':None,'status':'active'},admin,method='PUT')
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)

def verify_rates(expected, call, admin, member, owner, keys, *, restored):
    _, original, _, _, account_id, wallet, _ = expected
    root = '/api/v1/admin/accounts'
    path = root + '/' + account_id
    export = root + '/data?ids=' + account_id
    before = call(path,200,token=admin)['data']
    if restored:
        assert before['rate_multiplier'] == Decimal('0.3756')
    else:
        assert before['rate_multiplier'] == original.get('rate_multiplier',1)
    prior, = call(export,200,token=admin)['data']['accounts']
    assert prior['credentials'] == original['credentials']
    value = 0 if restored else 0.37555
    exact = 0 if restored else Decimal('0.3756')
    targets = {'filters':{'search':original['name']}} if restored else {'account_ids':[account_id]}
    body = {**targets,'rate_multiplier':value}
    call(root+'/bulk-update',403,body,member)
    assert call(root+'/bulk-update',200,body,admin)['data']['success_ids'] == [account_id]
    changed = call(path,200,token=admin)['data']
    assert changed['rate_multiplier'] == exact and changed['proxy_id'] == before['proxy_id']
    assert call(export,200,token=admin)['data']['accounts'] == [{**prior,'rate_multiplier':exact}]
    assert user_state(call,admin,owner) == wallet
    check_key_access(call,member,keys)
    print('PASS: migrated bulk account rate, exact four-place Go export, wallet and personal keys; restored='+str(restored),flush=True)
