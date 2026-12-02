import { CH } from '../channels';
import { createInvokeBridge } from '../ipc';

export const ffmpegBridge = {
  checkFFmpegStatus: createInvokeBridge<[], { available: boolean }>(CH.ffmpeg.SETUP_STATUS),
};
