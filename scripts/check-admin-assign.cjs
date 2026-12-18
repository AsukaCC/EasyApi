// Exercise the original assignment dialog on a disposable instance.
const assert = require('node:assert/strict');
const {readFileSync} = require('node:fs');
const {chromium} = require('playwright');

async function run({base,user,token,target,group,width,mode,days,batch}) {
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d+$/);
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
  try {
    const p=await browser.newPage({viewport:{width,height:844},locale:'en-US',serviceWorkers:'block'});
    p.setDefaultTimeout(15000);
    const list='/api/v1/admin/subscriptions', pending=list+'/pending', op=list+(batch?'/bulk-assign':'/assign'), writes=[];
    const wait=(path,method='GET')=>p.waitForResponse(r=>new URL(r.url()).pathname===path && r.request().method()===method);
    await p.route('**/*',route=>{
      const req=route.request(),u=new URL(req.url());
      if(u.origin!==base)return route.abort();
      if(u.pathname.startsWith(list) && req.method()!=='GET') {
        writes.push(u.pathname);
        if(u.pathname!==op || req.method()!=='POST')return route.abort();
      }
      return route.continue();
    });
    await p.goto(base+'/login');await p.evaluate(({user,token})=>{
      localStorage.setItem('auth_user',JSON.stringify(user));localStorage.setItem('auth_token',token);
      localStorage.setItem(`admin_guide_${user.id}_admin_v4_interactive`,'true');
    },{user,token});
    await Promise.all([wait(list),wait(pending),wait('/api/v1/admin/groups/all'),p.goto(base+'/admin/subscriptions')]);
    const open=p.getByRole('button',{name:/^assign subscription$|^分配订阅$/i}).first();
    const dialog=p.getByRole('dialog'),form=dialog.locator('#assign-subscription-form');
    await open.click();if(batch)await form.getByRole('checkbox').check();
    await dialog.getByRole('button',{name:/^cancel$|^取消$/i}).click();
    await form.waitFor({state:'hidden'});assert.deepEqual(writes,[]);
    await open.click();assert.equal(await form.getByRole('checkbox').isChecked(),false);
    const search=form.locator('[data-assign-user-search]');
    if(batch)await form.getByRole('checkbox').check();
    const targets=batch?[batch.created,batch.pending,batch.failed]:[target];
    for(const selected of targets){await search.getByRole('textbox').fill(selected.email);
      await search.getByRole('button').filter({hasText:selected.email}).click();}
    await form.locator('.select-trigger').click();await p.getByRole('option').filter({hasText:group.name}).click();
    await form.getByRole('spinbutton').fill(String(days));
    const [posted,terms,queue]=await Promise.all([wait(op,'POST'),wait(list),wait(pending),dialog.locator('[type=submit]').click()]);
    assert.equal(posted.status(),200);assert.deepEqual(writes,[op]);
    assert.equal(posted.request().headers()['idempotency-key'],undefined);
    const grant=(await posted.json()).data, active=(await terms.json()).data.items, waiting=(await queue.json()).data;
    if(batch){
      assert.deepEqual(posted.request().postDataJSON(),{user_ids:targets.map(u=>u.id),group_id:group.id,validity_days:days});
      assert.deepEqual(grant.statuses,{[batch.created.id]:'created',[batch.pending.id]:'pending',[batch.failed.id]:'failed'});
      assert.deepEqual([grant.success_count,grant.created_count,grant.failed_count,grant.reused_count],[2,1,1,0]);
      const term=active.find(r=>r.id===grant.subscriptions[0].id), pendingRow=waiting.find(r=>r.user_id===batch.pending.id);
      assert.equal(term.user_id,batch.created.id);assert.equal(pendingRow.source_type,'admin_bulk_assignment');
      await form.getByRole('status').getByText(grant.errors[0],{exact:true}).waitFor();
      const chips=form.locator('li').filter({has: p.getByRole('button')});
      assert.equal(await chips.count(),1);assert.match(await chips.innerText(),new RegExp(batch.failed.id));
      const [retry]=await Promise.all([wait(op,'POST'),wait(list),wait(pending),dialog.locator('[type=submit]').click()]);
      assert.deepEqual(retry.request().postDataJSON(),{user_ids:[batch.failed.id],group_id:group.id,validity_days:days});
      assert.deepEqual((await retry.json()).data.statuses,{[batch.failed.id]:'failed'});assert.deepEqual(writes,[op,op]);
      await dialog.getByRole('button',{name:/^close$|^关闭$/i}).last().click();await form.waitFor({state:'hidden'});
      process.stdout.write(JSON.stringify({term:term.id,pending:pendingRow.id}));return;
    }
    assert.deepEqual(posted.request().postDataJSON(),{user_id:target.id,group_id:group.id,validity_days:days});
    assert.equal(grant.activation_status,mode);
    const term=active.find(r=>r.user_id===target.id && r.group_id===group.id);assert(term);assert.equal(term.reset_cards.available_count,0);
    const ownerQueue=waiting.filter(r=>r.user_id===target.id);
    if(mode==='active'){assert.equal(grant.subscription.ID,term.id);assert.equal(grant.subscription.AssignedBy,user.id);assert.equal(ownerQueue.length,0);}
    else {assert.equal(ownerQueue.length,1);assert.equal(ownerQueue[0].id,grant.pending_subscription.id);assert.equal(ownerQueue[0].expected_activation_at,term.expires_at);assert.equal(ownerQueue[0].blocked_by_subscription_id,term.id);}
    await form.waitFor({state:'hidden'});
    process.stdout.write(JSON.stringify({term:term.id,expires:term.expires_at,pending:ownerQueue[0]?.id}));
  } finally {await browser.close();}
}
run(JSON.parse(readFileSync(0,'utf8'))).catch(e=>{console.error(e.message);process.exitCode=1;});
