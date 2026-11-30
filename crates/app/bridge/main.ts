import { screenforgeBridge } from '../../../electron/bridge';
import { normalizeSavedProject } from 'src/lib/effects/frame';
import { decideWhatsNew } from 'src/lib/whatsNew/decision';
import type {
  ExportResult,
  NativeExportRequest,
  SavedProject,
  ScreenforgeAPI,
  StoredProjectLike,
} from 'src/types';
import { call } from './ipc';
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

watchPlayers();

window.screenforge = {
  ...screenforgeBridge,
  mediaBase: window.__SCREENFORGE_MEDIA__,
  // Older projects are brought up to date here, by the code the editor itself uses.
  getProjects: async () =>
    ((await screenforgeBridge.getProjects()) as StoredProjectLike[]).map(normalizeSavedProject),
  saveProject: async (project: SavedProject) =>
    normalizeSavedProject(await screenforgeBridge.saveProject(normalizeSavedProject(project))),
  renderProject: (request: NativeExportRequest) => call<ExportResult>('export:render', [request]),
  consumeWhatsNewOnLaunch,
  getPathForFile,
  saveMusic,
} as unknown as ScreenforgeAPI;
