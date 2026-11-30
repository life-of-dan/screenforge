import { contextBridge, webUtils } from 'electron';
import { screenforgeBridge } from './bridge';

contextBridge.exposeInMainWorld('screenforge', {
  ...screenforgeBridge,
  getPathForFile: (file: File) => webUtils.getPathForFile(file),
});
