import { sourcesBridge } from './modules/sources';
import { recordingBridge } from './modules/recording';
import { appBridge } from './modules/app';
import { libraryBridge } from './modules/library';
import { presetsBridge } from './modules/presets';
import { settingsBridge } from './modules/settings';
import { exportBridge } from './modules/export';
import { ffmpegBridge } from './modules/ffmpeg';
import { captionsBridge } from './modules/captions';
import { teleprompterBridge } from './modules/teleprompter';
import { sceneOverlayBridge } from './modules/scene-overlay';
import { cameraPreviewBridge } from './modules/camera-preview';
import { areaSelectorBridge } from './modules/area-selector';
import { displayPickerBridge } from './modules/display-picker';
import { importBridge } from './modules/import';
import { screenshotBridge } from './modules/screenshot';
import { captureShortcutsBridge } from './modules/capture-shortcuts';
import { onboardingBridge } from './modules/onboarding';

/**
 * What the app's pages ask of it, `window.screenforge`, but for what `main.ts` adds.
 */
export const screenforgeBridge = {
  ...sourcesBridge,
  ...recordingBridge,
  ...appBridge,
  ...libraryBridge,
  ...presetsBridge,
  ...settingsBridge,
  ...exportBridge,
  ...ffmpegBridge,
  ...captionsBridge,
  ...teleprompterBridge,
  ...sceneOverlayBridge,
  ...cameraPreviewBridge,
  ...areaSelectorBridge,
  ...displayPickerBridge,
  ...importBridge,
  ...screenshotBridge,
  ...captureShortcutsBridge,
  ...onboardingBridge,
};
