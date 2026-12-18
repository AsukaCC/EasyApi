"""Only synthetic personal keys for the isolated migration smoke test."""
from datetime import datetime
from decimal import Decimal
import hashlib
import hmac
from pathlib import Path
import secrets
import sqlite3


def make_key_fixture(sql, user, admin, archived, group, markers, secondary=None):
    names = ('legacy-personal-budget','legacy-expired','legacy-paused','legacy-removed','legacy-archived-owner')
    records = {}
    for name, owner, status in zip(names, (user,user,admin,user,archived), ('quota_exhausted','expired','inactive','active','active')):
        secret = 'sk-fixture-' + secrets.token_hex(24)
        markers.append(secret)
        kid = sql(f"INSERT INTO api_keys(user_id,name,status,key) VALUES('{owner}','{name}','{status}','{secret}') RETURNING id")
        records[name] = (kid,secret)
    budget, expired, paused, removed, other = (records[n][0] for n in names)
    group_ids = [secondary,group] if secondary else [group]
    ordered = 'jsonb_build_array('+','.join(f"'{gid}'::text" for gid in group_ids)+')'
    sql(f"""UPDATE api_keys SET group_id='{group}',group_ids=jsonb_build_array('{group}'::text),
        quota=999999999999.99999999,quota_used=999999999999.99999999,rate_limit_5h=8,rate_limit_1d=10,rate_limit_7d=12,
        usage_5h=0.00000001,usage_1d=3.3,usage_7d=4.4,window_5h_start=now(),window_1d_start=now()-interval '2 days',window_7d_start=now(),
        ip_whitelist='["192.0.2.0/24","2001:db8::/32"]',ip_blacklist='["192.0.2.9"]',last_used_at='2025-01-02T03:04:05.123456Z' WHERE id='{budget}';
        UPDATE api_keys SET expires_at='2024-02-03T04:05:06Z' WHERE id='{expired}';
        UPDATE api_keys SET deleted_at=now() WHERE id='{removed}'""")
    sql(f"UPDATE api_keys SET group_ids={ordered} WHERE id='{budget}'")
    def exercise(stage,preflight,db,key_file):
        count = int(sql('SELECT count(*) FROM api_keys'))
        def digest():
            with sqlite3.connect(db.as_uri()+'?mode=ro',uri=True) as dest:
                return hashlib.sha256(dest.serialize()).digest()
        before=digest()
        assert preflight(0)=={'would_insert':count,'unchanged':0,'conflicts':0,'record_issues':{}}
        assert digest()==before
        # Derive the live lookup independently. No real or synthetic raw credential goes in SQLite.
        prk=hmac.digest(bytes(32),Path(key_file).read_bytes(),'sha256')
        index=hmac.digest(prk,b'EasyApi/key-index/v1\x01','sha256')
        lookup=hmac.digest(index,b'credential\x00'+records[names[0]][1].encode(),'sha256')
        with sqlite3.connect(db) as dest:
            dest.execute("INSERT INTO users(id,email,role,password_hash) VALUES('existing','native@example.test','user','synthetic')")
            dest.execute("INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at) VALUES('native-key','existing','synthetic',?,zeroblob(64),'{}','fixture','fixture')",(lookup,))
        assert preflight(2)['conflicts']==1
        assert stage(2)['inserted']==0
        with sqlite3.connect(db) as dest:
            dest.execute('PRAGMA foreign_keys=ON')
            assert dest.execute("SELECT count(*) FROM legacy_personal_key_stage").fetchone()==(0,)
            dest.execute("DELETE FROM personal_keys WHERE id='native-key'")
            dest.execute("DELETE FROM wallet_balances WHERE user_id='existing'")
            dest.execute("DELETE FROM user_level_assignments WHERE user_id='existing'")
            dest.execute("DELETE FROM users WHERE id='existing'")
            assert dest.execute('PRAGMA foreign_key_check').fetchone() is None
        assert stage(0)=={'inserted':count,'unchanged':0,'conflicts':0}
        assert stage(0)=={'inserted':0,'unchanged':count,'conflicts':0}
        with sqlite3.connect(db) as dest:
            assert dest.execute('SELECT count(*) FROM personal_keys').fetchone()==(0,)
            assert dest.execute('SELECT lookup FROM legacy_personal_key_stage WHERE key_id=?',(budget,)).fetchone()==(lookup,)
            assert dest.execute('SELECT lookup FROM legacy_personal_key_stage WHERE key_id=?',(removed,)).fetchone()==(None,)
            assert all(s.encode() not in dest.serialize() for _,s in records.values())
        new=sql(f"INSERT INTO api_keys(user_id,name,key) VALUES('{user}','new',gen_random_uuid()::text) RETURNING id")
        for change, undo, issue in [
            (f"user_id='{admin}'",f"user_id='{user}'",'changed_or_conflicting_personal_key'),
            ("quota_used=999999999999.99999998","quota_used=999999999999.99999999",'changed_or_conflicting_personal_key'),
            (f"group_ids=jsonb_build_array('{group}'::text,gen_random_uuid()::text)", f"group_ids={ordered}",'unsupported_personal_key_record'),
            ("group_ids=jsonb_build_array(gen_random_uuid()::text)", f"group_ids={ordered}",'unsupported_personal_key_record'),
            ("ip_whitelist='[\"invalid-range\"]'", "ip_whitelist='[\"192.0.2.0/24\",\"2001:db8::/32\"]'",'unsupported_personal_key_record')]:
            sql(f"UPDATE api_keys SET {change} WHERE id='{budget}'")
            result=stage(2)
            assert result['inserted']==0 and result['record_issues']=={issue:1} and preflight(2)['record_issues']=={issue:1}
            sql(f"UPDATE api_keys SET {undo} WHERE id='{budget}'")
        with sqlite3.connect(db) as dest:
            assert dest.execute('SELECT count(*) FROM legacy_personal_key_stage WHERE key_id=?',(new,)).fetchone()==(0,)
        sql(f"DELETE FROM api_keys WHERE id='{new}'")
        assert stage(0)['unchanged']==count
    def cleanup():
        sql('DELETE FROM api_keys WHERE id IN ('+','.join(f"'{i}'" for i,_ in records.values())+')')
    return {'rows':records,'group':group,'group_ids':group_ids},exercise,cleanup


def check_admin_key_directory(call, admin, member, owner, operator, fixture):
    key_id, secret = fixture['rows']['legacy-personal-budget']
    for group_id in fixture['group_ids']:
        path = f'/api/v1/admin/groups/{group_id}/api-keys'
        call(path, 403, token=member)
        entries = call(path+'?page_size=1000', 200, token=admin)['data']['items']
        entry, = [item for item in entries if item['id'] == key_id]
        assert entry['key'] == secret and entry['group_ids'] == [fixture['group']]
        assert entry['group_id'] == fixture['group'] and 'group' not in entry
        assert entry['user']['id'] == owner and 'notes' not in entry['user']
        assert entry['quota_used'] == Decimal('999999999999.99999999')
    print('PASS: migrated key membership, primary group projection and nested owner', flush=True)
    for user_id, names in ((owner, {'legacy-expired','legacy-personal-budget'}),
                           (operator, {'legacy-paused'})):
        path = f'/api/v1/admin/users/{user_id}/api-keys'
        call(path, 403, token=member)
        items = call(path+'?page_size=1000', 200, token=admin)['data']['items']
        assert all(item['user_id'] == user_id for item in items)
        legacy = {item['name']:item for item in items if item['name'].startswith('legacy-')}
        assert set(legacy) == names
        for name, entry in legacy.items():
            key_id, secret = fixture['rows'][name]
            assert entry['id'] == key_id and entry['key'] == secret
            expected = call('/api/v1/keys/'+key_id, 200,
                            token=member if user_id == owner else admin)['data']
            for field in ('status','quota','quota_used','last_used_at','group_ids','expires_at'):
                assert entry.get(field) == expected.get(field)


def check_key_access(call, token, fixture, admin=False):
    rows=fixture['rows']
    def one(name,status):
        return call('/api/v1/keys/'+rows[name][0],status,token=token)
    items=call('/api/v1/keys?sort_by=last_used_at&sort_order=asc',200,token=token)['data']['items']
    expected={'legacy-paused'} if admin else {'legacy-expired','legacy-personal-budget'}
    assert {v['name'] for v in items if v['name'].startswith('legacy-')}==expected
    for name in set(rows)-expected:
        one(name,404)
    if admin:
        assert one('legacy-paused',200)['data']['status']=='inactive'
        return
    assert items[0]['name']=='legacy-personal-budget'
    v=one('legacy-personal-budget',200)['data']
    assert v['key']==rows['legacy-personal-budget'][1] and v['id']==rows['legacy-personal-budget'][0]
    assert v['group_id']==fixture['group'] and v['group_ids']==fixture['group_ids']
    assert v['last_used_at']=='2025-01-02T03:04:05.123456Z' and v['status']=='quota_exhausted'
    assert v['quota']==v['quota_used']==Decimal('999999999999.99999999')
    assert (v['rate_limit_5h'],v['rate_limit_1d'],v['rate_limit_7d'])==(8,10,12)
    assert v['usage_5h']==Decimal('0.00000001') and v['usage_7d']==Decimal('4.4') and v['usage_1d']==0
    assert v['window_1d_start'] and v.get('reset_1d_at') is None and v['reset_5h_at'] and v['reset_7d_at']
    assert v['ip_whitelist']==['192.0.2.0/24','2001:db8::/32'] and v['ip_blacklist']==['192.0.2.9']
    v=one('legacy-expired',200)['data']
    assert v['status']=='expired' and datetime.fromisoformat(v['expires_at'].replace('Z','+00:00')).year==2024
    assert v['group_id'] is None
