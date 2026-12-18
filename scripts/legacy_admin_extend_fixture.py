"""Exercise adjustments only on the isolated copy left by the issue-card fixture."""
import json
import subprocess
from datetime import timedelta,datetime,timezone
from legacy_admin_subscription_fixture import PATH,instant


def exercise(docker,start,ready,login,tag,name,call,token,step,root,browser,terms):
    active,expired,gone=(next(r['id'] for r in terms if r['status']==state) for state in ('active','expired','revoked'))
    detail=PATH+'/'+active
    def post(c,t,sid,key,days,status=200):return c(PATH+'/'+sid+'/extend',status,{'days':days},t,idempotency_key=key)
    prior=call(detail,200,token=token)['data'];old=post(call,token,active,'wk-old',3)['data']
    assert old['expires_at']=='2031-01-03T07:08:09Z' and old['notes']=='historical adjustment'
    for key in ('ex-busy','ex-corrupt','ex-owner','ex-profile'):
        assert post(call,token,active,key,3,503)['reason']=='IDEMPOTENCY_STORE_UNAVAILABLE'
    assert post(call,token,active,'wk-old',2,409)['reason']=='IDEMPOTENCY_KEY_CONFLICT'
    assert post(call,token,expired,'bad-short',-1,400)['reason']=='CANNOT_SHORTEN_EXPIRED'
    assert post(call,token,gone,'bad-revoked',1,404)['reason']=='SUBSCRIPTION_NOT_FOUND'
    assert call(detail,200,token=token)['data']==prior
    receipts=[];base='http://'+docker('port',name,'8080/tcp').stdout.strip();user=call('/api/v1/auth/me',200,token=token)['data']
    # The source term has only one day remaining. Shorten it after extending it.
    for width,days in ((1280,4),(390,-2)):
        if browser:
            r=json.loads(subprocess.run(['node',root/'scripts/check-admin-extend.cjs'],check=True,text=True,timeout=75,stdout=subprocess.PIPE,
                         input=json.dumps(dict(base=base,user={k:user[k] for k in ('email','role','id')},token=token,width=width,id=active,days=days,rejectedDays=-3 if width==1280 else None))).stdout)
            assert call(detail,200,token=token)['data']['expires_at']==r['expires_at']
        else: post(call,token,active,None,days)
    data=post(call,token,active,'api-confirm',-1)['data']; receipts.append((active,'api-confirm',-1,data))
    before=datetime.now(timezone.utc)+timedelta(days=2);renew=post(call,token,expired,'expired-renew',2)['data'];after=datetime.now(timezone.utc)+timedelta(days=2)
    assert before-timedelta(seconds=2)<=instant(renew['expires_at'])<=after+timedelta(seconds=2) and renew['status']=='active';receipts.append((expired,'expired-renew',2,renew))
    def check(c,t):
        for sid,k,n,r in receipts:assert post(c,t,sid,k,n)['data']==r
        assert post(c,t,active,'wk-old',3)['data']==old
        current=c(detail,200,token=t)['data'];assert current['expires_at']==receipts[0][3]['expires_at']
        assert all(current[k]==prior[k] for k in ('starts_at','reset_cards','daily_usage_points','weekly_usage_points','monthly_usage_points'))
        assert c(PATH+'/'+expired,200,token=t)['data']['expires_at']==renew['expires_at']
    docker('kill','-s','KILL',name);docker('start',name);check(ready(name),token)
    docker('exec',name,'easyapi','backup','/data/extended.sqlite');docker('exec',name,'easyapi','restore','/data/extended.sqlite','/data/extend-restored')
    c=start(tag+'-extend-restore','/data/extend-restored','archive-key');c(detail,401,token=token);t,barrier=login(c,step);check(c,t)
    print('PASS: PG historic and native term confirmations, expired renewal, failed requests without writes, unchanged usage/cards, SIGKILL and fresh-login restore; browser='+str(browser),flush=True)
    from legacy_admin_quota_fixture import exercise as verify_quota
    verify_quota(docker,start,ready,login,tag,c,t,barrier,active,gone)
