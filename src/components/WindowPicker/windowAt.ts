import type { PickableWindow } from 'src/types';

/** The topmost window at a point: they come in that order. */
export function windowAt(
  windows: readonly PickableWindow[],
  { x, y }: { x: number; y: number },
): PickableWindow | null {
  return (
    windows.find(
      (candidate) =>
        x >= candidate.x &&
        y >= candidate.y &&
        x < candidate.x + candidate.width &&
        y < candidate.y + candidate.height,
    ) ?? null
  );
}
