"""Synthetic archived MFA users for the read-only PostgreSQL migration rehearsal."""
from decimal import Decimal
import hmac
import json
import secrets
import subprocess
import time


def seed_recoverable(sql, root, env):
    users = []
    for width in (1280, 390):
        email = f'restored-{width}@example.test'
        seed, password = secrets.token_bytes(20), secrets.token_hex(24)
        encrypted = subprocess.check_output(['go', 'run', root/'scripts/fixtures/legacy-factor.go',
            env['EASYAPI_LEGACY_TOTP_KEY_FILE'], '--existing-fixture-key'], input=seed).decode()
        uid = sql(f"""INSERT INTO users(email,password_hash,role,status,deleted_at,totp_enabled,totp_enabled_at,
            totp_secret_encrypted,recharge_balance,bonus_balance,frozen_bonus_balance,total_recharged)
            VALUES('{email}',crypt('{password}',gen_salt('bf',4)),'user','active',now(),true,now(),
            '{encrypted}',23.00000007,1.00000003,0.00000002,27.00000001) RETURNING id""")
        identity = sql(f"INSERT INTO auth_identities(user_id,provider_type,provider_key,provider_subject) VALUES('{uid}','email','email','{email}') RETURNING id")
        users.append(dict(id=uid, identity_id=identity, email=email, width=width, seed=seed, password=password))
    return users


def verify_recoverable(call, base, admin, users, root, browser):
    login = '/api/v1/auth/login'
    me = call('/api/v1/auth/me', 200, token=admin)['data']
    for u in users:
        credentials = {'email':u['email'], 'password':u['password']}
        route = '/api/v1/admin/users/'+u['id']+'/restore'
        call(login, 401, credentials)
        step = int(time.time())//30
        def otp(s):
            digest = hmac.digest(u['seed'],s.to_bytes(8,'big'),'sha1')
            offset = digest[-1]&15
            return f'{(int.from_bytes(digest[offset:offset+4],"big")&0x7fffffff)%1000000:06}'
        # Select an incorrect value outside every accepted step, including the next window.
        invalid = next(f'{n:06}' for n in range(10) if f'{n:06}' not in {otp(s) for s in range(step-1,step+3)})
        if browser:
            payload = dict(base=base, admin=admin, profile={k:me[k] for k in ('email','role','id')},
                           width=u['width'], id=u['id'], **credentials, invalid=invalid, seed=u['seed'].hex())
            p = subprocess.run(['node',root/'scripts/check-legacy-restore.cjs'],text=True,
                               input=json.dumps(payload),capture_output=True,timeout=90)
            if p.returncode: raise AssertionError('archive UI check failed: '+p.stderr.strip())
            result=json.loads(p.stdout)
            token, step = result['session'], result['step']
        else:
            assert call(route,200,{},admin)['data']['id']==u['id']
            challenge=call(login,200,credentials)['data']
            assert challenge['requires_2fa'] and 'access_token' not in challenge
            call(login+'/2fa',400,{'temp_token':challenge['temp_token'],'totp_code':invalid})
            step=int(time.time())//30
            token=call(login+'/2fa',200,{'temp_token':challenge['temp_token'],'totp_code':otp(step)})['data']['access_token']
        fresh=call(login,200,credentials)['data']
        assert fresh['requires_2fa'] and 'access_token' not in fresh and 'refresh_token' not in fresh
        call(login+'/2fa',400,{'temp_token':fresh['temp_token'],'totp_code':otp(step)})
        user=call('/api/v1/auth/me',200,token=token)['data']
        assert (user['id'],user['role'],user['status'])==(u['id'],'user','active')
        assert [user[k] for k in ('recharge_balance','bonus_balance','frozen_recharge_balance','frozen_bonus_balance','total_recharged')]==[Decimal('23.00000007'),Decimal('1.00000003'),0,Decimal('0.00000002'),Decimal('27.00000001')]
        call('/api/v1/admin/users',403,token=token)
        assert call(route,409,{},admin)['reason']=='USER_NOT_ARCHIVED'
        u['session'],u['used_step']=token,step
        print(f"PASS: restored original MFA identity at {u['width']}px" if browser else 'PASS: restored original MFA identity via HTTP',flush=True)
