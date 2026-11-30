// WebKit has no regions that move a window, and a layer surface cannot be moved by the compositor.
// Elements with the class `app-drag` move their window by its margins instead.

const NOT_A_HANDLE = '.app-no-drag, button, input, textarea, select, a, [role="slider"]';

export function isHandle(target: EventTarget | null): boolean {
  return (
    target instanceof Element && !!target.closest('.app-drag') && !target.closest(NOT_A_HANDLE)
  );
}

/** `move` moves the window, and has once it resolves. */
export function watchDrags(move: (x: number, y: number) => Promise<unknown>): () => void {
  let from: { x: number; y: number } | null = null;
  let moving = false;

  const onDown = (event: PointerEvent) => {
    if (event.button === 0 && isHandle(event.target)) {
      from = { x: event.clientX, y: event.clientY };
      (event.target as Element).setPointerCapture(event.pointerId);
    }
  };
  const onMove = (event: PointerEvent) => {
    if (!from || moving) {
      return;
    }
    // Places are told from the window's corner, so they are only right again once it has moved.
    const [x, y] = [event.clientX - from.x, event.clientY - from.y];
    if (x === 0 && y === 0) {
      return;
    }
    moving = true;
    void move(x, y)
      .catch(() => undefined)
      .finally(() => requestAnimationFrame(() => (moving = false)));
  };
  const onUp = () => {
    from = null;
  };

  document.addEventListener('pointerdown', onDown);
  document.addEventListener('pointermove', onMove);
  document.addEventListener('pointerup', onUp);
  document.addEventListener('pointercancel', onUp);
  return () => {
    document.removeEventListener('pointerdown', onDown);
    document.removeEventListener('pointermove', onMove);
    document.removeEventListener('pointerup', onUp);
    document.removeEventListener('pointercancel', onUp);
  };
}
