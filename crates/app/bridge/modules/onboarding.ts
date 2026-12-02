import { CH } from '../channels';
import { createSendBridge } from '../ipc';
import type { OnboardingOutcome } from 'src/lib/onboarding/flow';

export const onboardingBridge = {
  resizeOnboardingWindow: createSendBridge<[number]>(CH.onboarding.RESIZE),
  finishOnboarding: createSendBridge<[OnboardingOutcome]>(CH.onboarding.FINISH),
};
