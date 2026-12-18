// Local Docker only. RSA material is synthetic, generated in memory and never logged.
const assert = require('node:assert/strict')
const { generateKeyPairSync, randomBytes } = require('node:crypto')
const { site, docker, address, request } = require('./local-proxy-site.cjs')
const containers = []

async function run(image) {
  const { id, base, auth, admin } = await site(containers, image)
  const path = '/api/v1/admin/payment/providers'
  const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 })
  const secret = randomBytes(16).toString('hex')
  const privateDer = privateKey.export({ type: 'pkcs8', format: 'der' }).toString('base64')
  const publicDer = publicKey.export({ type: 'spki', format: 'der' }).toString('base64')
  const config = { appId: 'app', mchId: 'merchant', apiV3Key: secret, certSerial: 'serial', publicKeyId: 'test', privateKey: privateDer, publicKey: publicDer }
  const body = { provider_key: 'wxpay', name: 'Synthetic payment', enabled: true, supported_types: ['wxpay'], config }
  function checkMasked(result) {
    const text = JSON.stringify(result)
    for (const value of [secret, privateDer.slice(0, 64), publicDer.slice(0, 64)]) {
      if (text.includes(value)) throw new Error('unmasked provider material')
    }
  }
  for (const patch of [{ privateKey: 'invalid' }, { publicKey: 'invalid' }, { privateKey: publicDer }, { publicKey: privateDer }, { apiV3Key: 'short' }]) {
    await request(base, path, 'POST', auth.access_token, { ...body, config: { ...config, ...patch } }, 400)
  }
  console.log('PASS malformed credentials rejected')
  const result = await request(base, path, 'POST', auth.access_token, body, 201)
  checkMasked(result)
  const item = path + '/' + result.id
  const pem = { privateKey: privateKey.export({ type: 'pkcs8', format: 'pem' }), publicKey: publicKey.export({ type: 'spki', format: 'pem' }) }
  checkMasked(await request(base, item, 'PUT', auth.access_token, { config: pem, enabled: true }))
  console.log('PASS DER create and PEM update masked')
  docker('restart', id)
  const restarted = await address(id)
  const login = await request(restarted, '/api/v1/auth/login', 'POST', null, admin)
  const compliance = await request(restarted, '/api/v1/admin/compliance', 'GET', login.access_token)
  await request(restarted, '/api/v1/admin/compliance/accept', 'POST', login.access_token, { phrase: compliance.ack_phrase_en })
  for (const enabled of [false, true]) {
    const updated = await request(restarted, item, 'PUT', login.access_token, { enabled, config: { privateKey: '', publicKey: '', apiV3Key: '' } })
    checkMasked(updated)
    assert.equal(updated.enabled, enabled ? true : undefined)
    const channels = await request(restarted, path, 'GET', login.access_token)
    checkMasked(channels)
    assert.equal(channels.find(row => row.id === result.id)?.enabled, enabled)
  }
  console.log('PASS masked credentials reused after restart')
}
run(process.argv[2]).catch(error => {
  console.error('FAIL local payment credential checks', error.stack?.match(/check-wxpay-keys.cjs:(\d+)/)?.[1], Number.isInteger(error.actual) ? error.actual : error.name)
  process.exitCode = 1
}).finally(() => { for (const id of containers) docker('rm', '-fv', id) })
