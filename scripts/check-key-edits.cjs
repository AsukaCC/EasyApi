const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');

module.exports = async function checkKeyEdits({page, endpoint, id, name, row, reply, db}) {
  page.setDefaultTimeout(15000);
  const keyPath = '/api/v1/keys/' + id;
  const form = page.locator('#key-form');
  await row.locator('.views-user-keys-view__action-8').click();
  await form.locator('[data-tour="key-form-name"]').fill(name + ' edited');
  const edited = reply('PUT', keyPath);
  await page.locator('[data-tour="key-form-submit"]').click();
  assert.equal((await edited).status(), 200);
  await row.getByText(name + ' edited', {exact:true}).waitFor();
  for (const [was, next, status] of [['15','16','inactive'],['16','15','active']]) {
    const changed = reply('PUT', keyPath);
    await row.locator('.views-user-keys-view__action-' + was).click();
    assert.equal((await (await changed).json()).data.status,status);
    await row.locator('.views-user-keys-view__action-' + next).waitFor();
  }

  const peerName = 'Peer key fixture';
  await page.locator('[data-tour="keys-create-btn"]').click();
  await page.locator('[data-tour="key-form-name"]').fill(peerName);
  await form.locator('[data-tour="key-form-group"] label').first().click();
  const peerCreated=reply('POST','/api/v1/keys');
  await page.locator('[data-tour="key-form-submit"]').click();
  const peerPath='/api/v1/keys/'+(await (await peerCreated).json()).data.id;
  const peer=page.getByRole('row').filter({hasText:peerName});
  const bulk=page.locator('#bulk-edit-keys-form');
  async function bulkForm(quota) {
    for(const r of [row,peer]) await r.getByRole('checkbox').check();
    await page.locator('[data-test="bulk-edit-keys"]').click();
    await bulk.locator('[data-test="enable-quota"]').check();
    await bulk.locator('[data-test="quota-input"]').fill(quota);
  }
  const apply=page.locator('[form="bulk-edit-keys-form"]');
  await bulkForm('14.75');
  await bulk.locator('[data-test="enable-rate_limit_5h"]').check();
  await bulk.locator('[data-test="rate_limit_5h-input"]').fill('4');
  let writes=Promise.all([reply('PUT',keyPath),reply('PUT',peerPath)]);
  await apply.click();
  for(const res of await writes) {assert.equal(res.status(),200);assert.equal((await res.json()).data.quota,14.75);}
  await bulk.waitFor({state:'hidden'});

  await bulkForm('19.25');
  // A second request by the same synthetic owner deletes a selected row while the modal is open.
  const authorization=await (await edited).request().headerValue('authorization');
  assert.equal((await page.request.delete(endpoint+peerPath,{headers:{authorization}})).status(),200);
  writes=Promise.all([reply('PUT',keyPath),reply('PUT',peerPath)]);
  await apply.click();
  assert.deepEqual((await writes).map(r=>r.status()),[200,404]);
  await bulk.getByRole('alert').filter({hasText:peerName}).waitFor();
  assert(!((await bulk.getByRole('alert').innerText()).includes(name + ' edited')));
  await page.keyboard.press('Escape');await bulk.waitFor({state:'hidden'});

  // No gateway yet: seed nonzero counters only in the disposable test database.
  assert.match(id,/^[0-9a-f-]{36}$/);
  execFileSync('sqlite3',[db,`UPDATE personal_keys SET quota_used='3.5',usage_5h='1.5',window_5h_us=unixepoch()*1000000 WHERE id='${id}'`]);
  const loaded=reply('GET','/api/v1/keys');await page.reload();
  const rows=(await (await loaded).json()).data.items;
  assert.deepEqual(rows.map(r=>[r.id,r.name,r.status,r.quota,r.quota_used,r.usage_5h]),[[id,name+' edited','active',19.25,3.5,1.5]]);
  await row.locator('.views-user-keys-view__action-8').click();
  const resets=form.locator('button.views-user-keys-view__panel-8.btn-secondary');
  for(const [i,quota,window] of [[0,0,1.5],[1,0,0]]) {
    await resets.nth(i).click();const changed=reply('PUT',keyPath);
    await page.locator('.confirm-dialog__button--danger').click();
    const res=await changed;assert.equal(res.status(),200);const data=(await res.json()).data;
    assert.equal(data.quota_used,quota);assert.equal(data.usage_5h,window);
  }
  await page.keyboard.press('Escape');await form.waitFor({state:'hidden'});
  console.log('PASS: Vue edit, status toggle, two-key bulk success, partial failure and both meter resets');
};
