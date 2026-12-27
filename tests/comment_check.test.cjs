'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const scanner = import(pathToFileURL(path.join(__dirname, '..', 'tools', 'comment_check.mjs')).href);
const HEADER = 'path\tline\tcategory\tfingerprint\n';

async function failures(files, inventory = HEADER) {
  const { check } = await scanner;
  return check(files, inventory).failures.map(f => f.message);
}

async function lines(file, text) {
  const { commentUnits } = await scanner;
  const result = commentUnits({ [file]: text })[file];
  assert.equal(result.error, undefined, result.error);
  return result.units.filter(unit => !unit.directive).map(unit => unit.line);
}

const CASES = {
  'a.py': {
    plain: 'x = 1\n# why\ny = 2  # and why\n',
    plainLines: [2, 3],
    directive: '#!/usr/bin/env python3\n# -*- coding: utf-8 -*-\nimport os  # noqa: F401\nx = 1  # type: int\n',
    strings: 's = "# no"\nt = f"{s} # no"\nu = """\n# still a string\n"""\nurl = "http://x//y"\n',
  },
  'a.js': {
    plain: 'const a = 1; // why\n/* block */\nconst b = 2;\n',
    plainLines: [1, 2],
    directive: '#!/usr/bin/env node\nconst D = /*__DATA__*/null;\n/* eslint-disable no-console */\n',
    strings: 'const u = "http://x"; const r = /\\/\\/no/; const t = `// ${"/* no */"}`;\n',
  },
  'a.mjs': {
    plain: 'export const a = 1;\n// why\n',
    plainLines: [2],
    directive: '#!/usr/bin/env node\nexport const a = 1;\n',
    strings: "export const u = 'https://x/#y';\n",
  },
  'a.html': {
    plain: '<p>x</p>\n<!-- why -->\n<script>\n// why\nlet a = 1;\n</script>\n<style>\n/* why */\np{color:red}\n</style>\n',
    plainLines: [2, 4, 8],
    directive: '<!--__FOOTER__-->\n<style>/*__MAP_CSS__*/</style>\n<script>/*__BOARD_SCRIPT__*/</script>\n',
    strings: '<a href="https://x/#y" title="<!-- no -->">x</a>\n<script>const s = "<!-- no -->";</script>\n<script type="application/json">{"u":"http://x"}</script>\n',
  },
  'a.css': {
    plain: 'p{color:red} /* why */\n',
    plainLines: [1],
    directive: '/*__WIKI_CSS__*/\np{color:red}\n',
    strings: 'p::after{content:"/* no */";background:url(http://x/y.png)}\n',
  },
  'A.cs': {
    plain: 'class A {\n    // why\n    int b; /* why */\n    /// <summary>why</summary>\n    void C() {}\n}\n',
    plainLines: [2, 3, 4],
    directive: '#region Parts\nclass A {}\n#endregion\n',
    strings: 'class A {\n    string u = "http://x"; string v = @"C:\\x // no"" y"; string w = $"{u} // {"/* no */"}";\n    char q = \'"\'; string r = """\n    // no\n    """;\n}\n',
  },
  'a.sql': {
    plain: '-- why\nCREATE TABLE t (a TEXT); /* why */\n',
    plainLines: [1, 2],
    directive: 'CREATE TABLE t (a TEXT);\n',
    strings: "INSERT INTO t VALUES ('-- no', 'it''s /* no */');\n",
  },
  'a.sh': {
    plain: '#!/usr/bin/env bash\n# why\necho hi  # why\n',
    plainLines: [2, 3],
    directive: '#!/usr/bin/env bash\n# shellcheck disable=SC2086\necho hi\n',
    strings: 'echo "# no" \'# no\' a#b ${#x}\ncat <<EOF\n# no\nEOF\n',
  },
  'a.ps1': {
    plain: '<#\nwhy\n#>\n$a = 1 # why\n',
    plainLines: [1, 4],
    directive: '#requires -Version 5.1\n<#\n.SYNOPSIS\nRun it.\n#>\n$a = 1\n',
    strings: "$a = '# no'\n$b = \"# no `\" # no\"\n$c = @'\n# no\n'@\n",
  },
  'a.yml': {
    plain: '# why\non: push\njobs:\n  a:\n    steps:\n      - run: |\n          # why\n          echo hi\n      - run: echo hi # why\n',
    plainLines: [1, 7, 9],
    directive: '# yaml-language-server: $schema=x.json\non: push\n',
    strings: 'name: "a # no"\nurl: http://x/#y\nb: \'it\'\'s # no\'\nc: a#b\n',
  },
  'a.jsonc': {
    plain: '{\n  // why\n  "a": 1 /* why */\n}\n',
    plainLines: [2, 3],
    directive: '{"a": 1}\n',
    strings: '{"u": "http://x // no", "v": "/* no */"}\n',
  },
  'a.toml': {
    plain: '# why\na = 1 # why\n',
    plainLines: [1, 2],
    directive: 'a = 1\n',
    strings: 'a = "# no"\nb = \'# no\'\nc = """\n# no\n"""\n',
  },
  '.gitignore': {
    plain: '# why\n*.log\n',
    plainLines: [1],
    directive: '*.log\n\\#literal\n',
    strings: '*.log\nfile#1\n',
  },
};

for (const [file, c] of Object.entries(CASES)) {
  test(`${file}: a comment fails, a directive passes, a string is not a comment`, async () => {
    assert.deepEqual(await lines(file, c.plain), c.plainLines);
    const { MESSAGE } = await scanner;
    assert.deepEqual(await failures({ [file]: c.plain }), c.plainLines.map(line => `${file}:${line}: ${MESSAGE}`));
    assert.deepEqual(await failures({ [file]: c.directive }), []);
    assert.deepEqual(await failures({ [file]: c.strings }), []);
  });
}

test('Python docstrings are comments, except a module docstring the file reads as __doc__', async () => {
  assert.deepEqual(await lines('a.py', '"""Doc."""\ndef f():\n    """Doc."""\n    x = 1\n    "bare"\n'), [1, 3, 5]);
  assert.deepEqual(await lines('a.py', '"""Usage."""\nimport argparse\nargparse.ArgumentParser(description=__doc__)\n'), []);
});

test('a noqa or pragma with words after it is a comment, not a directive', async () => {
  assert.deepEqual(await lines('a.py', 'import os  # noqa: F401 (used by a test)\nx = 1  # pragma: no cover - slow\n'), [1, 2]);
});

test('adjacent full-line comments are one unit; a blank line or code splits them', async () => {
  const { commentUnits } = await scanner;
  const units = commentUnits({ 'a.js': '// one\n// two\n\n// three\nlet a; // four\n// five\n' })['a.js'].units;
  assert.deepEqual(units.map(u => [u.line, u.endLine]), [[1, 2], [4, 4], [5, 5], [6, 6]]);
});

test('an allowlisted excuse passes by path and fingerprint, wherever its line moved', async () => {
  const { check, commentUnits } = await scanner;
  const text = 'let a = 1;\n// Chromium drops this, so it is set twice.\nlet b = 2;\n';
  const [unit] = commentUnits({ 'web/a.js': text })['web/a.js'].units;
  const row = `web/a.js\t40\tworkaround\t${unit.fingerprint}\n`;
  const result = check({ 'web/a.js': text }, HEADER + row);
  assert.deepEqual(result.failures, []);
  assert.deepEqual(result.moved.map(r => r.line), [40]);
  assert.deepEqual(check({ 'web/b.js': text }, HEADER + row).failures.map(f => f.line), [2]);
  assert.equal(check({ 'web/a.js': text.replace('twice', 'thrice') }, HEADER + row).failures.length, 1);
});

test('one row allows one copy of an excuse', async () => {
  const { check, commentUnits } = await scanner;
  const text = '// Same excuse.\nlet a;\n// Same excuse.\n';
  const [unit] = commentUnits({ 'a.js': text })['a.js'].units;
  assert.deepEqual(check({ 'a.js': text }, `${HEADER}a.js\t1\ttodo\t${unit.fingerprint}\n`).failures.map(f => f.line), [3]);
});

test('a stale row is a notice, never a failure; a malformed row fails', async () => {
  const { check } = await scanner;
  const stale = check({ 'a.js': 'let a;\n' }, `${HEADER}a.js\t3\ttodo\t0123456789ab\ngone.py\t1\tskipped\tba9876543210\n`);
  assert.deepEqual(stale.failures, []);
  assert.deepEqual(stale.stale.map(r => r.file), ['a.js', 'gone.py']);
  assert.equal(check({}, `${HEADER}a.js\t3\tbecause\t0123456789ab\n`).failures.length, 1);
  assert.equal(check({}, 'path\tline\n').failures.length, 1);
});

test('only tracked source files are in scope; vendored, fixture and design paths are not', async () => {
  const { languageOf } = await scanner;
  assert.equal(languageOf('ba_dashboard.py'), 'python');
  assert.equal(languageOf('template/board.html'), 'html');
  assert.equal(languageOf('web/_headers'), 'ignore');
  assert.equal(languageOf('mod/BigCopilotLink/Scripts/LinkMod.cs'), 'csharp');
  for (const file of ['web/pyodide/v314.0.6/pyodide.mjs', 'web/fonts/fonts.css', 'tests/fixtures/legacy_worker_53497965.js', 'mockup/revamp/build_canvas.py', 'README.md', 'web/changelog.json']) {
    assert.equal(languageOf(file), null, file);
  }
});

test('the committed inventory parses: every row has a path, a line, a category and a fingerprint', async () => {
  const { parseInventory } = await scanner;
  const fs = require('node:fs');
  const { rows, errors } = parseInventory(fs.readFileSync(path.join(__dirname, '..', 'tools', 'comment_excuses.tsv'), 'utf8'));
  assert.deepEqual(errors, []);
  assert.ok(rows.length > 0);
});

test('the inventory parses with CRLF line endings, as a Windows checkout writes it', async () => {
  const { parseInventory } = await scanner;
  const fs = require('node:fs');
  const text = fs.readFileSync(path.join(__dirname, '..', 'tools', 'comment_excuses.tsv'), 'utf8');
  const lf = parseInventory(text.replace(/\r\n/g, '\n'));
  const crlf = parseInventory(text.replace(/\r?\n/g, '\r\n'));
  assert.deepEqual(crlf.errors, []);
  assert.deepEqual(crlf.rows, lf.rows);
});

test('the Python scan reads and writes UTF-8 whatever the host encoding', async () => {
  const { pythonUnits } = await scanner;
  const env = { ...process.env, PYTHONIOENCODING: 'cp1252', PYTHONUTF8: '0' };
  const out = pythonUnits({ 'a.py': 's = "Größe → 東京"\n# warum ✓\n' }, { env });
  assert.equal(out['a.py'].error, undefined, out['a.py'].error);
  assert.equal(out['a.py'].units.length, 1);
});

test('a YAML quoted value continued over lines is not a comment; a real comment after it is', async () => {
  assert.deepEqual(await lines('a.yml', 'name: "first part\n  # part of the value"\non: push # why\n'), [3]);
  assert.deepEqual(await lines('a.yml', "name: 'first\n  # still the value'\n# why\n"), [3]);
});

test('a quote inside a YAML plain value opens no quoted value', async () => {
  const text = 'steps:\n  - run: grep -F "[\'" file.txt\n  # why\n  - run: |\n      echo hi # and why\n';
  assert.deepEqual(await lines('a.yml', text), [3, 5]);
  assert.deepEqual(await lines('a.yml', "a: [x, 'y # no', \"z\"] # why\nb: {k: 'v # no'}\nc: it's # why\n"), [1, 3]);
});

test('a YAML flow collection over lines, a quoted flow key and a node property keep quoted text a value', async () => {
  assert.deepEqual(await lines('a.yml', "label: [\n  nightly, 'build #42'\n] # why\n"), [3]);
  assert.deepEqual(await lines('a.yml', 'env: {"BUILD_LABEL":"build #42"} # why\n'), [1]);
  assert.deepEqual(await lines('a.yml', "a: !!str 'x # no'\nb: &x 'v # no'\nc: [!t 'w # no', &y \"z # no\"]\nd: *x # why\n"), [4]);
});

test('a bracket in a YAML plain value continued over lines opens no flow collection', async () => {
  const text = "steps:\n  - name: Test the\n      [ key binding\n    run: |\n      printf '%s\\n' 'build #42'\n      echo done;# why\n";
  assert.deepEqual(await lines('a.yml', text), [6]);
  assert.deepEqual(await lines('a.yml', 'a: one\n  two {\nb: |\n  echo x # no\nc: d # why\n'), [5]);
});

test('a YAML plain value continues past the indentation of the node that holds it, not of its line', async () => {
  const text = "steps:\n  - name:\n      Test the\n      [ key binding\n    run: |\n      printf '%s\\n' 'build #42'\n      echo done;# why\n";
  assert.deepEqual(await lines('a.yml', text), [7]);
  assert.deepEqual(await lines('a.yml', "- platform: linux\n  'release #42': stable\n  b: c # why\n"), [3]);
  assert.deepEqual(await lines('a.yml', "a:\n  # note\n  one\n  [ two\nb: |\n  echo x # no\n"), [2]);
});

test('a YAML document marker ends the plain value before it', async () => {
  assert.deepEqual(await lines('a.yml', "---\n- 'build #42'\n- stable # why\n"), [3]);
  assert.deepEqual(await lines('a.yml', "a: one\n---\n'b #1': c # why\n...\n- 'd #2'\n"), [3]);
});

test('C# interpolation: comments in a raw hole count, a format field is literal text', async () => {
  assert.deepEqual(await lines('A.cs', 'class A {\n    string s = $"""{1 /* why */ + 2}""";\n}\n'), [2]);
  assert.deepEqual(await lines('A.cs', 'class A {\n    string s = $$"""{ {{1 /* why */ + 2}} }""";\n    string t = $"""{ "// no" }""";\n}\n'), [2]);
  assert.deepEqual(await lines('A.cs', 'class A {\n    string s = $"{1:0//0}";\n    string t = $"{F(x: 1),5:0/*no*/}"; // why\n}\n'), [3]);
});

test('Rust comments: line and nested block comments count; raw strings, chars and lifetimes do not', async () => {
  const { languageOf } = await scanner;
  assert.equal(languageOf('crates/ba-core/src/lib.rs'), 'rust');
  assert.deepEqual(await lines('a.rs', 'fn f<\'a>(s: &\'a str) {\n    let a = r#"// not a comment /* nope */"#;\n    let b = \'/\';\n    let c = "\\\\"; // real\n    /* outer /* nested */ still */\n}\n'), [4, 5]);
});
