"""Check SQLite 0459 on a clean install and against a reopened 0456 database."""
import sqlite3
from pathlib import Path
from tempfile import TemporaryDirectory

scripts = sorted((Path(__file__).resolve().parents[1] / 'migrations').glob('*.sql'))
scripts = [script for script in scripts if int(script.name.split('_')[0]) <= 459]
assert scripts[-1].name == '0459_reset_credit_target.sql'


def check(path, reopen):
    db = sqlite3.connect(path)
    db.execute('PRAGMA foreign_keys=ON')
    for script in scripts[:-3]:
        db.executescript(script.read_text())
    old = set(db.execute('SELECT model, version FROM responses_text_price_models'))
    assert old
    if reopen:
        db.close()
        db = sqlite3.connect(path)
        db.execute('PRAGMA foreign_keys=ON')
    for script in scripts[-3:]:
        db.executescript('BEGIN;\n' + script.read_text() + '\nCOMMIT;')
    db.execute('SELECT observed_service_tier,settled_service_tier,tier_price_quote '
               'FROM visible_native_usage_history LIMIT 0')
    expected = {('gpt-6.3-astra', 'gpt-6.3-astra' + suffix + '-v1')
                for suffix in ('', '-long', '-promo', '-long-promo')}
    assert set(db.execute('SELECT model, version FROM responses_text_price_models')) == old | expected
    assert db.execute('PRAGMA integrity_check').fetchone() == ('ok',)
    assert db.execute('PRAGMA foreign_key_check').fetchall() == []
    db.close()


with TemporaryDirectory() as directory:
    check(':memory:', False)
    print('fresh install through 0459 passed')
    check(Path(directory) / 'test.sqlite', True)
    print('0456 -> 0459 passed')
