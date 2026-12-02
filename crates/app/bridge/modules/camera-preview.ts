import { CH } from '../channels';
import { createSendBridge } from '../ipc';

export const cameraPreviewBridge = {
  closeCameraPreview: createSendBridge<[]>(CH.cameraPreview.CLOSE),
};
