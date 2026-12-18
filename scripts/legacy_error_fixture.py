"""Synthetic owner, privacy, and visibility cases for the fixed PG ops schema."""
import json
import secrets
import uuid


def seed_errors(sql, user, admin, key, group):
    marker = 'private-fixture-' + secrets.token_hex(12)
    ids = {}
    for label, owner, status, upstream, count, phase, kind in [
        ('provider',user,502,429,False,'upstream','rate_limit_error'),
        ('quota',user,403,None,False,'request','billing_error'),
        ('count',user,500,None,True,'internal','api_error'),
        ('recovered',user,200,503,False,'upstream','upstream_error'),
        ('policy',user,200,None,False,'request','cyber_policy'),
        ('admin',admin,400,None,False,'request','invalid_request_error'),
        ('unowned',None,401,None,False,'auth','authentication_error'),
    ]:
        eid=ids[label]=str(uuid.uuid4())
        sql(f"""INSERT INTO ops_error_logs(id,user_id,api_key_id,group_id,error_phase,error_type,status_code,upstream_status_code,
            is_count_tokens,is_business_limited,model,requested_model,upstream_model,inbound_endpoint,client_ip,platform,stream,request_type,
            error_message,error_body,upstream_error_message,user_agent,created_at)
            VALUES('{eid}',{repr(owner) if owner else 'NULL'},{repr(key) if owner!=admin else 'NULL'},'{group}',
                '{phase}','{kind}',{status},{upstream or 'NULL'},{str(count).lower()},{str(label=='quota').lower()},
                'fallback-model','old-client-model','{marker}','/v1/messages?secret={marker}','192.0.2.9','anthropic',false,1,
                '{marker}','{json.dumps({'error':{'type':'rate_limit_error','message':marker}}) if label=='provider' else marker}',
                '{marker}','{marker}',now(){"- interval '40 days'" if label=='quota' else ''})""")
    return ids,marker


def verify_errors(call, token, normal, ids, marker):
    path='/api/v1/usage/errors'
    # Additional local gateway failures can appear on a restored instance.
    page=call(path+'?model=old-client-model',200,token=token)['data']
    expected={'provider','quota','policy'} if normal else {'admin'}
    assert {r['id'] for r in page['items']}=={ids[k] for k in expected} and page['total']==len(expected)
    assert marker not in str(page) and all('error_body' not in r and 'user_agent' not in r for r in page['items'])
    if normal:
        r=call(path+'/'+ids['provider'],200,token=token)['data']
        assert (r['status_code'],r['upstream_status_code'],r['model'],r['category'],r['client_ip'],r['inbound_endpoint'])==(429,429,'old-client-model','upstream','192.0.2.9','/v1/messages')
        assert json.loads(r['error_body'])=={'error':{'type':'rate_limit_error'}} and marker not in str(r)
        assert call(path+'?status_code=429&model=old-client-model',200,token=token)['data']['total']==1
        for k in ['count','recovered','quota']:
            assert call(path+'/'+ids[k],200,token=token)['data']['error_body']==''
    for k in ('unowned', 'admin' if normal else 'provider'):
        assert call(path+'/'+ids[k],404,token=token)['reason']=='OPS_ERROR_NOT_FOUND'
