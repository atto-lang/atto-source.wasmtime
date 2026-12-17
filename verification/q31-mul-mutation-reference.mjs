// Abstract arithmetic proof mutation gate; not native execution or compiler refinement.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
const cases = [
  { path: 'formal/dynamic-mul-sign.smt2', sha: '1e69a89155864c369d2f63db648f076c0fbdfcaf', unsat: 3, sat: 2, mutants: [
    ['ignore-rhs-sign', '(neg (bvxor a b))', '(neg a)', 0],
    ['identity-magnitude', '(ite (neg x) (bvneg x) x)', 'x', 2],
  ] },
  { path: 'formal/q31-finish-order.smt2', sha: 'f9ff4aa6e1d244138da5ba471ea9c22ffe519a9f', unsat: 6, sat: 4, mutants: [
    ['floor-instead-of-truncate', '(+ h (ite (and (< h 0) (> r 0)) 1 0))', 'h', 5],
    ['zero-positive-saturation', '(ite (> q max32) max32 q)', '(ite (> q max32) 0 q)', 0],
  ] },
];
let statuses = 0, detected = 0;
function solve(model, count) {
  const p = spawnSync('z3', ['-in', '-smt2'], { input: model, encoding: 'utf8', timeout: 60000, maxBuffer: 1024 * 1024 });
  assert.ifError(p.error);
  assert.equal(p.status, 0, p.stderr);
  assert.equal(p.signal, null);
  assert.equal(p.stderr, '');
  const out = p.stdout.trim().split(/\r?\n/);
  assert.equal(out.length, count);
  assert(out.every(x => x === 'sat' || x === 'unsat'));
  statuses += out.length;
  return out;
}
for (const c of cases) {
  const bytes = readFileSync(c.path);
  const sha = createHash('sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
  assert.equal(sha, c.sha);
  const model = bytes.toString('utf8');
  const expected = [...Array(c.unsat).fill('unsat'), ...Array(c.sat).fill('sat')];
  assert.deepEqual(solve(model, expected.length), expected);
  for (const [name, before, after, query] of c.mutants) {
    assert.equal(model.split(before).length, 2, name);
    assert.equal(expected[query], 'unsat', name);
    const out = solve(model.replace(before, after), expected.length);
    assert.equal(out[query], 'sat', name);
    detected++;
    console.log(`MUTANT_DETECTED ${name} query=${query + 1}`);
  }
}
assert.deepEqual([statuses, detected], [45, 4]);
console.log('ARITHMETIC_MUTATION_REFERENCE_PASS statuses=45 mutants=4 ABSTRACT_ONLY');
