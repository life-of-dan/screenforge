import { describe, expect, it } from 'vitest';
import { GlUboSystem, Matrix, UniformGroup } from 'pixi.js';

/** A block of uniforms as Pixi writes it for the GPU. */
function written(): number[] {
  const group = new UniformGroup(
    {
      uTilt: { value: 0.25, type: 'f32' },
      uCount: { value: 7, type: 'i32' },
      uDistance: { value: 1800, type: 'f32' },
      uPoint: { value: [3, 4], type: 'vec2<f32>' },
      uColor: { value: [0.1, 0.2, 0.3, 0.4], type: 'vec4<f32>' },
      uMatrix: { value: new Matrix(1, 2, 3, 4, 5, 6), type: 'mat3x3<f32>' },
    },
    { ubo: true },
  );
  new GlUboSystem().syncUniformGroup(group);
  return [...new Uint8Array(group.buffer.data.buffer)];
}

describe('the stand-in for the code Pixi writes', () => {
  it('writes uniform blocks as that code does', async () => {
    const prototype = GlUboSystem.prototype as unknown as { _generateUboSync: unknown };
    const pixis = prototype._generateUboSync;
    const own = written();
    expect(own.some((byte) => byte !== 0)).toBe(true);

    await import('./pixi');
    expect(prototype._generateUboSync).not.toBe(pixis);
    expect(written()).toEqual(own);
  });

  it('works with a Pixi that has been corrected', async () => {
    const { correct } = await import('./pixi');
    const offsets: unknown[] = [];
    const system = {
      _generateUboSync: () => (_values: unknown, _floats: unknown, offset: unknown) => {
        offsets.push(offset);
      },
    };
    correct(system as never);
    const sync = (system._generateUboSync as (elements: unknown[]) => unknown)([]) as (
      ...args: unknown[]
    ) => void;
    sync({}, new Float32Array(4), 2);
    sync({}, new Float32Array(4), new Int32Array(4), 3);
    sync({}, new Float32Array(4), null, 1);
    expect(offsets).toEqual([2, 3, 1]);
  });
});
