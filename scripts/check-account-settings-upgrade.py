"""Interrupt the real 0072 SQL migration between dropping and renaming the account table."""
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

MIGRATIONS = Path(__file__).resolve().parents[1] / 'migrations'
UPGRADE = MIGRATIONS / '0072_account_scheduling_fields.sql'


def connect(path):
    db = sqlite3.connect(path, isolation_level=None)
    db.execute('PRAGMA foreign_keys=ON')
    return db


def upgrade(path, interrupt=False):
    db = connect(path)
    if interrupt:
        # This callback runs after DROP has executed and before the transaction commits.
        def stop_before_rename(statement):
            if statement.strip().startswith('ALTER TABLE next_account_data'):
                os._exit(91)
        db.set_trace_callback(stop_before_rename)
    db.executescript('BEGIN IMMEDIATE;\n' + UPGRADE.read_text() + '\nCOMMIT;')
    db.close()


def check():
    with tempfile.TemporaryDirectory(prefix='easyapi-account-fields-') as directory:
        path = Path(directory) / 'prior.sqlite'
        db = connect(path)
        assert db.execute('PRAGMA journal_mode=WAL').fetchone() == ('wal',)
        for migration in sorted(MIGRATIONS.glob('*.sql')):
            if migration.name >= UPGRADE.name:
                break
            db.executescript(migration.read_text())
        db.executescript("""
            BEGIN IMMEDIATE;
            WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<10000)
            INSERT INTO upstream_accounts(id,name,platform,account_type)
                SELECT printf('%08x-0000-0000-0000-000000000000',n),printf('sample %d',n),'openai','apikey' FROM seq;
            INSERT INTO upstream_account_data(account_id,envelope,credential_tag,batch_id,row_index,concurrency,priority,rate_units,auto_pause)
                SELECT id,randomblob(256),randomblob(32),'fixture',row_number() OVER (ORDER BY id),2,4,10000,0 FROM upstream_accounts;
            INSERT INTO account_weekly_observation
                SELECT account_id,42.5,1700000000000000,NULL FROM upstream_account_data;
            COMMIT;
        """)
        columns = ','.join(c[1] for c in db.execute('PRAGMA table_info(upstream_account_data)'))

        def snapshot():
            return (db.execute('SELECT ' + columns + ' FROM upstream_account_data ORDER BY account_id').fetchall(),
                    db.execute('SELECT * FROM account_weekly_observation ORDER BY account_id').fetchall())

        before = snapshot()
        assert len(before[0]) == len(before[1]) == 10000
        interrupted = subprocess.run([sys.executable, __file__, '--interrupt', str(path)])
        assert interrupted.returncode == 91
        assert snapshot() == before
        assert 'load_factor' not in [c[1] for c in db.execute('PRAGMA table_info(upstream_account_data)')]
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
        print('PASS process exit after DROP; all 10,000 original rows and observations recovered')
        start = time.monotonic()
        upgrade(path)
        elapsed = time.monotonic() - start
        assert snapshot() == before
        assert db.execute('SELECT count(load_factor) FROM upstream_account_data').fetchone() == (0,)
        assert db.execute('PRAGMA foreign_key_check').fetchall() == []
        assert db.execute('PRAGMA integrity_check').fetchall() == [('ok',)]
        db.execute('UPDATE upstream_account_data SET concurrency=-2,priority=-2,load_factor=12 WHERE row_index=1')
        assert db.execute('SELECT concurrency,priority,load_factor FROM upstream_account_data WHERE row_index=1').fetchone() == (-2,-2,12)
        db.close()
        print(f'PASS retried 0072 in {elapsed:.3f}s on SQLite {sqlite3.sqlite_version}; fields, observations and FK checked')


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == '--interrupt':
        upgrade(sys.argv[2], interrupt=True)
    else:
        check()
