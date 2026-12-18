// Operate only on synthetic users in a disposable loopback deployment.
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const { base, user, token, targets, includeLevel } = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
const usersPath = '/api/v1/admin/users';
const limits = '/batch-limits', levels = '/level-rules', assign = levels + '/assignments/batch';

async function exercise(browser, width) {
  const page = await browser.newPage({ viewport: { width, height: 844 }, locale: 'zh-CN', serviceWorkers: 'block' });
  page.setDefaultTimeout(7000);
  try {
    await page.route('**/*', r => new URL(r.request().url()).origin === base ? r.continue() : r.abort());
    await page.goto(base + '/login');
    await page.evaluate(({ user, token }) => {
      localStorage.setItem('auth_user', JSON.stringify(user));
      localStorage.setItem('auth_token', token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`, 'true');
    }, { user, token });
    const wait = (method, suffix) => page.waitForResponse(r => r.request().method() === method && new URL(r.url()).pathname === usersPath + suffix);
    const [list] = await Promise.all([wait('GET', ''), page.goto(base + '/admin/users')]);
    assert.equal(list.status(), 200);
    const before = (await list.json()).data.items;
    const checkbox = id => page.getByRole('checkbox', { name: '选择 ' + before.find(row => row.id === id).email, exact: true });
    const evidence = process.env.EASYAPI_BULK_EVIDENCE;
    if (width === 390 && includeLevel && ['before', 'after'].includes(evidence)) {
      const dir = require('node:path').join(__dirname, '../docs/evidence/user-bulk-limits');
      require('node:fs').mkdirSync(dir, { recursive: true });
      const card = page.locator('.data-table__mobile-card').filter({ has: checkbox(targets[0]) });
      await card.scrollIntoViewIfNeeded();
      const { x, y, width: w } = await card.boundingBox();
      await page.screenshot({ path: `${dir}/${evidence}-390.png`, clip: { x, y, width: w, height: 64 }, animations: 'disabled' });
    }
    for (const id of targets) await checkbox(id).check();
    const bulk = page.locator('[data-test=bulk-edit-limits]');
    const [rules] = await Promise.all([wait('GET', levels), bulk.click()]);
    const form = page.getByRole('dialog'), submit = form.locator('[data-test=submit]');
    assert(await submit.isDisabled());
    await form.locator('[data-test=enable-rpm-limit]').click();
    const mobile = width === 390;
    const values = { rpm_limit: mobile ? 0 : 27 };
    await form.locator('#bulk-rpm-limit').fill(String(values.rpm_limit));
    let rule;
    if (mobile) {
      values.concurrency = 13;
      await form.locator('[data-test=enable-concurrency]').click();
      await form.locator('#bulk-concurrency').fill(String(values.concurrency));
      if (includeLevel) {
        rule = (await rules.json()).data.find(r => r.is_default && r.enabled);
        assert(rule);
        await form.locator('[data-test=enable-level-rules]').click();
        await form.locator(`input[name="bulk-user-level-rule"][value="${rule.id}"]`).check();
      }
    }
    const posted = [];
    page.on('request', req => {
      const path = new URL(req.url()).pathname;
      if (req.method() === 'POST' && (path === usersPath + limits || path === usersPath + assign)) posted.push(path);
    });
    const confirm = async accept => {
      const dialog = page.waitForEvent('dialog').then(async d => {
        assert.equal(d.type(), 'confirm');
        await (accept ? d.accept() : d.dismiss());
      });
      await Promise.all([dialog, submit.click()]);
    };
    if (!mobile) {
      await confirm(false);
      assert(await form.isVisible());
      assert.deepEqual(posted, []);
    }
    const [write, refresh, assignment] = await Promise.all([wait('POST', limits), wait('GET', ''), rule ? wait('POST', assign) : null, confirm(true)]);
    assert.equal(write.status(), 200);
    assert.deepEqual(write.request().postDataJSON(), { user_ids: targets, all: false, ...values });
    assert.deepEqual((await write.json()).data, { affected: targets.length });
    assert.deepEqual(posted, [usersPath + limits, ...(rule ? [usersPath + assign] : [])]);
    if (rule) {
      assert.equal(assignment.status(), 200);
      assert.deepEqual(assignment.request().postDataJSON(), { user_ids: targets, rule_ids: [rule.id], operation: 'replace' });
      const changed = (await assignment.json()).data.affected;
      assert(Number.isInteger(changed) && changed >= 0 && changed <= targets.length);
    }
    assert.equal(refresh.status(), 200);
    const after = (await refresh.json()).data.items;
    assert.equal(after.length, before.length);
    for (const old of before) {
      const now = after.find(row => row.id === old.id);
      assert(now);
      const expected = targets.includes(old.id) ? { ...old, ...values } : old;
      for (const k of ['concurrency', 'rpm_limit', 'recharge_balance', 'bonus_balance', 'frozen_recharge_balance', 'frozen_bonus_balance', 'total_recharged']) {
        assert(Object.hasOwn(now, k));
        assert.equal(now[k], expected[k], k);
      }
    }
    await bulk.waitFor({ state: 'hidden' });
    await form.waitFor({ state: 'hidden' });
    for (const id of targets) assert.equal(await checkbox(id).isChecked(), false);
    console.log(`PASS: original bulk edit at ${width}px; ${targets.length} selected, list refreshed, wallets unchanged`);
  } finally { await page.close(); }
}
async function main() {
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
  try { for (const width of [1280, 390]) await exercise(browser, width); }
  finally { await browser.close(); }
}
main().catch(err => { console.error(err.message); process.exitCode = 1; });
