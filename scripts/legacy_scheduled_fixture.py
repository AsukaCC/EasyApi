"""Exercise the real minute timer on a private copy of a reconciled synthetic candidate."""
from contextlib import closing
import json
import sqlite3
import subprocess
import time


def prepare(source, path, ordinary, admin):
    assert not path.exists()
    with closing(sqlite3.connect(source.as_uri()+'?mode=ro',uri=True)) as src, closing(sqlite3.connect(path)) as db:
        src.backup(db)
        assert db.execute('SELECT count(*) FROM subscription_expiry_verified').fetchone()==(1,)
        until=time.time_ns()//1000+40_000_000
        with db:
            for uid,expected in [(ordinary,1),(admin,None)]:
                assert db.execute("UPDATE pending_subscriptions SET expected_activation_us=? WHERE user_id=? AND status='PENDING'",(expected,uid)).rowcount==1
            assert db.execute("UPDATE user_subscriptions SET status='suspended', expires_at_us=? WHERE user_id=? AND deleted_at IS NULL",(until,admin)).rowcount==1
        old=db.execute('SELECT id FROM user_subscriptions WHERE user_id=? AND deleted_at IS NULL',(admin,)).fetchone()[0]
        return old,until


def exercise(docker,start,ready,admin_login,tag,branch,admin_id,root,password,browser,blocker):
    dest,_,last,ordinary,*_=branch
    name=tag+'-scheduled'
    call=start(name,'/data/scheduled','archive-key')
    subs='/api/v1/subscriptions'
    owners=(ordinary,admin_id)
    def snapshot(container,label):
        filename='scheduled-'+label+'.sqlite'
        docker('exec',container,'easyapi','backup','/data/'+filename)
        path=dest.parent/filename
        docker('cp',container+':/data/'+filename,str(path))
        return sqlite3.connect(path.as_uri()+'?mode=ro',uri=True)

    # Only /health and offline-consistent backups before both timers have executed.
    deadline=time.monotonic()+18
    i=0
    while True:
        with closing(snapshot(name,'first-'+str(i))) as db:
            ordinary_mode=db.execute("SELECT activation_mode FROM pending_subscriptions WHERE user_id=? AND source_type='default_subscription'",(ordinary,)).fetchone()
            waiting=db.execute("SELECT blocked_by,expected_activation_us FROM pending_subscriptions WHERE user_id=? AND status='PENDING'",(admin_id,)).fetchone()
        if ordinary_mode==('scheduled',) and waiting==blocker: break
        assert time.monotonic()<deadline, 'startup scan did not grant due term and reschedule suspended blocker'
        i+=1
        time.sleep(.5)
    print('PASS: startup without subscription requests granted the overdue owner and rescheduled the NULL payment to the exact suspended term',flush=True)
    # Verify each grant and all card identities at baseline, then repeat after restart and restore.
    def ledger(db):
        result=[]
        for uid,kind,days,n in [(ordinary,'default_subscription',7,0),(admin_id,'payment',5,3)]:
            row=db.execute('''SELECT p.id,p.group_id,p.status,p.activation_mode,p.forfeited_subscription_ids,p.source_id,p.activated_at_us,
                s.id,s.starts_at_us,s.expires_at_us,p.blocked_by,p.expected_activation_us,p.last_error
                FROM pending_subscriptions p JOIN user_subscriptions s ON s.id=p.activated_subscription_id AND s.user_id=p.user_id AND s.group_id=p.group_id
                WHERE p.user_id=? AND p.source_type=?''',(uid,kind)).fetchone()
            assert row and row[2:5]==('ACTIVATED','scheduled','[]') and row[6]==row[8] and row[9]-row[8]==days*86400000000 and row[12]==''
            if uid==admin_id: assert row[10:12]==blocker and row[6]>=blocker[1]
            original=db.execute('SELECT status,expires_at_us FROM user_subscriptions WHERE id=?',(row[10],)).fetchone()
            assert original[0]==('expired' if uid==ordinary else 'suspended') and original[1]<=row[6]
            cards=db.execute('''SELECT id,grant_index,grant_batch_id,issued_us,expires_us,source_type,source_id,status,user_id,group_id
                FROM subscription_reset_cards WHERE subscription_id=? ORDER BY grant_index''',(row[7],)).fetchall()
            assert [c[1] for c in cards]==list(range(n)) and len({c[2] for c in cards})<=1
            assert all(c[3:]==(row[6],row[6]+12*86400000000,kind,row[5],'available',uid,row[1]) for c in cards)
            result.append((row,cards))
        assert db.execute('SELECT count(*) FROM subscription_reset_cards').fetchone()==(12,)
        return result

    deadline=time.monotonic()+85
    time.sleep(max(0,blocker[1]/1e6-time.time()))
    while True:
        with closing(snapshot(name,'tick-'+str(i))) as db:
            if not db.execute("SELECT 1 FROM pending_subscriptions WHERE status='PENDING'").fetchone():
                baseline=ledger(db)
                break
        assert time.monotonic()<deadline, 'minute timer did not activate without a request'
        i+=1
        time.sleep(3)
    def login(c): return c('/api/v1/auth/login',200,{'email':'normal@example.test','password':password})['data']['access_token']
    def inspect(c,tokens,show=False):
        for uid,auth,(row,cards),width in zip(owners,tokens,baseline,(1280,390)):
            assert c(subs+'/pending',200,token=auth)['data']==[]
            term,=[v for v in c(subs+'/active',200,token=auth)['data'] if v['id']==row[7]]
            assert term['user_id']==uid and term['group_id']==row[1] and term['reset_cards']['available_count']==len(cards)
            assert row[1] in [g['id'] for g in c('/api/v1/groups/available',200,token=auth)['data']]
            if show:
                user=c('/api/v1/auth/me',200,token=auth)['data']
                base='http://'+docker('port',name,'8080/tcp').stdout.strip()
                subprocess.run(['node',root/'scripts/check-my-subscriptions.cjs'],check=True,text=True,timeout=65,
                    input=json.dumps(dict(base=base,user={k:user[k] for k in ('id','email','role')},token=auth,width=width,scheduled=dict(term=row[7],cards=len(cards)))))
    auth,step=admin_login(call,last,fresh=True)
    tokens=(login(call),auth)
    inspect(call,tokens,browser)
    docker('kill','-s','KILL',name)
    docker('start',name)
    inspect(ready(name),tokens)
    with closing(snapshot(name,'restart')) as db: assert ledger(db)==baseline
    docker('exec',name,'easyapi','restore','/data/scheduled-restart.sqlite','/data/scheduled-restore')
    restored=start(name+'-restore','/data/scheduled-restore','archive-key')
    for token in tokens: restored('/api/v1/auth/me',401,token=token)
    fresh,_=admin_login(restored,step)
    inspect(restored,(login(restored),fresh))
    with closing(snapshot(name+'-restore','restored')) as db: assert ledger(db)==baseline
    print('PASS: unattended minute tick, PG-derived 0/3 cards, same terms, expiry, receipt and card IDs across SIGKILL and fresh-login restore',flush=True)
