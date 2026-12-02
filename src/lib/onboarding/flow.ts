export type OnboardingStep = 'welcome' | 'preferences' | 'first-recording';

/** How onboarding ends: straight into a recording, or into the editor. */
export type OnboardingOutcome = 'record' | 'editor';

export const ONBOARDING_STEPS: OnboardingStep[] = ['welcome', 'preferences', 'first-recording'];

export const getNextStep = (steps: OnboardingStep[], current: OnboardingStep): OnboardingStep =>
  steps[Math.min(steps.length - 1, steps.indexOf(current) + 1)];

export const getPreviousStep = (steps: OnboardingStep[], current: OnboardingStep): OnboardingStep =>
  steps[Math.max(0, steps.indexOf(current) - 1)];

// Fixed parts of the window, in px. The picture and dots end at 348; the copy starts 24px below.
export const ONBOARDING_WIDTH = 600;
const CONTENT_TOP = 372;
const CONTENT_TO_BUTTON = 32;
const BUTTON_HEIGHT = 44;
const SECONDARY_GAP = 8;
const SECONDARY_HEIGHT = 28;
// 40px under the last thing at the bottom; the text button has 4px of air inside its box.
const BOTTOM_INSET = 40;
const BOTTOM_INSET_UNDER_TEXT_BUTTON = 36;

export const getOnboardingWindowHeight = ({
  contentHeight,
  hasSecondaryAction,
}: {
  contentHeight: number;
  hasSecondaryAction: boolean;
}): number =>
  CONTENT_TOP +
  contentHeight +
  CONTENT_TO_BUTTON +
  BUTTON_HEIGHT +
  (hasSecondaryAction
    ? SECONDARY_GAP + SECONDARY_HEIGHT + BOTTOM_INSET_UNDER_TEXT_BUTTON
    : BOTTOM_INSET);

export const ONBOARDING_BOTTOM_INSET = BOTTOM_INSET;
export const ONBOARDING_BOTTOM_INSET_UNDER_TEXT_BUTTON = BOTTOM_INSET_UNDER_TEXT_BUTTON;
