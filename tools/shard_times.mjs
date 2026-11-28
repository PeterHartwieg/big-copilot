import path from 'node:path';

export default async function* shardTimes(source) {
  const seconds = new Map();
  for await (const event of source) {
    if (event.type !== 'test:summary' || !event.data.file) continue;
    const file = path.relative(process.cwd(), event.data.file).split(path.sep).join('/');
    seconds.set(file, (seconds.get(file) || 0) + (event.data.duration_ms || 0) / 1000);
  }
  for (const [file, total] of [...seconds].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) {
    yield `shard-weight node ${file} ${Math.max(total, 0.1).toFixed(1)}\n`;
  }
}
