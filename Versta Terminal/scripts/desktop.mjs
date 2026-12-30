import { spawnSync } from 'node:child_process';

const release = process.argv[2] === 'build';
const manifest = ['--manifest-path', 'src-tauri/Cargo.toml'];

function cargo(args) {
  const result = spawnSync('cargo', args, { stdio: 'inherit' });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

cargo(['build', ...manifest, '--bins', ...(release ? ['--release'] : [])]);
if (!release) cargo(['run', ...manifest, '--bin', 'versta-terminal', '--', ...process.argv.slice(3)]);
