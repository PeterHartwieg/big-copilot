#!/usr/bin/env node

import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { readFileSync, realpathSync } from 'node:fs';
import path from 'node:path';
import { selectPython, wranglerBin } from './verify.mjs';

export const ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));

export class DeployStop extends Error {}

function stop(message) {
  throw new DeployStop(message);
}

async function optimizeHosted(root) {
  const { optimizeWeb, checkOptimized } = await import('./optimize_web.mjs');
  const raw = readFileSync(path.join(root, 'web', 'index.html'), 'utf8');
  optimizeWeb(root);
  const stale = checkOptimized(root, raw);
  if (stale.length) stop(`optimized assets differ: ${stale.join(', ')}`);
}

export async function deploy(args = [], {
  root = ROOT, env = process.env, spawn = spawnSync, optimize = optimizeHosted, log = console.log,
} = {}) {
  const buildEnv = { ...env, BA_REQUIRE_WASM_OPT: '1' };
  delete buildEnv.BA_WASM_PATH;
  const run = (cmd, cmdArgs, customEnv) => {
    const shown = [cmd, ...cmdArgs].join(' ');
    log(`> ${shown}`);
    const opts = { cwd: root, stdio: 'inherit' };
    if (customEnv) opts.env = customEnv;
    const result = spawn(cmd, cmdArgs, opts);
    if (result.error) stop(`${shown}: ${result.error.message}`);
    return result.status;
  };
  const output = (cmd, cmdArgs) => {
    const result = spawn(cmd, cmdArgs, { cwd: root, encoding: 'utf8' });
    if (result.error) stop(`${cmd} ${cmdArgs.join(' ')}: ${result.error.message}`);
    if (result.status !== 0) stop(`${cmd} ${cmdArgs.join(' ')} failed:\n${result.stderr}`);
    return result.stdout;
  };
  const dirty = () => output('git', ['status', '--porcelain']).split('\n').filter(Boolean);
  const python = () => {
    try { return selectPython(env, spawn); } catch (err) { stop(err.message); }
  };

  let changed = dirty();
  if (changed.length) stop(`the working tree is not clean; commit or stash first:\n${changed.join('\n')}`);

  if (run('git', ['fetch', 'origin']) !== 0) stop('git fetch origin failed');
  if (run('git', ['merge-base', '--is-ancestor', 'origin/main', 'HEAD']) !== 0) {
    stop('origin/main is not an ancestor of HEAD; merge or check out an up-to-date main first');
  }

  const py = python();
  if (run(py, ['build_web.py', '--assemble'], buildEnv) !== 0) stop('python build_web.py --assemble failed');
  changed = dirty();
  if (changed.length) {
    stop('assembling changed committed files, so main is stale; rebuild and commit these first:\n'
      + changed.join('\n'));
  }
  if (run(py, ['build_web.py', '--check'], buildEnv) !== 0) stop('python build_web.py --check reports stale files');

  let wrangler;
  try { wrangler = wranglerBin(root); } catch (err) { stop(err.message); }

  const interrupted = () => {};
  process.on('SIGINT', interrupted);
  try {
    try {
      await optimize(root);
    } catch (err) {
      if (err instanceof DeployStop) throw err;
      stop(`page optimization failed: ${err.message}; ensure dependencies are installed with npm ci`);
    }
    return run(process.execPath, [wrangler, 'deploy', '--config', 'wrangler.jsonc', ...args]) ?? 1;
  } finally {
    let restored = false;
    try { restored = run(py, ['build_web.py', '--assemble'], buildEnv) === 0; } catch (err) { console.error(err.message); }
    if (!restored) {
      console.error('deploy: re-assembling the readable page failed; web/ still holds the minified page, '
        + 'so run python build_web.py --assemble before --check or the tests');
    }
    process.off('SIGINT', interrupted);
  }
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = await deploy(process.argv.slice(2));
  } catch (err) {
    if (!(err instanceof DeployStop)) throw err;
    console.error(`deploy stopped: ${err.message}`);
    process.exitCode = 1;
  }
}
