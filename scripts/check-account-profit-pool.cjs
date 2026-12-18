const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {performance} = require('node:perf_hooks')
const {docker, site} = require('./local-proxy-site.cjs')

const size = 1001
const pageSize = 100
const names = Array.from({length:size}, (_, i) => 'Pool-' + String(i).padStart(4, '0'))

function seedHistory(owner) {
  const db = new (require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite')
  db.exec('BEGIN IMMEDIATE')
  db.prepare("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k',?,'fixture','{}','then','then','then')").run(owner)
  db.exec(`UPDATE upstream_account_data SET created_at=strftime('%Y-%m-%dT%H:%M:%fZ','now','-40 days');
    INSERT INTO account_profit_daily_rollups(account_id,bucket_date,account_name_snapshot,requests,tokens,revenue_e10,cost_e10,profit_e10)
    SELECT id,date('now','+8 hours','-8 days'),name,2,6,'50000000000','20000000000','30000000000' FROM upstream_accounts`)
  db.prepare(`INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,
    meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost)
    SELECT id,?,'k',id,randomblob(32),zeroblob(32),1,'fixture',100000000,10000,1,0,'UTC','0',1,'settled',
    unixepoch()*1000000,2,1,'2.00000000',printf('%d.00000000',cast(substr(name,6) as integer)) FROM upstream_accounts`).run(owner)
  db.exec('COMMIT')
  db.close()
}

async function run() {
  const image = process.argv[2]
  assert.ok(image, 'provide the candidate image tag')
  const containers = []
  try {
    const server = await site(containers, image)
    const accounts = names.map((name,i) => ({
      name, platform:'openai', type:'oauth',
      credentials:{access_token:randomUUID(),plan_type:i%2 ? 'pro' : 'team'}
    }))
    const result = await server.call('admin/accounts/data','POST',{data:{accounts,proxies:[]}})
    assert.equal(result.account_created,size)
    docker('run','--rm','--network','none','--volumes-from',server.id,'--user','10001:10001',
      'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      '('+seedHistory.toString()+')(process.argv[1])',server.auth.user.id)
    const timings = []
    const list = async (page,filter='') => {
      const start = performance.now()
      const data = await server.call('admin/accounts/profit?sort_by=period_30d_profit&sort_order=desc'
        +'&page_size='+pageSize+'&page='+page+filter,'GET')
      timings.push(Math.round(performance.now()-start))
      return data
    }
    const seen = []
    for (let page=1; page<=Math.ceil(size/pageSize); page++) {
      const data = await list(page)
      assert.equal(data.total,size)
      assert.equal(data.pages,11)
      assert.equal(data.page,page)
      for (const item of data.items) {
        const i = size - seen.length - 1
        assert.equal(item.name,names[i])
        assert.equal(item.period_7d.profit_points,i-2)
        assert.deepEqual(item.period_30d,{revenue_points:i+5,cost_usd:4,profit_points:i+1,requests:3,tokens:9})
        assert.deepEqual(item.lifetime,item.period_30d)
        assert.ok(item.id)
        seen.push(item.id)
      }
    }
    assert.equal(new Set(seen).size,size)
    const filtered = await list(6,'&subscription_tier=team')
    assert.equal(filtered.total,501)
    assert.deepEqual(filtered.items.map(item=>item.name),[names[0]])
    const first = timings.shift()
    const tier = timings.pop()
    const target = seen[0]
    const reads = Array.from({length:4}, () => list(1))
    const start = performance.now()
    const update = server.call('admin/accounts/'+target+'/profit-settings','PUT',{subscription_cost_points:6})
    const [pages,settings] = await Promise.all([Promise.all(reads),update])
    const concurrent = Math.round(performance.now()-start)
    assert.equal(settings.subscription_cost_points,6)
    for (const page of pages) {
      const index = page.items.findIndex(item=>item.id===target)
      assert.ok(index>=0)
      const item = page.items[index]
      if (item.subscription_cost_points===undefined) {
        assert.equal(index,0)
        assert.equal(item.period_30d.profit_points,1001)
      } else {
        assert.equal(item.subscription_cost_points,6)
        assert.equal(item.period_30d.profit_points,999)
        // Pool-0998 ties at 999 and sorts before Pool-1000 by name.
        assert.equal(index,2)
      }
    }
    const final = await list(1)
    assert.equal(final.items[2].id,target)
    assert.equal(final.items[2].period_30d.subscription_cost_points,6)
    assert.equal(final.items[2].period_30d.profit_points,999)
    console.log(JSON.stringify({accounts:size,page_size:pageSize,first_ms:first,
      subsequent_pages_ms:timings.slice(0,10),filtered_last_page_ms:tier,
      four_reads_and_write_ms:concurrent,concurrent_reads_ms:timings.slice(10,14)}))
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
  }
}
run().catch(err=>{console.error(err.message);process.exitCode=1})
