import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { isHandle, watchDrags } from './drag';

const pointer = (type: string, x: number, y: number) =>
  Object.assign(new MouseEvent(type, { bubbles: true, button: 0, clientX: x, clientY: y }), {
    pointerId: 1,
  });

describe('dragging a window', () => {
  let stop: () => void;
  const move = vi.fn();

  beforeEach(() => {
    document.body.innerHTML =
      '<div class="app-drag"><span id="handle"></span><button id="button"></button>' +
      '<div class="app-no-drag"><i id="held"></i></div></div><p id="outside"></p>';
    vi.stubGlobal('requestAnimationFrame', (run: () => void) => {
      run();
      return 0;
    });
    move.mockReset().mockResolvedValue(undefined);
    stop = watchDrags(move);
  });

  afterEach(() => {
    stop();
    vi.unstubAllGlobals();
  });

  const at = (id: string) => document.getElementById(id) as HTMLElement;

  it('knows what it can be dragged by', () => {
    expect(isHandle(at('handle'))).toBe(true);
    for (const id of ['button', 'held', 'outside']) {
      expect(isHandle(at(id))).toBe(false);
    }
  });

  it('moves the window by as much as the pointer moved in it', async () => {
    at('handle').dispatchEvent(pointer('pointerdown', 10, 10));
    document.dispatchEvent(pointer('pointermove', 15, 4));
    // Not again until the window has moved.
    document.dispatchEvent(pointer('pointermove', 30, 30));
    expect(move.mock.calls).toEqual([[5, -6]]);
    await vi.waitFor(() => {
      document.dispatchEvent(pointer('pointermove', 12, 10));
      expect(move.mock.calls.length).toBe(2);
    });
    expect(move).toHaveBeenLastCalledWith(2, 0);
  });

  it('stops when the button is let go, and starts only on a handle', () => {
    at('button').dispatchEvent(pointer('pointerdown', 10, 10));
    document.dispatchEvent(pointer('pointermove', 50, 50));
    at('handle').dispatchEvent(pointer('pointerdown', 10, 10));
    document.dispatchEvent(pointer('pointerup', 10, 10));
    document.dispatchEvent(pointer('pointermove', 50, 50));
    expect(move).not.toHaveBeenCalled();
  });
});
