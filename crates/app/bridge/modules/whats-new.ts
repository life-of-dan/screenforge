import { CH } from '../channels';
import { createInvokeBridge } from '../ipc';

export interface WhatsNewLaunchState {
  /** Open the dialog now. */
  show: boolean;
  /** Show releases newer than this; null means only `currentVersion`. */
  sinceVersion: string | null;
  currentVersion: string;
}

export const whatsNewBridge = {
  consumeWhatsNewOnLaunch: createInvokeBridge<[], WhatsNewLaunchState>(
    CH.whatsNew.CONSUME_ON_LAUNCH,
  ),
};
