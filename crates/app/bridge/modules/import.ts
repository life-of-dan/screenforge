import { CH } from '../channels';
import { createInvokeBridge, createSubscription } from '../ipc';
import type { RecordingResult } from 'src/types';

export const importBridge = {
  importVideo: createInvokeBridge<[], RecordingResult | null>(CH.import.PICK),
  importVideoForInsert: createInvokeBridge<[], RecordingResult | null>(CH.import.PICK_FOR_INSERT),
  onImportTriggeredFromTray: createSubscription<RecordingResult>(CH.import.TRIGGER),
};
