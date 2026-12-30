const IMAGE_EXT_MIME: Record<string, string> = {
  png: 'image/png',
  jpg: 'image/jpeg',
  jpeg: 'image/jpeg',
  gif: 'image/gif',
  webp: 'image/webp',
  bmp: 'image/bmp',
  ico: 'image/x-icon',
  svg: 'image/svg+xml',
  avif: 'image/avif',
  tif: 'image/tiff',
  tiff: 'image/tiff',
  heic: 'image/heic',
  heif: 'image/heif',
  jfif: 'image/jpeg',
  apng: 'image/apng',
  jxl: 'image/jxl',
};

export function extOf(name: string): string {
  const idx = name.lastIndexOf('.');
  return idx >= 0 ? name.slice(idx + 1).toLowerCase() : '';
}

export function imageMimeType(name: string): string | undefined {
  return IMAGE_EXT_MIME[extOf(name)];
}

export function isImageName(name: string): boolean {
  return extOf(name) in IMAGE_EXT_MIME;
}

const VIDEO_EXT_MIME: Record<string, string> = {
  mp4: 'video/mp4', m4v: 'video/mp4', mov: 'video/quicktime', webm: 'video/webm',
  ogv: 'video/ogg', ogg: 'video/ogg', mkv: 'video/x-matroska', avi: 'video/x-msvideo',
  wmv: 'video/x-ms-wmv', flv: 'video/x-flv', mpg: 'video/mpeg', mpeg: 'video/mpeg',
  '3gp': 'video/3gpp', ts: 'video/mp2t', m2ts: 'video/mp2t', mts: 'video/mp2t',
};

export function videoMimeType(name: string): string | undefined {
  return VIDEO_EXT_MIME[extOf(name)];
}

const VIDEO_EXTS = new Set(Object.keys(VIDEO_EXT_MIME));

export function isVideoName(name: string): boolean {
  return VIDEO_EXTS.has(extOf(name));
}

const CODE_EXTS = new Set([
  'js', 'jsx', 'ts', 'tsx', 'mjs', 'cjs', 'json', 'html', 'htm', 'css', 'scss', 'sass', 'less',
  'py', 'php', 'java', 'c', 'h', 'cpp', 'hpp', 'cs', 'go', 'rs', 'rb', 'sh', 'bash', 'ps1',
  'yml', 'yaml', 'xml', 'md', 'markdown', 'sql', 'vue', 'svelte', 'toml', 'ini', 'conf', 'env',
  'txt', 'log', 'gitignore', 'dockerfile', 'lua', 'kt', 'swift', 'vb', 'bat',
]);

export function isLikelyCodeOrText(name: string): boolean {
  return CODE_EXTS.has(extOf(name));
}

export const QUICK_FILE_EXTENSIONS = [
  'txt', 'md', 'html', 'css', 'js', 'ts', 'jsx', 'tsx', 'json', 'php', 'py', 'java', 'go', 'rb',
  'sh', 'sql', 'yml', 'xml', 'env',
];
