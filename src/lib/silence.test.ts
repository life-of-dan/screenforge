import { afterEach, describe, expect, it } from 'vitest';
import { silence } from './silence';

const before = window.screenforge;

afterEach(() => {
  window.screenforge = before;
});

describe('silence', () => {
  it('mutes in the Electron app', () => {
    window.screenforge = {} as typeof window.screenforge;
    const video = document.createElement('video');
    silence(video, true);
    expect([video.muted, video.volume]).toEqual([true, 1]);
    silence(video, false);
    expect(video.muted).toBe(false);
  });

  it('turns the volume down in the Rust app, where a muted video would stop', () => {
    window.screenforge = { mediaBase: 'http://127.0.0.1:1/x/' } as typeof window.screenforge;
    const video = document.createElement('video');
    silence(video, true);
    expect([video.muted, video.volume]).toEqual([false, 0]);
    silence(video, false);
    expect(video.volume).toBe(1);
  });
});
