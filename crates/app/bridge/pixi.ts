import 'pixi.js/unsafe-eval';
import { GlUboSystem, GpuUboSystem, type UniformGroup } from 'pixi.js';

// Stands in for src/lib/pixi/codegen.ts in the Rust app's build: Pixi's replacement for the code it
// writes as it runs, corrected. In Pixi 8.17 the replacement takes the offset as its third argument
// where the rest of Pixi passes it as the fourth, after a view of the same bytes as integers. The
// uniforms of every filter that keeps them in a block stayed 0, so a tilted scene was not tilted.

type Values = UniformGroup['uniforms'];
type Element = { offset: number; data: { name?: string; type: string; size: number } };
type Sync = (
  values: Values,
  floats: Float32Array,
  third: Int32Array | number | null,
  fourth?: number,
) => void;

interface Generator {
  _generateUboSync(elements: Element[]): Sync;
}

export function correct(system: Generator): void {
  const generate = system._generateUboSync;
  system._generateUboSync = function corrected(this: Generator, elements: Element[]): Sync {
    const sync = generate.call(this, elements);
    const integers = elements.filter(({ data }) => data.type === 'i32' && data.size === 1);
    return (values, floats, third, fourth) => {
      // A Pixi that has been corrected passes three.
      const offset = fourth ?? (typeof third === 'number' ? third : 0);
      sync(values, floats, offset);
      if (third instanceof Int32Array) {
        for (const { offset: at, data } of integers) {
          third[offset + at / 4] = (values as Record<string, number>)[String(data.name)];
        }
      }
    };
  };
}

for (const system of [GlUboSystem, GpuUboSystem]) {
  correct(system.prototype as unknown as Generator);
}
