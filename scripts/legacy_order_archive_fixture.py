"""Only for the smoke runner's disposable source and private candidate volumes."""
import json
import sqlite3
import subprocess
from uuid import uuid4
import legacy_stock_fixture as stock
import legacy_admin_subscription_fixture as admin_subs

PATH='/api/v1/admin/payment/orders'


def build(sql, invoke, target, source, env, ordinary, digest):
    before=digest()
    dest=target.parent/'archive-candidate'
    released,owner=sql("SELECT id,user_id FROM wallet_holds WHERE status='released'").split('|')
    ids=[str(uuid4()) for _ in range(6)]
    for oid,who,inventory,hold in [(ids[0],ordinary,'NONE','NULL'),(ids[1],owner,'RELEASED',f"'{released}'"),(ids[2],owner,'RESERVED','NULL'),(ids[3],ordinary,'NONE','NULL'),(ids[4],ordinary,'NONE','NULL')]:
        sql(f"INSERT INTO payment_orders(id,user_id,out_trade_no,order_type,amount,pay_amount,status,inventory_status,wallet_hold_id,user_notes,qr_code,expires_at) VALUES('{oid}','{who}','{oid}','subscription',1,1,'CANCELLED','{inventory}',{hold},'fixture-admin-only','fixture-admin-qr',now())")
    reviewed,direct=[sql('SELECT id FROM payment_provider_instances WHERE refund_enabled AND allow_user_refund='+flag) for flag in ('false','true')]
    sql(f"INSERT INTO payment_orders(id,user_id,out_trade_no,status,currency,provider_instance_id,expires_at,amount,pay_amount) VALUES('{ids[5]}','{ordinary}','{ids[5]}','COMPLETED','CNY','{reviewed}',now(),0,0)")
    sql("UPDATE settings SET value='true' WHERE key='payment_user_visible'")
    old_sub=sql("SELECT quote_nullable(value) FROM settings WHERE key='subscription_enabled'")
    sql("UPDATE settings SET value='true' WHERE key='subscription_enabled'")
    cleanup_stock = stock.seed(sql, ordinary, ids[1], ids[2])
    expected_stock = stock.source_rows(sql)
    counts = dict(plans=4, orders=12, reserved=3, orphan_reservations=2, plans_with_difference=1)
    seeded=digest()
    report=invoke(0,'build-candidate',target,source,dest,'--include-admins',settings=env)
    assert seeded==digest() and report['payment_order_audit']['orders']==12
    assert report['stock_inventory_audit']==counts
    with sqlite3.connect((dest/'data/easyapi.sqlite').as_uri()+'?mode=ro',uri=True) as db:
        stock.verify(db, expected_stock, counts)
    sql('DELETE FROM payment_orders WHERE id IN ('+','.join(f"'{i}'" for i in ids)+')')
    cleanup_stock()
    sql("UPDATE settings SET value='false' WHERE key='payment_user_visible'")
    sql(f"UPDATE settings SET value={old_sub} WHERE key='subscription_enabled'")
    assert before==digest()
    return dest,ids,report['last_step'],ordinary,reviewed,direct,expected_stock,counts


def exercise(docker,start,ready,admin_login,tag,branch,admin_id,root,browser,password,expected_terms,subscriptions_browser=False):
    dest,ids,last,ordinary,reviewed,direct,expected_stock,counts=branch
    name=tag+'-archive'
    call=start(name,'/data/archive','archive-key')
    token,step=admin_login(call,last,fresh=True)
    assert call(PATH+'/'+ids[2],409,token=token,method='DELETE')['reason']=='ORDER_CANCELLATION_INCOMPLETE'
    profile=call('/api/v1/auth/me',200,token=token)['data']
    for width,oid in zip((1280,390),ids):
        if browser:
            base='http://'+docker('port',name,'8080/tcp').stdout.strip()
            subprocess.run(['node',root/'scripts/check-order-archive.cjs'],check=True,text=True,timeout=60,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=token,id=oid,width=width)))
        else:
            assert call(PATH+'/'+oid,200,token=token,method='DELETE')['data']=={'message':'order deleted'}
        assert call(PATH+'/'+oid,404,token=token,method='DELETE')['reason']=='NOT_FOUND'
    mine='/api/v1/payment/orders'
    login=lambda c:c('/api/v1/auth/login',200,{'email':'normal@example.test','password':password})['data']['access_token']
    normal=login(call)
    admin_subs.verify(call,token,normal,expected_terms,initial=True)
    admin_subs.verify_progress(call,token,normal,expected_terms,initial=True)
    print('PASS: migrated subscription progress and summary match PG owner, quota, usage, expiry and card count',flush=True)
    if subscriptions_browser:
        base='http://'+docker('port',name,'8080/tcp').stdout.strip()
        for width in (1280,390):
            subprocess.run(['node',root/'scripts/check-admin-subscriptions.cjs'],check=True,text=True,timeout=75,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=token,width=width,
                    terms=[{k:r[k] for k in ('id','email','status','available_count')} for r in expected_terms])))
    print('PASS: admin list, status filters, details and issued card counts match the three source PG terms'+('; original Vue filters at 1280px and 390px' if subscriptions_browser else ''),flush=True)
    from legacy_admin_weekly_fixture import exercise as verify_weekly
    verify_weekly(docker,start,ready,admin_login,tag,name,step,root,subscriptions_browser,expected_terms)
    from legacy_admin_issue_fixture import exercise as verify_issues
    verify_issues(docker,start,ready,admin_login,tag,name,step,root,subscriptions_browser,expected_terms)
    subs='/api/v1/subscriptions'
    active=call(subs+'/active',200,token=token)['data']
    sub,=[s for s in active if s['reset_cards']['available_count']==2]
    reset_path=subs+'/'+sub['id']+'/reset-card'
    def post(c,auth,k,status=200): return c(reset_path,status,{},auth,idempotency_key=k)
    old=post(call,token,'old-ok'); assert old['data']['reset_cards']['consumed_count']==7
    for k in ('old-busy','old-truncated','old-mismatch'): post(call,token,k,503)
    assert post(call,normal,'old-ok',409)['reason']=='IDEMPOTENCY_KEY_CONFLICT'
    assert post(call,normal,'someone-else',403)['reason']=='RESET_CARD_FORBIDDEN'
    receipts={}
    for width,remaining in [(1280,2),(390,1)]:
        if subscriptions_browser:
            base='http://'+docker('port',name,'8080/tcp').stdout.strip()
            output=subprocess.run(['node',root/'scripts/check-consume-card.cjs'],check=True,text=True,stdout=subprocess.PIPE,timeout=75,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=token,id=sub['id'],width=width,remaining=remaining)))
            key=json.loads(output.stdout)
        else: key='synthetic-click-'+str(width)
        assert key not in receipts
        receipts[key]=post(call,token,key)
        assert receipts[key]['data']['reset_cards']['available_count']==remaining-1
    def check_replays(c,auth):
        assert all(post(c,auth,k)==v for k,v in receipts.items()) and post(c,auth,'old-ok')==old
        assert post(c,auth,'no-cards',409)['reason']=='RESET_CARD_NOT_AVAILABLE'
        final=next(s for s in c(subs,200,token=auth)['data'] if s['id']==sub['id'])
        assert final['weekly_window_start']==list(receipts.values())[-1]['data']['reset_at'] and final['reset_cards']['available_count']==0
    if subscriptions_browser:
        profile=call('/api/v1/auth/me',200,token=normal)['data']
        base='http://'+docker('port',name,'8080/tcp').stdout.strip()
        for width in (1280,390):
            subprocess.run(['node',root/'scripts/check-my-subscriptions.cjs'],check=True,text=True,timeout=65,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=normal,width=width)))
    for method in ('GET','DELETE'):
        assert call(mine+'/'+ids[2],403,token=normal,method=method)['reason']=='FORBIDDEN'
    assert call(mine+'/'+ids[0],404,token=normal)['reason']=='NOT_FOUND'
    actual=call(mine+'/refund-eligible-providers',200,token=normal)['data']
    assert actual==dict(provider_instance_ids=[direct],refund_enabled_provider_instance_ids=sorted([direct,reviewed]))
    for width,oid in zip((1280,390),ids[3:5]):
        listing=call(mine+'/my?status=CANCELLED&order_type=subscription&keyword=ignored&user_id='+admin_id,200,token=normal)['data']
        dto=call(mine+'/'+oid,200,token=normal)['data']
        assert dto in listing['items'] and all(x['user_id']==ordinary for x in listing['items'])
        assert not {'__archive_v1','user_email','user_notes','qr_code','inventory_status','wallet_hold_id','auditLogs','client_ip','updated_at'} & dto.keys()
        if browser:
            base='http://'+docker('port',name,'8080/tcp').stdout.strip()
            profile=call('/api/v1/auth/me',200,token=normal)['data']
            subprocess.run(['node',root/'scripts/check-my-orders.cjs'],check=True,text=True,timeout=65,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=normal,id=oid,width=width,ticket=ids[5])))
        else:
            assert call(mine+'/'+oid,200,token=normal,method='DELETE')['data']=={'message':'order deleted'}
        for path in (mine,PATH): call(path+'/'+oid,404,token=normal if path==mine else token)
    docker('restart',name)
    call=ready(name)
    check_replays(call,token)
    for oid in ids[:2]: call(PATH+'/'+oid,404,token=token)
    file=dest.parent/'archive-result.sqlite'
    docker('exec',name,'easyapi','backup','/data/archive-result.sqlite')
    docker('cp',name+':/data/archive-result.sqlite',str(file))
    with sqlite3.connect(file.as_uri()+'?mode=ro',uri=True) as db:
        db.execute('ATTACH DATABASE ? AS prior',((dest/'data/easyapi.sqlite').as_uri()+'?mode=ro',))
        assert db.execute("SELECT count(*) FROM subscription_reset_cards c JOIN prior.subscription_reset_cards p USING(id) WHERE c.status<>p.status AND c.consumed_by=? AND c.status='consumed' AND p.status='available'",(admin_id,)).fetchone()==(2,)
        assert db.execute('SELECT daily_window_start_us,daily_usage,monthly_window_start_us,monthly_usage FROM user_subscriptions EXCEPT SELECT daily_window_start_us,daily_usage,monthly_window_start_us,monthly_usage FROM prior.user_subscriptions').fetchall()==[]
        for table in ('payment_history_records','legacy_payment_order_manifest','wallet_balances','legacy_wallet_history','wallet_bonus_grants','legacy_wallet_holds','legacy_hold_allocations','legacy_payment_refunds'):
            for a,b in [('main','prior'),('prior','main')]:
                assert not db.execute(f'SELECT * FROM {a}.{table} EXCEPT SELECT * FROM {b}.{table} LIMIT 1').fetchall(),table
        rows=db.execute('SELECT order_id,actor_id,action,operator,deleted_at,detail FROM payment_order_archives').fetchall()
        assert {r[0] for r in rows}==set(ids[:2]+ids[3:5]) and len(rows)==4
        for oid,actor,action,op,stamp,detail in rows:
            expected=(admin_id,'admin') if oid in ids[:2] else (ordinary,'user:'+ordinary)
            assert (actor,op)==expected and action=='ORDER_ARCHIVED' and stamp.endswith('Z') and json.loads(detail)=={'deleted_at':stamp}
    docker('exec',name,'easyapi','restore','/data/archive-result.sqlite','/data/archived-restore')
    restored=start(tag+'-archive-restore','/data/archived-restore','archive-key')
    restored('/api/v1/auth/me',401,token=token)
    restored(mine+'/my',401,token=normal)
    fresh=login(restored)
    assert restored(mine+'/refund-eligible-providers',200,token=fresh)['data']==actual
    assert not ({r['id'] for r in restored(mine+'/my',200,token=fresh)['data']['items']} & set(ids[:2]+ids[3:5]))
    new,restored_step=admin_login(restored,step)
    admin_subs.verify(restored,new,fresh,expected_terms,initial=False)
    admin_subs.verify_progress(restored,new,fresh,expected_terms,initial=False)
    print('PASS: restored progress and summary retain original daily usage and reflect both consumed cards',flush=True)
    print('PASS: fresh-login restore retained source identities, notes and microsecond revocations in the admin list',flush=True)
    check_replays(restored,new)
    print('PASS: two independent owner confirmations, migrated success and unresolved keys, identical receipts after restart and fresh-login restore'+('; original Vue cancel/confirm at 1280px and 390px' if subscriptions_browser else ''),flush=True)
    for oid in ids[:2]: restored(PATH+'/'+oid,404,token=new)
    assert restored(PATH+'/'+ids[2],200,token=new)['data']['order']['status']=='CANCELLED'
    docker('exec',tag+'-archive-restore','easyapi','backup','/data/stock-restored-result.sqlite')
    stock_file=dest.parent/'stock-restored-result.sqlite'
    docker('cp',tag+'-archive-restore:/data/stock-restored-result.sqlite',str(stock_file))
    with sqlite3.connect(stock_file.as_uri()+'?mode=ro',uri=True) as db:
        stock.verify(db, expected_stock, counts)
    print('PASS: restored four stock plans and twelve order inventory rows matched PG; retained two orphan reservations and one frozen-stock difference',flush=True)
    print('PASS: original payment rows and wallets unchanged; two admin and two owner archives retained, refund directory and owner visibility survived restore',flush=True)
    # Use only the restored copy, after previous-stage comparisons against the source are done.
    name=tag+'-archive-restore'
    base='http://'+docker('port',name,'8080/tcp').stdout.strip()
    confirmed={'confirm_forfeit_current':True}
    observations=[]
    for width,auth,blockers in [(1280,fresh,[]),(390,new,[sub['id']])]:
        p,=restored(subs+'/pending',200,token=auth)['data']
        path=subs+'/pending/'+p['id']+'/activate-now'
        if subscriptions_browser:
            profile=restored('/api/v1/auth/me',200,token=auth)['data']
            subprocess.run(['node',root/'scripts/check-activate-pending.cjs'],check=True,text=True,timeout=75,
                input=json.dumps(dict(base=base,user={k:profile[k] for k in ('id','email','role')},token=auth,id=p['id'],width=width)))
        else: restored(path,200,confirmed,auth)
        term,=[s for s in restored(subs+'/active',200,token=auth)['data'] if s['group_id']==p['group_id']]
        assert term['reset_cards']['available_count']==p['reset_card_count']
        assert restored(path,409,confirmed,auth)['reason']=='PENDING_SUBSCRIPTION_NOT_PENDING'
        observations.append((p,term,blockers,path))
    docker('restart',name)
    restarted=ready(name)
    def unchanged(call,tokens):
        for (p,term,_,path),auth in zip(observations,tokens):
            assert call(subs+'/pending',200,token=auth)['data']==[]
            assert term in call(subs+'/active',200,token=auth)['data']
            assert call(path,409,confirmed,auth)['reason']=='PENDING_SUBSCRIPTION_NOT_PENDING'
    unchanged(restarted,[fresh,new])
    docker('exec',name,'easyapi','backup','/data/activation-result.sqlite')
    snap=dest.parent/'activation-result.sqlite'
    docker('cp',name+':/data/activation-result.sqlite',str(snap))
    with sqlite3.connect(snap.as_uri()+'?mode=ro',uri=True) as db:
        for p,term,blockers,_ in observations:
            event=db.execute('SELECT status,activation_mode,forfeited_subscription_ids,blocked_by,activated_subscription_id,last_error,activated_at_us FROM pending_subscriptions WHERE id=?',(p['id'],)).fetchone()
            assert event[:2]==('ACTIVATED','immediate') and json.loads(event[2])==blockers
            assert event[3:6]==(p['blocked_by_subscription_id'],term['id'],'')
            for old_id in blockers:
                assert db.execute('SELECT status,expires_at_us FROM user_subscriptions WHERE id=?',(old_id,)).fetchone()==('expired',event[6])
            row=db.execute('SELECT assigned_by,notes,starts_at_us,expires_at_us-starts_at_us FROM user_subscriptions WHERE id=?',(term['id'],)).fetchone()
            assert row==(admin_id if p['user_id']==ordinary else None,p.get('notes',''),event[6],p['validity_days']*86400000000)
            cards=db.execute('SELECT grant_index,grant_batch_id,expires_us-issued_us FROM subscription_reset_cards WHERE subscription_id=? ORDER BY grant_index',(term['id'],)).fetchall()
            assert [c[0] for c in cards]==list(range(p['reset_card_count'])) and len({c[1] for c in cards})<=1
            assert all(c[2]==p['reset_card_validity_days']*86400000000 for c in cards)
    docker('exec',name,'easyapi','restore','/data/activation-result.sqlite','/data/activation-restore')
    again=start(tag+'-activation-restore','/data/activation-restore','archive-key')
    again('/api/v1/auth/me',401,token=new)
    admin,last_step=admin_login(again,restored_step)
    unchanged(again,[login(again),admin])
    print('PASS: migrated owners activated 0/3 promised cards, real blockers only; assignment, expiry, source sequence, duplicate rejection, restart and fresh-login restore verified',flush=True)
    from legacy_subscription_lifecycle_fixture import exercise as verify_lifecycle
    verify_lifecycle(docker,start,ready,admin_login,tag,again,admin,last_step,root,subscriptions_browser,observations,expected_terms,dest.parent)
