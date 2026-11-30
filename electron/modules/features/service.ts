import { app } from 'electron';
import { resolveFeatureFlags } from './flags';
import type { FeatureFlags } from '../../../src/types/index';

export function getFeatureFlags(): FeatureFlags {
  return resolveFeatureFlags(app.isPackaged, process.env);
}
