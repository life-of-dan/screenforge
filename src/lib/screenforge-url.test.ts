import { describe, expect, it } from 'vitest';
import { createScreenforgeFileUrl } from './screenforge-url';

describe('createScreenforgeFileUrl', () => {
  it('encodes paths as one part of the address', () => {
    window.screenforge = { mediaBase: 'http://127.0.0.1:1/x/' } as typeof window.screenforge;
    expect(createScreenforgeFileUrl('/home/mo/Temp/video file.mp4')).toBe(
      'http://127.0.0.1:1/x/%2Fhome%2Fmo%2FTemp%2Fvideo%20file.mp4',
    );
  });
});
