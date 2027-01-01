// node run.mjs ATTOC BUILDER RUNNER SOURCE
// Compiles one Atto program with the Rust compiler, precompiles the unmodified
// Wasm, runs it in the development runner and exits with the value of main.
// 1: the compiler refused the program. 125: it compiled but did not finish.
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, realpathSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const [attoc, builder, runner, source] = process.argv.slice(2);
if (!source) throw new Error('usage: run.mjs ATTOC BUILDER RUNNER SOURCE');
const run = (bin, args) => spawnSync(bin, args, {encoding: 'utf8', timeout: 50000});
const stop = (code, step, result) => {
  process.stderr.write(`${step}: ${result.error ?? ''}${result.stdout ?? ''}${result.stderr ?? ''}\n`);
  return code;
};

function main(dir) {
  const wasm = join(dir, 'guest.wasm'), aot = join(dir, 'guest.cwasm');
  const compiled = run(attoc, [source, '-o', wasm]);
  if (compiled.status !== 0) return stop(compiled.status === null ? 125 : 1, 'compile', compiled);
  const pin = createHash('sha256').update(readFileSync(wasm)).digest('hex');
  const built = run(builder, [wasm, pin, aot]);
  const native = built.stdout?.match(/^aot_sha256=([a-f0-9]{64})$/m)?.[1];
  if (built.status !== 0 || !native) return stop(125, 'precompile', built);
  const ran = run(runner, [aot, native]);
  const value = ran.stdout?.trim();
  if (ran.status !== 0 || !/^\d{1,2}$/.test(value)) return stop(125, 'run', ran);
  return Number(value);
}

const dir = realpathSync(mkdtempSync(join(tmpdir(), 'atto-rust-guest-')));
try { process.exitCode = main(dir); } finally { rmSync(dir, {recursive: true, force: true}); }
