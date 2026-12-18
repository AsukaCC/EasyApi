"""Build and exercise setup in a fresh loopback-only Compose project and volume."""

import json
import base64
import hashlib
import hmac
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timedelta
from urllib.error import HTTPError, URLError
from urllib.request import ProxyHandler, Request, build_opener
from group_copy_fixture import exercise_copy, verify_copy_http, verify_copy_snapshot


def main():
    root = Path(__file__).resolve().parents[1]
    project = 'easyapi-smoke-' + secrets.token_hex(6)
    env = {**os.environ, 'EASYAPI_HOST_PORT': '0', 'SKIP_SETUP': 'false',
           'TOTP_ENCRYPTION_KEY': secrets.token_hex(32)}
    local_http = build_opener(ProxyHandler({}))

    def compose(*args, capture=False):
        return subprocess.run(['docker', 'compose', '-f', str(root / 'compose.yaml'),
                               '-p', project, *args], cwd=root, env=env,
                              check=True, text=True, stdout=subprocess.PIPE if capture else None)

    def request(path, payload=None, bearer=None, method=None, headers=None):
        body = None if payload is None else json.dumps(payload).encode()
        req = Request(base + path, data=body, method=method, headers={'Content-Type': 'application/json'})
        for name, value in (headers or {}).items():
            req.add_header(name, value)
        if bearer:
            req.add_header('Authorization', 'Bearer ' + bearer)
        try:
            with local_http.open(req, timeout=5) as res:
                return res.status, json.load(res)
        except HTTPError as err:
            return err.code, json.load(err)

    def ready():
        for _ in range(240):
            try:
                if request('/health') == (200, {'status': 'ok'}):
                    return
            except (URLError, OSError):
                pass
            time.sleep(0.25)
        raise RuntimeError('Docker HTTP health check timed out')

    def installed():
        # During the wizard handoff /health can still be served by the old
        # listener. Poll a read-only endpoint, never replay install or login.
        for _ in range(120):
            try:
                status, result = request('/setup/status')
                if status == 200 and result.get('data', {}).get('needs_setup') is False:
                    return
            except (URLError, OSError):
                pass
            time.sleep(0.1)
        raise RuntimeError('Installed server did not become ready')

    def endpoint():
        for _ in range(25):
            addr = compose('port', 'easyapi', '8080', capture=True).stdout.strip()
            if not addr:
                time.sleep(.2)
                continue
            host, _, port = addr.rpartition(':')
            if host != '127.0.0.1' or not port.isdigit() or not 0 < int(port) <= 65535:
                raise RuntimeError(f'test requires loopback publication, received {addr!r}')
            return 'http://' + addr
        raise RuntimeError('Compose did not publish the loopback port in time')

    try:
        # Use a disposable tag even when exercising an existing release image.
        image = os.environ.get('EASYAPI_SMOKE_IMAGE')
        if image:
            subprocess.run(['docker', 'tag', image, project + '-easyapi'], check=True)
        compose('up', '-d', '--no-build' if image else '--build')
        base = endpoint()
        ready()
        nav = Request(base + '/setup', headers={'Accept': 'text/html'})
        with local_http.open(nav, timeout=5) as res:
            assert res.status == 200 and b'id="app"' in res.read()
        assert request('/setup/status')[1]['data'] == {'needs_setup': True, 'step': 'welcome'}
        # The standalone wizard must not dispatch normal API routes until installation commits.
        try:
            local_http.open(Request(base + '/api/v1/auth/register', data=b'{}',
                                    headers={'Content-Type': 'application/json'}), timeout=5).close()
        except HTTPError as err:
            assert err.code == 404
            err.close()
        else:
            raise AssertionError('registration route was available before setup')
        payload = {'admin': {'email': 'admin@example.test', 'password': secrets.token_urlsafe(24)}}
        assert request('/setup/install', payload)[0] == 200
        installed()
        assert request('/setup/install', payload)[0] == 403
        assert request('/setup/install', {})[0] == 403
        auth = '/api/v1/auth/'
        tokens = request(auth + 'login', payload['admin'])[1]['data']
        assert request(auth + 'me', bearer=tokens['access_token'])[1]['data']['role'] == 'admin'
        assert request('/api/v1/groups/available')[0] == 401
        status, catalog = request('/api/v1/groups/available', bearer=tokens['access_token'])
        assert status == 200 and len(catalog['data']) == 1
        group = catalog['data'][0]
        assert group['name'] == 'default' and group['platform'] == 'openai' and group['effective_rate_multiplier'] == 1
        assert request('/api/v1/groups/rates', bearer=tokens['access_token'])[1]['data'] == {group['id']: 1}
        owner = tokens['access_token']
        stats_path = '/api/v1/admin/groups/' + group['id'] + '/stats'
        assert request(stats_path)[0] == 401
        assert request(stats_path, bearer=owner)[0] == 423
        directory = '/api/v1/admin/users'
        assert request(directory)[0]==401
        assert request(directory,bearer=owner)[0]==423
        compliance='/api/v1/admin/compliance'
        status=request(compliance,bearer=owner)[1]['data']
        assert status['required'] and not request(compliance+'/accept',{'phrase':status['ack_phrase_en']},owner)[1]['data']['required']
        status, stats = request(stats_path, bearer=owner)
        assert status == 200 and stats['data'] == {
            'total_api_keys': 0, 'active_api_keys': 0, 'total_requests': 0, 'total_cost': 0,
        }
        current=request(directory+'?include_subscriptions=true', bearer=owner)[1]['data']
        if '--user-purge-step-up' in sys.argv[1:] or '--bulk-purge-step-up' in sys.argv[1:]:
            credentials = {'email':'protected-delete@example.test','password':secrets.token_urlsafe(24)}
            status, created = request(directory, credentials, owner)
            assert status == 200
            member = created['data']
            member_session = request(auth+'login', credentials)[1]['data']['access_token']
            subprocess.run(['node',root/'scripts/check-user-purge-step-up.cjs'], check=True, text=True,
                           timeout=120, input=json.dumps(dict(base=base,token=owner,user=tokens['user'],
                           password=payload['admin']['password'],member=member,memberToken=member_session,
                           bulk='--bulk-purge-step-up' in sys.argv[1:])))
            compose('restart','easyapi')
            base = endpoint()
            ready()
            assert request(auth+'me',bearer=member_session)[0] == 401
            print('PASS: deleted user session remained invalid after restart')
            return
        if '--user-purge' in sys.argv[1:]:
            victims = []
            batches = []
            for width in [1280, 390]:
                credentials = {'email':f'purge-{width}@example.test','password':secrets.token_urlsafe(24)}
                status, created = request(directory, {**credentials,'balance':5}, owner)
                assert status == 200
                member = created['data']
                session = request(auth+'login', credentials)[1]['data']['access_token']
                assert request('/api/v1/keys', {'name':'fixture'}, session)[0] == 200
                assert request(directory+'/'+member['id'], bearer=session, method='DELETE')[0] == 403
                victims.append((member, session))
                batch = []
                for index in range(4):
                    credentials = {'email':f'batch-{width}-{index}@example.test','password':secrets.token_urlsafe(24)}
                    status, result = request(directory, {**credentials,'role':'admin' if index==1 else 'user'}, owner)
                    assert status == 200
                    batch.append({'id':result['data']['id'],'email':credentials['email']})
                batches.append(batch)
            subprocess.run(['node', root/'scripts/check-user-purge.cjs'], check=True, text=True,
                           timeout=120, input=json.dumps(dict(base=base,user=tokens['user'],token=owner,
                           members=[member for member,_ in victims], batches=batches)))
            compose('restart','easyapi')
            base = endpoint()
            ready()
            for member,session in victims:
                assert request(auth+'me', bearer=session)[0] == 401
                assert request(directory+'/'+member['id']+'/restore', {}, owner)[0] == 404
            assert request(auth+'me', bearer=owner)[0] == 200
            for batch in batches:
                for member in batch:
                    assert request(directory+'/'+member['id']+'?include_deleted=true', bearer=owner)[0] == 404
            print('PASS: deleted accounts absent after restart and original administrator retained access')
            return
        if '--replace-user-group' in sys.argv[1:]:
            groups = []
            for name in ('Source exclusive', 'Destination exclusive'):
                status, result = request('/api/v1/admin/groups', {
                    'name': name, 'is_exclusive': True,
                }, owner)
                assert status == 200
                groups.append(result['data'])
            source, target = groups
            password = secrets.token_urlsafe(24)
            status, created = request(directory, {
                'email': 'member@example.test', 'password': password, 'allowed_groups': [source['id']],
            }, owner)
            assert status == 200
            member = created['data']
            session = request(auth+'login', {'email': member['email'], 'password': password})[1]['data']['access_token']
            status, key = request('/api/v1/keys', {'name': 'Group replacement', 'group_id': source['id']}, session)
            assert status == 200
            route = directory+'/'+member['id']+'/replace-group'
            assert request(route, {'old_group_id': source['id'], 'new_group_id': target['id']}, session)[0] == 403
            subprocess.run(['node', root/'scripts/check-user-group-replacement.cjs'], check=True,
                           text=True, timeout=120, input=json.dumps(dict(base=base, token=owner,
                           user=tokens['user'], member=member, groups=groups)))
            compose('restart', 'easyapi')
            base = endpoint()
            ready()
            assert request(directory+'/'+member['id'], bearer=owner)[1]['data']['allowed_groups'] == [source['id']]
            persisted = request('/api/v1/keys/'+key['data']['id'], bearer=session)[1]['data']
            assert persisted['group_id'] == source['id'] and persisted['group_ids'] == [source['id']]
            print('PASS: original group and Key membership persisted after round trip and restart')
            return
        if '--group-live' in sys.argv[1:]:
            subprocess.run(['node',root/'scripts/check-group-live.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps(dict(base=base,user=tokens['user'],token=owner)))
            return
        if '--group-rpm' in sys.argv[1:]:
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            seed="""import sqlite3,sys
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('INSERT INTO user_group_overrides VALUES(?,?,1234,8)',sys.argv[1:])"""
            subprocess.run(['docker','run','--rm','--network','none','--volumes-from',ident,
                '--user','10001:10001','--entrypoint','python3','rust:1.91-bookworm','-c',seed,tokens['user']['id'],group['id']],check=True)
            rates = '/api/v1/admin/groups/'+group['id']+'/rate-multipliers'
            status_path = directory+'/'+tokens['user']['id']+'/rpm-status'
            assert request(status_path,bearer=owner)[1]['data']['per_group'] is None
            assert request('/api/v1/keys',{'name':'RPM fixture','group_id':group['id']},owner)[0] == 200
            def check_user_limit(limit, source):
                status, result = request(status_path,bearer=owner)
                assert status == 200
                assert result['data']['user_rpm_used'] == 0
                assert result['data']['per_group'] == [{
                    'group_id':group['id'], 'group_name':group['name'], 'used':0,
                    'limit':limit, 'source':source,
                }]
            check_user_limit(8,'override')
            batch = {'entries':[{'user_id':tokens['user']['id'],'rate_multiplier':2}]}
            for method, body in [('PUT',batch),('DELETE',None)]:
                status, result = request(rates,body,owner,method)
                assert status == 400 and result['reason'] == 'USER_GROUP_RATE_DEPRECATED'
                entry, = request(rates,bearer=owner)[1]['data']
                assert entry['rate_multiplier'] == 0.1234 and entry['rpm_override'] == 8
            print('PASS: retired group rate PUT and DELETE preserved rate and RPM')
            subprocess.run(['node',root/'scripts/check-group-rpm.cjs'],check=True,text=True,timeout=90,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,gid=group['id'])))
            compose('restart','easyapi')
            base=endpoint()
            ready()
            path='/api/v1/admin/groups/'+group['id']
            entry,=request(path+'/rate-multipliers',bearer=owner)[1]['data']
            assert entry['rpm_override']==0 and entry['rate_multiplier']==0.1234
            check_user_limit(0,'override')
            status, created = request(directory, {'email':'rpm-member@example.test','password':secrets.token_urlsafe(24)}, owner)
            assert status==200
            member=created['data']
            subprocess.run(['node',root/'scripts/check-group-rpm.cjs'],check=True,text=True,timeout=90,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,gid=group['id'],
                                      member={'id':member['id'],'email':member['email']})))
            compose('restart','easyapi')
            base=endpoint()
            ready()
            entry,=request(path+'/rate-multipliers',bearer=owner)[1]['data']
            assert 'rpm_override' not in entry and entry['rate_multiplier']==0.1234
            check_user_limit(0,'group')
            verify="""import sqlite3,sys
with sqlite3.connect('file:/data/easyapi.sqlite?mode=ro',uri=True) as db:
    assert db.execute('SELECT user_id,rate_units,rpm_override FROM user_group_overrides WHERE group_id=?',(sys.argv[1],)).fetchall()==[(sys.argv[2],1234,None)]
    assert db.execute('SELECT count(*) FROM users WHERE id=? AND deleted_at IS NULL',(sys.argv[3],)).fetchone()==(1,)"""
            subprocess.run(['docker','run','--rm','--network','none','--volumes-from',ident+':ro',
                '--user','10001:10001','--entrypoint','python3','rust:1.91-bookworm','-c',verify,
                group['id'],tokens['user']['id'],member['id']],check=True)
            print('PASS: restart preserved zero and rate, clearing removed only RPM')
            return
        if '--group-usage' in sys.argv[1:]:
            fixture={'name':'Capacity fixture','platform':'openai','type':'apikey','concurrency':7,
                     'credentials':{'api_key':secrets.token_urlsafe(24)},'extra':{'max_sessions':3,'base_rpm':23}}
            status,report=request('/api/v1/admin/accounts/data',{'data':{'accounts':[fixture],'proxies':[]}},owner)
            assert status==200 and report['data']['account_created']==1
            account,=request('/api/v1/admin/accounts',bearer=owner)[1]['data']['items']
            status,bound=request('/api/v1/admin/accounts/bulk-update',
                                 {'account_ids':[account['id']],'group_ids':[group['id']]},owner)
            assert status==200 and bound['data']['success']==1
            seed = '''import sqlite3,sys
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    db.execute("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES('fixture','fixture','openai','apikey')")
    db.execute("INSERT INTO personal_keys(id,user_id,group_id,name,status,policy,created_at,updated_at,deleted_at) VALUES('fixture',?,?,'test','disabled','{}','then','then','now')",sys.argv[1:])
    # This backdated fixture bypasses settlement. Reopen the raw tail in the same transaction.
    db.execute('UPDATE native_group_rollup_state SET closed_before=NULL WHERE singleton=1')
    for age,cost in ((0,'1.25'),(1,'2.50'),(2,'4.00')):
        db.execute("""INSERT INTO message_calls(id,user_id,key_id,account_id,group_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
            VALUES(?,?,'fixture','fixture',?,randomblob(32),zeroblob(32),1,'m',1,1,0,0,'UTC','0',1,'settled',(unixepoch()-86400*?)*1000000,1,1,'99',?)""",(str(age),*sys.argv[1:],age,cost))'''
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            subprocess.run(['docker','run','--rm','--network','none','--volumes-from',ident,
                '--user','10001:10001','--entrypoint','python3','rust:1.91-bookworm','-c',seed,tokens['user']['id'],group['id']],check=True)
            subprocess.run(['node',root/'scripts/check-group-usage.cjs'],check=True,text=True,timeout=75,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,gid=group['id'])))
            return
        assert current['total']==1 and current['items'][0]['id']==tokens['user']['id']
        assert current['items'][0]['available_balance']==0 and 'deleted_at' not in current['items'][0]
        archived=request(directory+'/archived', bearer=owner)[1]['data']
        assert archived=={'items':[], 'page':1, 'page_size':20, 'pages':1, 'total':0}
        if '--proxy-accounts' in sys.argv[1:]:
            proxy={'proxy_key':secrets.token_hex(12),'name':'Linked proxy','protocol':'http','port':80,'host':'proxy.invalid'}
            def account(name):
                return {'name':name,'platform':'openai','type':'apikey','credentials':{'api_key':secrets.token_urlsafe(24)}}
            rows=[dict(account('Linked first'),proxy_key=proxy['proxy_key'],notes='visible note'),
                  dict(account('Linked second'),proxy_key=proxy['proxy_key']),account('Not linked')]
            inactive=dict(name='Inactive proxy',host='inactive.invalid',protocol='http',port=80,status='inactive')
            status,report=request('/api/v1/admin/accounts/data',{'data':{'accounts':rows,'proxies':[proxy,inactive]}},owner)
            assert status==200 and report['data']['account_created']==3
            proxies=request('/api/v1/admin/proxies',bearer=owner)[1]['data']['items']
            active,=[p for p in proxies if p['status']=='active']
            assert len(proxies)==2 and active['account_count']==2
            pid=active['id'];path='/api/v1/admin/proxies/'+pid+'/accounts'
            before=request(path,bearer=owner)
            assert before[0]==200 and len(before[1]['data'])==2
            for item in before[1]['data']:
                assert set(item) in ({'id','name','platform','type'},{'id','name','platform','type','notes'})
            subprocess.run(['node',root/'scripts/check-proxy-accounts.cjs'],text=True,timeout=90,check=True,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,proxyId=pid)))
            choice_path='/api/v1/admin/proxies/all'
            snapshots=[request(choice_path+q,bearer=owner) for q in ('','?with_count=true')]
            assert all(code==200 and [p['id'] for p in body['data']]==[pid] for code,body in snapshots)
            compose('restart','easyapi');base=endpoint();ready()
            assert request(path,bearer=owner)==before
            assert [request(choice_path+q,bearer=owner) for q in ('','?with_count=true')]==snapshots
            print('PASS: desktop/mobile account and fallback selectors chose the active proxy without writing; both choice lists matched after restart')
            print('PASS: imported account links and optional notes in original desktop/mobile proxy dialog, unchanged after restart');return
        if '--consume-reset-card' in sys.argv[1:]:
            email='reset-card@example.test'; password=secrets.token_urlsafe(24)
            status,created=request(directory,{'email':email,'password':password},owner);assert status==200
            uid=created['data']['id'];ident=compose('ps','-q','easyapi',capture=True).stdout.strip();compose('stop','easyapi')
            with (root/'scripts/seed-consume-card.py').open() as script:
                sub=subprocess.run(['docker','run','--rm','-i','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',ident,'--entrypoint','python3','rust:1.91-bookworm','-',uid],stdin=script,text=True,stdout=subprocess.PIPE,check=True).stdout.strip()
            compose('start','easyapi');base=endpoint();ready()
            status,data=request(auth+'login',{'email':email,'password':password});assert status==200
            tok=data['data']['access_token'];path='/api/v1/subscriptions/'+sub+'/reset-card';receipts={}
            assert request(path,{},owner)[0]==403
            def progress_snapshot(available):
                collection='/api/v1/subscriptions'
                detail='/api/v1/admin/subscriptions/'+sub+'/progress'
                def get(url,token):
                    code,body=request(url,bearer=token)
                    assert code==200
                    return body['data']
                assert request(collection+'/progress')[0]==401 and request(detail,bearer=tok)[0]==403
                assert get(collection+'/progress',owner)==[]
                rows=get(collection+'/progress',tok)
                assert len(rows)==1 and rows[0]['subscription']['id']==sub
                p=rows[0]['progress'];single=get(detail,owner)
                assert p['id']==single['id']==sub and p['group_name']==single['group_name']=='Weekly plan'
                summary=get(collection+'/summary',tok)
                assert summary['active_count']==1 and summary['pending']==[] and summary['total_used_points']==0
                item=summary['subscriptions'][0]
                assert item['id']==sub and item['reset_cards']==rows[0]['subscription']['reset_cards']
                assert item['reset_cards']['available_count']==available and item['weekly_limit_points']==5
                assert 'daily' not in p and 'monthly' not in p
                if available==2:
                    assert 'weekly' not in p and 'weekly' not in single and item['weekly_used_points']==4.25
                else:
                    assert 'weekly_used_points' not in item
                    for w in [p['weekly'],single['weekly']]:
                        assert w['used_points']==0 and w['remaining_points']==5 and w['resets_in_seconds']>0
                    assert p['weekly']['window_start']==single['weekly']['window_start']
                # Compare stable values only; the two countdowns may tick between requests.
                return rows[0]['subscription'],summary,p.get('weekly',{}).get('resets_at')
            progress_snapshot(2)
            for width,remaining in [(1280,2),(390,1)]:
                key=json.loads(subprocess.run(['node',root/'scripts/check-consume-card.cjs'],text=True,stdout=subprocess.PIPE,check=True,timeout=75,
                    input=json.dumps(dict(base=base,user=data['data']['user'],token=tok,width=width,id=sub,remaining=remaining))).stdout)
                assert key not in receipts
                receipts[key]=request(path,{},tok,headers={'Idempotency-Key':key});assert receipts[key][0]==200
            before_restart=progress_snapshot(0)
            compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready()
            assert progress_snapshot(0)==before_restart
            print('PASS: member progress and summary, administrator detail, owner isolation and stable usage/card snapshots after SIGKILL')
            for k,v in receipts.items(): assert request(path,{},tok,headers={'Idempotency-Key':k})==v
            assert request(path,{},tok,headers={'Idempotency-Key':'fresh-empty'})[0]==409
            print('PASS: native owner used two cards, cancelled and confirmed at 1280px and 390px, administrator denied on other owner; SIGKILL followed by replay did not consume again');return
        if '--default-grant-recovery' in sys.argv[1:] or '--admin-subscriptions-browser' in sys.argv[1:]:
            admin_list='/api/v1/admin/subscriptions'
            status,empty=request(admin_list,bearer=owner)
            assert status==200 and empty['data']=={'items':[],'page':1,'page_size':20,'pages':0,'total':0}
            password=secrets.token_urlsafe(24)
            email='recover-grant@example.test'
            status,created=request(directory,{'email':email,'password':password,'balance':2.5},owner)
            assert status==200
            uid=created['data']['id']
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            def offline(mode):
                compose('stop','easyapi')
                with (root/'scripts/seed-default-grant-recovery.py').open() as seed:
                    subprocess.run(['docker','run','--rm','-i','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',ident,'--entrypoint','python3','rust:1.91-bookworm','-',mode,uid],stdin=seed,check=True)
            def wait_group(group):
                status,new=request(auth+'login',{'email':email,'password':password}); assert status==200
                for _ in range(85):
                    status,groups=request('/api/v1/groups/available',bearer=new['data']['access_token'])
                    assert status==200
                    plans=[g['id'] for g in groups['data'] if g['subscription_type']=='subscription']
                    if plans==[group]: return new['data']['access_token']
                    time.sleep(.25)
                raise AssertionError('scheduled grant did not become visible')
            for mode,group in [('prepare','aa000000-0000-4000-8000-000000000001'),('expire','bb000000-0000-4000-8000-000000000002')]:
                offline(mode); compose('start','easyapi'); base=endpoint();ready();wait_group(group)
            compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready();member=wait_group(group)
            assert request(admin_list,bearer=member)[0]==403
            owner_list=f'/api/v1/admin/users/{uid}/subscriptions'
            assert request(owner_list,bearer=member)[0]==403
            status,terms=request(owner_list+'?page_size=1',bearer=owner)
            assert status==200 and [v['status'] for v in terms['data']]==['active','expired']
            for state,expected in [('expired','aa000000-0000-4000-8000-000000000001'),('active',group)]:
                status,data=request(admin_list+'?user_id='+uid+'&status='+state,bearer=owner)
                assert status==200 and data['data']['total']==1
                row,=data['data']['items']
                assert (row['group_id'],row['user_id'],row['user']['email'],row['status'])==(expected,uid,email,state)
                group_list='/api/v1/admin/groups/'+expected+'/subscriptions'
                assert request(group_list,bearer=member)[0]==403
                status,scoped=request(group_list+'?limit=1',bearer=owner)
                assert status==200 and scoped['data']['total']==1
                term,=scoped['data']['items']
                assert term=={k:v for k,v in row.items() if k!='assigned_by_user'}
                user_term,=(v for v in terms['data'] if v['id']==row['id'])
                assert user_term=={k:v for k,v in term.items() if k!='user'}
                print('PASS: group subscription list returned '+state+' term and exact card summary after restart')
                status,detail=request(admin_list+'/'+row['id'],bearer=owner)
                assert status==200 and detail['data']['id']==row['id']
            offline('verify')
            if '--admin-subscriptions-browser' in sys.argv[1:]:
                offline('revoked')
                compose('start','easyapi');base=endpoint();ready()
                terms=request(admin_list,bearer=owner)[1]['data']['items']
                assert len(terms)==3 and {s['status'] for s in terms}=={'active','expired','revoked'}
                sample=[dict(id=s['id'],email=email,status=s['status'],available_count=0) for s in terms]
                expired,=[s['id'] for s in terms if s['status']=='expired'];receipts=[]
                member_profile=request(auth+'me',bearer=member)[1]['data'];assert member_profile['role']=='user'
                for width in (1280,390):
                    subprocess.run(['node',root/'scripts/check-admin-weekly.cjs'],check=True,text=True,timeout=75,
                        input=json.dumps(dict(base=base,user=member_profile,token=member,width=width)))
                    subprocess.run(['node',root/'scripts/check-admin-subscriptions.cjs'],check=True,text=True,timeout=75,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,terms=sample)))
                    active,=[s for s in terms if s['status']=='active']
                    subprocess.run(['node',root/'scripts/check-subscription-lifecycle.cjs'],check=True,text=True,timeout=75,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,id=active['id'])))
                    data=json.loads(subprocess.run(['node',root/'scripts/check-admin-weekly.cjs'],check=True,text=True,timeout=80,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,active=active['id'],expired=expired))).stdout);receipts.append(data)
                    detail=request(admin_list+'/'+active['id'],bearer=owner)[1]['data']
                    assert (detail['daily_usage_points'],detail['monthly_usage_points'],detail['weekly_usage_points'])==(1.0000000001,2.0000000002,0)
                    assert detail['weekly_window_start']==data['data']['items'][0]['reset_at']
                assert receipts[0]['key']!=receipts[1]['key']
                issued=[]; revoked,=[s['id'] for s in terms if s['status']=='revoked']
                for width in (1280,390):
                    issued.append(json.loads(subprocess.run(['node',root/'scripts/check-admin-issue.cjs'],check=True,text=True,timeout=75,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,active=active['id'],revoked=revoked))).stdout))
                assert issued[0]['key']!=issued[1]['key']
                adjusted=[]
                for width,days in [(1280,-1),(390,2)]:
                    adjusted.append(json.loads(subprocess.run(['node',root/'scripts/check-admin-extend.cjs'],check=True,text=True,timeout=75,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,id=active['id'],days=days))).stdout))
                assert request(admin_list+'/reset-cards/issue',issued[0]['payload'],member)[0]==403
                print('PASS: regular user redirected from subscription management at both widths without quota writes')
                print('PASS: native single and mixed weekly resets, original 1280px and 390px actions, cancel, itemized results and unchanged daily/monthly usage')
                path=admin_list+'/'+active['id']
                before_quota=request(path,bearer=owner)[1]['data']
                quota_status,quota=request(path+'/reset-quota',
                    {'daily':True,'weekly':False,'monthly':True},owner)
                assert quota_status==200
                assert quota['data']['daily_usage_points']==0
                assert quota['data']['monthly_usage_points']==0
                assert quota['data']['weekly_usage_points']==before_quota['weekly_usage_points']
                assert quota['data']['expires_at']==before_quota['expires_at']
                # Mutations return the bare DTO; GET reads the actual card ledger.
                after_quota=request(path,bearer=owner)[1]['data']
                assert after_quota['reset_cards']==before_quota['reset_cards']
                assert after_quota['reset_cards']['available_count']==5
                assert after_quota['weekly_window_start']==before_quota['weekly_window_start']
                assert after_quota['daily_window_start']==quota['data']['daily_window_start']
                assert after_quota['monthly_window_start']==quota['data']['monthly_window_start']
                assert request(path+'/reset-quota',
                    {'daily':True,'weekly':False,'monthly':True},member)[0]==403
                print('PASS: native single quota reset cleared only daily/monthly windows, preserved weekly usage, term and cards')
                assert request(path,bearer=owner)[1]['data']['expires_at']==adjusted[-1]['expires_at']
                explicit=request(path+'/extend',{'days':1},owner,headers={'Idempotency-Key':'native-confirm'});assert explicit[0]==200
                assert request(path,bearer=member,method='DELETE')[0]==403
                assert request(path,bearer=owner,method='DELETE')[0]==200
                compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready()
                assert request(path,bearer=owner)[0]==404 and request(path+'/revoke',{},owner)[0]==404
                for r in receipts: assert request(admin_list+'/reset-weekly',{'subscription_ids':r['ids']},owner,headers={'Idempotency-Key':r['key']})[1]['data']==r['data']
                assert request(path+'/restore',{},owner)[1]['data']['id']==active['id']
                assert request(path+'/extend',{'days':1},owner,headers={'Idempotency-Key':'native-confirm'})==explicit
                assert request(path,bearer=owner)[1]['data']['expires_at']==explicit[1]['data']['expires_at']
                restored_quota=request(path,bearer=owner)[1]['data']
                for key in ('daily_window_start','weekly_window_start','monthly_window_start','daily_usage_points','weekly_usage_points','monthly_usage_points','reset_cards'):
                    assert restored_quota[key]==after_quota[key],key
                print('PASS: original single-term adjustment at both widths, cancel without write, shorten and extend, explicit confirmation replayed after SIGKILL')
                for r in issued: assert request(admin_list+'/reset-cards/issue',r['payload'],owner,headers={'Idempotency-Key':r['key']})[1]['data']==r['data']
                assert request(path,bearer=owner)[1]['data']['reset_cards']['available_count']==5
                print('PASS: original issue dialog at 1280/390, cancel, mixed revoked result, five cards after SIGKILL and no extra grants on replay')
                assert wait_group(group)
                print('PASS: native original admin subscription page displayed revoked and expired records at 1280px and 390px')
                target_email='manual-assignment@example.test'
                st,created=request(directory,{'email':target_email,'password':secrets.token_urlsafe(24)},owner)
                assert st==200
                target={'id':created['data']['id'],'email':target_email}; results=[]
                assert request(admin_list+'/assign',{'user_id':target['id'],'group_id':group},member)[0]==403
                for width,mode,days in [(1280,'active',13),(390,'pending',7)]:
                    results.append(json.loads(subprocess.run(['node',root/'scripts/check-admin-assign.cjs'],check=True,text=True,timeout=90,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,mode=mode,days=days,target=target,group={'id':group,'name':group}))).stdout))
                assert results[0]['term']==results[1]['term'] and results[0]['expires']==results[1]['expires']
                assert request(admin_list+'/assign',{'user_id':target['id'],'group_id':group},owner)[0]==409
                compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready()
                queue,=request(admin_list+'/pending?user_id='+target['id'],bearer=owner)[1]['data']
                term=request(admin_list+'/'+results[0]['term'],bearer=owner)[1]['data']
                assert (term['expires_at'],term['assigned_by'],term['reset_cards']['available_count'])==(results[0]['expires'],tokens['user']['id'],0)
                assert (queue['id'],queue['validity_days'],queue['blocked_by_subscription_id'])==(results[1]['pending'],7,term['id'])
                print('PASS: original 1280/390 manual assignment dialog: cancel, direct, queue, list refresh, conflict, no cards and durable state after SIGKILL')
                batches=[]
                for width in (1280,390):
                    batch={'failed':target}
                    for role in ('created','pending'):
                        email=f'bulk-{role}-{width}@example.test'
                        st,new=request(directory,{'email':email,'password':secrets.token_urlsafe(24)},owner)
                        assert st==200
                        batch[role]={'id':new['data']['id'],'email':email}
                    pre=request(admin_list+'/assign',{'user_id':batch['pending']['id'],'group_id':group},owner)
                    assert pre[0]==200 and pre[1]['data']['activation_status']=='active'
                    result=json.loads(subprocess.run(['node',root/'scripts/check-admin-assign.cjs'],check=True,text=True,timeout=90,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,days=11,batch=batch,group={'id':group,'name':group}))).stdout)
                    batches.append((batch,result))
                compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready()
                for batch,result in batches:
                    direct,=request(admin_list+'?user_id='+batch['created']['id'],bearer=owner)[1]['data']['items']
                    assert direct['id']==result['term'] and direct['reset_cards']['available_count']==0
                    assert request(admin_list+'/pending?user_id='+batch['created']['id'],bearer=owner)[1]['data']==[]
                    queued,=request(admin_list+'/pending?user_id='+batch['pending']['id'],bearer=owner)[1]['data']
                    assert queued['id']==result['pending'] and queued['source_type']=='admin_bulk_assignment' and queued['validity_days']==11
                assert request(admin_list+'/pending?user_id='+target['id'],bearer=owner)[1]['data']==[queue]
                print('PASS: original 1280/390 bulk assignment dialog: cancel, mixed direct/queued/failed, both lists refreshed, only failed user resubmitted; SIGKILL retained exact grants')
                confirmations=[]
                for width,(_,result) in zip((1280,390),batches,strict=True):
                    sid=result['term']; path=admin_list+'/'+sid
                    before=request(path,bearer=owner)[1]['data']
                    receipts=json.loads(subprocess.run(['node',root/'scripts/check-admin-bulk-action.cjs'],check=True,text=True,timeout=100,stdout=subprocess.PIPE,
                        input=json.dumps(dict(base=base,user=tokens['user'],token=owner,width=width,active=sid,expired=expired))).stdout)
                    after=request(path,bearer=owner)[1]['data']
                    instant=lambda s:datetime.fromisoformat(s.replace('Z','+00:00'))
                    assert instant(before['expires_at'])-instant(after['expires_at'])==timedelta(days=1)
                    assert after['weekly_window_start']!=before['weekly_window_start'] and after['status']=='active'
                    for k in ('reset_cards','daily_window_start','monthly_window_start','starts_at'):
                        assert after[k]==before[k],k
                    confirmations.append((path,receipts,after))
                compose('kill','-s','SIGKILL','easyapi');compose('up','-d');base=endpoint();ready()
                for path,receipts,after in confirmations:
                    for r in receipts:
                        st,res=request(admin_list+'/bulk-action',r['body'],owner,headers={'Idempotency-Key':r['key']})
                        assert st==200 and res['data']==r['data']
                    assert request(path,bearer=owner)[1]['data']==after
                print('PASS: native original bulk action dialog: four operations at 1280/390, cancel, mixed errors/selection, lost response then same-key retry, exact-once term/weekly reset after SIGKILL')
            print('PASS: cold-start unfinished grants; expired blocker activated the queue without a page visit; SIGKILL/restart preserved source receipts, one opening credit and exact term; admin filters and details verified');return
        if '--user-create' in sys.argv[1:]:
            password=secrets.token_urlsafe(24)
            ids=json.loads(subprocess.run(['node',root/'scripts/check-user-create.cjs'],check=True,text=True,
                timeout=120,stdout=subprocess.PIPE,input=json.dumps(dict(base=base,user=tokens['user'],token=owner,password=password))).stdout)
            assert len(set(ids))==2
            compose('restart','easyapi');base=endpoint();ready()
            assert request(directory,bearer=owner)[1]['data']['total']==3
            for uid,width,cost in zip(ids,[1280,390],[0,4.25],strict=True):
                new=request(auth+'login',{'email':f'created-{width}@example.test','password':password})[1]['data']
                assert new['user']['id']==uid and new['user']['bonus_balance']==cost
                assert request(directory,{'email':'unauthorized@example.test','password':password},new['access_token'])[0]==403
                log=request(directory+'/'+uid+'/balance-history',bearer=owner)[1]['data']
                assert [r['value'] for r in log['items']]==([cost] if cost else []) and log['total_recharged']==0
            print('PASS: desktop/mobile create, real rejected rule retry with one user and one credit, login, permissions and balances after restart');return
        if '--admin-wallet' in sys.argv[1:]:
            user=tokens['user']; uid=user['id']; path=directory+'/'+uid
            original=json.loads(subprocess.run(['node',root/'scripts/check-admin-wallet.cjs'],check=True,text=True,
                timeout=120,stdout=subprocess.PIPE,input=json.dumps(dict(base=base,user=user,token=owner))).stdout)
            compose('kill','-s','SIGKILL','easyapi'); compose('up','-d'); base=endpoint(); ready()
            status,replay=request(path+'/balance',original['body'],owner,headers={'Idempotency-Key':original['key']})
            assert status==200 and replay['data']['available_balance']==3.125
            assert request(path,bearer=owner)[1]['data']['available_balance']==1.875
            history=request(path+'/balance-history',bearer=owner)[1]['data']; assert history['total']==2
            assert [e['value'] for e in history['items']]==[-1.25,3.125]
            points=request(directory+'/point-changes?user_id='+uid,bearer=owner)[1]['data']; assert points['total']==2
            print('PASS: original desktop credit and mobile refund; after SIGKILL/restart, replay preserved balances and both history rows');return
        if '--bulk-limits' in sys.argv[1:]:
            uid=tokens['user']['id']
            subprocess.run(['node',root/'scripts/check-bulk-limits.cjs'],check=True,text=True,timeout=100,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,targets=[uid],includeLevel=True)))
            compose('restart','easyapi');base=endpoint();ready()
            for endpoint_path in (auth+'me',directory+'/'+uid):
                status, result=request(endpoint_path,bearer=owner)
                assert status==200
                row=result['data']
                assert (row['id'],row['concurrency'],row['rpm_limit'],row['available_balance'])==(uid,13,0,0)
            status, assigned=request(directory+'/'+uid+'/level-rules',bearer=owner)
            assert status==200 and len(assigned['data'])==1
            # GetAssignedLevelRulesBatch omits the global default flag. Compare the actual rule IDs.
            status, rules=request(directory+'/level-rules',bearer=owner)
            assert status==200 and [r['id'] for r in rules['data'] if r['is_default']]==[assigned['data'][0]['id']]
            print('PASS: native limits, default membership and original admin session survived restart');return
        if '--user-levels' in sys.argv[1:]:
            subprocess.run(['node',root/'scripts/check-user-levels.cjs'],check=True,text=True,timeout=120,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner)))
            levels=directory+'/level-rules'
            saved=request(levels,bearer=owner)[1]['data']
            assert [r['name'] for r in saved if not r['is_default']]==['fixture-level-1280']
            compose('restart','easyapi');base=endpoint();ready()
            assert request(levels,bearer=owner)[1]['data']==saved
            assigned=request(directory+'/'+tokens['user']['id']+'/level-rules',bearer=owner)[1]['data']
            assert len(assigned)==1 and [r['id'] for r in saved if r['is_default']]==[assigned[0]['id']]
            user_id = tokens['user']['id']
            status, result = request(directory+'/level-profiles/batch', {'user_ids':[user_id,user_id]}, owner)
            assert status == 200
            profile, = result['data']
            rule, = profile['rules']
            assert profile['user_id'] == user_id and profile['configured'] and profile['usage_7d'] == 0
            assert rule['rule_id'] == assigned[0]['id'] and rule['tiers'] == assigned[0]['tiers']
            assert profile['current_tier_ids'] == [rule['tiers'][0]['id']]
            assert rule['calculated_at'] == profile['calculated_at']
            print('PASS: rule IDs, tiers, default and membership survived restart');return
        if '--directory-usage' in sys.argv[1:]:
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            with (root/'scripts/seed-directory-usage.py').open() as seed:
                subprocess.run(['docker','run','--rm','-i','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',ident,'--entrypoint','python3','rust:1.91-bookworm','-'],stdin=seed,check=True)
            subprocess.run(['node',root/'scripts/check-directory-usage.cjs'],check=True,text=True,timeout=150,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner)))
            return
        if '--attribute-definitions' in sys.argv[1:]:
            deleted=json.loads(subprocess.run(['node',root/'scripts/check-attribute-definitions.cjs'],check=True,text=True,timeout=110,
                capture_output=False,stdout=subprocess.PIPE,input=json.dumps(dict(base=base,user=tokens['user'],token=owner,owner=tokens['user']['id']))).stdout)
            assert len(set(deleted))==2
            compose('restart','easyapi');base=endpoint();ready()
            assert request('/api/v1/admin/user-attributes',bearer=owner)[1]['data']==[]
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            with tempfile.TemporaryDirectory() as folder:
                subprocess.run(['docker','exec',ident,'easyapi','backup','/data/definitions.sqlite'],check=True,capture_output=True)
                path=Path(folder)/'snapshot.sqlite'
                subprocess.run(['docker','cp',ident+':/data/definitions.sqlite',str(path)],check=True,capture_output=True)
                with sqlite3.connect(path.as_uri()+'?mode=ro',uri=True) as db:
                    assert {i for i, in db.execute('SELECT id FROM user_attribute_definitions WHERE deleted_us IS NOT NULL')}==set(deleted)
                    assert db.execute('SELECT count(*) FROM user_attribute_values').fetchone()==(0,)
            print('PASS: both original definition UUIDs archived, their values removed after restart and backup');return
        if '--user-attributes' in sys.argv[1:]:
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            seed="""import sqlite3,sys,uuid
attr=str(uuid.uuid4())
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    db.execute("INSERT INTO user_attribute_definitions(id,key,name,type,created_us,updated_us) VALUES(?,'region','Fixture region','text',0,0)",(attr,))
    db.execute("INSERT INTO user_attribute_values(id,user_id,attribute_id,value,created_us,updated_us) VALUES(?,?,?,'initial',0,0)",(str(uuid.uuid4()),sys.argv[1],attr))
print(attr)"""
            uid=tokens['user']['id']
            attr=subprocess.check_output(['docker','run','--rm','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',ident,'--entrypoint','python3','rust:1.91-bookworm','-c',seed,uid],text=True).strip()
            subprocess.run(['node',root/'scripts/check-user-attributes.cjs'],check=True,text=True,timeout=110,
                           input=json.dumps(dict(base=base,user=tokens['user'],token=owner,owner=uid,attribute=attr,initial='initial')))
            compose('restart','easyapi');base=endpoint();ready()
            status, result=request(directory+'/'+uid+'/attributes',bearer=owner)
            assert status==200 and [(r['attribute_id'],r['value'],r['created_at']) for r in result['data']]==[(attr,'region-390','1970-01-01T00:00:00Z')]
            print('PASS: native attribute edit and original creation time survived restart');return
        if '--user-edit' in sys.argv[1:]:
            subprocess.run(['node',root/'scripts/check-user-edit.cjs'],check=True,text=True,timeout=100,
                input=json.dumps(dict(base=base,user=tokens['user'],token=owner,owner=tokens['user']['id'])))
            compose('restart','easyapi');base=endpoint();ready()
            status, profile=request(directory+'/'+tokens['user']['id'],bearer=owner)
            assert status==200 and (profile['data']['username'],profile['data']['notes'],profile['data']['concurrency'],profile['data']['rpm_limit'])==('reader-390','edited-390',8,19)
            print('PASS: profile and unchanged admin session survived restart');return
        def ranks(token):
            status, result = request('/api/v1/admin/groups/all?include_inactive=true',bearer=token)
            assert status == 200
            return [(g['id'],g['sort_order']) for g in result['data']]
        saved_ranks = None
        def check_account_references(container, directory, token_set, gid, name, platform, alias=None):
            # Write fixture configuration only in a disposable DB. Exercise the actual Vue and GET routes.
            seed = """import json, sqlite3, sys, uuid
directory,gid,name,platform=sys.argv[1:]
with sqlite3.connect(directory+'/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    aid,=db.execute('SELECT id FROM upstream_accounts WHERE name=? AND platform=?',(name,platform)).fetchone()
    missing=str(uuid.uuid4())
    db.execute('INSERT INTO upstream_account_groups(account_id,group_id) VALUES(?,?)',(aid,gid))
    cfg=json.loads(db.execute('SELECT admin_config FROM groups WHERE id=?',(gid,)).fetchone()[0])
    if platform=='openai': cfg['codex_models_manifest_config']={'enabled':True,'account_ids':[aid,missing]}
    else: cfg.update(model_routing_enabled=True,model_routing={'fixture-*':[aid,missing]})
    db.execute('UPDATE groups SET platform=?,admin_config=? WHERE id=?',(platform,json.dumps(cfg),gid))
    print(json.dumps([{'id':aid,'name':name},{'id':missing}]))"""
            refs=subprocess.check_output(['docker','run','--rm','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',container,'--entrypoint','python3','rust:1.91-bookworm','-c',seed,directory,gid,name,platform],text=True)
            subprocess.run(['node',root/'scripts/check-group-edit-read.cjs'],check=True,text=True,timeout=90,
                           input=json.dumps({'base':base,'user':token_set['user'],'token':token_set['access_token'],'id':gid,'mappedModel':alias,'references':json.loads(refs)}))
        if '--browser' in sys.argv[1:]:
            subprocess.run(['node',root/'scripts/check-native-directory.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps({'base':base,'user':tokens['user'],'token':owner}))
            # Seed only the disposable Compose volume; the application image stays read-only.
            ident=compose('ps','-q','easyapi',capture=True).stdout.strip()
            seed="""import sqlite3, uuid
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    for w in (1280,390):
        db.execute(\"INSERT INTO users(id,email,role,status,password_hash,deleted_at) VALUES(?,?,'user','disabled','unused','2025-01-01T00:00:00Z')\",(str(uuid.uuid4()),f'restore-{w}@example.test'))"""
            seed += '''
    for i, status in enumerate(('active','active','disabled'),1):
        db.execute("INSERT INTO groups(id,name,status,sort_order,model_forwarding,admin_config) SELECT ?,?,?,?,model_forwarding,admin_config FROM groups WHERE name='default'",(str(uuid.uuid4()),f'sort-fixture-{i}',status,i*31))'''
            subprocess.run(['docker','run','--rm','--network','none','--read-only','--cap-drop=ALL','--user','10001:10001','--volumes-from',ident,'--entrypoint','python3','rust:1.91-bookworm','-c',seed],check=True)
            subprocess.run(['node',root/'scripts/check-native-directory.cjs','--restore'],check=True,text=True,timeout=100,
                           input=json.dumps({'base':base,'user':tokens['user'],'token':owner}))
            subprocess.run(['node',root/'scripts/check-group-sort.cjs'],check=True,text=True,timeout=90,
                           input=json.dumps({'base':base,'user':tokens['user'],'token':owner}))
            saved_ranks = ranks(owner)
            assert [v for _,v in saved_ranks] == [0,10,20,93]
            edit_id=next(gid for gid,rank in saved_ranks if gid!=group['id'] and rank!=93)
            edit_path='/api/v1/admin/groups/'+edit_id
            # Convert only a synthetic group in this ephemeral volume to a subscription fixture.
            assert request(edit_path,{'subscription_type':'subscription','profit_control_enabled':True,'profit_min_margin':0.1234,'profit_safety_buffer':0.0001},owner,'PUT')[0]==200
            subprocess.run(['node',root/'scripts/check-group-edit-read.cjs'],check=True,text=True,timeout=100,
                           input=json.dumps({'base':base,'token':owner,'user':tokens['user'],'id':edit_id,'saveLimits':True,'savePrices':True}))
            saved_edit=request(edit_path,bearer=owner)[1]['data']
            assert saved_edit['daily_limit_points']==0 and saved_edit['description']=='subscription edit 390'
        proxies = '/api/v1/admin/proxies'
        proxy_secret = secrets.token_urlsafe(32)
        proxy_data = {'data': {'proxies': [{'name':'fixture','host':'fixture.invalid','protocol':'socks5','port':1080,'password':proxy_secret}], 'accounts':[]}}
        assert request(proxies + '/data', proxy_data, owner)[1]['data']['proxy_created'] == 1
        accounts = '/api/v1/admin/accounts'
        secret = secrets.token_urlsafe(32)
        account_row = {'name':'Smoke account','type':'apikey','platform':'openai','credentials':{'api_key':secret},'proxy_key':'socks5|fixture.invalid|1080||' + proxy_secret}
        mapped_model = 'fixture-bound-alias'
        account_row['credentials']['model_mapping'] = {mapped_model:'fixture-private-target'}
        mixed = {'data':{'accounts':[account_row, {**account_row, 'proxy_key':'not present'}], 'proxies':[], 'exported_at':'first'}}
        receipt = request(accounts + '/data', mixed, owner)
        assert receipt[0] == 200 and receipt[1]['data']['account_created'] == receipt[1]['data']['account_failed'] == 1
        if saved_ranks is not None:
            check_account_references(ident,'/data',tokens,saved_ranks[-1][0],'Smoke account','openai',mapped_model)

        def verify_account(bearer):
            status, page = request(accounts, bearer=bearer)
            assert status == 200 and page['data']['total'] == 1
            row = page['data']['items'][0]
            assert row['proxy']['name'] == 'fixture' and row['credentials_status'] == {'has_api_key':True}
            assert secret not in json.dumps(page) and proxy_secret not in json.dumps(page)
            assert request(accounts + '/data', mixed, bearer) == receipt
        status, record = request('/api/v1/keys', {'name': 'Smoke key', 'group_id': group['id']}, owner)
        assert status == 200
        key_id = record['data']['id']
        personal = record['data']['key']
        assert request('/v1/usage', bearer=personal)[1]['balance'] == 0
        for route in ('/antigravity/models','/antigravity/v1/models','/antigravity/v1/usage'):
            try:
                local_http.open(Request(base + route, headers={'Authorization': 'Bearer ' + personal}), timeout=5).close()
            except HTTPError as err:
                assert err.code in (404, 405)
                err.close()
            else:
                raise AssertionError('retired gateway route still active')
        status, error = request('/v1/messages/count_tokens',{'model':'claude-fixture'},personal)
        assert status==403 and error['code']=='INSUFFICIENT_BALANCE'
        assert request('/api/v1/keys/' + key_id, {'quota':3.25}, owner, 'PUT')[0] == 200
        assert request('/v1/usage', bearer=personal)[1]['quota'] == {'limit':3.25,'used':0,'remaining':3.25,'unit':'points'}
        if os.environ.get('EASYAPI_SMOKE_USAGE_BROWSER')=='1':
            subprocess.run(['node',root/'scripts/check-key-usage.cjs'],check=True,input=json.dumps({'base':base,'key':personal}),text=True,timeout=60)
        status, page = request('/api/v1/keys', bearer=owner)
        assert status == 200 and page['data']['items'][0]['id'] == key_id
        assert request('/api/v1/keys/' + key_id, {'status': 'inactive', 'quota': 3.25}, owner, 'PUT')[0] == 200
        setting = '/api/v1/admin/settings'
        assert request(setting)[0] == 401
        assert request(setting, {'usage_guide_enabled': True, 'usage_guide_content_md': '# Local guide'}, tokens['access_token'], 'PUT')[0] == 200
        compose('restart', 'easyapi')
        base = endpoint()
        ready()
        assert request('/setup/status')[1] == {'code': 0, 'data': {'needs_setup': False, 'step': 'completed'}}
        assert request('/setup/install', payload)[0] == 403
        assert request(auth + 'me', bearer=tokens['access_token'])[0] == 200
        if saved_ranks is not None:
            assert ranks(owner) == saved_ranks
            assert request(edit_path,bearer=owner)[1]['data']==saved_edit
        assert request(proxies + '/data', proxy_data, owner)[1]['data']['proxy_reused'] == 1
        assert request(proxies, bearer=owner)[1]['data']['items'][0]['password'] == proxy_secret
        mixed['data']['exported_at'] = 'second'
        verify_account(owner)
        status, saved = request('/api/v1/keys/' + key_id, bearer=owner)
        assert status == 200 and (saved['data']['status'], saved['data']['quota']) == ('inactive', 3.25)
        assert request('/v1/usage',bearer=personal)[1]['code']=='API_KEY_DISABLED'
        assert request('/api/v1/keys/' + key_id, bearer=owner, method='DELETE')[0] == 200
        assert request('/api/v1/keys', bearer=owner)[1]['data']['total'] == 0
        public = request('/api/v1/settings/public')[1]['data']
        assert public['usage_guide_enabled'] and 'usage_guide_content_md' not in public
        assert request('/api/v1/usage-guide', bearer=tokens['access_token'])[1]['data']['content_md'] == '# Local guide'
        compose('exec', '-T', 'easyapi', 'easyapi', 'backup', '/data/smoke-copy.sqlite')
        # Compare the image's embedded migrations against the checkout, not against itself.
        with tempfile.TemporaryDirectory() as tmp:
            snapshot = Path(tmp) / 'snapshot.sqlite'
            compose('cp', 'easyapi:/data/smoke-copy.sqlite', str(snapshot))
            assert proxy_secret.encode() not in snapshot.read_bytes()
            assert secret.encode() not in snapshot.read_bytes()
            expected = [(int(p.name.split('_')[0]), hashlib.sha384(p.read_bytes()).digest())
                        for p in sorted((root / 'migrations').glob('*.sql'))]
            with sqlite3.connect(snapshot.as_uri() + '?mode=ro', uri=True) as db:
                assert db.execute('SELECT version,checksum FROM _sqlx_migrations WHERE success ORDER BY version').fetchall() == expected
        key_env = 'EASYAPI_SIGNING_KEY_FILE=/data/easyapi.sqlite.session-key'
        compose('exec', '-T', '-e', key_env, 'easyapi', 'easyapi', 'restore', '/data/smoke-copy.sqlite', '/data/recovered')
        original = base
        recovered = project + '-recovered'
        try:
            compose('run','--detach','--no-deps','--name',recovered,'-p','127.0.0.1::8080',
                    '-e','EASYAPI_DATA_DIR=/data/recovered','-e',key_env,'easyapi')
            addr = subprocess.check_output(['docker','port',recovered,'8080/tcp'],text=True).strip()
            assert addr.startswith('127.0.0.1:')
            base = 'http://' + addr
            ready()
            assert request('/setup/status')[1]['data']['needs_setup'] is False
            assert request(auth + 'me', bearer=tokens['access_token'])[0] == 401
            recovered_tokens = request(auth + 'login', payload['admin'])[1]['data']
            if saved_ranks is not None:
                assert ranks(recovered_tokens['access_token']) == saved_ranks
                assert request(edit_path,bearer=recovered_tokens['access_token'])[1]['data']==saved_edit
            verify_account(recovered_tokens['access_token'])
            assert request(proxies, bearer=recovered_tokens['access_token'])[1]['data']['items'][0]['password'] == proxy_secret
            assert request('/api/v1/usage-guide', bearer=recovered_tokens['access_token'])[1]['data']['content_md'] == '# Local guide'
            if saved_ranks is not None:
                manifest={'name':'Manifest fixture','platform':'openai','type':'apikey','credentials':{'api_key':secrets.token_urlsafe(32)}}
                assert request(accounts+'/data',{'data':{'accounts':[manifest],'proxies':[]}},recovered_tokens['access_token'])[1]['data']['account_created']==1
                check_account_references(recovered,'/data/recovered',recovered_tokens,saved_ranks[-1][0],manifest['name'],'openai')
                def copy_call(path, expected, body=None, token=None):
                    status, value = request(path,body,token)
                    assert status == expected
                    return value
                rt = recovered_tokens['access_token']
                links = exercise_copy(root,recovered,'/data/recovered',base,copy_call,recovered_tokens['user'],rt,edit_id)
                copy_call('/api/v1/admin/groups',400,{'name':'retired-route','platform':'composite'},rt)
                subprocess.run(['docker','restart',recovered],check=True,capture_output=True)
                base = 'http://' + subprocess.check_output(['docker','port',recovered,'8080/tcp'],text=True).strip()
                ready()
                verify_copy_http(copy_call,rt,links)
                subprocess.run(['docker','exec',recovered,'easyapi','backup','/data/copy-links.sqlite'],check=True)
                subprocess.run(['docker','exec',recovered,'easyapi','restore','/data/copy-links.sqlite','/data/copy-links-restore'],check=True)
                with tempfile.TemporaryDirectory() as temp:
                    restored=Path(temp)/'links.sqlite'
                    subprocess.run(['docker','cp',recovered+':/data/copy-links-restore/easyapi.sqlite',str(restored)],check=True)
                    with sqlite3.connect(restored.as_uri()+'?mode=ro',uri=True) as db:
                        verify_copy_snapshot(db,links)
                print('PASS: native group memberships after restart and snapshot restore')
                # Exercise the two original confirmation dialogs only after copy/restore reconciliation.
                victim,= [g['id'] for g in copy_call('/api/v1/admin/groups?search=create-fixture-1280',200,token=rt)['data']['items'] if g['name']=='create-fixture-1280']
                subprocess.run(['node',root/'scripts/check-group-delete.cjs'],check=True,timeout=100,text=True,
                               input=json.dumps(dict(base=base,user=recovered_tokens['user'],token=rt,targets=[victim,edit_id])))
                subprocess.run(['docker','restart',recovered],check=True,capture_output=True)
                base='http://'+subprocess.check_output(['docker','port',recovered,'8080/tcp'],text=True).strip()
                ready()
                for gid in (victim,edit_id): assert request('/api/v1/admin/groups/'+gid,bearer=rt)[0]==404
        finally:
            subprocess.run(['docker','rm','-f',recovered],check=False)
            base = original
        old = {'refresh_token': tokens['refresh_token']}
        fresh = request(auth + 'refresh', old)[1]['data']
        assert request(auth + 'refresh', old)[0] == 401
        assert request(auth + 'logout', {'refresh_token': fresh['refresh_token']})[0] == 200
        assert request(auth + 'me', bearer=fresh['access_token'])[0] == 401
        # Independently compute authenticator codes without logging the seed or temporary credentials.
        session = request(auth+'login', payload['admin'])[1]['data']['access_token']
        totp = '/api/v1/user/totp/'
        status, settings = request(setting, {'totp_enabled': True}, session, 'PUT')
        assert status == 200 and settings['data']['totp_encryption_key_configured'] is True
        binding = request(totp+'setup', {'password':payload['admin']['password']}, session)[1]['data']
        def code(offset):
            counter = int(time.time()) // 30 + offset
            mac = hmac.digest(base64.b32decode(binding['secret']), counter.to_bytes(8,'big'), hashlib.sha1)
            i = mac[-1] & 15
            return f'{(int.from_bytes(mac[i:i+4],"big") & 0x7fffffff) % 1000000:06d}'
        assert request(totp+'enable', {'setup_token':binding['setup_token'],'totp_code':code(-1)},session)[0] == 200
        assert request(auth+'me', bearer=session)[0] == 401
        challenge = request(auth+'login', payload['admin'])[1]['data']
        assert challenge['requires_2fa'] and 'access_token' not in challenge
        compose('restart', 'easyapi')
        base = endpoint()
        ready()
        proof = {'temp_token':challenge['temp_token'], 'totp_code':code(0)}
        verified = request(auth+'login/2fa', proof)[1]['data']['access_token']
        assert request(auth+'login/2fa', proof)[0] == 400
        assert request(setting, {'step_up_enabled': True}, verified, 'PUT')[0] == 200
        protected = accounts + '/data'
        status, denied = request(protected, bearer=verified)
        assert status == 403 and denied['code'] == 'STEP_UP_REQUIRED' and 'data' not in denied
        assert request(setting, {'step_up_enabled': False}, verified, 'PUT')[1]['code'] == 'STEP_UP_REQUIRED'
        assert request(totp+'step-up', {'code':code(1)}, verified)[0] == 200
        status, bundle = request(protected, bearer=verified)
        assert status == 200 and bundle['data']['accounts'][0]['credentials']['api_key'] == secret
        assert bundle['data']['proxies'][0]['password'] == proxy_secret
        # A separate installation with its own SQLite database AND key; do not transfer the source volume/key.
        target = project + '-json-target'
        try:
            image = compose('images', '-q', 'easyapi', capture=True).stdout.strip()
            subprocess.run(['docker','run','-d','--name',target,'-p','127.0.0.1::8080',
                            '--tmpfs','/data:rw,noexec,nosuid,size=64m,uid=10001,gid=10001,mode=0700',image],check=True)
            addr = subprocess.check_output(['docker','port',target,'8080/tcp'],text=True).strip()
            assert addr.startswith('127.0.0.1:')
            base = 'http://' + addr
            ready()
            assert request('/setup/status')[1]['data']['needs_setup'] is True
            assert request('/setup/install',payload)[0] == 200
            installed()
            dest = request(auth+'login',payload['admin'])[1]['data']['access_token']
            assert request(protected,bearer=verified)[0] == 401
            status, denied = request(protected, {'data':bundle['data']}, dest)
            assert status == 423 and denied['code'] == 'ADMIN_COMPLIANCE_ACK_REQUIRED'
            status, policy = request(compliance, bearer=dest)
            assert status == 200 and policy['data']['required']
            status, accepted = request(compliance+'/accept', {'phrase':policy['data']['ack_phrase_en']}, dest)
            assert status == 200 and not accepted['data']['required']
            original_settings = request(setting, bearer=dest)[1]['data']
            assert original_settings['totp_encryption_key_configured'] is False
            assert original_settings['totp_enabled'] is False
            status, denied = request(setting, {'totp_enabled': True, 'site_name': 'Rejected change'}, dest, 'PUT')
            assert status == denied['code'] == 400 and 'TOTP_ENCRYPTION_KEY' in denied['message']
            current = request(setting, bearer=dest)[1]['data']
            assert current['site_name'] == original_settings['site_name'] and current['totp_enabled'] is False
            # The destination is disposable. Use the same settings->creation flow as the admin pages.
            rule = request(directory+'/level-rules', {'name': 'New member level'}, dest)[1]['data']['id']
            invalid = {'default_balance': 8.125, 'default_user_level_rule_ids': []}
            status, denied = request(setting, invalid, dest, 'PUT')
            assert status == 400 and denied['reason'] == 'USER_LEVEL_RULE_ASSIGNMENT_INVALID'
            assert request(setting, bearer=dest)[1]['data']['default_balance'] == current['default_balance']
            policy = {'default_balance': 1.125, 'default_subscriptions': [], 'default_user_level_rule_ids': [rule]}
            status, saved = request(setting, policy, dest, 'PUT')
            assert status == 200 and all(saved['data'][k] == v for k,v in policy.items())
            member = request(directory, {'email': 'defaults@example.test', 'password': secrets.token_urlsafe(24)}, dest)[1]['data']
            assert member['bonus_balance'] == 1.125
            levels = request(directory+'/'+member['id']+'/level-rules', bearer=dest)[1]['data']
            assert [level['id'] for level in levels] == [rule]
            status, receipt = request(protected, {'data':bundle['data']}, dest)
            assert status == 200, (status, receipt.get('code'), receipt.get('reason'))
            imported = receipt['data']
            assert imported['account_created'] == imported['proxy_created'] == 1
            second = request(protected, bearer=dest)[1]['data']
            # A new installation generates its own protection timestamp and
            # rollback limit. The effective settings and secrets must round-trip.
            for data in (bundle['data'], second):
                account, = data['accounts']
                policy = account['extra']['anti_degrade']
                assert policy['enabled'] and policy['mode'] == 'generic'
                assert policy['max_concurrency'] == account['concurrency']
                assert datetime.fromisoformat(policy.pop('applied_at').replace('Z', '+00:00')).tzinfo
                previous = policy.pop('prev')
                assert previous == {'concurrency': account['concurrency'] if data is second else 0}
            assert second['accounts'] == bundle['data']['accounts']
            assert second['proxies'] == bundle['data']['proxies']
        finally:
            subprocess.run(['docker','rm','-fv',target],check=False)
            base = endpoint()
        assert request(setting, {'step_up_enabled': False}, verified, 'PUT')[0] == 200
        assert request(totp+'disable', {'password':payload['admin']['password']}, verified)[0] == 200
        assert request(auth+'me', bearer=verified)[0] == 401
        print('PASS: Docker setup, settings, mixed accounts/proxies, replay, snapshot, restored login, sessions, TOTP enrollment, restart, 2FA login, step-up and disable')
    finally:
        compose('down', '--volumes', '--remove-orphans', '--rmi', 'local')


if __name__ == '__main__':
    main()
