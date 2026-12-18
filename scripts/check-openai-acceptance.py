"""Run isolated Docker checks. Do not mount the operator's data or use live credentials."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[1]
# group-live already runs in check-openai-docker.cjs.
ADMIN = (
    'admin-wallet', 'user-create', 'bulk-limits', 'user-levels', 'group-rpm',
    'group-usage', 'user-attributes', 'attribute-definitions', 'user-edit',
    'replace-user-group', 'proxy-accounts', 'consume-reset-card', 'default-grant-recovery',
    'user-purge', 'user-purge-step-up', 'bulk-purge-step-up', 'directory-usage',
    'admin-subscriptions-browser',
)


def image_id(name):
    value = subprocess.check_output(
        ['docker', 'image', 'inspect', '--format', '{{.Id}}', name], cwd=ROOT, text=True
    ).strip()
    if not re.fullmatch(r'sha256:[0-9a-f]{64}', value):
        raise SystemExit('Cannot identify local image')
    return value


def run(name, command, env, *, expected=None):
    # Never forward raw output. Only report the exit status and numeric source
    # location from the expected script, never the error message or source text.
    result = subprocess.run(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    count = sum(bool(re.match(rb'^PASS\b', line)) for line in result.stdout.splitlines())
    ok = result.returncode == 0 and (count > 0 if expected is None else count == expected)
    if ok:
        print('PASS', name, flush=True)
    else:
        script = Path(command[1]).name
        locations = re.findall(rb'File "[^"\n]*/' + re.escape(script.encode()) +
                               rb'", line ([0-9]{1,7})', result.stderr)
        if script.endswith('.cjs'):
            locations = re.findall(rb'(?m)^FAIL ' + re.escape(script.encode()) +
                                   rb':([1-9][0-9]{0,6})$', result.stderr)
        location = f' {script} line {int(locations[-1])}' if locations else ''
        print(f'FAIL {name} (exit {result.returncode}, PASS lines {count}){location}', flush=True)
    return ok


def layouts(image, env):
    cache = ROOT / '.cache'
    cache.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='layout-', dir=cache) as folder:
        phase = Path(folder).name[len('layout-'):]
        result = subprocess.run(['node', 'scripts/check-page-layouts.cjs', image, phase],
                                cwd=ROOT, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        try:
            rows = json.loads((Path(folder) / 'routes.json').read_text())
            entries = re.split(r'(?m)(?=^    path: )', (ROOT / 'frontend/src/router/index.ts').read_text())
            routes = {e.split("'", 2)[1] for e in entries if 'component: () => import(' in e}
            expected = {(r, w) for r in routes for w in (1280, 390)}
            passed = {(r['route'], r['width']) for r in rows if r['status'] == 'rendered'}
            print('Rendered', len(passed & expected), '/', len(expected), flush=True)
            return result.returncode == 0 and bool(expected) and len(rows) == len(expected) and passed == expected
        except (OSError, ValueError, KeyError, IndexError):
            return False


# These restores use two builds of the same SQLite schema, unlike the 0460 upgrade.
def operations(current, previous, env):
    checks = [
        ('openai-key-lifecycle', 5, False), ('openai-protected-probe', 7, False),
        ('account-bulk-fields', 3, True), ('account-bulk-groups', 3, True),
        ('account-bulk-scheduling', 4, True), ('account-bulk-rate', 5, False),
        ('proxy-create', 1, True), ('proxy-batch', 1, True), ('proxy-edit', 1, True),
        ('proxy-test', 1, True), ('proxy-export', 1, False),
        ('admin-announcements', 4, False), ('announcement-publish', 4, False),
    ]
    results = []
    for name, expected, restore in checks:
        command = ['node', f'scripts/check-{name}.cjs', current]
        if restore:
            command.append(previous)
        results.append(run(name, command, env, expected=expected))
    return results


def summarize(results):
    print(f'Checks passed {sum(results)}/{len(results)}. Failed {results.count(False)}.')
    return 0 if all(results) else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('current')
    parser.add_argument('previous', help='0460 for the upgrade suite, or a prior 0461 build for operations')
    parser.add_argument('--only', choices=('setup', 'supplemental', 'operations'), help='rerun a subset in isolation')
    parser.add_argument('--jobs', type=int, default=2, choices=(1, 2))
    args = parser.parse_args()
    os.umask(0o077)
    current, previous = map(image_id, (args.current, args.previous))
    if current == previous:
        parser.error('Supply distinct current and previous images')
    print('Testing', current, 'with baseline', previous, flush=True)
    env = dict(os.environ, EASYAPI_SMOKE_IMAGE=current)
    env.pop('PYTHONOPTIMIZE', None)
    if args.only == 'operations':
        return summarize(operations(current, previous, env))
    setup = [sys.executable, 'scripts/smoke-setup.py']
    realtime = [sys.executable, 'scripts/smoke-realtime.py', '--image', current]
    results = []
    if not args.only:
        results.append(run('OpenAI regression', ['node', 'scripts/check-openai-docker.cjs',
                                                current, previous], env))
        results.append(layouts(current, env))
        print('PASS layouts' if results[-1] else 'FAIL layouts', flush=True)
    if args.only != 'supplemental':
        results.append(run('install and restore', setup, env))
    if args.only != 'setup':
        results.append(run('custom endpoints', ['node', 'scripts/check-openai-directory.cjs', current],
                           env, expected=3))
        results.append(run('edit archive', ['node', 'scripts/check-openai-edit-archive.cjs', current],
                           env, expected=4))
        results.append(run('protection', [sys.executable, 'scripts/smoke-protection.py', current],
                           env, expected=6))
        for label, flags in [('dashboard', []), ('paid', ['--paid']), ('turns', ['--turns'])]:
            results.append(run('WS ' + label, [*realtime, *flags], env))
    if not args.only:
        results.append(run('mapped HTTP and WS', [*realtime, '--turns', '--mapped-rates'], env))
        # Each smoke invocation creates its own private Compose project and volume.
        with ThreadPoolExecutor(max_workers=args.jobs) as pool:
            results.extend(pool.map(lambda key: run(key, [*setup, '--' + key], env), ADMIN))
    return summarize(results)


if __name__ == '__main__':
    sys.exit(main())
