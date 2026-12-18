"""Compare source cards, new admin grants and immutable confirmation results on a private restore."""
import json
from pathlib import Path
import sqlite3
import subprocess
import tempfile
from legacy_admin_subscription_fixture import PATH


def exercise(docker,start,ready,admin_login,tag,original,step,root,browser,terms):
    docker('exec',original,'easyapi','backup','/data/issue-before.sqlite')
    docker('exec',original,'easyapi','restore','/data/issue-before.sqlite','/data/issue')
    name=tag+'-issue';call=start(name,'/data/issue','archive-key');token,barrier=admin_login(call,step)
    active,=[r for r in terms if r['status']=='active'];revoked,=[r['id'] for r in terms if r['status']=='revoked'];sid=active['id']
    detail=PATH+'/'+sid;op=PATH+'/reset-cards/issue'; old={'subscription_ids':[sid],'quantity':7}
    before=call(detail,200,token=token)['data'];profile=call('/api/v1/auth/me',200,token=token)['data']
    def post(c,t,k,payload,status=200):return c(op,status,payload,t,idempotency_key=k)
    historic=post(call,token,'wk-old',old)['data'];assert historic=={'success_count':1,'failed_count':0,'total_issued':7,'items':[{'subscription_id':sid,'success':True,'issued_count':7}]}
    for k in ('is-corrupt','is-busy'):assert post(call,token,k,old,503)['reason']=='IDEMPOTENCY_STORE_UNAVAILABLE'
    assert post(call,token,'wk-old',{**old,'quantity':8},409)['reason']=='IDEMPOTENCY_KEY_CONFLICT'
    assert before==call(detail,200,token=token)['data'];base='http://'+docker('port',name,'8080/tcp').stdout.strip();receipts=[]
    for width,ids,q,days in [(1280,[sid],2,7),(390,[sid,revoked],3,17)]:
        payload={'subscription_ids':ids,'quantity':q,'validity_days':days}
        if browser:
            r=json.loads(subprocess.run(['node',root/'scripts/check-admin-issue.cjs'],check=True,text=True,timeout=75,stdout=subprocess.PIPE,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','role','email')},token=token,width=width,active=sid,revoked=revoked))).stdout)
            assert r['payload']==payload;key,result=r['key'],r['data']
        else:
            key='test-issue-'+str(width);result=post(call,token,key,payload)['data']
        assert (result['success_count'],result['failed_count'],result['total_issued'])==(1,len(ids)-1,q);receipts.append((key,payload,result))
    def check(c,t):
        for k,p,r in receipts: assert post(c,t,k,p)['data']==r
        assert post(c,t,'wk-old',old)['data']==historic
        after=c(detail,200,token=t)['data']; assert after['reset_cards']['available_count']==before['reset_cards']['available_count']+5
        mine,=[s for s in c('/api/v1/subscriptions',200,token=t)['data'] if s['id']==sid]; assert mine['reset_cards']==after['reset_cards']
        for k in ('starts_at','expires_at','daily_usage_points','weekly_usage_points','monthly_usage_points','weekly_window_start'):assert before.get(k)==after.get(k)
    docker('kill','-s','KILL',name);docker('start',name);check(ready(name),token)
    docker('exec',name,'easyapi','backup','/data/issue-after.sqlite');docker('exec',name,'easyapi','restore','/data/issue-after.sqlite','/data/issue-restored')
    second=tag+'-issue-restore';c=start(second,'/data/issue-restored','archive-key');c(detail,401,token=token);fresh,next_step=admin_login(c,barrier);check(c,fresh)
    docker('exec',second,'easyapi','backup','/data/issue-rechecked.sqlite')
    with tempfile.TemporaryDirectory() as temp:
        def snapshot(container,source):
            dest=Path(temp)/source; docker('cp',container+':/data/'+source,str(dest))
            with sqlite3.connect(dest.as_uri()+'?mode=ro',uri=True) as db:
                db.row_factory=sqlite3.Row;return {r['id']:dict(r) for r in db.execute('SELECT * FROM subscription_reset_cards')}
        prior=snapshot(original,'issue-before.sqlite');after=snapshot(second,'issue-rechecked.sqlite');assert len(after)==len(prior)+5 and all(after[k]==v for k,v in prior.items())
        grants=[r for k,r in after.items() if k not in prior];assert len({r['grant_batch_id'] for r in grants})==2
        for key,p,_ in receipts:
            rows=[r for r in grants if r['source_id']==key];assert sorted(r['grant_index'] for r in rows)==list(range(p['quantity']))
            assert len({r['grant_batch_id'] for r in rows})==1
            for r in rows: assert (r['subscription_id'],r['user_id'],r['group_id'],r['issued_by'],r['source_type'],r['status'],r['expires_us']-r['issued_us'])==(sid,before['user_id'],before['group_id'],profile['id'],'admin_issue','available',p['validity_days']*86400000000)
    print('PASS: historic issue confirmations isolated and replayed or refused, original cards unchanged, five new cards with exact issuer, batch sequence and UTC lifetime after SIGKILL and fresh-login restore; browser='+str(browser),flush=True)
    from legacy_admin_extend_fixture import exercise as verify_extend
    verify_extend(docker,start,ready,admin_login,tag,second,c,fresh,next_step,root,browser,terms)
