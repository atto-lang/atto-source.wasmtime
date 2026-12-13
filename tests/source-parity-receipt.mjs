import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {writeFileSync} from 'node:fs';
import {join} from 'node:path';

export const sourceCases = Object.freeze(['scalar_direct','scalar_wrappers','scalar_signed','scalar_overflow']);
const sha = /^[0-9a-f]{64}$/;
const commit = /^[0-9a-f]{40}$/;
export const digest = bytes => createHash('sha256').update(bytes).digest('hex');

// This is a local cross-test identity receipt, not a deployment signature.
export function encodeReceipt(producer, rows) {
  assert(commit.test(producer),'exact producer commit required');
  assert.equal(rows.length,sourceCases.length);
  const lines = [`atto-source-parity-v1 ${producer}`];
  for (const [i,r] of rows.entries()) {
    assert.equal(r.case,sourceCases[i],'unexpected or reordered case');
    for (const key of ['source_sha256','wasm_sha256','esm_sha256']) assert(sha.test(r[key]),key);
    lines.push([r.case,r.source_sha256,r.wasm_sha256,r.esm_sha256].join(' '));
  }
  return lines.join('\n')+'\n';
}
export function publishReceipt(dir,producer,rows) {
  // Exclusive creation after every expected compile/execute/rejection passed.
  // Never overwrite an earlier run's evidence.
  writeFileSync(join(dir,'source-parity-v1.txt'),encodeReceipt(producer,rows),{flag:'wx',mode:0o600});
}
