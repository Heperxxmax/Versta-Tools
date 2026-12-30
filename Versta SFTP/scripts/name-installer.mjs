// Tauri names the installer VerstaSFTP_<version>_x64-setup.exe; releases ship it
// as release/Versta-setup.exe. Runs after `tauri build` (npm run dist).
import { copyFile, mkdir, readdir, stat } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const bundleDir = path.join(root, 'src-tauri', 'target', 'release', 'bundle', 'nsis');
const target = path.join(root, 'release', 'Versta-setup.exe');

const candidates = (await readdir(bundleDir)).filter((name) => name.startsWith('VerstaSFTP_') && name.endsWith('-setup.exe'));
if (candidates.length === 0) throw new Error(`No installer found in ${bundleDir}`);
// Pick the newest, in case installers of older versions are still there.
const withTimes = await Promise.all(
  candidates.map(async (name) => ({ name, time: (await stat(path.join(bundleDir, name))).mtimeMs })),
);
const newest = withTimes.sort((a, b) => b.time - a.time)[0].name;

await mkdir(path.dirname(target), { recursive: true });
await copyFile(path.join(bundleDir, newest), target);
console.log(`installer: release/Versta-setup.exe (from ${newest})`);
