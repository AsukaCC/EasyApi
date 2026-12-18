// Only for isolated synthetic PG fixtures. The parent captures stdout privately.
const assert = require('node:assert/strict');
const {createHmac} = require('node:crypto');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

let stage = 'input';
let viewport, profileStatus;
async function run() {
  const {base, admin, profile, width, id, email, password, invalid, seed} = JSON.parse(readFileSync(0, 'utf8'));
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.equal(profile.role, 'admin');
  assert([1280, 390].includes(width));
  viewport = width;
  const browser = await chromium.launch({executablePath: process.env.CHROME_BIN});
  async function page() {
    const context = await browser.newContext({viewport: {width, height: 844}, locale: 'zh-CN', serviceWorkers: 'block'});
    await context.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
    const p = await context.newPage();
    await p.goto(base + '/login');
    return p;
  }
  const wait = (p, path, method = 'GET') => p.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === '/api/v1/' + path);
  async function data(r, status = 200) {
    assert.equal(r.status(), status);
    return (await r.json()).data;
  }
  try {
    stage = 'directory';
    const a = await page();
    await a.evaluate(({admin, profile}) => {
      localStorage.setItem('auth_token', admin);
      localStorage.setItem('auth_user', JSON.stringify(profile));
      localStorage.setItem(`admin_guide_${profile.id}_admin_v4_interactive`, 'true');
    }, {admin, profile});
    const current = 'admin/users', archived = current + '/archived';
    const [before] = await Promise.all([wait(a, current), a.goto(base + '/admin/users')]);
    const [opened] = await Promise.all([wait(a, archived), a.locator('[data-test="open-archived-users"]').click()]);
    const c0 = await data(before), a0 = await data(opened);
    assert(!c0.items.some(u => u.id === id));
    assert(a0.items.some(u => u.id === id && u.email === email));
    stage = 'restore';
    const row = a.locator('.archived-users__table tr').filter({hasText: email});
    const [result, after, remaining] = await Promise.all([wait(a, `${current}/${id}/restore`, 'POST'), wait(a, current), wait(a, archived), row.getByRole('button').click()]);
    assert.equal((await data(result)).id, id);
    const c1 = await data(after), a1 = await data(remaining);
    assert.equal(c1.total, c0.total + 1);
    assert.equal(a1.total, a0.total - 1);
    assert(c1.items.some(u => u.id === id && u.status === 'active'));
    assert(!a1.items.some(u => u.id === id));
    await row.waitFor({state: 'hidden'});
    await a.context().close();

    stage = 'password';
    const p = await page();
    await p.locator('#email').fill(email);
    await p.locator('#password').fill(password);
    const [first] = await Promise.all([wait(p, 'auth/login', 'POST'), p.locator('button[type="submit"]').click()]);
    const challenge = await data(first);
    assert(challenge.requires_2fa && challenge.temp_token && !('access_token' in challenge) && !('refresh_token' in challenge));
    const selector = '.components-auth-totp-login-modal__panel input[maxlength="1"]';
    const digits = p.locator(selector);
    async function enter(code) {
      await digits.first().waitFor();
      assert.equal(await digits.count(), 6);
      for (let i = 0; i < 6; i++) await digits.nth(i).fill(code[i]);
    }
    stage = 'incorrect-code';
    const [bad] = await Promise.all([wait(p, 'auth/login/2fa', 'POST'), enter(invalid)]);
    assert.equal(bad.status(), 400);
    const denied = await bad.json();
    for (const value of [denied, denied.data || {}]) assert(!('access_token' in value) && !('refresh_token' in value));
    await p.waitForFunction(s => [...document.querySelectorAll(s)].length === 6 && [...document.querySelectorAll(s)].every(e => !e.disabled && !e.value), selector);
    assert.equal(await p.evaluate(() => localStorage.getItem('auth_token')), null);
    stage = 'original-code';
    const step = Math.floor(Date.now() / 30000), counter = Buffer.alloc(8);
    counter.writeBigUInt64BE(BigInt(step));
    const hash = createHmac('sha1', Buffer.from(seed, 'hex')).update(counter).digest();
    const code = String((hash.readUInt32BE(hash[hash.length - 1] & 15) & 0x7fffffff) % 1000000).padStart(6, '0');
    const [verified] = await Promise.all([wait(p, 'auth/login/2fa', 'POST'), enter(code)]);
    const session = (await data(verified)).access_token;
    assert(typeof session === 'string' && session.length > 0);
    stage = 'dashboard-navigation';
    await p.waitForURL(base + '/dashboard');
    stage = 'dashboard-settle';
    await p.waitForLoadState('networkidle');
    stage = 'profile-reload';
    // Only accept a request initiated after the new dashboard document commits.
    let committed = false;
    p.on('framenavigated', frame => {
      if (frame === p.mainFrame() && frame.url() === base + '/dashboard') committed = true;
    });
    const [request] = await Promise.all([p.waitForRequest(r => {
      const url = new URL(r.url());
      return committed && r.method() === 'GET' && url.origin === base
        && url.pathname === '/api/v1/auth/me' && r.frame() === p.mainFrame();
    }), p.reload()]);
    stage = 'profile-response';
    const me = await request.response();
    assert(me);
    profileStatus = me.status();
    stage = 'profile-body';
    const u = await data(me);
    stage = 'profile-identity';
    assert.equal(u.id, id);
    assert.equal(u.role, 'user');
    return {session, step};
  } finally { await browser.close(); }
}
run().then(result => process.stdout.write(JSON.stringify(result))).catch(e => {
  console.error(`archive check: ${stage} (${e.name}, width=${viewport ?? '-'}, profile_status=${profileStatus ?? '-'})`);
  process.exitCode = 1;
});
