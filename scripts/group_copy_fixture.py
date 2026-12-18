"""Prepare only synthetic memberships in an isolated restored Docker volume."""
import json
import secrets
import subprocess


def exercise_copy(root, container, directory, base, call, user, token, target):
    accounts = [{'name': 'copy-fixture-' + name, 'platform': 'anthropic', 'type': 'apikey',
                 'credentials': {'api_key': secrets.token_urlsafe(32)}} for name in ('old', 'shared', 'left', 'right')]
    receipt = call('/api/v1/admin/accounts/data', 200, {'data': {'accounts': accounts, 'proxies': []},
                   'skip_default_group_bind': True}, token)
    assert receipt['data']['account_created'] == 4
    # Use existing groups, including real group UUIDs in the PG-derived copy. No name-based relinking.
    seed = '''import json, sqlite3, sys
directory, target = sys.argv[1:]
with sqlite3.connect(directory+'/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    empty = [r[0] for r in db.execute("SELECT id FROM groups g WHERE platform='anthropic' AND deleted_at IS NULL AND status='active' AND NOT EXISTS(SELECT 1 FROM upstream_account_groups b WHERE b.group_id=g.id) ORDER BY sort_order,id")]
    assert target in empty
    left, right = [g for g in empty if g != target][:2]
    accounts = dict(db.execute("SELECT substr(name,14),id FROM upstream_accounts WHERE name LIKE 'copy-fixture-%'"))
    groups = {target:['old'],left:['shared','left'],right:['shared','right']}
    for gid, names in groups.items():
        db.executemany('INSERT INTO upstream_account_groups(account_id,group_id,priority) VALUES(?,?,?)', [(accounts[n],gid,10+i) for i,n in enumerate(names)])
    print(json.dumps({'target':target,'left':left,'right':right,'accounts':accounts}))'''
    fixture = json.loads(subprocess.check_output(['docker', 'run', '--rm', '--network', 'none', '--read-only',
                         '--cap-drop=ALL', '--user', '10001:10001', '--volumes-from', container,
                         '--entrypoint', 'python3', 'rust:1.91-bookworm', '-c', seed, directory, target], text=True))
    subprocess.run(['node', root/'scripts/check-group-copy.cjs'], check=True, timeout=100, text=True,
                   input=json.dumps(dict(base=base, token=token, user=user, **fixture)))
    a = fixture['accounts']
    existing = {target: sorted([a['shared'], a['right']]), fixture['left']: sorted([a['shared'], a['left']]),
                fixture['right']: sorted([a['shared'], a['right']])}
    created = json.loads(subprocess.check_output(['node', root/'scripts/check-group-create.cjs'], timeout=100,
                         text=True, input=json.dumps(dict(base=base, token=token, user=user, **fixture))))
    assert len(created) == 2 and created.keys().isdisjoint(existing)
    copies = json.loads(subprocess.check_output(['node', root/'scripts/check-group-duplicate.cjs'], timeout=110,
                        text=True, input=json.dumps(dict(base=base, token=token, user=user, **fixture))))
    assert len(copies) == 2 and copies.keys().isdisjoint(existing.keys() | created.keys())
    return {**existing, **created, **copies}


def verify_copy_http(call, token, bindings):
    for group, ids in bindings.items():
        assert call('/api/v1/admin/groups/'+group, 200, token=token)['data']['id'] == group
        page = call('/api/v1/admin/accounts?group='+group, 200, token=token)['data']
        assert page['total'] == len(ids) and sorted(r['id'] for r in page['items']) == ids


def verify_copy_snapshot(db, bindings):
    for group, ids in bindings.items():
        assert db.execute('SELECT id FROM groups WHERE id=? AND deleted_at IS NULL', (group,)).fetchone() == (group,)
        assert [r[0] for r in db.execute('SELECT account_id FROM upstream_account_groups WHERE group_id=? ORDER BY account_id', (group,))] == ids
    copies = [row for group in bindings for row in db.execute(
        "SELECT id,name,default_validity_days,status FROM groups WHERE id=? AND duplicate_operation_id IS NOT NULL", (group,))]
    assert len(copies) == 2 and len({row[0] for row in copies}) == 2
    for gid,name,validity,status in copies:
        source,days = db.execute('SELECT id,default_validity_days FROM groups WHERE name=?',(name.rsplit(' (Copy',1)[0],)).fetchone()
        assert days is not None and days == validity and status == 'inactive'
        def ranks(group):
            return list(db.execute('SELECT account_id,priority FROM upstream_account_groups WHERE group_id=? ORDER BY priority,account_id',(group,)))
        assert ranks(source) == ranks(gid) and [r[1] for r in ranks(gid)] == [10,11]
