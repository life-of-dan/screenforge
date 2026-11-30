import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { keepGoing } from './player';

type State = { paused: boolean; seeking: boolean; currentTime: number; end: number };

const player = (state: Partial<State> = {}) => {
  const now: State = { paused: false, seeking: false, currentTime: 1, end: 10, ...state };
  const video = document.createElement('video');
  for (const key of ['paused', 'seeking', 'currentTime'] as const) {
    Object.defineProperty(video, key, { get: () => now[key] });
  }
  Object.defineProperty(video, 'ended', { get: () => false });
  Object.defineProperty(video, 'duration', { get: () => 10 });
  Object.defineProperty(video, 'buffered', {
    get: () => ({ length: 1, start: () => 0, end: () => now.end }),
  });
  const play = vi.fn(() => Promise.resolve());
  const pause = vi.fn();
  Object.assign(video, { play, pause });
  keepGoing(video);
  return { video, now, play, pause };
};

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

const wait = (video: HTMLVideoElement) => {
  video.dispatchEvent(new Event('waiting'));
  vi.advanceTimersByTime(1000);
};

describe('a video that waits', () => {
  it('is set going again when it has what it needs and stands still', () => {
    const { video, play, pause } = player();
    wait(video);
    expect(pause).toHaveBeenCalledTimes(1);
    expect(play).toHaveBeenCalledTimes(1);
    // It can happen again, and once each time.
    wait(video);
    expect(play).toHaveBeenCalledTimes(2);
  });

  it('is left alone when it went on by itself', () => {
    const { video, now, play } = player();
    video.dispatchEvent(new Event('waiting'));
    now.currentTime = 1.2;
    vi.advanceTimersByTime(1000);
    expect(play).not.toHaveBeenCalled();
  });

  it.each([
    ['it was paused', { paused: true }],
    ['it is seeking', { seeking: true }],
    ['it really has nothing to show', { end: 1.1 }],
  ])('is left alone when %s', (_why, state) => {
    const { video, play, pause } = player(state);
    wait(video);
    expect(play).not.toHaveBeenCalled();
    expect(pause).not.toHaveBeenCalled();
  });

  it('is set going near its end, where less is left than it usually needs', () => {
    const { video, play } = player({ currentTime: 9.8 });
    wait(video);
    expect(play).toHaveBeenCalledTimes(1);
  });
});
