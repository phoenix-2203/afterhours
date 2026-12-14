// ML-DSA-65 guardian for Afterhours standby lines (FIPS 204, empty context).
//
//   node guardian.mjs keygen <seed-file>        -> prints the public key (hex)
//   node guardian.mjs sign <seed-file> <hex>    -> prints the signature (hex)
//
// The 32-byte seed is written with mode 0600; keep it out of git (*.secret).
import { ml_dsa65 } from '@noble/post-quantum/ml-dsa.js';
import { randomBytes } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const hex = (b) => Buffer.from(b).toString('hex');
const [cmd, file, msgHex] = process.argv.slice(2);

if (cmd === 'keygen') {
  const seed = randomBytes(32);
  writeFileSync(file, hex(seed), { mode: 0o600 });
  console.log(hex(ml_dsa65.keygen(seed).publicKey));
} else if (cmd === 'sign') {
  const seed = Buffer.from(readFileSync(file, 'utf8').trim(), 'hex');
  const { secretKey } = ml_dsa65.keygen(seed);
  console.log(hex(ml_dsa65.sign(Buffer.from(msgHex, 'hex'), secretKey)));
} else {
  console.error('usage: guardian.mjs keygen <seed-file> | sign <seed-file> <message-hex>');
  process.exit(2);
}
