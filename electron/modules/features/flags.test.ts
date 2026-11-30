import { describe, expect, it } from 'vitest';
import { resolveFeatureFlags } from './flags';

describe('resolveFeatureFlags', () => {
  it('is on in development builds and off in packaged ones', () => {
    expect(resolveFeatureFlags(false, {})).toEqual({
      directorSharing: true,
      chunkedExport: true,
      fastExportEdges: true,
      betaUpdates: true,
    });
    expect(Object.values(resolveFeatureFlags(true, {}))).toEqual([false, false, false, false]);
  });

  it('lets the environment force one flag', () => {
    const env = { SCREENFORGE_FEATURE_CHUNKED_EXPORT: ' 1 ' };
    expect(resolveFeatureFlags(true, env)).toMatchObject({
      chunkedExport: true,
      directorSharing: false,
    });
    expect(resolveFeatureFlags(false, { SCREENFORGE_FEATURE_BETA_UPDATES: '0' }).betaUpdates).toBe(
      false,
    );
  });

  it('ignores any other value', () => {
    expect(
      resolveFeatureFlags(true, { SCREENFORGE_FEATURE_CHUNKED_EXPORT: 'yes' }).chunkedExport,
    ).toBe(false);
  });
});
