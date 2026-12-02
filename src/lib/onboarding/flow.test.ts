import { describe, expect, it } from 'vitest';
import {
  getNextStep,
  getOnboardingWindowHeight,
  getPreviousStep,
  ONBOARDING_STEPS as steps,
} from './flow';

describe('onboarding steps', () => {
  it('moves forward and back within the steps', () => {
    expect(getNextStep(steps, 'welcome')).toBe('preferences');
    expect(getNextStep(steps, 'first-recording')).toBe('first-recording');
    expect(getPreviousStep(steps, 'preferences')).toBe('welcome');
    expect(getPreviousStep(steps, 'welcome')).toBe('welcome');
  });
});

describe('getOnboardingWindowHeight', () => {
  it('fits the content: picture, 32px to the button, 40px under it', () => {
    // 372 (picture, dots, 24px) + 80 content + 32 + 44 button + 40 inset
    expect(getOnboardingWindowHeight({ contentHeight: 80, hasSecondaryAction: false })).toBe(568);
  });

  it('makes room for the text button and keeps its text 40px from the edge', () => {
    // + 8 gap + 28 text button, and a 36px inset because that button has 4px of air
    expect(getOnboardingWindowHeight({ contentHeight: 80, hasSecondaryAction: true })).toBe(600);
  });
});
