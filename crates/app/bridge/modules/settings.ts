import { CH } from '../channels';
import { createInvokeBridge } from '../ipc';
import type { OnboardingRecord } from 'src/lib/onboarding/decision';

export interface AppSettings {
  language: string;
  /** Version whose release notes were last offered in "What's new"; absent before the first check. */
  lastSeenVersion?: string;
  /** First-run onboarding: done, or the step to reopen at; absent before it first ran. */
  onboarding?: OnboardingRecord;
}

export const settingsBridge = {
  getSettings: createInvokeBridge<[], AppSettings>(CH.settings.GET),
  saveSettings: createInvokeBridge<[Partial<AppSettings>], AppSettings>(CH.settings.SAVE),
};
