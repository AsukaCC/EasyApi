"""Check original Vue operations and reconcile their UUIDs in the restored SQLite copy."""
import json
import subprocess


def exercise_routes(root, base, token, user, group, name, seed=None):
    return json.loads(subprocess.check_output(['node', root/'scripts/check-composite-routes.cjs'],
        text=True, timeout=100, input=json.dumps(dict(base=base, token=token, user=user,
            id=group, name=name, seedId=seed))))


def verify_http(call, token, evidence):
    path='/api/v1/admin/groups/'+evidence['group']+'/composite-routes'
    ids={r['id'] for r in call(path,200,token=token)['data']}
    assert ids.issuperset(evidence['live']) and ids.isdisjoint(evidence['archived'])


def verify_snapshot(db, evidence):
    for archived, ids in [(False,evidence['live']),(True,evidence['archived'])]:
        for rid in ids:
            assert db.execute('SELECT deleted_at IS NOT NULL FROM composite_model_routes WHERE group_id=? AND id=?',
                (evidence['group'],rid)).fetchone()==(archived,)
