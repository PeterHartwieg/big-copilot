import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

export const ROOT = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
export const LABEL = 'docs-approved';
export const LOCAL_BASE = 'origin/main';

export const isMarkdown = file => /\.mdx?$/i.test(file);

export function parseNameStatus(text) {
  const parts = text.split('\0');
  const entries = [];
  for (let i = 0; i < parts.length && parts[i];) {
    const status = parts[i++][0];
    if (status === 'R' || status === 'C') entries.push({ status, from: parts[i++], path: parts[i++] });
    else entries.push({ status, path: parts[i++] });
  }
  return entries;
}

export function newMarkdown(entries) {
  return entries.filter(({ status, from, path: file }) => {
    if (!isMarkdown(file)) return false;
    if (status === 'A' || status === 'C') return true;
    if (status === 'R') return !isMarkdown(from);
    return false;
  });
}

export function check(entries, labels = []) {
  const added = newMarkdown(entries);
  if (!added.length) return { ok: true, added, lines: [] };
  if (labels.includes(LABEL)) {
    return { ok: true, added, lines: added.map(e => `notice: ${e.path} is a new markdown file; the ${LABEL} label allows it`) };
  }
  const lines = [
    `markdown ban: this branch adds ${added.length} new markdown file${added.length === 1 ? '' : 's'}.`,
    ...added.map(e => `  ${e.path}${e.from ? ` (${e.status === 'R' ? 'renamed' : 'copied'} from ${e.from})` : ''}`),
    'Put status, plans and reviews in the PR description or the issue instead.',
    `Only Peter allows a new markdown file, by adding the ${LABEL} label to the pull request.`,
  ];
  return { ok: false, added, lines };
}

function git(root, args) {
  return spawnSync('git', args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });
}

export function changes(root, base, head = 'HEAD') {
  const result = git(root, ['diff', '--name-status', '-z', '-M100%', '--no-ext-diff', base, head, '--']);
  if (result.error || result.status !== 0) throw new Error(`git diff ${base} ${head} failed: ${result.error?.message || result.stderr.trim()}`);
  return parseNameStatus(result.stdout);
}

export function localBase(root) {
  if (git(root, ['rev-parse', '--verify', '--quiet', `${LOCAL_BASE}^{commit}`]).status !== 0) return null;
  const result = git(root, ['merge-base', LOCAL_BASE, 'HEAD']);
  return result.status === 0 ? result.stdout.trim() : null;
}

export function eventLabels(file) {
  const event = JSON.parse(readFileSync(file, 'utf8'));
  return (event.pull_request?.labels || []).map(label => label.name);
}

export function parseArgs(args) {
  const options = {};
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === '--base' || arg === '--event') {
      if (i + 1 >= args.length) throw new Error(`${arg} needs a value`);
      options[arg.slice(2)] = args[++i];
    } else throw new Error(`unknown argument: ${arg}`);
  }
  return options;
}

export function main(args = process.argv.slice(2), { root = ROOT, log = console.log } = {}) {
  const options = parseArgs(args);
  let base = options.base;
  if (!base) {
    base = localBase(root);
    if (!base) {
      log(`notice: markdown ban skipped; ${LOCAL_BASE} or its merge base with HEAD is not available here`);
      return 0;
    }
  }
  const labels = options.event ? eventLabels(options.event) : [];
  const result = check(changes(root, base), labels);
  for (const line of result.lines) log(line);
  return result.ok ? 0 : 1;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { process.exitCode = main(); }
  catch (error) { console.error(`markdown ban stopped: ${error.message}`); process.exitCode = 1; }
}
