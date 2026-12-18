// Synthetic loopback provider and client for smoke-realtime.py --turns --mapped-rates.
const assert = require('node:assert/strict')
const { once } = require('node:events')
const args = JSON.parse(require('node:fs').readFileSync(0, 'utf8'))
const primary = 'gpt-4.1-mini'
const dated = primary + '-2025-04-14'
async function provider() {
  const { WebSocketServer } = require('/ws')
  const server = require('node:http').createServer()
  const socket = new WebSocketServer({ server, path: '/v1/responses' })
  let count = 0
  function shutdown() {
    if (count !== 4) return
    server.close()
    // The gateway pools upstream sockets after the downstream client closes.
    for (const peer of socket.clients) peer.terminate()
    socket.close()
    server.closeAllConnections()
  }
  function result(body) {
    assert.equal(body.model, body.input === 'reset' ? dated : primary)
    count++
    return { id: 'resp_' + count, object: 'response', model: body.model, status: 'completed', output: [],
      usage: { input_tokens: 100, output_tokens: 10, total_tokens: 110 } }
  }
  server.on('request', async (request, response) => {
    assert.ok(request.headers.authorization === 'Bearer ' + args.secret)
    let payload = ''
    for await (const chunk of request) payload += chunk
    const body = result(JSON.parse(payload))
    response.writeHead(200, { 'content-type': 'application/json', connection: 'close' })
    response.end(JSON.stringify(body), shutdown)
  })
  socket.on('connection', (ws, request) => {
    assert.ok(request.headers.authorization === 'Bearer ' + args.secret)
    ws.on('message', bytes => {
      const response = result(JSON.parse(bytes))
      ws.send(JSON.stringify({ type: 'response.completed', response }), shutdown)
    })
  })
  server.listen(19095,'127.0.0.1')
  await once(server,'listening')
  process.stdout.write('READY\n')
}
async function exercise() {
  const { base, key, publicModel, wsPath } = args
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  const WS = require(wsPath)
  const ws = new WS(base.replace('http:', 'ws:') + '/v1/responses', {headers: {'x-api-key':key}})
  await once(ws, 'open')
  try {
    for (const input of ['first', 'follow', 'reset']) {
      const model = input === 'reset' ? 'legacy-reset' : publicModel
      ws.send(JSON.stringify({type:'response.create', model, input, event_id:input, max_output_tokens:16}))
      const [bytes] = await once(ws,'message',{signal:AbortSignal.timeout(15000)})
      const frame = JSON.parse(bytes)
      assert.equal(frame.type,'response.completed',input + ' status ' + frame.status)
      assert.equal(frame.response.model,model)
    }
  } finally { ws.close() }
  const reply = await fetch(base + '/v1/responses', {method:'POST',headers:{'x-api-key':key,'content-type':'application/json'},
    body:JSON.stringify({model:publicModel,input:'http',max_output_tokens:16,stream:false}),signal:AbortSignal.timeout(20000)})
  const body = await reply.json()
  assert.equal(reply.status,200,'HTTP ' + reply.status + ' ' + body.error?.type)
  assert.equal(body.model,publicModel)
  console.log('EXERCISED')
}
;(process.argv[2] === 'provider' ? provider() : exercise()).catch(e => {console.error(e.message);process.exitCode=1})
