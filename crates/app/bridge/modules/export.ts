import { CH } from '../channels';
import { createInvokeBridge, createSubscription } from '../ipc';
import type { ExportFormat, ExportProgress, ExportRuntimeStats, ExportSourceInfo } from 'src/types';

export const exportBridge = {
  cancelExport: createInvokeBridge<[string], void>(CH.export.CANCEL),
  pickExportPath: createInvokeBridge<[string, ExportFormat, string?], string | null>(
    CH.export.PICK_PATH,
  ),
  suggestExportPath: createInvokeBridge<[string, ExportFormat, string?], string>(
    CH.export.SUGGEST_PATH,
  ),
  revealExportInFolder: createInvokeBridge<[string], void>(CH.export.REVEAL_IN_FOLDER),
  onExportProgress: createSubscription<ExportProgress>(CH.export.PROGRESS),
  probeExportSource: createInvokeBridge<[string], ExportSourceInfo>(CH.export.PROBE_SOURCE),
  getExportStats: createInvokeBridge<[string | undefined], ExportRuntimeStats>(CH.export.GET_STATS),
  checkFileExists: createInvokeBridge<[string], boolean>(CH.export.FILE_EXISTS),
};
