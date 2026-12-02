import { CH } from '../channels';
import { createInvokeBridge, createSubscription } from '../ipc';
import type { FeatureFlags } from 'src/types';

export const featuresBridge = {
  getFeatureFlags: createInvokeBridge<[], FeatureFlags>(CH.features.GET),
  onFeatureFlagsChanged: createSubscription<FeatureFlags>(CH.features.CHANGED),
};
