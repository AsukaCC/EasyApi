"""Exercise the original modal against a restored synthetic candidate only."""
import json
import sqlite3
import subprocess


def exercise(docker, ready, root, name, prior, token, admin, owner, attr_id, value_id, value):
    addr = docker('port', name, '8080/tcp').stdout.strip()
    args = dict(base='http://'+addr, token=token, user={k:admin[k] for k in ('id','role','email')},
                owner=owner, existing=dict(key='fixture_region',id=attr_id,value=value))
    run = subprocess.run(['node',root/'scripts/check-attribute-definitions.cjs'],check=True,
                         input=json.dumps(args),stdout=subprocess.PIPE,text=True,timeout=120)
    removed = json.loads(run.stdout)
    assert len(set(removed))==2 and removed[1]==attr_id
    docker('restart',name)
    call = ready(name)
    assert not set(removed).intersection(row['id'] for row in call('/api/v1/admin/user-attributes',200,token=token)['data'])
    assert all(v['attribute_id']!=attr_id for v in call('/api/v1/admin/users/'+owner+'/attributes',200,token=token)['data'])
    docker('exec',name,'easyapi','backup','/data/after-definitions.sqlite')
    after=prior.parent/'after-definitions.sqlite'
    docker('cp',name+':/data/after-definitions.sqlite',str(after))
    with sqlite3.connect(after.as_uri()+'?mode=ro',uri=True) as db:
        db.execute('ATTACH DATABASE ? AS prior',(prior.as_uri()+'?mode=ro',))
        rows=db.execute('SELECT id, deleted_us FROM user_attribute_definitions WHERE id IN (?,?)',removed).fetchall()
        assert len(rows)==2 and all(deleted is not None for _,deleted in rows)
        assert db.execute('SELECT count(*) FROM user_attribute_values WHERE attribute_id IN (?,?)',removed).fetchone()==(0,)
        assert db.execute('SELECT created_us FROM user_attribute_definitions WHERE id=?',(attr_id,)).fetchone()==db.execute('SELECT created_us FROM prior.user_attribute_definitions WHERE id=?',(attr_id,)).fetchone()
        for table, key in [('user_attribute_values','attribute_id'),('user_attribute_definitions','id')]:
            for a,b in [('main','prior'),('prior','main')]:
                assert not db.execute(f'SELECT * FROM {a}.{table} WHERE {key} NOT IN (?,?) EXCEPT SELECT * FROM {b}.{table} WHERE {key} NOT IN (?,?)',removed*2).fetchall()
        assert db.execute('SELECT * FROM legacy_attribute_manifest').fetchall()==db.execute('SELECT * FROM prior.legacy_attribute_manifest').fetchall()
    # Restore to a distinct directory; never replace the post-delete instance.
    docker('exec',name,'easyapi','restore','/data/after-user-restore.sqlite','/data/pre-definition-delete')
    restored=prior.parent/'pre-definition-delete.sqlite'
    docker('cp',name+':/data/pre-definition-delete/easyapi.sqlite',str(restored))
    with sqlite3.connect(restored.as_uri()+'?mode=ro',uri=True) as db:
        assert db.execute('SELECT d.name,d.deleted_us,v.id,v.value FROM user_attribute_definitions d JOIN user_attribute_values v ON v.attribute_id=d.id WHERE d.id=? AND v.user_id=?',(attr_id,owner)).fetchall()==[('Fixture region',None,value_id,value)]
    print('PASS: migrated definition deletion survived restart; unrelated rows and manifest matched; restoring the prior backup recovered the original definition and value UUIDs',flush=True)
