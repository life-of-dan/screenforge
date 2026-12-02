import { describe, expect, it } from 'vitest';
import { silence } from './silence';

describe('silence', () => {
  it('turns the volume down, as a muted video would stop', () => {
    const video = document.createElement('video');
    silence(video, true);
    expect([video.muted, video.volume]).toEqual([false, 0]);
    silence(video, false);
    expect(video.volume).toBe(1);
  });
});
