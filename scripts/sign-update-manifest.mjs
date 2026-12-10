import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const eq = a.indexOf('=');
      if (eq !== -1) out[a.slice(2, eq)] = a.slice(eq + 1);
      else if (i + 1 < argv.length && !argv[i + 1].startsWith('--')) out[a.slice(2)] = argv[++i];
      else out[a.slice(2)] = '1';
    }
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));

if (args.keygen) {
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
  const spkiDer = publicKey.export({ type: 'spki', format: 'der' });
  // Ed25519 SPKI DER ends with the 32-byte raw public key.
  const rawPub = spkiDer.subarray(spkiDer.length - 32);
  assert.equal(rawPub.length, 32);
  const result = {
    publicKeyHex: rawPub.toString('hex'),
    privateKeyPem: privateKey.export({ type: 'pkcs8', format: 'pem' }),
  };
  if (args.out) {
    fs.mkdirSync(path.dirname(path.resolve(args.out)), { recursive: true });
    fs.writeFileSync(args.out, JSON.stringify(result, null, 2) + '\n', { mode: 0o600 });
  } else {
    process.stdout.write(JSON.stringify(result, null, 2) + '\n');
  }
  process.exit(0);
}

if (args.sign) {
  assert.ok(args.manifest && args.key, 'Usage: node scripts/sign-update-manifest.mjs --sign --manifest <file.json> --key <private.pem> [--key-id <id>] [--out <signed.json>]');
  const payload = fs.readFileSync(args.manifest);
  JSON.parse(payload.toString('utf8'));
  const privateKey = crypto.createPrivateKey(fs.readFileSync(args.key, 'utf8'));
  const signature = crypto.sign(null, payload, privateKey);
  const envelope = {
    payload: payload.toString('base64'),
    signature: signature.toString('base64'),
    keyId: args['key-id'] || 'fingerbox-release',
  };
  const json = JSON.stringify(envelope, null, 2) + '\n';
  if (args.out) fs.writeFileSync(args.out, json);
  else process.stdout.write(json);
  process.exit(0);
}

if (args.verify) {
  assert.ok(args.envelope && args.pubkey, 'Usage: node scripts/sign-update-manifest.mjs --verify --envelope <signed.json> --pubkey <hex>');
  const env = JSON.parse(fs.readFileSync(args.envelope, 'utf8'));
  const payload = Buffer.from(env.payload, 'base64');
  const signature = Buffer.from(env.signature, 'base64');
  const rawPub = Buffer.from(args.pubkey.trim(), 'hex');
  assert.equal(rawPub.length, 32, 'Expected 32-byte hex Ed25519 public key');
  // ASN.1 SPKI prefix for Ed25519 (RFC 8410)
  const spki = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), rawPub]);
  const publicKey = crypto.createPublicKey({ key: spki, format: 'der', type: 'spki' });
  const ok = crypto.verify(null, payload, publicKey, signature);
  assert.equal(ok, true, 'Signature verification failed');
  console.log('VERIFIED:', JSON.parse(payload.toString('utf8')).version);
  process.exit(0);
}

console.error('Specify --keygen, --sign, or --verify');
process.exit(2);
