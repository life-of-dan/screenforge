import type { FeatureFlags } from '../../../src/types/index';

/** The environment variable that forces each flag: '1' turns it on, '0' off. */
export const FEATURE_FLAG_VARIABLES: Record<keyof FeatureFlags, string> = {
  directorSharing: 'SCREENFORGE_FEATURE_DIRECTOR_SHARING',
  chunkedExport: 'SCREENFORGE_FEATURE_CHUNKED_EXPORT',
  fastExportEdges: 'SCREENFORGE_FEATURE_FAST_EXPORT_EDGES',
  betaUpdates: 'SCREENFORGE_FEATURE_BETA_UPDATES',
};

/**
 * The feature flags, decided on this machine: on in development builds and off in packaged ones,
 * unless the environment says otherwise. Nothing is asked of a server.
 */
export function resolveFeatureFlags(
  isPackaged: boolean,
  env: Record<string, string | undefined>,
): FeatureFlags {
  const names = Object.keys(FEATURE_FLAG_VARIABLES) as (keyof FeatureFlags)[];
  return Object.fromEntries(
    names.map((name) => {
      const override = env[FEATURE_FLAG_VARIABLES[name]]?.trim();
      return [name, override === '1' ? true : override === '0' ? false : !isPackaged];
    }),
  ) as unknown as FeatureFlags;
}
