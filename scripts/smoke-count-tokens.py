"""Exercise the release binary with a loopback upstream and no external network."""

import json
import os
from pathlib import Path
import secrets
import sqlite3
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
NODE = 'node:22-bookworm-slim@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'


def main():
    name = 'easyapi-count-' + secrets.token_hex(8)
    username = 'native@example.test'
    login = json.dumps({'email': username, 'password': secrets.token_urlsafe(28)})
    script = ROOT / 'scripts/check-count-tokens.cjs'

    def docker(*args, **opts):
        return subprocess.run(['docker', *args], cwd=ROOT, text=True, check=True, **opts)

    def exercise(phase):
        docker('run', '--rm', '-i', '--network', 'container:' + name, '--read-only', '--cap-drop=ALL',
               '--mount', f'type=bind,src={script},dst=/fixture.cjs,readonly',
               NODE, 'node', '/fixture.cjs', phase, input=login, timeout=60)

    with tempfile.TemporaryDirectory() as tmp:
        try:
            docker('build', '-q', '-t', name, '.')
            docker('run', '-d', '--name', name, '--network', 'none', '--read-only', '--cap-drop=ALL',
                   '--user', f'{os.getuid()}:{os.getgid()}', '--mount', f'type=bind,src={tmp},dst=/data',
                   '-e', 'EASYAPI_ANTHROPIC_ORIGIN=http://127.0.0.1:19091', name)
            exercise('install')
            docker('stop', name)
            # Work only on this disposable, stopped database. The public HTTP surface has no funding shortcut.
            with sqlite3.connect(Path(tmp)/'easyapi.sqlite') as db:
                assert db.execute("UPDATE wallet_balances SET recharge_balance='0.00000100' WHERE user_id=(SELECT id FROM users WHERE email=?)", (username,)).rowcount == 1
            docker('start', name)
            exercise('forward')
            docker('restart',name)
            exercise('restart')
            docker('stop', name)
            with sqlite3.connect((Path(tmp)/'easyapi.sqlite').as_uri()+'?mode=ro',uri=True) as db:
                assert db.execute('SELECT recharge_balance FROM wallet_balances').fetchall()==[('0.00000100',)]
                assert db.execute('SELECT count(*) FROM usage_cost_events').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM wallet_usage_debits').fetchone()==(0,)
                assert db.execute('SELECT count(*) FROM wallet_bonus_grants').fetchone()==(0,)
        finally:
            for args in [('rm','-f',name), ('image','rm',name)]:
                subprocess.run(['docker',*args],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    print('PASS: isolated Docker count_tokens, account routing, upstream errors, revocation, wallet and usage reconciliation')


if __name__ == '__main__':
    main()
