const { createHash, generateKeyPairSync, sign } = require('node:crypto')
const { readFileSync } = require('node:fs')

// Material exists only for this synthetic migration run, passed over private pipes.
const input = JSON.parse(readFileSync(0, 'utf8'))
if (input.operation === 'generate') {
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' })
  const jwk = publicKey.export({ format: 'jwk' })
  // COSE EC2 / ES256 with P-256 affine coordinates (RFC 9053).
  const cose = Buffer.concat([Buffer.from('a5010203262001215820', 'hex'),
    Buffer.from(jwk.x, 'base64url'), Buffer.from('225820', 'hex'), Buffer.from(jwk.y, 'base64url')])
  process.stdout.write(JSON.stringify({ key: privateKey.export({ format: 'pem', type: 'pkcs8' }), cose: cose.toString('base64') }))
} else if (input.operation === 'sign') {
  const hash = value => createHash('sha256').update(value).digest()
  const client = Buffer.from(JSON.stringify({ type: 'webauthn.get', origin: 'http://localhost', challenge: input.challenge }))
  const auth = Buffer.alloc(37)
  hash('localhost').copy(auth)
  auth[32] = 0x1d // UP, UV, BE and BS
  auth.writeUInt32BE(input.counter, 33)
  const signature = sign('sha256', Buffer.concat([auth, hash(client)]), input.key)
  const id = Buffer.from(input.id, 'hex').toString('base64url')
  process.stdout.write(JSON.stringify({ type: 'public-key', id, rawId: id, clientExtensionResults: {},
    response: { authenticatorData: auth.toString('base64url'), clientDataJSON: client.toString('base64url'),
      signature: signature.toString('base64url'), userHandle: Buffer.from(input.handle, 'hex').toString('base64url') } }))
} else {
  throw new Error('unknown fixture operation')
}
