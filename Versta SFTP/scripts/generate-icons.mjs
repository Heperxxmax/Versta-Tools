// Renders the Tauri bundle icons from build/icon.svg.
// Run with: npm run icons
import { readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';
import pngToIco from 'png-to-ico';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const svgPath = path.join(root, 'build', 'icon.svg');
const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256];

const svg = await readFile(svgPath);

const render = (size) => sharp(svg, { density: 384 }).resize(size, size).png().toBuffer();

// PNG for bundles that use a raster icon.
const png512 = await render(512);
await writeFile(path.join(root, 'build', 'icon.png'), png512);

// Windows .exe icon needs every size baked into one .ico.
const icoFrames = await Promise.all(ICO_SIZES.map(render));
await writeFile(path.join(root, 'build', 'icon.ico'), await pngToIco(icoFrames));

console.log(`icons written: build/icon.png (512), build/icon.ico (${ICO_SIZES.join(', ')})`);
