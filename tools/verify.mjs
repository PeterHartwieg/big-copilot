#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, existsSync, realpathSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';
import { createRequire } from 'node:module';

export const ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
export const NODE_CONCURRENCY = 2;
export const SHARD_REPORTERS = ['--test-reporter=spec', '--test-reporter-destination=stdout',
  `--test-reporter=${pathToFileURL(path.join(ROOT, 'tools', 'shard_times.mjs')).href}`, '--test-reporter-destination=stdout'];
export const OPTIMIZED_NODE_SUITES = ['release'].map(name => path.join('tests', `${name}.test.cjs`));

export function selectPython(env = process.env, spawn = spawnSync) {
  const explicit = Object.hasOwn(env, 'PYTHON');
  const candidates = explicit ? [env.PYTHON] : ['python3', 'python', 'py'];
  for (const command of candidates) {
    if (!command) break;
    const probe = spawn(command, ['-c', 'import sys; print(sys.executable)'], { encoding: 'utf8', env });
    if (!probe.error && probe.status === 0 && probe.stdout?.trim()) return probe.stdout.trim();
  }
  throw new Error(explicit
    ? `PYTHON override is invalid: ${env.PYTHON || '(empty)'}; set it to a Python executable path`
    : 'no Python found; install Python 3 or set PYTHON to its executable path');
}

function packageBin(root, name, label) {
  const require = createRequire(path.join(root, 'package.json'));
  try {
    const manifest = require.resolve(`${name}/package.json`);
    const bin = require(manifest).bin;
    const file = path.resolve(path.dirname(manifest), typeof bin === 'string' ? bin : bin[name]);
    if (!existsSync(file)) throw new Error('missing executable');
    return file;
  } catch {
    throw new Error(`${label} is missing; run npm ci or point NODE_PATH at the checkout containing node_modules`);
  }
}

export const wranglerBin = (root = ROOT) => packageBin(root, 'wrangler', 'Wrangler');
export const eslintBin = (root = ROOT) => packageBin(root, 'eslint', 'ESLint');

export const RUFF_VERSION = '0.16.10';

export function ruffCommand(root, env, python, spawn = spawnSync, log = console.log) {
  const probe = (command, args) => {
    const result = spawn(command, [...args, '--version'], { cwd: root, encoding: 'utf8', env });
    return !result.error && result.status === 0 ? String(result.stdout || '').trim() : null;
  };
  let found = probe('ruff', []), command = ['ruff', []];
  if (found === null) {
    try { python ??= selectPython(env, spawn); } catch { python = null; }
    if (python) { found = probe(python, ['-m', 'ruff']); command = [python, ['-m', 'ruff']]; }
  }
  if (found === null) throw new Error(`install ruff: pip install ruff==${RUFF_VERSION} (or put ruff on PATH)`);
  if (!found.includes(RUFF_VERSION)) log(`note: ${found || 'ruff'} found; CI runs ruff ${RUFF_VERSION}`);
  return command;
}

export function nodeFiles(root, requested = []) {
  const files = readdirSync(path.join(root, 'tests')).filter(name => name.endsWith('.test.cjs')).sort();
  if (!requested.length) return files.map(name => `tests/${name}`);
  return [...new Set(requested.flatMap(file => {
    const relative = path.relative(root, path.resolve(root, file));
    const name = path.basename(relative);
    const pattern = new RegExp('^' + name.split('*').map(part => part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('.*') + '$');
    const matches = path.dirname(relative) === 'tests' ? files.filter(candidate => pattern.test(candidate)) : [];
    if (!matches.length) throw new Error(`unknown Node suite: ${file}; use tests/<name>.test.cjs`);
    return matches.map(match => `tests/${match}`);
  }))];
}

const byName = (a, b) => a < b ? -1 : a > b ? 1 : 0;

export function laneSeconds(files, weight, slots = 1) {
  const workers = Array(slots).fill(0);
  for (const file of [...files].sort(byName)) {
    let free = 0;
    for (let i = 1; i < slots; i++) if (workers[i] < workers[free]) free = i;
    workers[free] += weight(file);
  }
  return Math.max(...workers);
}

export function weightOf(files, weights) {
  const known = files.map(file => weights[file]).filter(value => Number.isFinite(value) && value > 0).sort((a, b) => a - b);
  const middle = Math.floor(known.length / 2);
  const fallback = known.length ? (known.length % 2 ? known[middle] : (known[middle - 1] + known[middle]) / 2) : 1;
  return file => Number.isFinite(weights[file]) && weights[file] > 0 ? weights[file] : fallback;
}

export function assignShards(files, weights, total, slots = 1) {
  if (!Number.isSafeInteger(total) || total < 1) throw new Error('invalid shard total');
  if (!Number.isSafeInteger(slots) || slots < 1) throw new Error('invalid shard slots');
  const weight = weightOf(files, weights);
  const lanes = Array.from({ length: total }, () => []);
  const sums = Array(total).fill(0);
  for (const file of [...new Set(files)].sort((a, b) => weight(b) - weight(a) || byName(a, b))) {
    let best = 0, bestSeconds = Infinity;
    for (let i = 0; i < total; i++) {
      const seconds = laneSeconds([...lanes[i], file], weight, slots);
      if (seconds < bestSeconds || (seconds === bestSeconds && sums[i] < sums[best])) { best = i; bestSeconds = seconds; }
    }
    lanes[best].push(file);
    sums[best] += weight(file);
  }
  return lanes.map(lane => lane.sort(byName));
}

export function shardWeights(root = ROOT) {
  return JSON.parse(readFileSync(path.join(root, 'tests', 'shard-weights.json'), 'utf8'));
}

export function pythonModules(root, python, env, spawn = spawnSync) {
  const result = spawn(python, ['tools/python_shard.py', '--list'], { cwd: root, env, encoding: 'utf8' });
  if (result.error || result.status !== 0) throw new Error(`Python discovery failed: ${result.error?.message || result.stderr || result.signal || result.status}`);
  return JSON.parse(result.stdout);
}

export function verify(args = [], { root = ROOT, env = process.env, spawn = spawnSync, log = console.log } = {}) {
  const [stage = 'all', ...focused] = args;
  if (!['all', 'assemble', 'lint', 'python', 'node', 'optimized', 'worker', 'check'].includes(stage)) throw new Error(`unknown stage: ${stage}`);
  if (focused.length && !['node', 'python'].includes(stage)) throw new Error(`${stage} does not accept extra arguments`);
  let shard;
  if (['node', 'python'].includes(stage) && focused[0]?.startsWith('--shard')) {
    const match = /^--shard=([1-9]\d*)\/([1-9]\d*)$/.exec(focused.shift());
    if (!match || !Number.isSafeInteger(Number(match[1])) || !Number.isSafeInteger(Number(match[2])) || Number(match[1]) > Number(match[2])) {
      throw new Error(`invalid ${stage} shard; use --shard=index/total with 1 <= index <= total`);
    }
    if (focused.length) throw new Error('sharding runs the full suite list; do not combine it with focused suites');
    shard = { index: Number(match[1]) - 1, total: Number(match[2]) };
  }
  const python = ['worker', 'lint'].includes(stage) ? null : selectPython(env, spawn);
  const childEnv = python ? { ...env, PYTHON: python } : { ...env };
  const run = (command, commandArgs, envOverrides = {}) => {
    log(`> ${JSON.stringify([command, ...commandArgs])}`);
    const result = spawn(command, commandArgs, { cwd: root, env: { ...childEnv, ...envOverrides }, stdio: 'inherit' });
    if (result.error) throw new Error(`${command}: ${result.error.message}`);
    if (result.signal) throw new Error(`${command} stopped by ${result.signal}`);
    return result.status ?? 1;
  };
  let files = ['all', 'node'].includes(stage) ? nodeFiles(root, focused) : [];
  let modules;
  let assembled = false;
  if (shard) {
    const weights = shardWeights(root);
    if (stage === 'python') {
      const status = run(python, ['build_web.py', '--assemble']);
      if (status !== 0) return status;
      assembled = true;
    }
    const suites = stage === 'node' ? files : pythonModules(root, python, childEnv, spawn);
    const selected = assignShards(suites, weights[stage] || {}, shard.total, stage === 'node' ? NODE_CONCURRENCY : 1)[shard.index];
    if (!selected.length) throw new Error(`${stage} shard is empty; use no more lanes than discovered suites`);
    log(`${stage} shard ${shard.index + 1}/${shard.total}: ${selected.join(', ')}`);
    if (stage === 'node') files = selected; else modules = selected;
  }
  const commands = [];
  if (!assembled && ['all', 'assemble', 'python', 'node', 'optimized'].includes(stage)) commands.push([python, ['build_web.py', '--assemble']]);
  if (['all', 'lint'].includes(stage)) {
    commands.push(() => { const [command, prefix] = ruffCommand(root, childEnv, python, spawn, log); return [command, [...prefix, 'check', '.']]; });
    commands.push([process.execPath, [eslintBin(root), '.', '--max-warnings=0']]);
    commands.push([process.execPath, [path.join(root, 'tools', 'comment_check.mjs')]]);
    commands.push([process.execPath, [path.join(root, 'tools', 'md_ban.mjs')]]);
  }
  if (['all', 'python'].includes(stage)) commands.push([python, modules
    ? ['tools/python_shard.py', ...modules]
    : ['-m', 'unittest', ...(focused.length ? focused : ['discover', '-s', 'tests'])]]);
  if (['all', 'node'].includes(stage)) commands.push([process.execPath, ['--test', `--test-concurrency=${NODE_CONCURRENCY}`, ...(shard ? SHARD_REPORTERS : []), ...files]]);
  let optimizedAt = -1, restoreAt = -1;
  if (['all', 'optimized'].includes(stage)) {
    optimizedAt = commands.length;
    commands.push([process.execPath, [path.join(root, 'tools', 'optimize_web.mjs')]]);
    commands.push([process.execPath, [path.join(root, 'tools', 'optimize_web.mjs'), '--check']]);
    commands.push([process.execPath, ['--test', `--test-concurrency=${NODE_CONCURRENCY}`, ...OPTIMIZED_NODE_SUITES], { BOARD_TARGET: 'web' }]);
  }
  if (['all', 'optimized'].includes(stage)) {
    restoreAt = commands.length;
    commands.push([python, ['build_web.py', '--assemble']]);
  }
  if (['all', 'worker'].includes(stage)) commands.push([process.execPath, [wranglerBin(root), 'deploy', '--dry-run']]);
  if (['all', 'check'].includes(stage)) commands.push([python, ['build_web.py', '--check']]);
  let next = 0;
  try {
    for (; next < commands.length; next++) {
      const command = commands[next];
      const status = run(...(typeof command === 'function' ? command() : command));
      if (status !== 0) return status;
    }
    return 0;
  } finally {
    if (next >= optimizedAt && next < restoreAt) {
      let failure = null;
      try {
        if (run(...commands[restoreAt]) !== 0) failure = 'failed';
      } catch (error) {
        failure = error.message;
      }
      if (failure) log(`re-assembling the readable page failed (${failure}); run python build_web.py --assemble before --check or the tests`);
    }
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { process.exitCode = verify(process.argv.slice(2)); }
  catch (error) { console.error(`verification stopped: ${error.message}`); process.exitCode = 1; }
}
