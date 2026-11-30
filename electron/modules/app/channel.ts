import { app } from 'electron';
import { CH } from '../../channels';
import { handleChannel, listenChannel } from '../../lib/ipc-main';
import {
  getAppVersion,
  getDiagnosticLogFilePath,
  readDiagnosticLog,
  prepareRecordingStartPermissions,
  prepareScreenshotPermissions,
  requestScreenAccess,
  focusWindow,
  getStartupPermissionStatuses,
  openSystemSettings,
  openExternalUrl,
  relaunchApp,
  requestMediaAccess,
  showSystemWarning,
  writeDiagnosticLog,
  saveScreenshot,
  saveMusic,
} from './service';

/**
 * Renderer diagnostics, such as the export speed lines. Export test runs need
 * it too, and they register nothing else from this module.
 */
export function registerDiagnosticLogChannel(): void {
  listenChannel<[string, unknown?]>(CH.app.WRITE_DIAGNOSTIC_LOG, (scope, payload) => {
    writeDiagnosticLog(scope, payload);
  });
}

export function registerAppChannels(): void {
  listenChannel(CH.app.QUIT, () => app.quit());
  listenChannel(CH.app.RELAUNCH, () => relaunchApp());
  listenChannel<[string]>(CH.app.SYSTEM_WARNING, (message) => showSystemWarning(message));
  handleChannel<[], string>(CH.app.GET_APP_VERSION, () => getAppVersion());
  handleChannel(CH.app.PREPARE_RECORDING_START_PERMISSIONS, () =>
    prepareRecordingStartPermissions(),
  );
  handleChannel(CH.app.PREPARE_SCREENSHOT_PERMISSIONS, () => prepareScreenshotPermissions());
  handleChannel(CH.app.GET_STARTUP_PERMISSION_STATUSES, () => getStartupPermissionStatuses());
  handleChannel(CH.app.REQUEST_SCREEN_ACCESS, () => requestScreenAccess());
  handleChannel(CH.app.REQUEST_MEDIA_ACCESS, (permission) => requestMediaAccess(permission));
  handleChannel<[], string>(CH.app.GET_LOG_FILE_PATH, () => getDiagnosticLogFilePath());
  handleChannel<[], string>(CH.app.READ_LOG_FILE, () => readDiagnosticLog());
  registerDiagnosticLogChannel();
  listenChannel<[string]>(CH.app.OPEN_EXTERNAL_URL, (url) => {
    void openExternalUrl(url);
  });
  listenChannel<[Parameters<typeof openSystemSettings>[0]]>(
    CH.app.OPEN_SYSTEM_SETTINGS,
    (permission) => {
      void openSystemSettings(permission);
    },
  );
  listenChannel<[Parameters<typeof focusWindow>[0]]>(CH.app.FOCUS_WINDOW, (target) => {
    void focusWindow(target);
  });
  handleChannel<[Uint8Array], string>(CH.app.SAVE_SCREENSHOT, (png) => saveScreenshot(png));
  handleChannel<[string, string], { filePath: string; duration: number }>(
    CH.music.SAVE,
    (srcPath, projectId) => saveMusic(srcPath, projectId),
  );
}
