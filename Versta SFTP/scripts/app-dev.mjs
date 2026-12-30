import { accessSync, constants } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';
import { run } from '@tauri-apps/cli';

// An IDE terminal opened before rustup was installed may still have the old PATH.
const cargoBin = join(process.env.CARGO_HOME || join(homedir(), '.cargo'), 'bin');
const cargoName = process.platform === 'win32' ? 'cargo.exe' : 'cargo';

try {
  accessSync(join(cargoBin, cargoName), constants.X_OK);
  process.env.PATH = [process.env.PATH, cargoBin].filter(Boolean).join(delimiter);
} catch {
  // Tauri can still use Cargo from PATH if it was installed another way.
}

try {
  await run(['dev', ...process.argv.slice(2)], 'npm run app:dev');
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
}
