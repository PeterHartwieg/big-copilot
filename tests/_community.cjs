'use strict';
const fs = require('node:fs');
const path = require('node:path');

const ROOT = path.resolve(__dirname, '..');
const MIGRATIONS = path.join(ROOT, 'migrations');

async function migrate(db) {
  for (const file of fs.readdirSync(MIGRATIONS).filter(name => name.endsWith('.sql')).sort()) {
    await db.prepare(fs.readFileSync(path.join(MIGRATIONS, file), 'utf8')).run();
  }
}

async function vmWorkerSource(features) {
  const result = await require('esbuild').build({
    stdin: {resolveDir: ROOT, contents: "import worker from './server/worker.mjs'; globalThis.worker = worker;"},
    bundle: true,
    write: false,
    format: 'iife',
    platform: 'browser',
    target: 'es2022',
    plugins: [{name: 'test-ballot', setup(build) {
      build.onLoad({filter: /[\\/]server[\\/]features\.json$/},
        () => ({contents: JSON.stringify(features), loader: 'json'}));
    }}],
  });
  return result.outputFiles[0].text;
}

module.exports = {migrate, vmWorkerSource};
