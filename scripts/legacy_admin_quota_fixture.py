"""Reset only the selected windows on an isolated copy, never on the source PG."""
from zoneinfo import ZoneInfo
from legacy_admin_subscription_fixture import PATH, instant


def exercise(docker, start, ready, login, tag, call, token, step, active, revoked):
    name = tag + '-extend-restore'
    detail = PATH + '/' + active
    before = call(detail, 200, token=token)['data']
    assert before['daily_usage_points'] != 0 and before['reset_cards']['available_count'] >= 5
    call(PATH + '/' + revoked + '/reset-quota', 404, {'daily': True}, token)
    call(detail + '/reset-quota', 400, {}, token)
    assert call(detail, 200, token=token)['data'] == before

    zone = ZoneInfo('Asia/Shanghai')
    # Bound the write using the service's own clock, not Docker Desktop's host clock.
    def service_now():
        return instant(docker('exec', name, 'date', '-u', '+%Y-%m-%dT%H:%M:%S.%6NZ').stdout.strip())

    earliest = service_now()
    result = call(detail + '/reset-quota', 200, {'daily': True, 'monthly': True}, token)['data']
    latest = service_now()
    after = call(detail, 200, token=token)['data']
    reset_at = instant(after['monthly_window_start'])
    assert earliest <= reset_at <= latest, (earliest, reset_at, latest)
    assert reset_at == instant(after['updated_at'])
    midnight = reset_at.astimezone(zone).replace(hour=0, minute=0, second=0, microsecond=0)
    assert instant(after['daily_window_start']) == midnight
    changed = {'daily_usage_points','daily_usage_usd','monthly_usage_points','monthly_usage_usd','daily_window_start','monthly_window_start','updated_at'}
    assert {k:v for k,v in before.items() if k not in changed} == {k:v for k,v in after.items() if k not in changed}
    assert all(after[k] == result[k] for k in changed)
    assert all(after[k] == 0 for k in changed if 'usage' in k)

    docker('kill','-s','KILL',name)
    docker('start',name)
    assert ready(name)(detail,200,token=token)['data'] == after
    docker('exec',name,'easyapi','backup','/data/quota.sqlite')
    docker('exec',name,'easyapi','restore','/data/quota.sqlite','/data/quota-restored')
    restored = start(tag+'-quota-restore','/data/quota-restored','archive-key')
    restored(detail,401,token=token)
    fresh,barrier = login(restored,step)
    row = restored(detail,200,token=fresh)['data']
    # Login can refresh the joined administrator's activity timestamp.
    for key in after.keys() - {'user','assigned_by_user'}:
        assert row[key] == after[key],key
    print('PASS: PG quota reset daily/monthly, unchanged weekly window, term and cards, exact result after SIGKILL and fresh-login restore',flush=True)
    from legacy_admin_assign_fixture import exercise as verify_assign
    verify_assign(docker,start,ready,login,tag,restored,fresh,barrier,row)
