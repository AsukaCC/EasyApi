// Submit the original dialogs against a disposable loopback instance, never mock the API.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { base, user, token } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
async function main() {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  let original;
  try { for (const width of [1280, 390]) {
    const p = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
    try {
      p.setDefaultTimeout(8000);
      await p.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
      await p.goto(base + '/login');
      await p.evaluate(({ user, token }) => {
        localStorage.setItem('auth_user', JSON.stringify(user)); localStorage.setItem('auth_token', token);
        localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
      }, { user, token });
      const wait = (method, path) => p.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === '/api/v1/admin/' + path);
      const [list] = await Promise.all([wait('GET', 'users'), p.goto(base + '/admin/users')]);
      assert.equal(list.status(), 200);
      const row = p.locator('.data-table__row, .data-table__mobile-card').filter({hasText:user.email});
      await row.locator('.action-menu-trigger').click();
      const add = width === 1280, action = p.locator('.views-admin-users-view__action-11').filter({hasText:add?'充值':'退款'});
      const [config] = await Promise.all([add ? wait('GET','payment/config') : null, action.click()]);
      if (add) { assert.equal(config.status(), 200); assert.deepEqual((await config.json()).data.recharge_bonus_tiers, []); }
      await p.locator('#balance-amount').fill(add ? '3.125' : '1.25');
      await p.locator('#balance-form textarea').fill('synthetic-' + width);
      const [write, refresh] = await Promise.all([wait('POST', `users/${user.id}/balance`), wait('GET','users'), p.locator('button[form="balance-form"]').click()]);
      assert.equal(write.status(), 200); assert.equal(refresh.status(), 200);
      const expected = add ? 3.125 : 1.875;
      assert.equal((await write.json()).data.available_balance, expected);
      assert.equal((await refresh.json()).data.items.find(x=>x.id===user.id).available_balance, expected);
      if (add) original = { body:write.request().postDataJSON(), key:write.request().headers()['idempotency-key'] };
      assert(original.key); await p.locator('#balance-form').waitFor({state:'hidden'});
    } finally { await p.close(); }
  } } finally { await browser.close(); }
  console.log(JSON.stringify(original));
}
main().catch(e => { console.error(e.message); process.exitCode=1; });
