"""Check imported admin confirmations on a separate copy before the owner's card exercises."""
import json
import subprocess
from legacy_admin_subscription_fixture import PATH


def exercise(docker,start,ready,admin_login,tag,original,step,root,browser,terms):
    docker('exec',original,'easyapi','backup','/data/week-before.sqlite')
    docker('exec',original,'easyapi','restore','/data/week-before.sqlite','/data/week')
    name=tag+'-weekly';call=start(name,'/data/week','archive-key');token,barrier=admin_login(call,step)
    active,=[r['id'] for r in terms if r['status']=='active']; expired,=[r['id'] for r in terms if r['status']=='expired']
    path=PATH+'/'+active; op=PATH+'/reset-weekly'
    def post(c,t,key,ids,status=200): return c(op,status,{'subscription_ids':ids},t,idempotency_key=key)
    before=call(path,200,token=token)['data']; prior=post(call,token,'wk-old',[active])['data'];assert prior['items'][0]['reset_at']=='2020-01-01T01:02:03.123456Z'
    for k in ('wk-busy','wk-corrupt'): assert post(call,token,k,[active],503)['reason']=='IDEMPOTENCY_STORE_UNAVAILABLE'
    assert post(call,token,'wk-old',[expired],409)['reason']=='IDEMPOTENCY_KEY_CONFLICT'
    assert call(path,200,token=token)['data']==before
    receipts=[];profile=call('/api/v1/auth/me',200,token=token)['data'];base='http://'+docker('port',name,'8080/tcp').stdout.strip()
    for width,ids in [(1280,[active]),(390,[active,expired])]:
        if browser:
            info=json.loads(subprocess.run(['node',root/'scripts/check-admin-weekly.cjs'],check=True,text=True,timeout=75,stdout=subprocess.PIPE,
                input=json.dumps(dict(base=base,width=width,active=active,expired=expired,token=token,user={k:profile[k] for k in ('id','email','role')}))).stdout)
            key,result=info['key'],info['data']
        else:
            key='wk-native-'+str(width);result=post(call,token,key,ids)['data']
        assert (result['success_count'],result['failed_count'])==(1,len(ids)-1);receipts.append((key,ids,result))
    fields=('user_id','group_id','starts_at','expires_at','daily_usage_points','monthly_usage_points','daily_window_start','monthly_window_start','reset_cards')
    def unchanged(c,t):
        for k,ids,result in receipts: assert post(c,t,k,ids)['data']==result
        after=c(path,200,token=t)['data'];assert after['weekly_usage_points']==0 and after['weekly_window_start']==receipts[-1][2]['items'][0]['reset_at']
        assert all(before[k]==after[k] for k in fields) and after['reset_cards']['available_count']==2
    docker('kill','-s','KILL',name);docker('start',name);again=ready(name);unchanged(again,token)
    docker('exec',name,'easyapi','backup','/data/week-after.sqlite');docker('exec',name,'easyapi','restore','/data/week-after.sqlite','/data/week-restored')
    restored=start(tag+'-weekly-restore','/data/week-restored','archive-key');restored(path,401,token=token);t,_=admin_login(restored,barrier);unchanged(restored,t)
    print('PASS: PG weekly confirmations replayed or refused without reset; single/mixed results, two original cards, exact other counters and windows survived SIGKILL and fresh-login restore; browser='+str(browser),flush=True)
