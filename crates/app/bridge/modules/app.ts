import { CH } from '../channels';
import { createInvokeBridge, createSendBridge } from '../ipc';
import type { ToolbarShapeRect, WindowFocusTarget } from 'src/types';

export const appBridge = {
  getAppVersion: createInvokeBridge<[], string>(CH.app.GET_APP_VERSION),
  writeDiagnosticLog: createSendBridge<[string, unknown?]>(CH.app.WRITE_DIAGNOSTIC_LOG),
  openExternalUrl: createSendBridge<[string]>(CH.app.OPEN_EXTERNAL_URL),
  minimizeToDock: createSendBridge<[]>(CH.app.MINIMIZE_TO_DOCK),
  focusWindow: createSendBridge<[WindowFocusTarget]>(CH.app.FOCUS_WINDOW),
  setToolbarMouseInteractivity: createSendBridge<[boolean]>(CH.app.SET_TOOLBAR_MOUSE_INTERACTIVITY),
  setToolbarShape: createSendBridge<[ToolbarShapeRect[]]>(CH.app.SET_TOOLBAR_SHAPE),
  showMain: createSendBridge<[]>(CH.app.SHOW_MAIN),
  showToolbar: createSendBridge<[]>(CH.app.SHOW_TOOLBAR),
  systemWarning: createSendBridge<[string]>(CH.app.SYSTEM_WARNING),
  saveScreenshot: createInvokeBridge<[Uint8Array], string>(CH.app.SAVE_SCREENSHOT),
  saveMusic: createInvokeBridge<[string, string], { filePath: string; duration: number }>(
    CH.music.SAVE,
  ),
};
