import { CH } from '../channels';
import {
  createInvokeBridge,
  createSendBridge,
  createSubscription,
  createVoidSubscription,
} from '../ipc';
import type {
  AreaCrop,
  ConcatRecordingsOptions,
  CursorEvent,
  RecordingArea,
  RecordingBoundsSample,
  RecordingResult,
  RecordingSourceLostReason,
  SelectedArea,
  SystemAudioSupport,
} from 'src/types';

export const recordingBridge = {
  startRecording: createInvokeBridge<[string, SelectedArea | null | undefined], void>(
    CH.recording.START,
  ),
  stopRecording: createInvokeBridge<
    [],
    {
      mouseData: CursorEvent[];
      startTime: number;
      stopTime: number;
      durationMs: number;
      recordingArea: RecordingArea;
      captureBoundsTimeline?: RecordingBoundsSample[];
      hasEmbeddedAudio: boolean;
      filePath: string;
      areaCrop?: AreaCrop;
      cameraPath?: string | null;
    }
  >(CH.recording.STOP),
  getSystemAudioSupport: createInvokeBridge<[], SystemAudioSupport>(
    CH.recording.GET_SYSTEM_AUDIO_SUPPORT,
  ),
  pauseRecording: createSendBridge<[]>(CH.recording.PAUSE),
  resumeRecording: createSendBridge<[]>(CH.recording.RESUME),
  discardRecording: createInvokeBridge<[], void>(CH.recording.DISCARD),
  recordingFinished: createSendBridge<[RecordingResult]>(CH.recording.FINISHED),
  recordingFailed: createSendBridge<[string]>(CH.recording.FAILED),
  recordingProcessing: createSendBridge<[]>(CH.recording.PROCESSING),
  onRecordingProcessing: createVoidSubscription(CH.recording.PROCESSING),

  /** A recording is under way: the toolbar leaves the monitor that is recorded. */
  hideToolbar: createSendBridge<[]>(CH.recording.HIDE_TOOLBAR),
  onRecordingLoad: createSubscription<RecordingResult>(CH.recording.LOAD),
  onRecordingFailed: createSubscription<string>(CH.recording.FAILED),
  onStopRequested: createVoidSubscription(CH.recording.STOP_REQUESTED),
  /** The recorded display went away mid-recording; the toolbar stops and explains why. */
  onRecordingSourceLost: createSubscription<{ reason: RecordingSourceLostReason }>(
    CH.recording.SOURCE_LOST,
  ),
  activateAppendMode: createSendBridge<[]>(CH.recording.ACTIVATE_APPEND_MODE),
  getAppendMode: createInvokeBridge<[], boolean>(CH.recording.GET_APPEND_MODE),
  clearAppendMode: createInvokeBridge<[], void>(CH.recording.CLEAR_APPEND_MODE),
  concatRecordings: createInvokeBridge<[string, string, ConcatRecordingsOptions?], string>(
    CH.recording.CONCAT,
  ),
  reencodeRecording: createInvokeBridge<[string], string>(CH.recording.REENCODE),
};
