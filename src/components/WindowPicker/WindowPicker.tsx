import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { PickableWindow } from 'src/types';
import { windowAt } from './windowAt';

// The same dim as the area selector.
const SCRIM = 'rgba(0,0,0,0.65)';
const REFRESH_MS = 400;

/**
 * Covers one monitor while choosing a window to capture: the one under the pointer is lit, and
 * clicking picks it. Esc cancels.
 */
export const WindowPicker = () => {
  const { t } = useTranslation('toolbar');
  const [windows, setWindows] = useState<PickableWindow[]>([]);
  const [pointer, setPointer] = useState<{ x: number; y: number } | null>(null);
  const picker = window.screenforge.windowPicker;

  useEffect(() => {
    let live = true;
    const refresh = () =>
      picker
        ?.windows()
        .then((found) => live && setWindows(found))
        .catch(() => undefined);
    void refresh();
    // Windows can be moved by their keyboard shortcuts meanwhile.
    const timer = window.setInterval(() => void refresh(), REFRESH_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [picker]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        picker?.cancel();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [picker]);

  const pointed = pointer && windowAt(windows, pointer);

  return (
    <div
      className="fixed inset-0 cursor-pointer select-none overflow-hidden"
      style={{ background: pointed ? 'transparent' : SCRIM }}
      onMouseMove={(event) => setPointer({ x: event.clientX, y: event.clientY })}
      onMouseLeave={() => setPointer(null)}
      onClick={(event) => {
        const picked = windowAt(windows, { x: event.clientX, y: event.clientY });
        if (picked) {
          void picker?.confirm(picked.address);
        } else {
          picker?.cancel();
        }
      }}
    >
      {pointed && (
        <div
          data-testid="picked-window"
          className="pointer-events-none absolute rounded-md"
          style={{
            left: pointed.x,
            top: pointed.y,
            width: pointed.width,
            height: pointed.height,
            boxShadow: `inset 0 0 0 2px var(--primary), 0 0 0 9999px ${SCRIM}`,
          }}
        >
          <div className="absolute left-1/2 top-1/2 flex max-w-[280px] -translate-x-1/2 -translate-y-1/2 flex-col rounded-xl bg-sf-panel p-4 text-center">
            <span className="truncate text-sm font-medium text-sf-primary">{pointed.app}</span>
            <span className="truncate text-xs text-sf-secondary">{pointed.title}</span>
          </div>
        </div>
      )}
      <div className="pointer-events-none absolute bottom-10 left-1/2 -translate-x-1/2 rounded-full bg-sf-panel px-4 py-2 text-xs text-sf-secondary">
        {t('windowPick_hint')}
      </div>
    </div>
  );
};
