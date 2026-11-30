import { describe, expect, it } from 'vitest';
import { pack } from './pack';

const unpack = (message: Uint8Array) => {
  const size = new DataView(message.buffer).getUint32(0, true);
  return {
    header: JSON.parse(new TextDecoder().decode(message.slice(4, 4 + size))),
    rest: [...message.slice(4 + size)],
  };
};

describe('pack', () => {
  it('sends plain arguments as JSON', () => {
    const { header, rest } = unpack(pack('a:b', ['x', { y: 1 }, undefined]));
    expect(header).toEqual({ channel: 'a:b', args: ['x', { y: 1 }, null] });
    expect(rest).toEqual([]);
  });

  it('sends binary arguments as they are', () => {
    const view = new Uint8Array([9, 1, 2, 9]).subarray(1, 3);
    const { header, rest } = unpack(pack('a:b', [new Uint8Array([7]).buffer, 'x', view]));
    expect(header.args).toEqual([{ $bytes: 1 }, 'x', { $bytes: 2 }]);
    expect(rest).toEqual([7, 1, 2]);
  });
});
