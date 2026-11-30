import { screenforgeBridge } from '../../../electron/bridge';
import { normalizeSavedProject } from 'src/lib/effects/frame';
import { decideWhatsNew } from 'src/lib/whatsNew/decision';
import type {
  DisplayPickerPurpose,
  ExportResult,
  LiveEditsApi,
  LiveRequest,
  NativeDevice,
  NativeDevices,
  NativeExportRequest,
  PickableWindow,
  PreviewCopiesApi,
  RenderedFrame,
  SavedProject,
  ScreenforgeAPI,
  ScreenshotCaptureData,
  StoredProjectLike,
  WindowPickerApi,
} from 'src/types';
import { createScreenforgeFileUrl } from 'src/lib/screenforge-url';
import { watchDrags } from './drag';
import { call, createSubscription, createVoidSubscription } from './ipc';
import { watchPlayers } from './player';

// Runs before the app's own code and gives it `window.screenforge`, as Electron's preload does.

declare global {
  interface Window {
    /** Where the app's media server is, set by the Rust side before the page loads. */
    __SCREENFORGE_MEDIA__?: string;
  }
}

// A page here cannot learn where a picked or dropped file is, so it is named and its bytes are sent.
const pickedFiles = new Map<string, File>();

const getPathForFile = (file: File): string => {
  const name = `picked:${pickedFiles.size}/${file.name}`;
  pickedFiles.set(name, file);
  return name;
};

const saveMusic: ScreenforgeAPI['saveMusic'] = async (source, projectId) => {
  const file = pickedFiles.get(source);
  if (!file) {
    return screenforgeBridge.saveMusic(source, projectId);
  }
  pickedFiles.delete(source);
  return call('music:save', [await file.arrayBuffer(), projectId, file.name]);
};

const consumeWhatsNewOnLaunch: ScreenforgeAPI['consumeWhatsNewOnLaunch'] = async () => {
  const { currentVersion, isExistingInstall, settings } = await call<{
    currentVersion: string;
    isExistingInstall: boolean;
    settings: { lastSeenVersion?: string };
  }>('whats-new:launch', []);
  const { show, sinceVersion, markSeen } = decideWhatsNew({
    lastSeenVersion: settings.lastSeenVersion ?? null,
    currentVersion,
    isExistingInstall,
  });
  if (markSeen) {
    await call('settings:save', [{ lastSeenVersion: currentVersion }]);
  }
  return { show, sinceVersion, currentVersion };
};

const nativeDevices: NativeDevices = {
  microphones: () => call<NativeDevice[]>('devices:microphones', []),
  openMicrophone: (id) => call<{ id: string }>('devices:open-microphone', [id]),
  closeMicrophone: () => call<void>('devices:close-microphone', []),
  onLevel: createSubscription<number>('devices:level'),
  cameras: () => call<NativeDevice[]>('devices:cameras', []),
  openCamera: (id) => call<{ id: string }>('devices:open-camera', [id]),
  closeCamera: () => call<void>('devices:close-camera', []),
};

const windowPicker: WindowPickerApi = {
  windows: () => call<PickableWindow[]>('window-picker:windows', []),
  confirm: (address) => call<void>('window-picker:confirm', [address]),
  cancel: () => {
    void call('window-picker:cancel', []);
  },
};

// Every monitor gets an overlay to draw an area on, so there is none to pick first.
const pickDisplay = (purpose: DisplayPickerPurpose): Promise<number | null | undefined> =>
  purpose === 'area' ? Promise.resolve(undefined) : screenforgeBridge.pickDisplay(purpose);

// Stills are too large to be sent with the news of them, so they are read from a file.
const onStill = createSubscription<Omit<ScreenshotCaptureData, 'png'> & { file: string }>(
  'screenshot:captured',
);
const readStill = async (file: string): Promise<Uint8Array<ArrayBuffer>> => {
  const reply = await fetch(createScreenforgeFileUrl(file));
  const png = new Uint8Array(await reply.arrayBuffer());
  void call('screenshot:read', [file]);
  return png;
};

const onScreenshotCaptured: ScreenforgeAPI['onScreenshotCaptured'] = (cb) =>
  onStill(({ file, ...capture }) => {
    void (async () => {
      const png = await readStill(file);
      cb({ ...capture, windowTitle: capture.windowTitle ?? undefined, png });
    })().catch((error: unknown) => console.error('[screenshot:captured]', error));
  });

const renderFrame = async (
  project: NativeExportRequest['project'],
  time: number,
): Promise<RenderedFrame> => {
  const made = await call<{ file: string; width: number; height: number }>('preview:frame', [
    project,
    time,
  ]);
  return { png: await readStill(made.file), width: made.width, height: made.height };
};

const previewCopies: PreviewCopiesApi = {
  source: (recording) => call<string>('preview:source', [recording]),
  onReady: createSubscription<{ recording: string; preview: string }>('preview:ready'),
};

const projectNow = async (made: Promise<StoredProjectLike>) => normalizeSavedProject(await made);

const liveEdits: LiveEditsApi = {
  onRequest: createSubscription<LiveRequest>('live:request'),
  onChanged: createVoidSubscription('live:changed'),
  ready: () => {
    void call('live:ready', []);
  },
  answer: (number, value, error) => {
    void call('live:answer', [number, value, error ?? null]);
  },
  apply: async (project, operations, revision) => {
    const made = await call<{ project: StoredProjectLike; done: string[]; duration: number }>(
      'live:apply',
      [project, operations, revision],
    );
    return { ...made, project: normalizeSavedProject(made.project) };
  },
  save: (project, revision) => projectNow(call('live:save', [project, revision])),
  undo: (id) => projectNow(call('live:undo', [id])),
};

watchPlayers();
watchDrags((x, y) => call('app:drag-window', [x, y]));

window.screenforge = {
  ...screenforgeBridge,
  mediaBase: window.__SCREENFORGE_MEDIA__,
  // Older projects are brought up to date here, by the code the editor itself uses.
  getProjects: async () =>
    ((await screenforgeBridge.getProjects()) as StoredProjectLike[]).map(normalizeSavedProject),
  saveProject: async (project: SavedProject) =>
    normalizeSavedProject(await screenforgeBridge.saveProject(normalizeSavedProject(project))),
  nativeDevices,
  liveEdits,
  previewCopies,
  renderFrame,
  pickDisplay,
  pickWindow: () => call<string | null>('window-picker:open', []),
  windowPicker,
  cameraPicture: (seen: number) =>
    call<{ number: number; jpeg: string } | null>('camera-preview:picture', [seen]),
  onPauseRequested: createVoidSubscription('recording:pause-requested'),
  onScreenshotCaptured,
  renderProject: (request: NativeExportRequest) => call<ExportResult>('export:render', [request]),
  consumeWhatsNewOnLaunch,
  getPathForFile,
  saveMusic,
} as unknown as ScreenforgeAPI;
