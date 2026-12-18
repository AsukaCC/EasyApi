"""Only for the new smoke installation, while stopped. No login credentials here."""
import sqlite3
import sys
from uuid import uuid4

owner=sys.argv[1];group,sub,batch=[str(uuid4()) for _ in range(3)]
with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    assert db.execute('SELECT email,role FROM users WHERE id=?',(owner,)).fetchone()==('reset-card@example.test','user')
    db.execute('INSERT INTO groups(id,name,platform,subscription_type,config) VALUES(?,?,?,?,?)',(group,'Weekly plan','openai','subscription','{"weekly_limit_usd":5}'))
    db.execute("INSERT INTO user_subscriptions(id,user_id,group_id,starts_at_us,expires_at_us,weekly_usage) VALUES(?,?,?,1000000,4102444800000000,'4.25')",(sub,owner,group))
    for i in range(2):
        db.execute("INSERT INTO subscription_reset_cards(id,subscription_id,user_id,group_id,status,issued_us,expires_us,source_type,source_id,grant_batch_id,grant_index,created_us,updated_us) VALUES(?,?,?,?,'available',1,4102444800000000,'manual','fixture',?,?,1,1)",(str(uuid4()),sub,owner,group,batch,i))
print(sub)
