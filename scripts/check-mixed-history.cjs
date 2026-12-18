// Only loopback and ephemeral credentials supplied through stdin.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { chromium } = require('playwright');

async function verify({ base, user, token, owner }) {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try {
    for (const width of [1280, 390]) {
      const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
      page.setDefaultTimeout(9000);
      try {
        await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
        await page.goto(base + '/login');
        await page.evaluate(({ user, token }) => {
          localStorage.setItem('auth_token', token);
          localStorage.setItem('auth_user', JSON.stringify(user));
          localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
        }, { user, token });
        const load = async (path, act) => {
          const [r] = await Promise.all([page.waitForResponse(r => new URL(r.url()).pathname === path), act()]);
          assert.equal(r.status(), 200);
          return (await r.json()).data;
        };
        const usage = await load('/api/v1/admin/usage', () => page.goto(base + '/admin/usage?user_id=' + owner));
        const email = usage.items.find(x => x.user_id === owner).user.email;
        const path = `/api/v1/admin/users/${owner}/balance-history`;
        const history = await load(path, () => page.locator('.components-admin-usage-usage-table__action-2:visible').filter({ hasText: email }).first().click());
        assert.equal(history.total, 18);
        const dialog = page.getByRole('dialog');
        await dialog.getByText('mixed-fixture', { exact: true }).waitFor();
        await dialog.getByText('wallet-row-2', { exact: true }).waitFor();
        const tail = await load(path, () => dialog.locator('.components-admin-user-user-balance-history-modal__panel-16 button').last().click());
        assert.equal(tail.items.length, 3);
        await dialog.getByText('wallet-row-17', { exact: true }).waitFor();
        await page.keyboard.press('Escape');
        await dialog.waitFor({ state: 'hidden' });

        await load('/api/v1/admin/users', () => page.goto(base + '/admin/users'));
        const userRow = page.locator('.data-table__row:visible, .data-table__mobile-card:visible').filter({ hasText: email });
        const points = '/api/v1/admin/users/point-changes';
        const first = await load(points, () => userRow.locator('.views-admin-users-view__action-4').click());
        assert.equal(first.total, 35);
        assert.equal(new URL(page.url()).searchParams.get('user_id'), owner);
        assert.equal(first.items.filter(x => x.notes === 'mixed-fixture').length, 2);
        await page.locator(':text-is("mixed-fixture"):visible').nth(1).waitFor();
        await page.locator(':text-is("wallet-row-2"):visible').first().waitFor();
        const next = page.locator('.components-common-pagination__action-4:visible, .components-common-pagination__action-2:visible');
        const second = await load(points, () => next.click());
        assert.equal(second.items.length, 15);
        await page.locator(':text-is("wallet-row-17"):visible').first().waitFor();
        console.log(`PASS: mixed history rendered with original rows in both views; pagination at ${width}px`);
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
}

verify(JSON.parse(readFileSync(0, 'utf8'))).catch(e => { console.error(e.message); process.exitCode = 1; });
