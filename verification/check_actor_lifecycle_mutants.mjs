// Actual reference implementation mutations, not guest/runtime mutations.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, writeFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';
const path = process.argv[2];
assert.equal(process.argv.length, 3);
const raw = readFileSync(path);
const oid = createHash('sha1').update(`blob ${raw.length}\0`).update(raw).digest('hex');
assert.equal(oid, 'a4d2d665ec7349259f996c500fb5acb29062f7ba');
const src = raw.toString('utf8');
const run = file => spawnSync(process.execPath, [file, '--self-test'], {encoding:'utf8', timeout:30000});
const baseline = run(path);
assert.ifError(baseline.error);
assert.equal(baseline.status, 0, baseline.stderr);
const report = JSON.parse(baseline.stdout);
assert.deepEqual([report.positive, report.interleavings, report.mutations], [9,3432,20]);
assert.deepEqual([report.capacityOneAccepted, report.capacityOneRejected, report.orderedGenerationAccepted, report.orderedGenerationRejected], [2,3430,1,3431]);
const mutants = [
  ['operation type', 'typeof e.op === "string" && ', '', 'array_operation'],
  ['claim epoch', 'e.epoch===r.epoch+1', 'true', 'stale_claim'],
  ['retire owner', 'require(r.closed && owner(), "execution retirement denied")', 'require(r.closed, "execution retirement denied")', 'wrong_carrier'],
  ['release pin guard', 'r.running===null && r.pins.size===0 && !r.releasing', 'r.running===null && !r.releasing', 'missing_unpin'],
  ['release end backing guard', 'require(r.releasing && r.parts.size===0, "physical backing still owned")', 'require(r.releasing, "physical backing still owned")', 'missing_free'],
  ['event shape', 'require(Object.keys(e).length === keys.length && keys.every(k => Object.hasOwn(e,k)), "event schema mismatch")', 'require(true, "event schema mismatch")', 'unknown_field'],
];
const dir = mkdtempSync(join(tmpdir(), 'atto-lifecycle-mutants-'));
try {
  for (const [name, from, to, witness] of mutants) {
    assert.equal(src.split(from).length, 2, `nonunique anchor: ${name}`);
    const file = join(dir, 'mutant.mjs');
    writeFileSync(file, src.replace(from, to));
    const result = run(file);
    assert.ifError(result.error);
    assert.equal(result.status, 1, `${name}: mutant survived or failed unexpectedly`);
    assert.ok(result.stderr.includes(`undetected mutation ${witness}`) || result.stderr.includes(`wrong rejection for ${witness}:`), `${name}: unexpected witness: ${result.stderr}`);
    console.log(`detected ${name}: ${witness}`);
  }
} finally { rmSync(dir, {recursive:true, force:true}); }
console.log(`${mutants.length}/${mutants.length} actual checker mutations detected`);
