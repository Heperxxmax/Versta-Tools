import { describe, expect, it } from 'vitest';
import {
  extOf,
  isImageName,
  imageMimeType,
  isVideoName,
  isLikelyCodeOrText,
} from './fileKind';

describe('extOf', () => {
  it('lower-cases the extension', () => {
    expect(extOf('Photo.PNG')).toBe('png');
    expect(extOf('archive.TAR.GZ')).toBe('gz');
  });

  it('returns empty string when there is no extension', () => {
    expect(extOf('Makefile')).toBe('');
    expect(extOf('.gitignore')).toBe('gitignore');
  });
});

describe('file kind detection', () => {
  it('detects images and their mime types', () => {
    expect(isImageName('a.jpg')).toBe(true);
    expect(imageMimeType('a.jpg')).toBe('image/jpeg');
    expect(isImageName('a.txt')).toBe(false);
  });

  it('detects video and code/text', () => {
    expect(isVideoName('clip.mp4')).toBe(true);
    expect(isLikelyCodeOrText('index.php')).toBe(true);
    expect(isLikelyCodeOrText('photo.png')).toBe(false);
  });
});
