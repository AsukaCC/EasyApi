"""Compare the HTTP method and path templates registered by the pinned Go and current Rust routers."""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

BASELINE = '895bbb145330b837e5bee817749dda7a13326dac'
ROOT = Path(__file__).resolve().parents[1]

# Only dedicated provider operations. Shared Messages routes and account data stay in scope.
ANTHROPIC_ONLY = {
    ('POST', '/api/v1/admin/accounts/' + action)
    for action in ('generate-auth-url', 'generate-setup-token-url', 'exchange-code',
                   'exchange-setup-token-code', 'cookie-auth', 'setup-token-cookie-auth')
} | {
    ('GET', '/api/v1/admin/openai/accounts/{}/claude/reset-credits'),
    ('POST', '/api/v1/admin/openai/accounts/{}/claude/reset-credits/redeem'),
}

GROK_ACCOUNT_ADMIN = {
    ('POST', '/api/v1/admin/grok/' + action)
    for action in ('oauth/auth-url', 'oauth/exchange-code', 'oauth/refresh-token',
                   'oauth/sso-token', 'oauth/password', 'oauth/create-from-oauth',
                   'sso-to-oauth', 'oauth/reconcile', 'accounts/{}/refresh',
                   'accounts/{}/reset-quota')
} | {
    ('GET', '/api/v1/admin/grok/' + action)
    for action in ('oauth/capabilities', 'accounts/{}/quota', 'runtime-sanity')
} | {
    (method, '/api/v1/admin/accounts/{}/grok-media-eligibility')
    for method in ('GET', 'PUT')
}


GEMINI_ACCOUNT_ADMIN = {
    ('GET', '/api/v1/admin/gemini/oauth/capabilities'),
    ('POST', '/api/v1/admin/gemini/oauth/auth-url'),
    ('POST', '/api/v1/admin/gemini/oauth/exchange-code'),
    ('POST', '/api/v1/admin/accounts/{}/refresh-tier'),
    ('POST', '/api/v1/admin/accounts/batch-refresh-tier'),
}



# OpenAI-only runtime. Preserve shared protocol and OpenAI Live operations.
RETIRED_PROVIDER_OPERATIONS = {
    ('GET', '/api/v1/admin/groups/{}/composite-routes'),
    ('POST', '/api/v1/admin/groups/{}/composite-routes'),
    ('POST', '/api/v1/admin/groups/{}/composite-routes/preview'),
    ('PUT', '/api/v1/admin/groups/{}/composite-routes/{}'),
    ('DELETE', '/api/v1/admin/groups/{}/composite-routes/{}'),
    ('DELETE', '/api/v1/admin/accounts/{}/ollama-cloud-usage/session'),
    ('DELETE', '/custom-voices/{}'),
    ('DELETE', '/v1/custom-voices/{}'),
    ('GET', '/antigravity/models'),
    ('GET', '/antigravity/v1/models'),
    ('GET', '/antigravity/v1/usage'),
    ('GET', '/antigravity/v1beta/models'),
    ('GET', '/antigravity/v1beta/models/{}'),
    ('GET', '/api/v1/admin/accounts/antigravity/default-model-mapping'),
    ('GET', '/api/v1/admin/accounts/ollama-cloud-usage/settings'),
    ('GET', '/api/v1/admin/accounts/opencode-go-usage/settings'),
    ('GET', '/api/v1/admin/accounts/{}/ollama-cloud-usage'),
    ('GET', '/api/v1/admin/accounts/{}/opencode-go-usage'),
    ('GET', '/api/v1/admin/cn-providers/accounts/{}/balance'),
    ('GET', '/api/v1/admin/cn-providers/accounts/{}/quota'),
    ('GET', '/custom-voices'),
    ('GET', '/custom-voices/{}'),
    ('GET', '/custom-voices/{}/audio'),
    ('GET', '/realtime'),
    ('GET', '/v1/custom-voices'),
    ('GET', '/v1/custom-voices/{}'),
    ('GET', '/v1/custom-voices/{}/audio'),
    ('GET', '/v1/realtime'),
    ('GET', '/v1/videos/edits/{}'),
    ('GET', '/v1/videos/edits/{}/content'),
    ('GET', '/v1/videos/extensions/{}'),
    ('GET', '/v1/videos/extensions/{}/content'),
    ('GET', '/v1/videos/generations/{}'),
    ('GET', '/v1/videos/generations/{}/content'),
    ('GET', '/v1/videos/{}'),
    ('GET', '/v1/videos/{}/content'),
    ('GET', '/v1beta/models'),
    ('GET', '/v1beta/models/{}'),
    ('GET', '/videos/edits/{}'),
    ('GET', '/videos/edits/{}/content'),
    ('GET', '/videos/extensions/{}'),
    ('GET', '/videos/extensions/{}/content'),
    ('GET', '/videos/generations/{}'),
    ('GET', '/videos/generations/{}/content'),
    ('GET', '/videos/{}'),
    ('GET', '/videos/{}/content'),
    ('PATCH', '/custom-voices/{}'),
    ('PATCH', '/v1/custom-voices/{}'),
    ('POST', '/antigravity/v1/messages'),
    ('POST', '/antigravity/v1/messages/count_tokens'),
    ('POST', '/antigravity/v1beta/models/{*}'),
    ('POST', '/api/v1/admin/accounts/{}/ollama-cloud-usage/refresh'),
    ('POST', '/api/v1/admin/accounts/{}/opencode-go-usage/refresh'),
    ('POST', '/api/v1/admin/antigravity/oauth/auth-url'),
    ('POST', '/api/v1/admin/antigravity/oauth/exchange-code'),
    ('POST', '/api/v1/admin/antigravity/oauth/refresh-token'),
    ('POST', '/custom-voices'),
    ('POST', '/stt'),
    ('POST', '/tts'),
    ('POST', '/v1/custom-voices'),
    ('POST', '/v1/stt'),
    ('POST', '/v1/systemone'),
    ('POST', '/v1/tts'),
    ('POST', '/v1/videos'),
    ('POST', '/v1/videos/edits'),
    ('POST', '/v1/videos/extensions'),
    ('POST', '/v1/videos/generations'),
    ('POST', '/v1/x_search'),
    ('POST', '/v1beta/models/{*}'),
    ('POST', '/videos'),
    ('POST', '/videos/edits'),
    ('POST', '/videos/extensions'),
    ('POST', '/videos/generations'),
    ('POST', '/x_search'),
    ('PUT', '/api/v1/admin/accounts/ollama-cloud-usage/settings'),
    ('PUT', '/api/v1/admin/accounts/opencode-go-usage/settings'),
    ('PUT', '/api/v1/admin/accounts/{}/ollama-cloud-usage/auto-refresh'),
    ('PUT', '/api/v1/admin/accounts/{}/ollama-cloud-usage/session'),
    ('PUT', '/api/v1/admin/accounts/{}/opencode-go-usage/auto-refresh'),
}


def go_registrations(checkout, temp):
    git = ['git', '-C', checkout]
    backend = checkout / 'backend'
    # A locally modified checkout can still supply the exact baseline from its Git objects.
    if (subprocess.check_output([*git, 'rev-parse', 'HEAD'], text=True).strip() != BASELINE
            or subprocess.check_output([*git, 'status', '--porcelain', '--', 'backend'])):
        archive = temp / 'backend.tar'
        subprocess.run([*git, 'archive', '--output', archive, BASELINE, 'backend'], check=True)
        subprocess.run(['tar', '-xf', archive, '-C', temp], check=True)
        backend = temp / 'backend'
    injected = backend / 'internal/server/easyapi_route_inventory_test.go'
    overlay = temp / 'overlay.json'
    overlay.write_text(json.dumps({'Replace': {str(injected): str(ROOT/'scripts/legacy_route_inventory_test.go')}}))
    output = temp / 'original.json'
    subprocess.run(['go', 'test', '-mod=readonly', '-p=2', '-overlay', overlay, '-count=1', '-run',
                    '^TestEasyApiRouteInventory$', './internal/server'], cwd=backend, check=True,
                   env={**os.environ, 'EASYAPI_ROUTE_INVENTORY': str(output)})
    return json.loads(output.read_text())


def wire_path(path):
    # Gin :slug / *filename and Axum {id} / {*path} expose the same two matching rules.
    return re.sub(r'/(?:\*\w+|\{\*\w+\})', '/{*}', re.sub(r'/(?::\w+|\{\w+\})', '/{}', path))


def rust_registrations(baseline, output, features=()):
    sample = '00000000-0000-4000-8000-000000000001'
    paths = sorted({path.replace('{}', sample).replace('{*}', suffix)
                    for _, path in baseline for suffix in (sample, 'one/two')})
    subprocess.run(['cargo', 'run', '--quiet', '--locked', *features, '--example', 'http_route_inventory',
                    '--', str(output)], input=json.dumps(paths), stdout=subprocess.DEVNULL,
                   text=True, check=True, cwd=ROOT)
    modes = {}
    for mode, rows in json.loads(output.read_text()).items():
        found = {(method, wire_path(template)) for template, methods in rows.values() for method in methods}
        # Axum splits Gemini's single-segment model detail/action from nested actions.
        # Both POST templates in this configuration cover Gin's nonempty wildcard.
        for method, path in baseline:
            if path.endswith('/{*}'):
                head = path.removesuffix('/{*}')
                if (method, head + '/{}') in found and (method, head + '/{}/{*}') in found:
                    found.add((method, path))
        modes[mode] = found
    return modes


def module(path):
    if path.startswith('/api/v1/admin/'):
        return 'admin/' + path.split('/')[4]
    if path.startswith('/api/v1/'):
        return 'panel/' + path.split('/')[3]
    return 'setup' if path.startswith('/setup/') else 'other HTTP'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('checkout', type=Path)
    parser.add_argument('--missing', action='store_true', help='list each unmatched method and upstream template')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='easyapi-route-inventory-') as temp:
        temp = Path(temp).resolve()
        original = go_registrations(args.checkout.resolve(), temp)
        baseline = {(method, wire_path(path)): path for rows in original.values() for method, path in rows}
        upstream_total = len(baseline)
        probe_paths = set(baseline)
        excluded = ANTHROPIC_ONLY | GROK_ACCOUNT_ADMIN | GEMINI_ACCOUNT_ADMIN | RETIRED_PROVIDER_OPERATIONS
        for key in excluded:
            del baseline[key]  # A changed upstream contract requires a new scope review.
        modes = rust_registrations(probe_paths, temp / 'rust-default.json')
        diagnostics = rust_registrations(probe_paths, temp / 'rust-diagnostics.json', ('--features', 'setup-diagnostics'))
    found = set.union(*modes.values(), *diagnostics.values())
    missing = {key for key in baseline if key not in found}
    total, matched = Counter(), Counter()
    for key, path in baseline.items():
        label = module(path)
        total[label] += 1
        if key not in missing:
            matched[label] += 1
    for name in sorted(total):
        print(f'{name:36} {matched[name]:4} / {total[name]}')
    print(f'Go installed {len(original["installed"])}, setup {len(original["setup"])}. '
          f'Unique method/path {upstream_total}; Anthropic-only excluded {len(ANTHROPIC_ONLY)}; '
          f'Grok account admin excluded {len(GROK_ACCOUNT_ADMIN)}; '
          f'Gemini account admin excluded {len(GEMINI_ACCOUNT_ADMIN)}; '
          f'other provider operations excluded {len(RETIRED_PROVIDER_OPERATIONS)}; '
          f'in scope {len(baseline)}; Rust default {len(baseline.keys() & modes["default"])}, '
          f'across configurations {len(baseline)-len(missing)}; unmatched {len(missing)}.')
    retired = found & excluded
    if retired:
        for method, path in sorted(retired):
            print('Unexpected retired route', method, path)
        raise SystemExit(1)
    if args.missing:
        for key in sorted(missing):
            print(key[0], baseline[key])


if __name__ == '__main__':
    main()
