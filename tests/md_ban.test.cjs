'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { spawnSync } = require('node:child_process');
const { pathToFileURL } = require('node:url');

const SCRIPT = path.join(__dirname, '..', 'tools', 'md_ban.mjs');
const ban = import(pathToFileURL(SCRIPT).href);
const BODY = Array.from({ length: 40 }, (_, i) => `line ${i} of a file long enough for rename detection`).join('\n') + '\n';

function git(root, ...args) {
  const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
  assert.equal(result.status, 0, `git ${args.join(' ')}: ${result.stderr}`);
  return result.stdout.trim();
}

function repo(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'md-ban-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  git(root, 'init', '-q', '-b', 'work');
  git(root, 'config', 'user.email', 'test@example.invalid');
  git(root, 'config', 'user.name', 'test');
  git(root, 'config', 'commit.gpgsign', 'false');
  fs.mkdirSync(path.join(root, 'docs'));
  fs.writeFileSync(path.join(root, 'docs', 'old.md'), BODY);
  fs.writeFileSync(path.join(root, 'notes.txt'), BODY.replace(/line/g, 'note'));
  fs.writeFileSync(path.join(root, 'code.js'), 'export const a = 1;\n');
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '-m', 'base');
  git(root, 'update-ref', 'refs/remotes/origin/main', 'HEAD');
  return root;
}

function commit(root, change) {
  change(root);
  git(root, 'add', '-A');
  git(root, 'commit', '-q', '--allow-empty', '-m', 'change');
}

async function run(root, args = []) {
  const { main } = await ban;
  const lines = [];
  const status = main(args, { root, log: line => lines.push(line) });
  return { status, out: lines.join('\n') };
}

const write = (file, text = 'new\n') => root => {
  fs.mkdirSync(path.dirname(path.join(root, file)), { recursive: true });
  fs.writeFileSync(path.join(root, file), text);
};

test('a new .md file fails and names the label', async t => {
  const root = repo(t);
  commit(root, write('docs/plan.md'));
  const { status, out } = await run(root);
  assert.equal(status, 1);
  assert.match(out, /markdown ban/);
  assert.match(out, /docs\/plan\.md/);
  assert.match(out, /docs-approved/);
});

test('a new .mdx file fails', async t => {
  const root = repo(t);
  commit(root, write('site/page.mdx'));
  const { status, out } = await run(root);
  assert.equal(status, 1);
  assert.match(out, /site\/page\.mdx/);
});

test('a rename from a non-markdown path into .md fails', async t => {
  const root = repo(t);
  commit(root, () => git(root, 'mv', 'notes.txt', 'notes.md'));
  const { status, out } = await run(root);
  assert.equal(status, 1);
  assert.match(out, /notes\.md \(renamed from notes\.txt\)/);
});

test('a copy of an existing markdown file to a new path fails', async t => {
  const root = repo(t);
  commit(root, root => fs.copyFileSync(path.join(root, 'docs', 'old.md'), path.join(root, 'docs', 'copy.md')));
  assert.equal((await run(root)).status, 1);
});

test('copies and renames git reports as C and R are judged by their source', async () => {
  const { newMarkdown, parseNameStatus } = await ban;
  const entries = parseNameStatus(['C100', 'docs/old.md', 'docs/copy.md', 'C100', 'notes.txt', 'b.md', 'R095', 'docs/old.md', 'docs/moved.md', 'M', 'docs/old.md', ''].join('\0'));
  assert.deepEqual(newMarkdown(entries).map(e => e.path), ['docs/copy.md', 'b.md']);
});

test('no new markdown passes', async t => {
  const root = repo(t);
  commit(root, write('code2.js', 'export const b = 2;\n'));
  assert.deepEqual(await run(root), { status: 0, out: '' });
});

test('edits to existing markdown pass', async t => {
  const root = repo(t);
  commit(root, write('docs/old.md', BODY + 'one more line\n'));
  assert.equal((await run(root)).status, 0);
});

test('a rename of a grandfathered markdown file passes', async t => {
  const root = repo(t);
  commit(root, () => git(root, 'mv', 'docs/old.md', 'docs/renamed.md'));
  assert.equal((await run(root)).status, 0);
});

test('a rename of a grandfathered markdown file with edits fails', async t => {
  const root = repo(t);
  commit(root, root => {
    git(root, 'mv', 'docs/old.md', 'docs/renamed.md');
    fs.writeFileSync(path.join(root, 'docs', 'renamed.md'), BODY.replace('line 3 of', 'edited line 3 of'));
  });
  const { status, out } = await run(root);
  assert.equal(status, 1);
  assert.match(out, /docs\/renamed\.md/);
});

test('the docs-approved label on the pull-request event lets new markdown through', async t => {
  const root = repo(t);
  commit(root, write('docs/plan.md'));
  const event = path.join(root, '..', `${path.basename(root)}-event.json`);
  t.after(() => fs.rmSync(event, { force: true }));
  const base = git(root, 'rev-parse', 'HEAD^1');
  fs.writeFileSync(event, JSON.stringify({ pull_request: { labels: [{ name: 'bug' }] } }));
  assert.equal((await run(root, ['--base', base, '--event', event])).status, 1);
  fs.writeFileSync(event, JSON.stringify({ pull_request: { labels: [{ name: 'docs-approved' }] } }));
  const { status, out } = await run(root, ['--base', base, '--event', event]);
  assert.equal(status, 0);
  assert.match(out, /docs\/plan\.md.*docs-approved/);
});

test('PR mode diffs against the given base, not origin/main', async t => {
  const root = repo(t);
  commit(root, write('docs/plan.md'));
  git(root, 'update-ref', 'refs/remotes/origin/main', 'HEAD');
  assert.equal((await run(root)).status, 0);
  assert.equal((await run(root, ['--base', 'HEAD^1'])).status, 1);
});

test('local mode compares with the merge base, so markdown added on main does not count', async t => {
  const root = repo(t);
  const fork = git(root, 'rev-parse', 'HEAD');
  commit(root, write('docs/main-only.md'));
  git(root, 'update-ref', 'refs/remotes/origin/main', 'HEAD');
  git(root, 'checkout', '-q', '-b', 'side', fork);
  commit(root, write('code2.js'));
  assert.equal((await run(root)).status, 0);
});

test('a missing origin/main is a notice, not a failure', async t => {
  const root = repo(t);
  git(root, 'update-ref', '-d', 'refs/remotes/origin/main');
  commit(root, write('docs/plan.md'));
  const { status, out } = await run(root);
  assert.equal(status, 0);
  assert.match(out, /^notice: markdown ban skipped/);
});

test('the CLI exits non-zero on a new markdown file and rejects unknown arguments', async t => {
  const root = repo(t);
  commit(root, write('docs/plan.md'));
  fs.mkdirSync(path.join(root, 'tools'));
  fs.copyFileSync(SCRIPT, path.join(root, 'tools', 'md_ban.mjs'));
  const result = spawnSync(process.execPath, [path.join(root, 'tools', 'md_ban.mjs')], { encoding: 'utf8' });
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stdout, /docs\/plan\.md/);
  const { parseArgs } = await ban;
  assert.throws(() => parseArgs(['--base']), /--base needs a value/);
  assert.throws(() => parseArgs(['--label', 'x']), /unknown argument/);
});

test('the workflow is a single small job that re-runs on label changes', () => {
  const workflow = fs.readFileSync(path.join(__dirname, '..', '.github', 'workflows', 'md-ban.yml'), 'utf8').replace(/\r\n/g, '\n');
  assert.match(workflow, /types: \[opened, synchronize, reopened, labeled, unlabeled\]/);
  assert.match(workflow, /^permissions:\n {2}contents: read\n\n/m);
  assert.match(workflow, /cancel-in-progress: true/);
  assert.doesNotMatch(workflow, /npm ci|setup-|fetch-depth: 0|pull_request_target/);
  assert.equal((workflow.match(/runs-on:/g) || []).length, 1);
  assert.match(workflow, /node tools\/md_ban\.mjs --base HEAD\^1 --event "\$GITHUB_EVENT_PATH"/);
  const tests = fs.readFileSync(path.join(__dirname, '..', '.github', 'workflows', 'tests.yml'), 'utf8');
  assert.doesNotMatch(tests, /labeled/);
});
