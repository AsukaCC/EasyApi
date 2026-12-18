"""Read-only subscription expectations from the disposable upstream database."""
import json
from decimal import Decimal
from datetime import datetime, timezone

PATH = '/api/v1/admin/subscriptions'


def source_rows(sql):
    query = """SELECT row_to_json(t) FROM (
      SELECT s.id, s.user_id, u.email, s.group_id, g.name AS group_name,
             s.assigned_by, a.email AS assigner, coalesce(s.notes,'') AS notes,
             s.starts_at, s.expires_at, s.deleted_at AS revoked_at,
             s.daily_usage_usd::text AS daily_used, g.weekly_limit_usd::text AS weekly_limit,
             CASE WHEN s.deleted_at IS NOT NULL THEN 'revoked'
                  WHEN s.status='active' AND s.expires_at<=now() THEN 'expired'
                  ELSE s.status END AS status,
             count(c.id) FILTER (WHERE c.status='available' AND c.expires_at>now()) AS available_count,
             count(c.id) FILTER (WHERE c.status='expired' OR (c.status='available' AND c.expires_at<=now())) AS expired_count,
             count(c.id) FILTER (WHERE c.status='consumed') AS consumed_count
        FROM user_subscriptions s JOIN users u ON u.id=s.user_id JOIN groups g ON g.id=s.group_id
        LEFT JOIN users a ON a.id=s.assigned_by AND a.deleted_at IS NULL
        LEFT JOIN subscription_reset_cards c ON (c.subscription_id,c.user_id,c.group_id)=(s.id,s.user_id,s.group_id)
        GROUP BY s.id,u.email,g.id,a.email ORDER BY s.id) t"""
    rows = [json.loads(line) for line in sql(query).splitlines()]
    assert len(rows) == 3 and {r['status'] for r in rows} == {'active','expired','revoked'}
    return rows


def instant(text):
    return datetime.fromisoformat(text.replace('Z','+00:00')).astimezone(timezone.utc) if text else None


def verify_progress(call, admin, member, rows, *, initial):
    mine = '/api/v1/subscriptions'
    for token in (admin, member):
        owner = call('/api/v1/auth/me',200,token=token)['data']['id']
        active = {r['id']:r for r in rows if r['status']=='active' and r['user_id']==owner}
        progress = call(mine+'/progress',200,token=token)['data']
        summary = call(mine+'/summary',200,token=token)['data']
        assert len(active)==len(progress)==summary['active_count']==len(summary['subscriptions'])
        assert {r['subscription']['id'] for r in progress}==set(active)
        assert {r['id'] for r in summary['subscriptions']}==set(active)
        assert summary['pending']==call(mine+'/pending',200,token=token)['data']
        for item in summary['subscriptions']:
            src = active[item['id']]
            assert instant(item['expires_at'])==instant(src['expires_at']).replace(microsecond=0)
            assert item['group_name']==src['group_name'] and item['group_id']==src['group_id']
            assert Decimal(str(item['weekly_limit_points']))==Decimal(src['weekly_limit'])
            # The owner consumes two cards before the second snapshot; the daily meter stays intact.
            assert Decimal(str(item['daily_used_points']))==Decimal(src['daily_used'])
            expected = src['available_count'] if initial else src['available_count']-2
            assert item['reset_cards']['available_count']==expected
    for src in rows:
        path = PATH+'/'+src['id']+'/progress'
        call(path,403,token=member)
        if src['status']=='revoked':
            assert call(path,404,token=admin)=={'code':404,'message':'Subscription not found'}
        else:
            p = call(path,200,token=admin)['data']
            assert p['id']==src['id'] and p['group_name']==src['group_name']
            assert instant(p['expires_at'])==instant(src['expires_at'])
            if src['status']=='expired':
                assert p['expires_in_days']==0


def verify(call, admin, member, rows, *, initial):
    call(PATH,403,token=member)
    call(PATH+'/bad',400,token=admin)
    page = call(PATH,200,token=admin)['data']
    assert (page['total'],page['pages'],len(page['items'])) == (len(rows),1,len(rows))
    by_id = {r['id']:r for r in page['items']}
    for expected in rows:
        r = by_id[expected['id']]
        for key in ('user_id','group_id','assigned_by','notes','status'):
            assert r[key] == expected[key], key
        assert r['user']['email'] == expected['email'] and r['group']['name'] == expected['group_name']
        assert r.get('assigned_by_user',{}).get('email') == expected['assigner']
        for key in ('starts_at','expires_at','revoked_at'):
            assert instant(r.get(key)) == instant(expected[key]), key
        if initial:
            assert all(r['reset_cards'][k] == expected[k] for k in ('available_count','expired_count','consumed_count'))
        filtered = call(PATH+'?status='+expected['status'],200,token=admin)['data']
        assert filtered['items'] == [r] and filtered['total'] == 1
        detail = PATH+'/'+r['id']
        if r['status'] == 'revoked':
            assert call(detail,404,token=admin)['reason'] == 'SUBSCRIPTION_NOT_FOUND'
        else:
            item = call(detail,200,token=admin)['data']
            assert all(item[k] == r[k] for k in ('id','user_id','group_id','notes','reset_cards'))
