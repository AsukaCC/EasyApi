const assert = require('node:assert/strict')
const {randomUUID} = require('node:crypto')
const {address,docker,request,site,start} = require('./local-proxy-site.cjs')

async function run() {
  const [previous,candidate] = process.argv.slice(2)
  assert.ok(previous && candidate, 'provide the 0090 and candidate image tags')
  const containers = []
  const volume = docker('volume','create','easyapi-profit-detail-'+randomUUID())
  const mount = ['--volume',volume+':/data']
  try {
    const old = await site(containers,previous,mount)
    await old.call('admin/accounts/data','POST',{data:{proxies:[],accounts:[{
      name:'Detail fixture',platform:'openai',type:'oauth',credentials:{access_token:randomUUID()}
    }]}})
    const [account] = (await old.call('admin/accounts','GET')).items
    const path = 'admin/accounts/'+account.id+'/profit'
    await old.call(path+'-settings','PUT',{subscription_cost_points:25.5})
    docker('stop',old.id)
    const server = start(containers,candidate,mount)
    let base = await address(server)
    const db = (sql,...args) => docker('run','--rm','--network','none','--user','10001:10001',
      ...mount,'node:22-bookworm-slim','node','--disable-warning=ExperimentalWarning','-e',
      "const db=new(require('node:sqlite').DatabaseSync)('/data/easyapi.sqlite');db.prepare(process.argv[1]).run(...process.argv.slice(2))",sql,...args)
    db("INSERT INTO personal_keys(id,user_id,name,policy,deleted_at,created_at,updated_at) VALUES('k',?,'fixture','{}','then','then','then')",old.auth.user.id)
    db("UPDATE upstream_account_data SET created_at='2024-01-01T00:00:00Z' WHERE account_id=?",account.id)
    const insert = (id,baseCost,actual,rate,when) => db(
      "INSERT INTO message_calls(id,user_id,key_id,account_id,request_tag,payload_tag,explicit_id,model,rate_e8,account_rate_e4,meter_total,meter_windows,timezone,estimate,created_us,state,measured_us,input_tokens,output_tokens,base_cost,actual_cost) VALUES(?,?,'k',?,randomblob(32),zeroblob(32),1,'fixture',100000000,?,1,0,'UTC','0',1,'settled',unixepoch('now',?)*1000000,2,1,?,?)",
      id,old.auth.user.id,account.id,rate,when,baseCost,actual)
    insert('first','8.00000000','3.00000000','5000','+0 days')
    insert('second','0.00000001','0.00000000','50','+0 days')
    const read = () => request(base,'/api/v1/'+path,'GET',old.auth.access_token)
    const both = await read()
    assert.equal(both.today.requests,2)
    assert.equal(both.today.cost_usd,4.0000000001)
    assert.equal(both.today.profit_points,-1.0000000001)
    assert.equal(both.period_30d.profit_points,-22.5)
    db("DELETE FROM message_calls WHERE id='first'")
    const partial = await read()
    assert.deepEqual(partial.today,{requests:1,tokens:3,revenue_points:0,cost_usd:1e-10,profit_points:-1e-10})
    db("DELETE FROM message_calls WHERE id='second'")
    docker('restart',server)
    base = await address(server)
    assert.deepEqual((await read()).lifetime,partial.lifetime)
    console.log('Passed 0090 upgrade, independent rounding, partial cleanup and durable profit detail')
  } finally {
    for (const id of containers.reverse()) docker('rm','-fv',id)
    docker('volume','rm',volume)
  }
}
run().catch(err=>{console.error(err.message);process.exitCode=1})
