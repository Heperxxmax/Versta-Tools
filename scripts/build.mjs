import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = process.cwd();
const debug = process.argv.includes('--run');
const bundle = process.argv.includes('--bundle');
const profile = debug ? 'debug' : 'release';
const target = resolve(process.env.CARGO_TARGET_DIR || 'src-tauri/target');
const env = { ...process.env, CARGO_TARGET_DIR: target };
const host = execFileSync('rustc', ['--print','host-tuple'], { encoding: 'utf8' }).trim();
const ext = process.platform === 'win32' ? '.exe' : '';
const binaries = join(root, 'src-tauri', 'binaries');
const output = join(root, 'out');
const run = (cwd, command, args) => execFileSync(command, args, {cwd, env, stdio:'inherit'});
const build = (cwd, webview) => run(cwd, 'cargo', [
  'build', '--locked', '--bins', '--manifest-path', 'src-tauri/Cargo.toml',
  ...(webview ? ['--features','tauri/custom-protocol'] : []),
  ...(debug ? [] : ['--release'])
]);

mkdirSync(binaries, {recursive:true});
mkdirSync(output, {recursive:true});
run('Versta SFTP', process.execPath, [process.env.npm_execpath, 'run', 'build']);
build('Versta SFTP', true);
build('Versta Terminal', false);
for (const [source, name] of [['verstasftp','versta-sftp'],['versta-terminal','versta-terminal'],['versta','versta']]) {
  const built = join(target, profile, source + ext);
  copyFileSync(built, join(binaries, name + '-' + host + ext));
  copyFileSync(built, join(output, name + ext));
}
if (bundle) {
  const cli = join(root, 'Versta SFTP/node_modules/@tauri-apps/cli/tauri.js');
  run(root, process.execPath, [cli,'build','--bundles',process.platform === 'win32' ? 'nsis' : 'app']);
  if (process.platform === 'win32') {
    run(root, 'powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'installer/build.ps1', '-Target', target]);
  }
} else {
  build(root, true);
}
copyFileSync(join(target,profile,'versta-app'+ext),join(output,'versta-app'+ext));
if (debug) run(output,join(output,'versta-app'+ext),[]);
