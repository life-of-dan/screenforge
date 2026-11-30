import { sourcesBridge } from './modules/sources/bridge';
import { recordingBridge } from './modules/recording/bridge';
import { appBridge } from './modules/app/bridge';
import { libraryBridge } from './modules/library/bridge';
import { presetsBridge } from './modules/presets/bridge';
import { settingsBridge } from './modules/settings/bridge';
import { exportBridge } from './modules/export/bridge';
import { updaterBridge } from './modules/updater/bridge';
import { ffmpegBridge } from './modules/ffmpeg/bridge';
import { captionsBridge } from './modules/captions/bridge';
import { teleprompterBridge } from './modules/teleprompter/bridge';
import { sceneOverlayBridge } from './modules/scene-overlay/bridge';
import { cameraPreviewBridge } from './modules/camera-preview/bridge';
import { areaSelectorBridge } from './modules/area-selector/bridge';
import { displayPickerBridge } from './modules/display-picker/bridge';
import { importBridge } from './modules/import/bridge';
import { directorBridge } from './modules/director/bridge';
import { featuresBridge } from './modules/features/bridge';
import { shareBridge } from './modules/share/bridge';
import { whatsNewBridge } from './modules/whats-new/bridge';
import { screenshotBridge } from './modules/screenshot/bridge';
import { captureShortcutsBridge } from './modules/capture-shortcuts/bridge';
import { onboardingBridge } from './modules/onboarding/bridge';

/**
 * The API the app's pages use, `window.screenforge`, but for what only the shell can do. Electron's
 * preload script and the Rust app's `crates/app/bridge` both serve it, over their own IPC.
 */
export const screenforgeBridge = {
  ...sourcesBridge,
  ...recordingBridge,
  ...appBridge,
  ...libraryBridge,
  ...presetsBridge,
  ...settingsBridge,
  ...exportBridge,
  ...updaterBridge,
  ...ffmpegBridge,
  ...captionsBridge,
  ...teleprompterBridge,
  ...sceneOverlayBridge,
  ...cameraPreviewBridge,
  ...areaSelectorBridge,
  ...displayPickerBridge,
  ...importBridge,
  ...directorBridge,
  ...featuresBridge,
  ...shareBridge,
  ...whatsNewBridge,
  ...screenshotBridge,
  ...captureShortcutsBridge,
  ...onboardingBridge,
};
