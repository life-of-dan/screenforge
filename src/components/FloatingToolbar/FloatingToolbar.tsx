import { useState, useRef, useEffect, useCallback, useEffectEvent, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { motion, AnimatePresence, useDragControls, useReducedMotion } from 'framer-motion';
import { ChevronDown } from 'lucide-react';
import {
  IconX,
  IconHome,
  IconPlayerPauseFilled,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
  IconDeviceDesktop,
  IconAppWindow,
  IconPlayerRecordFilled,
  IconCheck,
  IconVideo,
  IconVideoOff,
  IconTrash,
  IconMoreVertical,
  IconScript,
  IconCrop,
  IconCamera,
  IconPointer,
} from 'src/lib/icons';
import { formatShortcut } from 'src/lib/captureShortcuts';
import { readableErrorMessage } from 'src/lib/ipcError';
import {
  Button,
  DropdownMenu,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  Spinner,
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '../../lib/ui';
import type {
  DesktopSource,
  DisplayPickerPurpose,
  CursorEvent,
  SystemAudioSupport,
  ToolbarShapeRect,
  ScreenshotCaptureRequest,
  RegisteredCaptureShortcuts,
  RecordingCaptureSource,
  SelectedArea,
  NativeDevice,
} from '../../types/index';
import { FloatingToolbarMic } from './_components/FloatingToolbarMic';
import { getSystemAudioNoticeKey } from '../../lib/recording/systemAudio';
import { FloatingToolbarMenuEmptyState } from './_components/FloatingToolbarMenuEmptyState';

type SourceTab = 'display' | 'window' | 'area';
type RecordState = 'idle' | 'countdown' | 'recording' | 'paused';

const VIDEO_STOP_TIMEOUT_MS = 15000;
// Clicks go through the toolbar's window but where the toolbar is, which the page measures and tells.
const SHAPE_MEASURE_INTERVAL_MS = 200;
// Room around it, for the handle that shows when it is pointed at.
const SHAPE_PAD = 24;
const Divider = () => {
  return <div className="h-6 w-px bg-sf-border-lt" />;
};

/**
 * One spring drives every part of the Video ↔ Screenshot switch, so the pill,
 * the collapsing controls and the shutter move as one gesture. A spring rather
 * than a fixed curve keeps it smooth when the switch is flicked mid-animation;
 * a small bounce gives it life without a wobble.
 */
const MODE_SPRING = { type: 'spring', visualDuration: 0.42, bounce: 0.14 } as const;
/** Content fades lead the spring so nothing is seen squeezing. */
const MODE_FADE = { duration: 0.18, ease: [0.32, 0.72, 0, 1] } as const;
const INSTANT = { duration: 0 } as const;

function formatTime(secs: number): string {
  const m = String(Math.floor(secs / 60)).padStart(2, '0');
  const s = String(secs % 60).padStart(2, '0');
  return `${m}:${s}`;
}

function tabCls(active: boolean, disabled = false) {
  return [
    'flex items-center justify-center rounded-full p-2 transition-all outline-none focus:outline-none focus-visible:outline-none',
    active ? 'bg-[#1e1e22] text-sf-primary shadow-sm' : 'text-sf-secondary hover:text-sf-primary',
    disabled ? 'cursor-not-allowed opacity-40' : 'cursor-pointer',
  ]
    .filter(Boolean)
    .join(' ');
}

function withTimeout<T>(promise: Promise<T>, label: string, timeoutMs: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = window.setTimeout(() => {
      reject(new Error(`${label} timed out after ${timeoutMs}ms`));
    }, timeoutMs);

    promise.then(
      (value) => {
        window.clearTimeout(timer);
        resolve(value);
      },
      (err) => {
        window.clearTimeout(timer);
        reject(err);
      },
    );
  });
}

function getErrorMessage(err: unknown): string {
  return readableErrorMessage(err, 'Could not finish the recording. Please try again.');
}

function logToolbarDiagnostic(scope: string, payload?: unknown): void {
  window.screenforge.writeDiagnosticLog(scope, payload);
}

function resolveSourceIdForTab(
  tab: SourceTab,
  selectedSource: DesktopSource | null,
  sources: DesktopSource[],
  /** The screen source of the monitor picked on its overlay, when several are attached. */
  chosenScreenId: string | null = null,
): string | null {
  if (tab === 'display') {
    return (
      chosenScreenId ??
      (selectedSource?.id?.startsWith('screen') ? selectedSource.id : null) ??
      sources.find((source) => source.id.startsWith('screen'))?.id ??
      'screen:0'
    );
  }

  if (tab === 'window') {
    return selectedSource?.id ?? null;
  }

  if (tab === 'area') {
    return sources.find((source) => source.id.startsWith('screen'))?.id ?? 'screen:0';
  }

  return null;
}

const IRRELEVANT_WINDOW_NAME_PATTERNS = [
  /^gesture overlay$/i,
  /^gesture blocking overlay$/i,
  /^app icon overlay$/i,
  /^window overlay$/i,
  /^app icon window$/i,
  /^window gesture icon$/i,
  /^window gesture overlay$/i,
  /^screenforgetoolbar$/i,
];
const IRRELEVANT_WINDOW_APP_NAME_PATTERNS = [/^screenforge$/i, /^screenforgecapture$/i];

function cleanSourceText(value: string | undefined | null): string | null {
  const trimmed = value?.trim();
  return trimmed ? trimmed : null;
}

function getWindowSourcePrimaryLabel(source: DesktopSource): string {
  return cleanSourceText(source.appName) ?? cleanSourceText(source.name) ?? 'Window';
}

function getWindowSourceTitle(source: DesktopSource): string | null {
  return cleanSourceText(source.windowTitle) ?? cleanSourceText(source.name);
}

function focusDesktopSourceWindow(source: DesktopSource | null): void {
  if (!source?.id.startsWith('window')) {
    return;
  }

  window.screenforge.focusWindow({
    appName: cleanSourceText(source.appName) ?? undefined,
    windowTitle: getWindowSourceTitle(source) ?? undefined,
    sourceId: source.id,
  });
}

function getWindowSourceSubtitle(
  source: DesktopSource,
  duplicatePrimaryLabelCounts: Map<string, number>,
): string | null {
  const primaryLabel = getWindowSourcePrimaryLabel(source);
  const windowTitle = getWindowSourceTitle(source);
  const duplicateCount = duplicatePrimaryLabelCounts.get(primaryLabel) ?? 0;

  if (!windowTitle || windowTitle === primaryLabel) {
    return null;
  }

  return duplicateCount > 1 ? windowTitle : null;
}

function isRelevantWindowSource(source: DesktopSource): boolean {
  if (!source.id.startsWith('window')) {
    return false;
  }

  const appName = cleanSourceText(source.appName);
  const rawName = cleanSourceText(source.name);
  const windowTitle = getWindowSourceTitle(source);

  if (appName && IRRELEVANT_WINDOW_APP_NAME_PATTERNS.some((pattern) => pattern.test(appName))) {
    return false;
  }

  return ![rawName, windowTitle].some((value) =>
    value ? IRRELEVANT_WINDOW_NAME_PATTERNS.some((pattern) => pattern.test(value)) : false,
  );
}

function getWindowSourceRelevance(source: DesktopSource): number {
  let score = 0;
  const primaryLabel = getWindowSourcePrimaryLabel(source);
  const windowTitle = getWindowSourceTitle(source);

  if (source.appIcon) {
    score += 4;
  }

  if (source.appName) {
    score += 3;
  }

  if (source.thumbnail) {
    score += 2;
  }

  if (primaryLabel.length > 0) {
    score += 1;
  }

  if (windowTitle && /^(window|untitled)$/i.test(windowTitle)) {
    score -= 1;
  }

  return score;
}

/** A device, as the browser would list it. */
function asMediaDevice({ id, label }: NativeDevice, kind: MediaDeviceKind): MediaDeviceInfo {
  return { deviceId: id, label, kind, groupId: '', toJSON: () => ({ id, label }) };
}

/** A global shortcut beside a tooltip label, styled like the editor's hotkey hints. */
const ShortcutHint = ({ accelerator }: { accelerator?: string }) =>
  accelerator ? <span className="ml-1 text-sf-muted">{formatShortcut(accelerator)}</span> : null;

export const FloatingToolbar = () => {
  const { t } = useTranslation('toolbar');
  // Microphones and cameras are recorded by the app, not by the page.
  const devices = window.screenforge.nativeDevices;
  const [tab, setTab] = useState<SourceTab>('display');
  // One source picker serves both: Video records it, Screenshot grabs a still.
  const [captureMode, setCaptureMode] = useState<'video' | 'photo'>('video');
  // Global shortcuts that registered, named in the tooltips so people find them.
  const [captureShortcuts, setCaptureShortcuts] = useState<RegisteredCaptureShortcuts>({});
  const reduceMotion = useReducedMotion();
  const modeSpring = reduceMotion ? INSTANT : MODE_SPRING;
  const modeFade = reduceMotion ? INSTANT : MODE_FADE;
  const [recordState, setRecordState] = useState<RecordState>('idle');
  // Before the countdown (append mode, permissions, area) and after Stop
  // (saving, handing the recording to the editor) the toolbar is still busy.
  // A count, so a second Record click can't end the first one's preparation.
  const [preparingRecordings, setPreparingRecordings] = useState(0);
  const [isSavingRecording, setIsSavingRecording] = useState(false);
  const [elapsed, setElapsed] = useState(0);
  const [countdown, setCountdown] = useState(3);
  const [sources, setSources] = useState<DesktopSource[]>([]);
  const [sourcesLoading, setSourcesLoading] = useState(false);
  const [selectedSource, setSelectedSource] = useState<DesktopSource | null>(null);
  // Several monitors: Record and Screenshot ask which one, on an overlay over each.
  /** The display picked for the recording about to start. */
  const recordDisplayIdRef = useRef<number | null>(null);
  const [micEnabled, setMicEnabled] = useState(false);
  const [micLevel, setMicLevel] = useState(0);
  const [micDevices, setMicDevices] = useState<MediaDeviceInfo[]>([]);
  const [selectedMicId, setSelectedMicId] = useState<string | null>(null);
  const [micLoading, setMicLoading] = useState(false);
  const [systemAudioSupport, setSystemAudioSupport] = useState<SystemAudioSupport | null>(null);
  const systemAudioNoticeKey = getSystemAudioNoticeKey(systemAudioSupport);
  const [cameraEnabled, setCameraEnabled] = useState(false);
  const [cameraDevices, setCameraDevices] = useState<MediaDeviceInfo[]>([]);
  const [selectedCameraId, setSelectedCameraId] = useState<string | null>(null);
  const [cameraLoading, setCameraLoading] = useState(false);
  const [windowMenuOpen, setWindowMenuOpen] = useState(false);
  const [micMenuOpen, setMicMenuOpen] = useState(false);
  const [cameraMenuOpen, setCameraMenuOpen] = useState(false);
  const [discardConfirming, setDiscardConfirming] = useState(false);
  const [teleprompterOpen, setTeleprompterOpen] = useState(false);
  const [teleprompterLoading, setTeleprompterLoading] = useState(false);
  const teleprompterLoadingRef = useRef(false);
  const [moreMenuOpen, setMoreMenuOpen] = useState(false);
  const [isAppendMode, setIsAppendMode] = useState(false);
  const [sceneOverlayOpen, setSceneOverlayOpen] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const [selectedArea, setSelectedArea] = useState<SelectedArea | null>(null);

  useEffect(() => {
    window.screenforge.getAppendMode().then(setIsAppendMode);
  }, []);

  useEffect(() => {
    window.screenforge
      .getCaptureShortcuts()
      .then(setCaptureShortcuts)
      .catch(() => undefined);
    // The record shortcut reopens the toolbar ready for video.
    return window.screenforge.onVideoModeRequested(() => setCaptureMode('video'));
  }, []);

  // From the Record click until the recording reaches the editor, a shortcut
  // screenshot would close this toolbar mid-flow, so it waits.
  useEffect(() => {
    window.screenforge.setToolbarRecording(
      recordState !== 'idle' || preparingRecordings > 0 || isSavingRecording,
    );
  }, [recordState, preparingRecordings, isSavingRecording]);
  useEffect(() => () => window.screenforge.setToolbarRecording(false), []);

  useEffect(() => {
    const unsubReady = window.screenforge.onTeleprompterReady(() => {
      teleprompterLoadingRef.current = false;
      setTeleprompterOpen(true);
      setTeleprompterLoading(false);
      setMoreMenuOpen(false);
    });
    const unsubClosed = window.screenforge.onTeleprompterClosed(() => {
      teleprompterLoadingRef.current = false;
      setTeleprompterOpen(false);
      setTeleprompterLoading(false);
    });
    return () => {
      unsubReady();
      unsubClosed();
    };
  }, []);

  useEffect(() => {
    const unsubReady = window.screenforge.onSceneOverlayReady(() => setSceneOverlayOpen(true));
    const unsubClosed = window.screenforge.onSceneOverlayClosed(() => setSceneOverlayOpen(false));
    return () => {
      unsubReady();
      unsubClosed();
    };
  }, []);

  const startTimeRef = useRef(0);
  // What this recording captures, kept for its window bar (RecordingResult.captureSource).
  const captureSourceRef = useRef<RecordingCaptureSource | null>(null);
  const timerRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const recordStateRef = useRef<RecordState>('idle');
  // The recorded display went away while startRecording was still in flight.
  const sourceLostDuringStartRef = useRef(false);
  const micLevelRef = useRef(0);
  const toolbarRootRef = useRef<HTMLDivElement | null>(null);
  const toolbarInteractiveRef = useRef<boolean | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const dragControls = useDragControls();
  const windowSources = useMemo(
    () =>
      sources.filter(isRelevantWindowSource).sort((a, b) => {
        const relevanceDelta = getWindowSourceRelevance(b) - getWindowSourceRelevance(a);
        if (relevanceDelta !== 0) {
          return relevanceDelta;
        }
        return getWindowSourcePrimaryLabel(a).localeCompare(getWindowSourcePrimaryLabel(b));
      }),
    [sources],
  );

  /**
   * Several monitors: covers each with an overlay to click the one to capture. Its id; null when
   * cancelled; undefined when there is nothing to pick (one monitor). The displays are
   * read now (cheap: nothing is captured), as a monitor may have been plugged in or out since the
   * toolbar opened.
   */
  const pickDisplayToCapture = async (
    purpose: DisplayPickerPurpose,
  ): Promise<number | null | undefined> => {
    const displays = await window.screenforge.getDisplays().catch(() => []);
    if (displays.length < 2) {
      return undefined;
    }
    try {
      return await window.screenforge.pickDisplay(purpose);
    } catch (err) {
      console.error('[display] the display picker failed:', err);
      return null;
    }
  };

  /**
   * The screen source that shows a picked display. Null when one was picked but no screen shows
   * it any more (unplugged during the countdown, or Screen Recording revoked): the capture then
   * stops rather than fall back to another monitor. Undefined when no display was picked, where
   * the usual source applies.
   */
  const resolveScreenSourceIdForDisplay = async (
    displayId: number | null | undefined,
  ): Promise<string | null | undefined> => {
    if (displayId === null || displayId === undefined) {
      return undefined;
    }
    const sourceId = await window.screenforge
      .getScreenSourceForDisplay(displayId)
      .catch(() => null);
    logToolbarDiagnostic('toolbar.display.resolved', { displayId, sourceId });
    return sourceId;
  };

  const duplicateWindowAppCounts = useMemo(
    () =>
      windowSources.reduce((counts, source) => {
        const label = getWindowSourcePrimaryLabel(source);
        counts.set(label, (counts.get(label) ?? 0) + 1);
        return counts;
      }, new Map<string, number>()),
    [windowSources],
  );

  const toolbarButtonCls =
    'focus:outline-none focus-visible:outline-none focus-visible:ring-0 focus-visible:border-transparent';

  const handleStartEvent = useEffectEvent(() => {
    void handleStart();
  });

  const handleStopEvent = useEffectEvent(() => {
    void handleStop();
  });

  useEffect(() => {
    if (!selectedSource) {
      return;
    }

    const nextSelectedSource =
      windowSources.find((source) => source.id === selectedSource.id) ?? null;

    if (!nextSelectedSource) {
      setSelectedSource(null);
      return;
    }

    if (
      nextSelectedSource.name !== selectedSource.name ||
      nextSelectedSource.thumbnail !== selectedSource.thumbnail ||
      nextSelectedSource.appIcon !== selectedSource.appIcon ||
      nextSelectedSource.appName !== selectedSource.appName ||
      nextSelectedSource.windowTitle !== selectedSource.windowTitle
    ) {
      setSelectedSource(nextSelectedSource);
    }
  }, [selectedSource, windowSources]);

  useEffect(() => {
    recordStateRef.current = recordState;
  }, [recordState]);

  useEffect(() => {
    window.screenforge
      .getSystemAudioSupport()
      .then(setSystemAudioSupport)
      .catch((err) => {
        console.error('[recording] could not resolve system audio support:', err);
      });
  }, []);

  useEffect(() => {
    if (recordState === 'idle' && micEnabled) {
      setMicLevel(micLevelRef.current);
    }
  }, [micEnabled, recordState]);

  const stopMicStream = useCallback(() => {
    micLevelRef.current = 0;
    setMicLevel(0);
    void devices.closeMicrophone().catch(() => undefined);
  }, [devices]);

  useEffect(
    () =>
      devices.onLevel((level) => {
        micLevelRef.current = level;
        if (recordStateRef.current === 'idle') {
          setMicLevel((prev) => (Math.abs(prev - level) < 0.02 ? prev : level));
        }
      }),
    [devices],
  );

  const refreshMicDevices = useCallback(async () => {
    try {
      const audioInputs = (await devices.microphones()).map((device) =>
        asMediaDevice(device, 'audioinput'),
      );
      setMicDevices(audioInputs);

      if (audioInputs.length === 0) {
        setSelectedMicId(null);
        return;
      }

      setSelectedMicId((current) => {
        if (!current) {
          return audioInputs[0].deviceId;
        }
        return audioInputs.some((device) => device.deviceId === current)
          ? current
          : audioInputs[0].deviceId;
      });
    } catch (err) {
      console.error('[mic] could not be listed:', err);
      setMicDevices([]);
      setSelectedMicId(null);
    }
  }, [devices]);

  const refreshCameraDevices = useCallback(async () => {
    try {
      const videoInputs = (await devices.cameras()).map((device) =>
        asMediaDevice(device, 'videoinput'),
      );
      setCameraDevices(videoInputs);

      if (videoInputs.length === 0) {
        setSelectedCameraId(null);
        return;
      }

      setSelectedCameraId((current) => {
        if (!current) {
          return videoInputs[0].deviceId;
        }
        return videoInputs.some((device) => device.deviceId === current)
          ? current
          : videoInputs[0].deviceId;
      });
    } catch (err) {
      console.error('[camera] could not be listed:', err);
      setCameraDevices([]);
      setSelectedCameraId(null);
    }
  }, [devices]);

  const startMicStream = useCallback(
    async (deviceId: string | null, fallbackToDefault = true): Promise<boolean> => {
      try {
        setSelectedMicId((await devices.openMicrophone(deviceId)).id);
        setMicEnabled(true);
        void refreshMicDevices();
        return true;
      } catch (err) {
        if (deviceId && fallbackToDefault) {
          return startMicStream(null, false);
        }

        console.error('[mic] could not be opened:', err);
        stopMicStream();
        setMicEnabled(false);
        window.screenforge.systemWarning(t('micNotFound'));
        return false;
      }
    },
    [devices, refreshMicDevices, stopMicStream, t],
  );

  const stopCameraPreview = useCallback(() => {
    window.screenforge.closeCameraPreview();
    void devices.closeCamera().catch(() => undefined);
  }, [devices]);

  const startCameraPreview = useCallback(
    async (deviceId: string | null, fallbackToDefault = true): Promise<boolean> => {
      try {
        setSelectedCameraId((await devices.openCamera(deviceId)).id);
        setCameraEnabled(true);
        void refreshCameraDevices();
        return true;
      } catch (err) {
        if (deviceId && fallbackToDefault) {
          return startCameraPreview(null, false);
        }

        console.error('[camera] could not be opened:', err);
        setCameraEnabled(false);
        window.screenforge.systemWarning(t('cameraNotFound'));
        return false;
      }
    },
    [devices, refreshCameraDevices, t],
  );

  useEffect(() => {
    void refreshMicDevices();
    void refreshCameraDevices();

    const onDeviceChange = () => {
      void refreshMicDevices();
      void refreshCameraDevices();
    };
    navigator.mediaDevices?.addEventListener?.('devicechange', onDeviceChange);
    return () => {
      navigator.mediaDevices?.removeEventListener?.('devicechange', onDeviceChange);
    };
  }, [refreshCameraDevices, refreshMicDevices]);

  useEffect(() => {
    if (recordState === 'recording') {
      timerRef.current = setInterval(() => {
        setElapsed(Math.floor((Date.now() - startTimeRef.current) / 1000));
      }, 1000);
    } else {
      if (timerRef.current) {
        clearInterval(timerRef.current);
      }
    }
    return () => {
      if (timerRef.current) {
        clearInterval(timerRef.current);
      }
    };
  }, [recordState]);

  useEffect(() => {
    if (recordState !== 'countdown') {
      return;
    }
    if (countdown <= 0) {
      handleStartEvent();
      return;
    }
    const t = setTimeout(() => setCountdown((c) => c - 1), 1000);
    return () => clearTimeout(t);
  }, [countdown, recordState]);

  // The app asks for this when F9 is pressed, or Stop in the tray.
  useEffect(() => {
    return window.screenforge.onStopRequested(() => {
      handleStopEvent();
    });
  }, []);

  const handlePauseEvent = useEffectEvent(() => {
    if (recordState === 'recording' || recordState === 'paused') {
      handlePause();
    }
  });

  useEffect(() => window.screenforge.onPauseRequested(() => handlePauseEvent()), []);

  // The recorded display was unplugged (or switched off) mid-recording: stop
  // and keep what was captured, and say why instead of failing silently.
  useEffect(() => {
    return window.screenforge.onRecordingSourceLost(() => {
      if (recordStateRef.current === 'countdown') {
        // The capture is still starting: stop once it has (see handleStart).
        sourceLostDuringStartRef.current = true;
        return;
      }
      if (recordStateRef.current !== 'recording' && recordStateRef.current !== 'paused') {
        return;
      }
      // Several displays can go at once: stop only for the first event.
      recordStateRef.current = 'idle';
      window.screenforge.systemWarning(t('recordingDisplayRemoved'));
      handleStopEvent();
    });
  }, [t]);

  useEffect(
    () => () => {
      stopMicStream();
      stopCameraPreview();
    },
    [stopCameraPreview, stopMicStream],
  );

  async function handleStart() {
    const pickedDisplayId = tab === 'display' ? recordDisplayIdRef.current : null;
    const chosenScreenId = await resolveScreenSourceIdForDisplay(pickedDisplayId);
    if (chosenScreenId === null) {
      logToolbarDiagnostic('toolbar.display.unavailable', { displayId: pickedDisplayId });
      setRecordState('idle');
      setCountdown(3);
      window.screenforge.systemWarning(t('displayUnavailable'));
      return;
    }
    const sourceId = resolveSourceIdForTab(tab, selectedSource, sources, chosenScreenId ?? null);
    if (!sourceId) {
      window.screenforge.systemWarning(tab === 'window' ? t('chooseWindow') : t('noDisplaySource'));
      return;
    }

    const startedAt = Date.now();
    logToolbarDiagnostic('toolbar.recording.start-clicked', {
      sourceId,
      tab,
      micEnabled,
      cameraEnabled,
    });

    sourceLostDuringStartRef.current = false;
    try {
      if (tab === 'window') {
        focusDesktopSourceWindow(selectedSource);
      }

      const cropArea = tab === 'area' ? selectedArea : null;
      captureSourceRef.current = {
        kind: tab,
        ...(tab === 'window' && selectedSource?.appName && { appName: selectedSource.appName }),
        ...(tab === 'window' &&
          selectedSource?.windowTitle && { windowTitle: selectedSource.windowTitle }),
      };
      await window.screenforge.startRecording(sourceId, cropArea);
    } catch (err) {
      console.error('[recording] start failed:', err);
      logToolbarDiagnostic('toolbar.recording.start-failed', {
        sourceId,
        message: getErrorMessage(err),
      });
      setRecordState('idle');
      setCountdown(3);
      window.screenforge.systemWarning(getErrorMessage(err));
      return;
    }

    const startupLatencyMs = Date.now() - startedAt;
    logToolbarDiagnostic('toolbar.recording.start-resolved', {
      sourceId,
      startupLatencyMs,
    });

    startTimeRef.current = Date.now();
    setElapsed(0);
    setRecordState('recording');
    localStorage.setItem('sf:recording-start', Date.now().toString());
    // It leaves the monitor that is recorded.
    window.screenforge.hideToolbar();

    if (sourceLostDuringStartRef.current) {
      sourceLostDuringStartRef.current = false;
      recordStateRef.current = 'idle';
      window.screenforge.systemWarning(t('recordingDisplayRemoved'));
      void handleStop();
    }
  }

  async function takePhoto(request: ScreenshotCaptureRequest) {
    try {
      await window.screenforge.captureScreenshot(request);
    } catch (err) {
      window.screenforge.writeDiagnosticLog('toolbar.screenshot.failed', {
        kind: request.kind,
        message: getErrorMessage(err),
      });
      window.screenforge.systemWarning(t('captureFailed', { ns: 'screenshot' }));
    }
  }

  async function handleShutterClick() {
    if (tab === 'window' && selectedSource) {
      await takePhoto({ kind: 'window', sourceId: selectedSource.id });
      return;
    }
    const displayId = await pickDisplayToCapture('screenshot');
    if (displayId === null) {
      return;
    }
    const chosenScreenId = await resolveScreenSourceIdForDisplay(displayId);
    if (chosenScreenId === null) {
      logToolbarDiagnostic('toolbar.display.unavailable', { displayId });
      window.screenforge.systemWarning(t('displayUnavailable'));
      return;
    }
    await takePhoto({
      kind: 'display',
      sourceId:
        resolveSourceIdForTab('display', selectedSource, sources, chosenScreenId ?? null) ??
        'screen:0',
    });
  }

  async function handleAreaPhotoClick() {
    setTab('area');
    const displayId = await pickDisplayToCapture('area');
    if (displayId === null) {
      setTab('display');
      return;
    }
    const area = await window.screenforge.openAreaSelector('screenshot', displayId ?? null);
    if (!area) {
      setTab('display');
      return;
    }
    await takePhoto({
      kind: 'area',
      sourceId: resolveSourceIdForTab('display', selectedSource, sources) ?? 'screen:0',
      area,
    });
  }

  async function handleAreaRecordClick() {
    if (recordState !== 'idle') {
      return;
    }

    setTab('area');
    setPreparingRecordings((n) => n + 1);
    try {
      try {
        setIsAppendMode(await window.screenforge.getAppendMode());
      } catch {
        setIsAppendMode(false);
      }

      const displayId = await pickDisplayToCapture('area');
      const area =
        displayId === null
          ? null
          : await window.screenforge.openAreaSelector('record', displayId ?? null);
      if (!area) {
        setTab('display');
        return;
      }

      setSelectedArea(area);
      setCountdown(3);
      setRecordState('countdown');
    } finally {
      // Batched with the countdown above, so busy never dips in between.
      setPreparingRecordings((n) => n - 1);
    }
  }

  /** The window pointed at on the screen. Null when none was. */
  async function pickWindowOnScreen(): Promise<DesktopSource | null> {
    const id = await window.screenforge.pickWindow().catch(() => null);
    if (!id) {
      return null;
    }
    const found = await window.screenforge.getSources();
    const picked = found.find((source) => source.id === id) ?? null;
    setSources(found);
    setSelectedSource(picked);
    setTab('window');
    return picked;
  }

  async function handleRecordClick() {
    setPreparingRecordings((n) => n + 1);
    try {
      try {
        setIsAppendMode(await window.screenforge.getAppendMode());
      } catch {
        setIsAppendMode(false);
      }

      if (tab === 'window' && !selectedSource && !(await pickWindowOnScreen())) {
        return;
      }
      let pickedDisplayId: number | null = null;
      if (tab === 'display') {
        const displayId = await pickDisplayToCapture('record');
        if (displayId === null) {
          return;
        }
        pickedDisplayId = displayId ?? null;
      }

      // Another Record press finished preparing first and its countdown is running: that one
      // records, with its own display. A late finish must not restart it or replace its pick.
      if (recordStateRef.current !== 'idle') {
        logToolbarDiagnostic('toolbar.recording.stale-preparation-dropped', {
          recordState: recordStateRef.current,
        });
        return;
      }
      recordDisplayIdRef.current = pickedDisplayId;
      // Now, not when the effect syncing it runs after the render: a preparation finishing in the
      // same tick must already see this countdown.
      recordStateRef.current = 'countdown';
      setCountdown(3);
      setRecordState('countdown');
    } finally {
      setPreparingRecordings((n) => n - 1);
    }
  }

  function handlePause() {
    if (recordState === 'recording') {
      window.screenforge.pauseRecording();
      setRecordState('paused');
    } else {
      window.screenforge.resumeRecording();
      startTimeRef.current = Date.now() - elapsed * 1000;
      setRecordState('recording');
    }
  }

  async function handleDiscard() {
    setDiscardConfirming(false);
    setRecordState('idle');

    try {
      await window.screenforge.discardRecording();
    } catch (err) {
      console.error('[recording] discard failed:', err);
    }

    await window.screenforge.clearAppendMode().catch(() => undefined);
    setIsAppendMode(false);

    logToolbarDiagnostic('toolbar.recording.discarded', { elapsed });
  }

  async function handleStop() {
    // What this recording captured, taken now: a next recording may start
    // (and set its own) before this one has finished saving.
    const captureSource = captureSourceRef.current;
    captureSourceRef.current = null;
    logToolbarDiagnostic('toolbar.recording.stop-clicked', {
      elapsed,
      micEnabled,
      cameraEnabled,
    });
    setDiscardConfirming(false);
    setRecordState('idle');
    setIsSavingRecording(true);

    if (teleprompterOpen) {
      window.screenforge.closeTeleprompter();
    }

    window.screenforge.closeSceneOverlay();
    window.screenforge.recordingProcessing();
    window.screenforge.closeCameraPreview();
    logToolbarDiagnostic('toolbar.recording.processing-emitted');

    try {
      const {
        mouseData,
        recordingArea,
        captureBoundsTimeline,
        filePath,
        hasEmbeddedAudio,
        startTime,
        durationMs,
        areaCrop,
        cameraPath,
      } = await withTimeout(
        window.screenforge.stopRecording(),
        'Video finalization',
        VIDEO_STOP_TIMEOUT_MS,
      );
      // Use the probed media duration as the authoritative timeline length.
      // durationMs = effectiveDurationMs from stopRecording(), which uses ffprobe on the
      // actual file. Falling back to elapsed (wall time) would make the timeline longer than
      // the video when the OS terminates the capture stream early, causing the playhead to
      // jump to the end as soon as video.ended fires.
      const duration = durationMs > 0 ? durationMs / 1000 : elapsed;
      logToolbarDiagnostic('toolbar.recording.finished-emitted', {
        filePath,
        duration,
        hasEmbeddedAudio,
        cameraPath,
      });
      window.screenforge.recordingFinished({
        filePath,
        mouseData: mouseData as CursorEvent[],
        duration,
        startTime,
        recordingArea,
        captureBoundsTimeline,
        areaCrop,
        hasEmbeddedAudio,
        cameraPath: cameraPath ?? undefined,
        ...(captureSource && { captureSource }),
      });
    } catch (err) {
      console.error('[recording] stop pipeline failed:', err);
      const message = getErrorMessage(err);
      logToolbarDiagnostic('toolbar.recording.stop-failed', { message });
      window.screenforge.recordingFailed(message);
    } finally {
      setIsSavingRecording(false);
      await window.screenforge.clearAppendMode().catch(() => undefined);
      setIsAppendMode(false);
    }
  }

  function handleTabChange(t: SourceTab) {
    setTab(t);
    if (t !== 'window') {
      setSelectedSource(null);
    }
    if (t !== 'area') {
      setSelectedArea(null);
    }
  }

  async function handleMicToggle() {
    if (recordState !== 'idle' || micLoading) {
      return;
    }

    if (micEnabled) {
      stopMicStream();
      setMicEnabled(false);
      return;
    }

    setMicLoading(true);
    try {
      const didStart = await startMicStream(selectedMicId);
      if (didStart) {
        setMicEnabled(true);
      }
    } finally {
      setMicLoading(false);
    }
  }

  async function handleMicDeviceSelect(deviceId: string) {
    if (recordState !== 'idle' || micLoading) {
      return;
    }

    setSelectedMicId(deviceId);
    if (!micEnabled) {
      return;
    }

    setMicLoading(true);
    try {
      await startMicStream(deviceId);
    } finally {
      setMicLoading(false);
    }
  }

  async function handleCameraToggle() {
    if (recordState !== 'idle' || cameraLoading) {
      return;
    }

    if (cameraEnabled) {
      stopCameraPreview();
      setCameraEnabled(false);
      return;
    }

    setCameraLoading(true);
    try {
      const didStart = await startCameraPreview(selectedCameraId);
      if (didStart) {
        setCameraEnabled(true);
      }
    } finally {
      setCameraLoading(false);
    }
  }

  async function handleCameraDeviceSelect(deviceId: string) {
    if (recordState !== 'idle' || cameraLoading) {
      return;
    }

    setSelectedCameraId(deviceId);
    if (!cameraEnabled) {
      return;
    }

    setCameraLoading(true);
    try {
      await startCameraPreview(deviceId);
    } finally {
      setCameraLoading(false);
    }
  }

  const pillVisible = tab === 'window' && !!selectedSource;
  const activeWindowSource = pillVisible ? selectedSource : null;
  const cameraLocked = recordState !== 'idle';
  const selectedMic =
    micDevices.find((device) => device.deviceId === selectedMicId) ?? micDevices[0] ?? null;
  const selectedCamera =
    cameraDevices.find((device) => device.deviceId === selectedCameraId) ??
    cameraDevices[0] ??
    null;
  const overlayActive =
    isDragging || windowMenuOpen || micMenuOpen || cameraMenuOpen || moreMenuOpen;
  const isPaused = recordState === 'paused';

  const setToolbarMouseInteractivity = useCallback((interactive: boolean) => {
    if (toolbarInteractiveRef.current === interactive) {
      return;
    }

    toolbarInteractiveRef.current = interactive;
    window.screenforge.setToolbarMouseInteractivity(interactive);
  }, []);

  useEffect(() => {
    if (overlayActive) {
      setToolbarMouseInteractivity(true);
      return;
    }

    const handleMouseMove = (event: MouseEvent) => {
      const target = document.elementFromPoint(event.clientX, event.clientY);
      const interactive = Boolean(target?.closest('[data-toolbar-interactive="true"]'));
      setToolbarMouseInteractivity(interactive);
    };

    const handleWindowBlur = () => {
      setToolbarMouseInteractivity(false);
    };

    setToolbarMouseInteractivity(false);
    window.addEventListener('mousemove', handleMouseMove, { passive: true });
    window.addEventListener('blur', handleWindowBlur);

    return () => {
      window.removeEventListener('mousemove', handleMouseMove);
      window.removeEventListener('blur', handleWindowBlur);
    };
  }, [windowMenuOpen, micMenuOpen, cameraMenuOpen, overlayActive, setToolbarMouseInteractivity]);

  useEffect(() => {
    let lastSent = '';

    const measure = () => {
      const rects: ToolbarShapeRect[] = [];

      document.querySelectorAll('[data-toolbar-interactive="true"]').forEach((el) => {
        const rect = el.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) {
          return;
        }
        rects.push({
          x: Math.max(0, Math.round(rect.left) - SHAPE_PAD),
          y: Math.max(0, Math.round(rect.top) - SHAPE_PAD),
          width: Math.round(rect.width) + SHAPE_PAD * 2,
          height: Math.round(rect.height) + SHAPE_PAD * 2,
        });
      });

      const key = JSON.stringify(rects);
      if (key === lastSent) {
        return;
      }
      lastSent = key;
      window.screenforge.setToolbarShape(rects);
    };

    // Poll: framer-motion transforms and layout animations move the toolbar
    // without firing events we could subscribe to.
    measure();
    const intervalId = window.setInterval(measure, SHAPE_MEASURE_INTERVAL_MS);

    return () => {
      window.clearInterval(intervalId);
    };
  }, []);

  return (
    <div
      ref={containerRef}
      className="relative flex h-full w-full items-end justify-center pb-10 bg-transparent"
    >
      {/* Area recording indicator — dims outside the selected region during countdown/recording/paused */}
      <AnimatePresence>
        {(recordState === 'countdown' || recordState === 'recording' || recordState === 'paused') &&
          selectedArea && (
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.25, ease: 'easeOut' }}
              className="fixed pointer-events-none"
              style={{
                left: selectedArea.x,
                top: selectedArea.y,
                width: selectedArea.width,
                height: selectedArea.height,
                boxShadow: '0 0 0 9999px rgba(0,0,0,0.35)',
                borderRadius: 2,
                zIndex: 0,
              }}
            />
          )}
      </AnimatePresence>

      <motion.div
        drag
        dragControls={dragControls}
        dragListener={false}
        dragMomentum={false}
        dragElastic={0}
        dragConstraints={containerRef}
        whileDrag={{ cursor: 'grabbing' }}
        onDragStart={() => setIsDragging(true)}
        onDragEnd={() => setIsDragging(false)}
        data-toolbar-interactive="true"
        className="group relative"
        style={{ paddingTop: 24 }}
      >
        <div
          onPointerDown={(e) => {
            e.preventDefault();
            dragControls.start(e);
          }}
          data-toolbar-interactive="true"
          data-toolbar-drag-handle=""
          className="absolute top-0 left-1/2 -translate-x-1/2 flex cursor-grab flex-col items-center gap-1 px-4 py-1 opacity-0 transition-opacity group-hover:opacity-100"
        >
          <div className="flex gap-1">
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
          </div>
          <div className="flex gap-1">
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
            <div className="h-1 w-1 rounded-full bg-[#6b6b6b]" />
          </div>
        </div>
        <div
          ref={toolbarRootRef}
          className="relative h-[60px] overflow-hidden rounded-full border border-sf-border-lt bg-[#111113]/90 shadow-2xl"
          style={{ backdropFilter: 'blur(16px)', WebkitBackdropFilter: 'blur(16px)' }}
        >
          <div className="flex h-full w-max items-center px-4">
            <AnimatePresence mode="wait">
              {recordState === 'countdown' ? (
                <motion.div
                  key="countdown"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.2 }}
                  className="flex items-center gap-2 px-2"
                >
                  <span className="text-md text-sf-secondary">{t('startingIn')}</span>
                  <AnimatePresence mode="wait">
                    <motion.span
                      key={countdown}
                      initial={{ opacity: 0, scale: 1.4 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.6 }}
                      transition={{ duration: 0.25, ease: 'easeOut' }}
                      className="min-w-[1ch] text-center font-mono text-2xl font-bold tabular-nums text-sf-primary"
                    >
                      {countdown}
                    </motion.span>
                  </AnimatePresence>
                </motion.div>
              ) : recordState === 'idle' ? (
                <motion.div
                  key="idle"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.2 }}
                  className="flex items-center gap-0"
                >
                  {/* Minimize to dock */}
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => window.screenforge.minimizeToDock()}
                        className={`${toolbarButtonCls} cursor-pointer rounded-full text-sf-secondary hover:text-sf-primary`}
                      >
                        <IconX size={15} />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent side="top">{t('minimizeToDock')}</TooltipContent>
                  </Tooltip>

                  {/* Home */}
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => {
                          if (sceneOverlayOpen) {
                            localStorage.setItem('sf:open-scene-modal', Date.now().toString());
                          }
                          window.screenforge.showMain();
                        }}
                        className={`${toolbarButtonCls} cursor-pointer rounded-full text-sf-secondary hover:text-sf-primary`}
                      >
                        <IconHome size={15} />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent side="top">{t('home')}</TooltipContent>
                  </Tooltip>

                  <div className="mx-3">
                    <Divider />
                  </div>

                  {/* Video | Screenshot */}
                  <div
                    role="group"
                    aria-label={t('captureMode')}
                    className="flex items-center gap-0.5 rounded-full bg-sf-bg p-1"
                  >
                    {(['video', 'photo'] as const).map((mode) => (
                      <Tooltip key={mode}>
                        <TooltipTrigger asChild>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-pressed={captureMode === mode}
                            aria-label={
                              mode === 'video' ? t('captureModeVideo') : t('captureModeScreenshot')
                            }
                            onClick={() => setCaptureMode(mode)}
                            className={`${toolbarButtonCls} relative flex cursor-pointer items-center justify-center rounded-full p-2 outline-none hover:bg-transparent ${
                              captureMode === mode
                                ? 'text-sf-primary'
                                : 'text-sf-secondary hover:text-sf-primary'
                            } transition-colors duration-300`}
                          >
                            {/* One pill that slides between the two icons. */}
                            {captureMode === mode && (
                              <motion.span
                                layoutId="capture-mode-pill"
                                transition={modeSpring}
                                className="absolute inset-0 rounded-full bg-[#1e1e22] shadow-sm"
                              />
                            )}
                            <span className="relative z-10 flex">
                              {mode === 'video' ? (
                                <IconVideo size={16} />
                              ) : (
                                <IconCamera size={16} />
                              )}
                            </span>
                          </Button>
                        </TooltipTrigger>
                        <TooltipContent side="top">
                          {mode === 'video' ? t('captureModeVideo') : t('captureModeScreenshot')}
                          <ShortcutHint
                            accelerator={
                              mode === 'video'
                                ? captureShortcuts.record
                                : captureShortcuts.screenshot
                            }
                          />
                        </TooltipContent>
                      </Tooltip>
                    ))}
                  </div>

                  <div className="mx-3">
                    <Divider />
                  </div>

                  {/* Source tabs */}
                  <div className="flex items-center gap-0.5 rounded-full bg-sf-bg p-1">
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={t('display')}
                          onClick={() => handleTabChange('display')}
                          className={`${toolbarButtonCls} ${tabCls(tab === 'display')}`}
                        >
                          <IconDeviceDesktop size={16} />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent side="top">{t('display')}</TooltipContent>
                    </Tooltip>

                    <DropdownMenu
                      onOpenChange={(open) => {
                        setWindowMenuOpen(open);
                        if (open) {
                          setSources([]);
                          setSourcesLoading(true);
                          window.screenforge.getSources().then((s) => {
                            setSources(s);
                            setSourcesLoading(false);
                          });
                        } else {
                          setSourcesLoading(false);
                        }
                      }}
                    >
                      <Tooltip>
                        <TooltipTrigger asChild>
                          <DropdownMenuTrigger asChild>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              aria-label={t('window')}
                              onClick={() => setTab('window')}
                              className={`${toolbarButtonCls} ${tabCls(tab === 'window')}`}
                            >
                              <IconAppWindow size={16} />
                            </Button>
                          </DropdownMenuTrigger>
                        </TooltipTrigger>
                        <TooltipContent side="top">
                          {tab === 'window' && selectedSource
                            ? getWindowSourcePrimaryLabel(selectedSource)
                            : t('window')}
                        </TooltipContent>
                      </Tooltip>

                      <DropdownMenuContent
                        side="top"
                        sideOffset={10}
                        align="center"
                        className="max-h-96 min-w-[240px]"
                      >
                        <DropdownMenuItem onSelect={() => void pickWindowOnScreen()}>
                          <IconPointer size={14} className="shrink-0" />
                          <span className="truncate">{t('windowPick')}</span>
                        </DropdownMenuItem>
                        {sourcesLoading ? (
                          <div className="flex items-center justify-center py-8">
                            <Spinner className="size-4 text-sf-border fill-sf-primary" />
                          </div>
                        ) : windowSources.length === 0 ? (
                          <FloatingToolbarMenuEmptyState
                            icon={<IconAppWindow size={16} />}
                            title={t('noWindows_title')}
                            description={t('noWindows_desc')}
                          />
                        ) : (
                          windowSources.map((src) => (
                            <DropdownMenuItem
                              key={src.id}
                              textValue={[
                                getWindowSourcePrimaryLabel(src),
                                getWindowSourceSubtitle(src, duplicateWindowAppCounts),
                              ]
                                .filter(Boolean)
                                .join(' ')}
                              onSelect={() => {
                                setSelectedSource(src);
                                setTab('window');
                                focusDesktopSourceWindow(src);
                              }}
                              className={
                                selectedSource?.id === src.id ? 'bg-[#17171c] font-medium' : ''
                              }
                            >
                              {src.thumbnail && (
                                <img
                                  src={src.thumbnail}
                                  alt=""
                                  className="h-9 w-14 shrink-0 rounded-sm object-cover"
                                />
                              )}
                              {src.appIcon && (
                                <img
                                  src={src.appIcon}
                                  alt=""
                                  className="h-4 w-4 shrink-0 rounded-sm"
                                />
                              )}
                              <div className="flex min-w-0 flex-1 flex-col">
                                <span className="truncate">{getWindowSourcePrimaryLabel(src)}</span>
                                {getWindowSourceSubtitle(src, duplicateWindowAppCounts) && (
                                  <span className="truncate text-xs text-sf-secondary">
                                    {getWindowSourceSubtitle(src, duplicateWindowAppCounts)}
                                  </span>
                                )}
                              </div>
                              {selectedSource?.id === src.id && (
                                <IconCheck size={12} className="shrink-0 text-primary" />
                              )}
                            </DropdownMenuItem>
                          ))
                        )}
                      </DropdownMenuContent>
                    </DropdownMenu>

                    <Tooltip>
                      <TooltipTrigger asChild>
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={t('area')}
                          onClick={() =>
                            void (captureMode === 'photo'
                              ? handleAreaPhotoClick()
                              : handleAreaRecordClick())
                          }
                          className={`${toolbarButtonCls} ${tabCls(tab === 'area')}`}
                        >
                          <IconCrop size={16} />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent side="top">
                        {t('area')}
                        {captureMode === 'photo' && (
                          <ShortcutHint accelerator={captureShortcuts.screenshot} />
                        )}
                      </TooltipContent>
                    </Tooltip>
                  </div>

                  <motion.div
                    className="overflow-hidden"
                    animate={{
                      maxWidth: pillVisible ? 360 : 0,
                      marginLeft: pillVisible ? 8 : 0,
                    }}
                    transition={{ duration: 0.45, ease: [0.4, 0, 0.2, 1] }}
                  >
                    <AnimatePresence mode="wait">
                      {activeWindowSource && (
                        <motion.div
                          key={activeWindowSource.id}
                          initial={{ opacity: 0, scale: 0.9 }}
                          animate={{
                            opacity: 1,
                            scale: 1,
                            transition: { duration: 0.2, delay: 0.32 },
                          }}
                          exit={{ opacity: 0, scale: 0.9, transition: { duration: 0.18 } }}
                          className="flex items-center gap-2 whitespace-nowrap rounded-full bg-[#25252c] px-3 py-1.5 shadow-[inset_0_1px_0_rgba(255,255,255,0.05)]"
                        >
                          {activeWindowSource.appIcon && (
                            <img
                              src={activeWindowSource.appIcon}
                              alt=""
                              className="h-4 w-4 shrink-0 rounded-sm"
                            />
                          )}
                          <span className="text-sm font-medium text-sf-primary">
                            {getWindowSourcePrimaryLabel(activeWindowSource)}
                          </span>
                        </motion.div>
                      )}
                    </AnimatePresence>
                  </motion.div>

                  {/* Video-only controls fold away for screenshots: the
                      width springs shut while the controls fade and blur out
                      ahead of it, so the toolbar reads as one piece reshaping
                      rather than buttons popping. */}
                  <AnimatePresence initial={false}>
                    {captureMode === 'video' && (
                      <motion.div
                        key="video-controls"
                        className="flex items-center"
                        initial={{ width: 0, overflow: 'hidden' }}
                        animate={{
                          width: 'auto',
                          transition: modeSpring,
                          transitionEnd: { overflow: 'visible' },
                        }}
                        exit={{ width: 0, overflow: 'hidden', transition: modeSpring }}
                      >
                        <motion.div
                          className="flex w-max items-center"
                          initial={{ opacity: 0, scale: 0.92, filter: 'blur(4px)' }}
                          animate={{
                            opacity: 1,
                            scale: 1,
                            filter: 'blur(0px)',
                            transition: { ...modeFade, delay: reduceMotion ? 0 : 0.08 },
                          }}
                          exit={{
                            opacity: 0,
                            scale: 0.92,
                            filter: 'blur(4px)',
                            transition: modeFade,
                          }}
                        >
                          <div className="mx-3">
                            <Divider />
                          </div>

                          {/* Mic */}
                          <FloatingToolbarMic
                            recordState={recordState}
                            micEnabled={micEnabled}
                            micLoading={micLoading}
                            micLevel={micLevel}
                            micDevices={micDevices}
                            selectedMicId={selectedMic?.deviceId ?? null}
                            systemAudioNotice={
                              systemAudioNoticeKey ? t(systemAudioNoticeKey) : null
                            }
                            onMenuOpenChange={setMicMenuOpen}
                            onToggle={handleMicToggle}
                            onSelectMicDevice={(deviceId) => {
                              void handleMicDeviceSelect(deviceId);
                            }}
                            onOpenMicMenu={() => {
                              void refreshMicDevices();
                            }}
                          />

                          <div className="mx-3">
                            <Divider />
                          </div>

                          {/* Camera */}
                          <div className="flex items-center gap-1 rounded-full bg-sf-bg p-1">
                            <Tooltip>
                              <TooltipTrigger asChild>
                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  onClick={() => {
                                    void handleCameraToggle();
                                  }}
                                  disabled={cameraLocked || cameraLoading}
                                  className={`${toolbarButtonCls} cursor-pointer rounded-full transition-colors ${
                                    cameraEnabled
                                      ? 'bg-[#1e1e22] text-sf-primary'
                                      : 'text-sf-secondary hover:text-sf-primary'
                                  }`}
                                >
                                  {cameraLoading ? (
                                    <Spinner className="size-4 text-sf-border fill-sf-primary" />
                                  ) : cameraEnabled ? (
                                    <IconVideo size={16} />
                                  ) : (
                                    <IconVideoOff size={16} />
                                  )}
                                </Button>
                              </TooltipTrigger>
                              <TooltipContent side="top">
                                {cameraLocked
                                  ? t('cameraLocked')
                                  : cameraLoading
                                    ? t('loadingCamera')
                                    : cameraEnabled
                                      ? t('cameraOff')
                                      : t('cameraOn')}
                              </TooltipContent>
                            </Tooltip>

                            <DropdownMenu
                              onOpenChange={(open) => {
                                setCameraMenuOpen(open);
                                if (open) {
                                  void refreshCameraDevices();
                                }
                              }}
                            >
                              <Tooltip>
                                <TooltipTrigger asChild>
                                  <DropdownMenuTrigger asChild>
                                    <Button
                                      variant="ghost"
                                      size="icon-sm"
                                      disabled={
                                        cameraLocked || cameraLoading || cameraDevices.length === 0
                                      }
                                      className={`${toolbarButtonCls} px-1.5 text-sf-primary/80 hover:bg-[#1e1e22] hover:text-sf-primary`}
                                    >
                                      <ChevronDown className="size-3.5" strokeWidth={2.25} />
                                    </Button>
                                  </DropdownMenuTrigger>
                                </TooltipTrigger>
                                <TooltipContent side="top">
                                  {selectedCamera?.label
                                    ? t('cameraSourceLabel', { label: selectedCamera.label })
                                    : t('cameraSource')}
                                </TooltipContent>
                              </Tooltip>

                              <DropdownMenuContent
                                side="top"
                                sideOffset={10}
                                align="center"
                                className="min-w-[220px] max-h-56"
                              >
                                {cameraDevices.length === 0 ? (
                                  <FloatingToolbarMenuEmptyState
                                    icon={<IconVideoOff size={16} />}
                                    title={t('noCameras_title')}
                                    description={t('noCameras_desc')}
                                  />
                                ) : (
                                  <DropdownMenuRadioGroup
                                    value={selectedCamera?.deviceId}
                                    onValueChange={(value) => {
                                      void handleCameraDeviceSelect(value);
                                    }}
                                  >
                                    {cameraDevices.map((device, idx) => (
                                      <DropdownMenuRadioItem
                                        key={device.deviceId}
                                        value={device.deviceId}
                                      >
                                        {device.label || `Camera ${idx + 1}`}
                                      </DropdownMenuRadioItem>
                                    ))}
                                  </DropdownMenuRadioGroup>
                                )}
                              </DropdownMenuContent>
                            </DropdownMenu>
                          </div>

                          <div className="mx-1"></div>

                          {/* More options */}
                          <DropdownMenu
                            open={moreMenuOpen}
                            onOpenChange={(open) => {
                              if (!open && teleprompterLoadingRef.current) {
                                return;
                              }
                              setMoreMenuOpen(open);
                            }}
                          >
                            <Tooltip>
                              <TooltipTrigger asChild>
                                <DropdownMenuTrigger asChild>
                                  <Button
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label={t('moreOptions')}
                                    className={`${toolbarButtonCls} cursor-pointer rounded-full text-sf-secondary hover:text-sf-primary ${moreMenuOpen ? 'bg-[#1e1e22] text-sf-primary' : ''}`}
                                  >
                                    <IconMoreVertical size={16} />
                                  </Button>
                                </DropdownMenuTrigger>
                              </TooltipTrigger>
                              <TooltipContent side="top">{t('moreOptions')}</TooltipContent>
                            </Tooltip>
                            <DropdownMenuContent
                              side="top"
                              sideOffset={10}
                              align="center"
                              className="min-w-[180px]"
                            >
                              <DropdownMenuItem
                                className="gap-2.5"
                                onSelect={() => {
                                  const opening = !teleprompterOpen;
                                  window.screenforge.toggleTeleprompter();
                                  setTeleprompterOpen(opening);
                                  if (opening) {
                                    teleprompterLoadingRef.current = true;
                                    setTeleprompterLoading(true);
                                  }
                                }}
                              >
                                <IconScript size={15} className="shrink-0 text-sf-secondary" />
                                <span className="flex-1">{t('teleprompter')}</span>
                                {teleprompterOpen &&
                                  (teleprompterLoading ? (
                                    <Spinner className="size-3 shrink-0 fill-sf-secondary text-sf-border" />
                                  ) : (
                                    <IconCheck size={12} className="shrink-0 text-primary" />
                                  ))}
                              </DropdownMenuItem>
                            </DropdownMenuContent>
                          </DropdownMenu>
                        </motion.div>
                      </motion.div>
                    )}
                  </AnimatePresence>

                  <div className="mx-2"></div>

                  {/* Record */}
                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => {
                          void (captureMode === 'photo'
                            ? handleShutterClick()
                            : handleRecordClick());
                        }}
                        aria-label={captureMode === 'photo' ? t('takeScreenshot') : t('record')}
                        disabled={(tab === 'window' && !selectedSource) || tab === 'area'}
                        className={`${toolbarButtonCls} relative flex h-9 w-9 cursor-pointer items-center justify-center overflow-visible rounded-full bg-transparent p-0 transition-transform hover:bg-transparent active:scale-95 disabled:opacity-40`}
                      >
                        {/* The button's fill morphs red ↔ white on the same
                            spring as the switch, then settles. */}
                        <motion.span
                          aria-hidden
                          className="absolute inset-0 rounded-full"
                          initial={false}
                          animate={
                            captureMode === 'photo'
                              ? {
                                  backgroundColor: '#f5f5f7',
                                  boxShadow: '0 0 14px rgba(255,255,255,0.35)',
                                }
                              : {
                                  backgroundColor: '#e54d4d',
                                  boxShadow: '0 0 14px rgba(229,77,77,0.5)',
                                }
                          }
                          transition={modeSpring}
                        />
                        <AnimatePresence mode="popLayout" initial={false}>
                          <motion.span
                            key={captureMode}
                            className={`relative z-10 flex ${
                              captureMode === 'photo' ? 'text-[#111113]' : 'text-white'
                            }`}
                            initial={{ opacity: 0, scale: 0.5, rotate: -45, filter: 'blur(3px)' }}
                            animate={{
                              opacity: 1,
                              scale: 1,
                              rotate: 0,
                              filter: 'blur(0px)',
                              transition: modeSpring,
                            }}
                            exit={{
                              opacity: 0,
                              scale: 0.5,
                              rotate: 45,
                              filter: 'blur(3px)',
                              transition: modeFade,
                            }}
                          >
                            {captureMode === 'photo' ? (
                              <IconCamera size={16} />
                            ) : (
                              <IconPlayerRecordFilled size={14} />
                            )}
                          </motion.span>
                        </AnimatePresence>
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent side="top">
                      {captureMode === 'photo' ? t('takeScreenshot') : t('record')}
                    </TooltipContent>
                  </Tooltip>
                </motion.div>
              ) : (
                <motion.div
                  key="recording"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.2 }}
                  className="flex items-center"
                >
                  <div className="relative flex h-7 w-7 items-center justify-center">
                    {!isPaused && (
                      <div
                        className={`absolute h-5 w-5 animate-ping rounded-full opacity-25 ${
                          isAppendMode ? 'bg-[var(--primary)]' : 'bg-[#e54d4d]'
                        }`}
                      />
                    )}
                    <div
                      className={`h-3 w-3 rounded-full transition-colors ${
                        isPaused
                          ? 'bg-sf-primary/55'
                          : isAppendMode
                            ? 'bg-[var(--primary)]'
                            : 'bg-[#e54d4d]'
                      }`}
                    />
                  </div>

                  <div className="mx-4 flex flex-col items-start">
                    {isAppendMode && (
                      <span className="text-[9px] font-medium uppercase tracking-widest text-[var(--primary)]/60">
                        Continuing
                      </span>
                    )}
                    <span
                      className={`min-w-[42px] font-mono text-md tabular-nums transition-colors ${
                        isPaused ? 'text-sf-secondary' : 'text-sf-primary'
                      }`}
                    >
                      {formatTime(elapsed)}
                    </span>
                  </div>

                  <Divider />

                  <AnimatePresence mode="wait">
                    {discardConfirming ? (
                      <motion.div
                        key="discard-confirm"
                        initial={{ opacity: 0, width: 0 }}
                        animate={{ opacity: 1, width: 'auto' }}
                        exit={{ opacity: 0, width: 0 }}
                        transition={{ duration: 0.18 }}
                        className="mx-3 flex items-center gap-1.5 overflow-hidden"
                      >
                        <span className="whitespace-nowrap text-xs text-sf-secondary">
                          {t('discardConfirm')}
                        </span>
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              onClick={() => {
                                void handleDiscard();
                              }}
                              aria-label={t('ariaConfirmDiscard')}
                              className={`${toolbarButtonCls} flex h-7 w-7 cursor-pointer items-center justify-center rounded-full bg-[#e54d4d]/15 text-[#e54d4d] hover:bg-[#e54d4d]/25 active:scale-95`}
                            >
                              <IconCheck size={13} />
                            </Button>
                          </TooltipTrigger>
                          <TooltipContent side="top">{t('ariaConfirmDiscard')}</TooltipContent>
                        </Tooltip>
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              onClick={() => setDiscardConfirming(false)}
                              className={`${toolbarButtonCls} flex h-7 w-7 cursor-pointer items-center justify-center rounded-full text-sf-secondary hover:text-sf-primary active:scale-95`}
                            >
                              <IconX size={13} />
                            </Button>
                          </TooltipTrigger>
                          <TooltipContent side="top">{t('ariaCancelDiscard')}</TooltipContent>
                        </Tooltip>
                      </motion.div>
                    ) : (
                      <motion.div
                        key="discard-idle"
                        initial={{ opacity: 0 }}
                        animate={{ opacity: 1 }}
                        exit={{ opacity: 0 }}
                        transition={{ duration: 0.15 }}
                        className="mx-3 flex items-center gap-1"
                      >
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              onClick={() => setDiscardConfirming(true)}
                              aria-label={t('discardRecording')}
                              className={`${toolbarButtonCls} cursor-pointer rounded-full text-sf-secondary hover:text-[#e54d4d]`}
                            >
                              <IconTrash size={14} />
                            </Button>
                          </TooltipTrigger>
                          <TooltipContent side="top">{t('discardRecording')}</TooltipContent>
                        </Tooltip>
                        <Tooltip>
                          <TooltipTrigger asChild>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              onClick={handlePause}
                              aria-label={isPaused ? t('resumeRecording') : t('pauseRecording')}
                              className={`${toolbarButtonCls} cursor-pointer rounded-full text-sf-secondary hover:text-sf-primary`}
                            >
                              {isPaused ? (
                                <IconPlayerPlayFilled size={15} />
                              ) : (
                                <IconPlayerPauseFilled size={15} />
                              )}
                            </Button>
                          </TooltipTrigger>
                          <TooltipContent side="top">
                            {isPaused ? t('resumeRecording') : t('pauseRecording')}
                          </TooltipContent>
                        </Tooltip>
                      </motion.div>
                    )}
                  </AnimatePresence>

                  <Tooltip>
                    <TooltipTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        onClick={handleStop}
                        aria-label={t('stopRecording')}
                        className={`${toolbarButtonCls} flex h-9 w-9 cursor-pointer items-center justify-center rounded-full bg-[#e54d4d] text-white shadow-[0_0_12px_rgba(229,77,77,0.4)] transition-all hover:bg-[#ef5f5f] active:scale-95`}
                      >
                        <IconPlayerStopFilled size={14} />
                      </Button>
                    </TooltipTrigger>
                    <TooltipContent side="top">{t('stopRecording')}</TooltipContent>
                  </Tooltip>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>
      </motion.div>
    </div>
  );
};
