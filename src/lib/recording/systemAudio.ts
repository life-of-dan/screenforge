import type { SystemAudioSupport } from '../../types';

/**
 * The `toolbar` namespace key saying that system audio won't be in the recording, or null when it
 * will be (or support isn't known yet).
 */
export function getSystemAudioNoticeKey(support: SystemAudioSupport | null): string | null {
  return !support || support.supported ? null : 'systemAudioUnsupported';
}
