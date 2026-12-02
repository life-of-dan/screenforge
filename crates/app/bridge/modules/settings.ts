import { CH } from '../channels';
import { createInvokeBridge } from '../ipc';

export interface AppSettings {
  language: string;
  /** Version whose release notes were last offered in "What's new"; absent before the first check. */
  lastSeenVersion?: string;
  /** Whether the first start's window is done with; absent before it first ran. */
  onboarding?: { completed: boolean };
}

export const settingsBridge = {
  getSettings: createInvokeBridge<[], AppSettings>(CH.settings.GET),
  saveSettings: createInvokeBridge<[Partial<AppSettings>], AppSettings>(CH.settings.SAVE),
};
