// Observe the original homepage's concurrent requests; do not stub stats to render a fake dashboard.
const assert = require('node:assert/strict');
module.exports = async function checkHomeUsers(page, base, ordinaryId) {
  const wait = path => page.waitForResponse(r => new URL(r.url()).pathname === '/api/v1/admin/dashboard/' + path);
  const [trend, ranking, snapshot, quotas, realtime] = await Promise.all([
    wait('users-trend'), wait('users-ranking'), wait('snapshot-v2'), wait('account-quotas'),wait('realtime'),page.goto(base + '/admin/dashboard')
  ]);
  assert.equal(realtime.status(),200);const pool=(await realtime.json()).data;
  assert.equal(pool.ws_pool_connections,0);assert.equal(pool.ws_pool_max_connections,512);
  assert.equal(trend.status(),200); assert.equal(ranking.status(),200);
  assert.equal(new URL(trend.url()).searchParams.get('metric'),'tokens');
  for(const res of [trend, ranking]) assert.equal(new URL(res.url()).searchParams.get('limit'),'12');
  const t=(await trend.json()).data.trend, r=(await ranking.json()).data;
  if(ordinaryId){
    assert.deepEqual(r.ranking.map(x=>x.user_id),[ordinaryId]);
    assert(t.length>0 && t.every(x=>x.user_id===ordinaryId));
    assert.equal(t.reduce((s,x)=>s+x.tokens,0),r.total_tokens+24);
  }else{ assert.deepEqual(t,[]); assert.deepEqual(r.ranking,[]); }
  assert.equal(snapshot.status(),200);
  const {stats}=(await snapshot.json()).data;
  assert.equal(stats.total_requests,ordinaryId?5:0);assert.equal(stats.total_actual_cost,ordinaryId?104:0);
  await page.locator('.admin-stat-grid').first().waitFor();
  assert.equal(quotas.status(),200);
  const cards=(await quotas.json()).data.platforms;
  assert.equal(await page.locator('.quota-platform').count(),cards.length);
  if(ordinaryId){assert(cards.every(p=>p.summary.enabled_account_count===0));}
  else {
    const {summary,groups}=cards.find(p=>p.platform==='anthropic');
    assert.equal(summary.known_account_count,1);assert.equal(summary.coverage_complete,true);
    assert.equal(summary.used_points,0.0004);assert.equal(summary.estimated_total_points,0.0016);
    const accountUrl='/api/v1/admin/dashboard/account-quotas/accounts?group_id='+encodeURIComponent(groups[0].id);
    // Use the live admin session; credentials are never printed or added to the report.
    const req=await quotas.request().allHeaders();const accounts=await page.request.get(base+accountUrl,{headers:{authorization:req.authorization}});
    assert.equal(accounts.status(),200);const [row]=(await accounts.json()).data.accounts;
    assert.equal(row.state,'available');assert.equal(row.weekly.source,'anthropic_passive');
    await page.locator('.quota-dashboard__updated').waitFor();
  }
  const [refreshed]=await Promise.all([wait('account-quotas'),page.locator('.quota-dashboard__header button').click()]);
  assert.equal(refreshed.status(),200);assert.deepEqual((await refreshed.json()).data.platforms,cards);
  for(const [button,metric] of [['points','actual_cost'],['tokens','tokens']]){
    const toggle=page.locator(`[data-test="user-trend-metric-${button}"]`);
    const [changed]=await Promise.all([wait('users-trend'),toggle.click()]);
    assert.equal(changed.status(),200);assert.equal((await changed.json()).data.metric,metric);
    assert.equal(await toggle.getAttribute('aria-pressed'),'true');
  }
  await page.getByRole('button',{name:/^(用户消费榜|User Spending Ranking)$/}).click();
  if(ordinaryId){
    const row=page.locator('tr.components-charts-model-distribution-chart__row-3').filter({hasText:/#1/});
    await Promise.all([page.waitForURL(u=>u.pathname==='/admin/usage/users'),row.click()]);
    const params=new URL(page.url()).searchParams,range=new URL(ranking.url()).searchParams;
    assert.equal(params.get('user_id'),ordinaryId);
    for(const key of ['start_date','end_date'])assert.equal(params.get(key),range.get(key));
  }else{
    const none=page.locator('.components-charts-model-distribution-chart__panel-10').filter({hasText:/暂无数据|No data available/});
    await none.waitFor();
  }
};
