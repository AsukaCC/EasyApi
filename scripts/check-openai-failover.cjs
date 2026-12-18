// Synthetic loopback only. The provider shares the disposable gateway's network namespace.
const assert = require('node:assert/strict')
const { randomUUID } = require('node:crypto')
const { site, docker, request } = require('./local-proxy-site.cjs')
const containers = []
const node = 'node@sha256:e9f565d32859f0cbfb52125eafe8be39390f24dac302dc3cdf566e8ba3ab21ee'
const origin = 'http://127.0.0.1:19095'
const mock = `
require('node:http').createServer(async (req, res) => {
  let text = ''
  for await (const chunk of req) text += chunk
  const body = JSON.parse(text || '{}')
  res.setHeader('content-type', 'application/json')
  if (req.url === '/v1/responses/input_tokens') {
    return res.end(JSON.stringify({input_tokens: 17}))
  }
  if (req.url !== '/v1/responses') return res.writeHead(404).end()
  if (Array.isArray(body.input) && body.input.some(row => Array.isArray(row.content) && row.content.some(part => part.type === 'input_image'))) {
    const response = {object:'response',id:'resp_vision',status:'completed',model:body.model,
      output:[{type:'message',id:'msg_vision',role:'assistant',status:'completed',content:[{type:'output_text',text:'description',annotations:[]}]}],
      usage:{input_tokens:10,output_tokens:2,input_tokens_details:{image_tokens:4}}}
    if (body.stream) {
      res.setHeader('content-type','text/event-stream')
      return res.end('data: '+JSON.stringify({type:'response.completed',response})+'\\n\\n')
    }
    return res.end(JSON.stringify(response))
  }
  const delays = {busy:'5', capped:'90', invalid:'synthetic-invalid', far:'604801'}
  if (Object.hasOwn(delays, body.input)) {
    return res.writeHead(529, {'retry-after': delays[body.input]}).end('{}')
  }
  res.end(JSON.stringify({object:'response',id:'resp_privacy',status:'completed',model:body.model,
    output:[],usage:{input_tokens:10,output_tokens:2}}))
}).listen(19095, '127.0.0.1')`
async function run(image) {
  const { id, base, call } = await site(containers, image, ['--volume','/data',
    '-e',`EASYAPI_OPENAI_ORIGIN=${origin}`, '-e','GATEWAY_RETRY_AFTER_MAX_SECONDS=20',
    '-e','EASYAPI_PAID_MESSAGES=1', '-e','RUST_MIN_STACK=33554432'])
  containers.push(docker('run','-d','--read-only','--cap-drop=ALL','--network','container:'+id,node,'node','-e',mock))
  const post = (route, token, body, nonce = randomUUID()) => fetch(base + route, {
    method:'POST', headers:{authorization:'Bearer '+token,'content-type':'application/json','idempotency-key':nonce},
    body:JSON.stringify(body), signal:AbortSignal.timeout(20000)
  })
  const user = {email:'gateway@example.test',password:randomUUID()}
  await call('admin/users','POST',{...user,balance:1,balance_type:'recharge'})
  const member = await request(base,'/api/v1/auth/login','POST',null,user)
  const owned = (route,method,body) => request(base,'/api/v1/'+route,method,member.access_token,body)
  const group = await call('admin/groups','POST',{name:'Retry fixture',rate_multiplier:1,allow_messages_dispatch:true})
  const account = await call('admin/accounts','POST',{name:'Retry',platform:'openai',type:'apikey',concurrency:3,
    group_ids:[group.id],credentials:{api_key:randomUUID(),base_url:origin}})
  const { key } = await owned('keys','POST',{name:'Synthetic request',group_id:group.id})
  const model = 'gpt-4.1-mini'
  const send = (input, nonce) => post('/v1/responses',key,{model,input,max_output_tokens:16},nonce)
  for (const [input, expected] of [['busy','5'],['capped','20'],['invalid',null],['far',null]]) {
    const response = await send(input)
    assert.equal(response.status,503)
    assert.ok(response.headers.get('retry-after') === expected)
    assert.equal((await response.json()).error.type,'upstream_error')
    await call(`admin/accounts/${account.id}/clear-rate-limit`,'POST',{})
    console.log('PASS upstream overload',input)
  }
  const count = () => post('/v1/messages/count_tokens',key,{model,max_tokens:8,messages:[{role:'user',content:'synthetic'}]})
  const updated = await call(`admin/groups/${group.id}`,'PUT',{require_privacy_set:true,allow_messages_dispatch:true})
  assert.equal(updated.require_privacy_set,true)
  assert.equal((await count()).status,503)
  const confirmed = await call('admin/accounts','POST',{name:'Confirmed',platform:'openai',type:'apikey',concurrency:3,
    group_ids:[group.id],credentials:{api_key:randomUUID(),base_url:origin},extra:{privacy_mode:'training_off'}})
  assert.equal(confirmed.extra.privacy_mode,'training_off')
  const free = await count()
  assert.equal(free.status,200)
  assert.equal((await free.json()).input_tokens,17)
  assert.equal((await owned('usage','GET')).total,0)
  console.log('PASS privacy gate and unbilled count')
  const nonce = randomUUID()
  const paid = await send('success',nonce)
  assert.equal(paid.status,200)
  assert.equal((await paid.json()).status,'completed')
  assert.equal((await send('success',nonce)).status,409)
  const usage = await owned('usage','GET')
  assert.equal(usage.total,1)
  assert.equal(usage.items[0].id,paid.headers.get('x-client-request-id'))
  assert.equal(usage.items[0].actual_cost,0.0000072)
  assert.equal((await owned('auth/me','GET')).recharge_balance,0.9999928)
  console.log('PASS paid response, one usage row and replay denied')
  const visionGroup = await call(`admin/groups/${group.id}`,'PUT',{
    allow_image_generation:false,image_count_billing:true,image_price_2k:0.01,require_privacy_set:true
  })
  assert.equal(visionGroup.allow_image_generation,false)
  assert.equal(visionGroup.image_count_billing,false)
  assert.equal(visionGroup.image_price_2k,0.01)
  const visionId = randomUUID()
  const describe = () => post('/v1/chat/completions',key,{model,max_tokens:4,messages:[{role:'user',content:[
    {type:'text',text:'describe'},{type:'image_url',image_url:{url:'data:image/png;base64,YQ=='}}
  ]}]},visionId)
  const vision = await describe()
  assert.equal(vision.status,200)
  assert.equal((await vision.json()).choices[0].message.content,'description')
  assert.equal((await describe()).status,409)
  const after = await owned('usage','GET')
  assert.equal(after.total,2)
  const row = after.items.find(r=>r.id === vision.headers.get('x-client-request-id'))
  assert.equal(row.actual_cost,0.0000072)
  assert.equal((await owned('auth/me','GET')).recharge_balance,0.9999856)
  console.log('PASS vision input charged once with generation disabled and stored image prices')
}
run(process.argv[2]).catch(e => {
  console.error('FAIL isolated gateway check', e.stack?.match(/check-openai-failover.cjs:(\d+)/)?.[1],Number.isInteger(e.actual)?e.actual:e.name)
  process.exitCode=1
}).finally(()=>{for(const id of containers.reverse()) docker('rm','-fv',id)})
