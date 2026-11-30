import { readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import type { MediaSegment } from '../../types/timeline';
import { migrateTransitionsToMotion } from './migrateTransitions';
import {
  MOTION_AMOUNTS,
  MOTION_FEELS,
  MOTION_MOVE_IDS,
  normalizeMotionClips,
  resolveMotionAt,
  type MotionClip,
} from './motionClips';
import { SCENE_MOTION_PROPS } from './sceneMotion';

// The Rust renderer ports this module (crates/render/src/moves.rs) and is tested against the same
// file. Run with UPDATE_GOLDEN=1 after changing how motion looks, then change the port.
const FILE = path.resolve(__dirname, '../../../test/fixtures/render/moves.json');

type Case = {
  name: string;
  mediaSegments: Partial<MediaSegment>[];
  motionClips: Partial<MotionClip>[];
  motionVersion?: number;
  times: number[];
};

const segment = (id: string, start: number, end: number, extra: Partial<MediaSegment> = {}) => ({
  id,
  timelineStart: start,
  timelineEnd: end,
  sourceStart: start,
  sourceEnd: end,
  videoEnabled: true,
  audioEnabled: true,
  ...extra,
});

const times = (from: number, to: number, count: number) =>
  Array.from({ length: count }, (_, i) => from + ((to - from) * i) / (count - 1));

const custom = {
  from: { scale: 0.5, x: 0.2, y: -0.1, rotation: 10, tiltX: 5, tiltY: -5, opacity: 0.2 },
  to: { scale: 1.5, x: -0.2, y: 0.1, rotation: -20, tiltX: 0, tiltY: 15, opacity: 0.9 },
};

const cases = (): Case[] => [
  ...MOTION_MOVE_IDS.map((move, index) => ({
    name: move,
    mediaSegments: [segment('a', 0, 10)],
    motionClips: [
      {
        id: 'm',
        move,
        start: 1,
        end: 3.5,
        amount: MOTION_AMOUNTS[index % 3],
        feel: MOTION_FEELS[Math.floor(index / 3) % 3],
      },
    ],
    motionVersion: 1,
    times: [...times(0, 3.6, 10), 7, ...times(7.5, 10, 6)],
  })),
  {
    name: 'a chain over three clips',
    mediaSegments: [segment('a', 0, 4), segment('b', 4, 6), segment('c', 7, 12)],
    motionClips: [
      {
        id: '1',
        move: 'tiltIn',
        clipId: 'a',
        start: 0,
        end: 1.6,
        amount: 'default',
        feel: 'smooth',
      },
      { id: '2', move: 'slowPush', start: 0.5, end: 3, amount: 'strong', feel: 'smooth' },
      { id: '3', move: 'orbit', start: 2, end: 5.2, amount: 'subtle', feel: 'snappy' },
      { id: '4', move: 'zoomIn', clipId: 'b', start: 4, end: 6, amount: 'default', feel: 'bouncy' },
      { id: '5', move: 'sink', clipId: 'b', start: 5, end: 7, amount: 'default', feel: 'bouncy' },
      { id: '6', move: 'drift', start: 8, end: 9, amount: 'strong', feel: 'bouncy' },
      { id: '7', move: 'float', start: 9, end: 11, amount: 'default', feel: 'smooth', custom },
      { id: '8', move: 'foldDown', start: 11, end: 12, amount: 'default', feel: 'smooth' },
      {
        id: '9',
        move: 'rise',
        clipId: 'gone',
        start: 1,
        end: 2,
        amount: 'default',
        feel: 'smooth',
      },
      { id: '10', move: 'slowPull', start: 6.9, end: 7.1, amount: 'default', feel: 'smooth' },
      { id: '11', move: 'no such move' as never, start: 1, end: 2 },
      { id: '12', move: 'rise', start: 2, end: 2 },
    ],
    motionVersion: 1,
    times: times(0, 12.5, 60),
  },
  {
    name: 'clip transitions from before motion',
    mediaSegments: [
      segment('a', 0, 3),
      segment('b', 3, 5, {
        transitionIn: { type: 'slide-left', duration: 0.5 },
        transitionOut: { type: 'grow', duration: 0.6 },
      }),
      segment('c', 5, 8, {
        transitionIn: { type: 'none', duration: 0.5 },
        transitionOut: { type: 'shrink', duration: 0 },
      }),
      segment('d', 8, 10, {
        transitionIn: { type: 'blur', duration: 9 },
        transitionOut: { type: 'fade', duration: 0.4 },
      }),
    ],
    motionClips: [],
    times: times(0, 10, 81),
  },
  {
    name: 'a lone clip with a transition out',
    mediaSegments: [segment('a', 0, 4, { transitionOut: { type: 'slide-up', duration: 1 } })],
    motionClips: [],
    times: times(0, 4, 33),
  },
];

const solve = (item: Case) => {
  const clips = normalizeMotionClips(item.motionClips);
  const segments = item.mediaSegments as MediaSegment[];
  const migrated = item.motionVersion
    ? { mediaSegments: segments, motionClips: clips }
    : migrateTransitionsToMotion(segments, clips);
  return item.times.map((time) => {
    const pose = resolveMotionAt(migrated.motionClips, migrated.mediaSegments, time);
    return SCENE_MOTION_PROPS.map((prop) => Number(pose[prop].toFixed(6)) + 0);
  });
};

describe('motion', () => {
  it('is what the Rust renderer is tested against', () => {
    const solved = cases().map((item) => ({
      ...item,
      times: item.times.map((time) => Number(time.toFixed(6))),
    }));
    const golden = solved.map((item) => ({ ...item, poses: solve(item) }));
    if (process.env.UPDATE_GOLDEN) {
      writeFileSync(FILE, `${JSON.stringify(golden)}\n`);
    }
    expect(golden).toEqual(JSON.parse(readFileSync(FILE, 'utf8')));
  });
});
