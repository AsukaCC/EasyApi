"""Run inside the isolated smoke Compose volume, with no external accounts or traffic."""
from datetime import datetime, timezone
import sqlite3
from uuid import UUID
from zoneinfo import ZoneInfo


with sqlite3.connect('/data/easyapi.sqlite') as db:
    db.execute('PRAGMA foreign_keys=ON')
    assert db.execute('SELECT count(*) FROM users').fetchone() == (1,)
    now = datetime.now(timezone.utc).astimezone(ZoneInfo('Asia/Shanghai'))
    midnight = int(now.replace(hour=0, minute=0, second=0, microsecond=0).timestamp()) * 1_000_000
    for platform in ('anthropic', 'openai'):
        db.execute("INSERT INTO upstream_accounts(id,name,platform,account_type) VALUES(?,?,?,'apikey')", (platform, platform, platform))
    for i in range(1, 24):
        uid = str(UUID(int=i))
        db.execute("INSERT INTO users(id,email,password_hash,role) VALUES(?,?,'unused','user')", (uid, f'usage-{i}@example.test'))
        db.execute("""INSERT INTO personal_keys(id,user_id,name,lookup,envelope,policy,created_at,updated_at)
            VALUES(?,?,'fixture',randomblob(32),zeroblob(64),'{}','then','then')""", (uid, uid))
        for platform, when, amount in [('openai', midnight, i), ('anthropic', midnight-1, 2*(24-i))]:
            db.execute("""INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,
                rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,
                input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,?,?,randomblob(32),zeroblob(32),1,'fixture',
                100000000,10000,1,0,'UTC','0',?,'settled',?,1,1,'0',?)""", (uid+platform, uid, uid, platform, when, when, str(amount)))
