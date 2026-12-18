"""Mutate only the final disposable copy, never the PG source or frozen candidate."""
from datetime import datetime, timedelta, timezone
import json
import sqlite3
import subprocess
from legacy_admin_subscription_fixture import PATH, instant


def exercise(docker,start,ready,admin_login,tag,call,token,step,root,browser,observations,source,folder):
    name=tag+'-activation-restore'
    base='http://'+docker('port',name,'8080/tcp').stdout.strip()
    user=call('/api/v1/auth/me',200,token=token)['data']
    for width,(_,sub,_,_) in zip((1280,390),observations,strict=True):
        path=PATH+'/'+sub['id']
        if browser:
            subprocess.run(['node',root/'scripts/check-subscription-lifecycle.cjs'],check=True,text=True,timeout=75,
                input=json.dumps(dict(base=base,width=width,id=sub['id'],token=token,user={k:user[k] for k in ('id','email','role')})))
        else:
            call(path+'/revoke',200,{},token);call(path+'/restore',200,{},token)
        fetched=call(path,200,token=token)['data']
        assert fetched['expires_at']==sub['expires_at'] and fetched['reset_cards']==sub['reset_cards']
    historical,=[s for s in source if s['status']=='revoked']
    earlier,=[s for s in source if s['user_id']==historical['user_id'] and s['status']=='active']
    new=observations[1][1]
    restore=PATH+'/'+historical['id']+'/restore'
    assert call(restore,409,{},token)['reason']=='SUBSCRIPTION_RESTORE_CONFLICT'
    call(PATH+'/'+new['id']+'/revoke',200,{},token)
    assert call(restore,409,{},token)['reason']=='SUBSCRIPTION_RESTORE_CONFLICT'
    call(PATH+'/'+earlier['id'],200,token=token,method='DELETE')
    recovered=call(restore,200,{},token)['data']
    assert recovered['status']=='expired' and recovered['notes']==historical['notes']
    for key in ('id','user_id','group_id','assigned_by'): assert recovered[key]==historical[key]
    assert all(instant(recovered[k])==instant(historical[k]) for k in ('starts_at','expires_at'))
    docker('kill','-s','KILL',name);docker('start',name);again=ready(name)
    path=PATH+'/'+historical['id'];actual=again(path,200,token=token)['data']
    assert actual['status']=='expired' and 'revoked_at' not in actual
    docker('exec',name,'easyapi','backup','/data/lifecycle.sqlite')
    local=folder/'lifecycle-audit.sqlite';docker('cp',name+':/data/lifecycle.sqlite',str(local))
    with sqlite3.connect(local.as_uri()+'?mode=ro',uri=True) as db:
        events=db.execute('SELECT actor_id,subscription_id,action,old_status,new_status,revoked_at_us FROM subscription_admin_events ORDER BY id').fetchall()
        expected=[(sub['id'],action) for _,sub,_,_ in observations for action in ('revoke','restore')]
        expected.extend([(new['id'],'revoke'),(earlier['id'],'revoke'),(historical['id'],'restore')])
        assert [r[1:3] for r in events]==expected and all(r[0]==user['id'] for r in events)
        assert events[-1][1:5]==(historical['id'],'restore','active','expired')
        assert datetime(1970,1,1,tzinfo=timezone.utc)+timedelta(microseconds=events[-1][5])==instant(historical['revoked_at'])
        cards='SELECT * FROM subscription_reset_cards ORDER BY id'
        with sqlite3.connect((folder/'activation-result.sqlite').as_uri()+'?mode=ro',uri=True) as before:
            original=before.execute(cards).fetchall()
        assert len(original)==12 and db.execute(cards).fetchall()==original
    docker('exec',name,'easyapi','restore','/data/lifecycle.sqlite','/data/lifecycle-restored')
    restored=start(tag+'-lifecycle-restore','/data/lifecycle-restored','archive-key')
    restored(path,401,token=token);admin,_=admin_login(restored,step)
    final=restored(path,200,token=admin)['data']
    for k in ('id','status','assigned_by','notes','expires_at','reset_cards'):assert final[k]==actual[k]
    assert restored(restore,409,{},admin)['reason']=='SUBSCRIPTION_NOT_REVOKED'
    print('PASS: restored archived PG term with exact original identity, note, expiry and revocation timestamp; seven local events, twelve original/issued cards, SIGKILL and fresh-login restore',flush=True)
