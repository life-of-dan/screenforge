import { CH } from '../channels';
import { createInvokeBridge } from '../ipc';
import type { DesktopSource, DisplayInfo } from 'src/types';

export const sourcesBridge = {
  getSources: createInvokeBridge<[], DesktopSource[]>(CH.sources.GET),
  /** The attached displays, in OS order. Cheap: it captures nothing, so it can be asked often. */
  getDisplays: createInvokeBridge<[], DisplayInfo[]>(CH.sources.DISPLAYS),
  /** The screen source that shows a display, or null when the screens can't be listed. */
  getScreenSourceForDisplay: createInvokeBridge<[displayId: number], string | null>(
    CH.sources.SOURCE_FOR_DISPLAY,
  ),
};
