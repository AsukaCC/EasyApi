// Original dialog on a disposable loopback deployment, with one invalid rule submission.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { base, user, token, password, defaultBalance = 0, activePlan } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
const root = '/api/v1/admin/users';

async function main() {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  const ids = [];
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
      const email = `created-${width}@example.test`;
      let posts = 0, puts = 0;
      try {
        page.setDefaultTimeout(8000);
        await page.route('**/*', route => {
          const req = route.request(), url = new URL(req.url());
          if (url.origin !== base) return route.abort();
          if (req.method() === 'POST' && url.pathname === root) posts++;
          if (req.method() === 'PUT' && url.pathname.endsWith('/level-rules') && ++puts === 1 && width === 390) {
            return route.continue({ postData: JSON.stringify({ rule_ids: ['00000000-0000-4000-8000-000000000099'] }) });
          }
          return route.continue();
        });
        const wait = (method, path) => page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === path);
        await page.goto(base + '/login');
        await page.evaluate(({ user, token }) => {
          localStorage.setItem('auth_token', token); localStorage.setItem('auth_user', JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, { user, token });
        await Promise.all([wait('GET', root), page.goto(base + '/admin/users')]);
        const [defs] = await Promise.all([wait('GET', root + '/level-rules'), page.getByRole('button', { name: '创建用户', exact: true }).click()]);
        const rule = (await defs.json()).data.find(r => r.is_default);
        const f = page.locator('#create-user-form'), submit = page.locator('button[form="create-user-form"]');
        await f.locator('input[type=email]').fill(email);
        await f.locator('input[type=text]').first().fill(password);
        const funded = width === 390;
        if (funded) {
          await f.locator('input[type=number]').first().fill('4.25');
          await f.locator('button[aria-haspopup]').last().click();
          await page.getByRole('option', { name: rule.name, exact: true }).click();
        }
        const followup = funded ? page.waitForResponse(r => r.request().method() === 'PUT' && new URL(r.url()).pathname.endsWith('/level-rules')) : wait('GET', root);
        const [created, next] = await Promise.all([wait('POST', root), followup, submit.click()]);
        assert.equal(created.status(), 200);
        const saved = (await created.json()).data; ids.push(saved.id);
        assert.equal(saved.available_balance, funded ? 4.25 : defaultBalance);
        if (funded) {
          assert(next.status() >= 400 && next.status() < 500);
          await f.locator('[role=status]').waitFor();
          const [bound,list] = await Promise.all([wait('PUT', `${root}/${saved.id}/level-rules`), wait('GET', root), submit.click()]);
          assert.equal(bound.status(), 200);
          if(activePlan) assert.deepEqual((await list.json()).data.items.find(u=>u.id===saved.id).subscriptions.map(s=>s.group_id),[activePlan]);
          assert.equal(puts, 2);
        } else { assert.equal(next.status(), 200); assert.equal(puts, 0);
          if(activePlan) assert.deepEqual((await next.json()).data.items.find(u=>u.id===saved.id).subscriptions.map(s=>s.group_id),[activePlan]); }
        await f.waitFor({ state: 'hidden' });
        await page.locator('.data-table__row, .data-table__mobile-card').filter({ hasText: email }).first().waitFor();
        assert.equal(posts, 1);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
  console.log(JSON.stringify(ids));
}
main().catch(e => { console.error(e.message); process.exitCode = 1; });
