import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { createElement, type ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { DisplayInfo } from '../../types/index';

// framer-motion's AnimatePresence exit animations never complete under jsdom
// fake timers, leaving the recording controls unmounted. Replace motion
// components with plain elements so state transitions render synchronously.
vi.mock('framer-motion', () => {
  const MOTION_ONLY_PROPS = [
    'initial',
    'animate',
    'exit',
    'transition',
    'variants',
    'whileHover',
    'whileTap',
    'whileDrag',
    'layout',
    'drag',
    'dragControls',
    'dragListener',
    'dragMomentum',
    'dragElastic',
    'dragConstraints',
    'onDragStart',
    'onDragEnd',
    'onAnimationComplete',
    'layoutId',
  ];

  const passthrough = (tag: string) => {
    const Passthrough = ({
      children,
      ...props
    }: { children?: ReactNode } & Record<string, unknown>) => {
      const domProps = Object.fromEntries(
        Object.entries(props).filter(([key]) => !MOTION_ONLY_PROPS.includes(key)),
      );
      return createElement(tag, domProps, children as ReactNode);
    };
    Passthrough.displayName = `motion.${tag}`;
    return Passthrough;
  };

  return {
    motion: new Proxy({}, { get: (_target, key) => passthrough(String(key)) }),
    AnimatePresence: ({ children }: { children?: ReactNode }) => children,
    useDragControls: () => ({ start: () => undefined }),
    useReducedMotion: () => false,
  };
});

import { FloatingToolbar } from './FloatingToolbar';

// ── window.screenforge mock ───────────────────────────────────────────────────

const noopUnsubscribe = () => () => undefined;

function createScreenforgeMock() {
  return {
    getAppendMode: vi.fn().mockResolvedValue(false),
    clearAppendMode: vi.fn().mockResolvedValue(undefined),
    onTeleprompterReady: vi.fn(noopUnsubscribe),
    onTeleprompterClosed: vi.fn(noopUnsubscribe),
    onSceneOverlayReady: vi.fn(noopUnsubscribe),
    onSceneOverlayClosed: vi.fn(noopUnsubscribe),
    onStopRequested: vi.fn(noopUnsubscribe),
    onRecordingSourceLost: vi.fn(noopUnsubscribe),
    onVideoModeRequested: vi.fn(noopUnsubscribe),
    setToolbarRecording: vi.fn(),
    getCaptureShortcuts: vi
      .fn()
      .mockResolvedValue({ screenshot: 'Alt+Shift+S', record: 'Alt+Shift+R' }),
    getSystemAudioSupport: vi.fn().mockResolvedValue({ supported: true }),
    captureScreenshot: vi.fn().mockResolvedValue(undefined),
    startRecording: vi.fn().mockResolvedValue(undefined),
    stopRecording: vi.fn().mockResolvedValue({
      mouseData: [],
      startTime: 1000,
      stopTime: 4000,
      durationMs: 3000,
      recordingArea: { x: 0, y: 0, width: 1280, height: 720 },
      captureBoundsTimeline: undefined,
      hasEmbeddedAudio: false,
      filePath: '/tmp/final.mp4',
    }),
    pauseRecording: vi.fn(),
    resumeRecording: vi.fn(),
    discardRecording: vi.fn().mockResolvedValue(undefined),
    recordingFinished: vi.fn(),
    recordingFailed: vi.fn(),
    recordingProcessing: vi.fn(),
    hideToolbar: vi.fn(),
    closeTeleprompter: vi.fn(),
    toggleTeleprompter: vi.fn(),
    closeSceneOverlay: vi.fn(),
    closeCameraPreview: vi.fn(),
    openAreaSelector: vi.fn().mockResolvedValue(null),
    getSources: vi.fn().mockResolvedValue([]),
    getDisplays: vi.fn().mockResolvedValue([]),
    getScreenSourceForDisplay: vi.fn().mockResolvedValue(null),
    pickDisplay: vi.fn().mockResolvedValue(null),
    focusWindow: vi.fn(),
    systemWarning: vi.fn(),
    setToolbarMouseInteractivity: vi.fn(),
    setToolbarShape: vi.fn(),
    pickWindow: vi.fn().mockResolvedValue(null),
    onPauseRequested: vi.fn(noopUnsubscribe),
    nativeDevices: {
      microphones: vi.fn().mockResolvedValue([]),
      openMicrophone: vi.fn().mockResolvedValue({ id: 'mic' }),
      closeMicrophone: vi.fn().mockResolvedValue(undefined),
      onLevel: vi.fn(noopUnsubscribe),
      cameras: vi.fn().mockResolvedValue([]),
      openCamera: vi.fn().mockResolvedValue({ id: 'camera' }),
      closeCamera: vi.fn().mockResolvedValue(undefined),
    },
    minimizeToDock: vi.fn(),
    showMain: vi.fn(),
    writeDiagnosticLog: vi.fn(),
  };
}

type ScreenforgeMock = ReturnType<typeof createScreenforgeMock>;

let screenforge: ScreenforgeMock;

function installMocks(): void {
  screenforge = createScreenforgeMock();
  Object.defineProperty(window, 'screenforge', {
    value: screenforge,
    writable: true,
    configurable: true,
  });
}

// ── Flows ────────────────────────────────────────────────────────────────────

// Generous enough for a loaded 2-core CI runner; local runs finish in ms.
const ASYNC_UI_TIMEOUT_MS = 5000;

/** The toolbar's most recent onRecordingSourceLost callback. */
function latestSourceLostHandler(): (info: { reason: 'display-removed' }) => void {
  const calls = screenforge.onRecordingSourceLost.mock.calls as unknown as Array<
    [(info: { reason: 'display-removed' }) => void]
  >;
  return calls[calls.length - 1][0];
}

async function clickRecordAndFinishCountdown(): Promise<void> {
  await clickRecord();
  await finishCountdown();
}

async function clickRecord(): Promise<void> {
  render(<FloatingToolbar />);
  await waitFor(() => expect(screenforge.getSystemAudioSupport).toHaveBeenCalled());

  // The toolbar re-renders its controls as mount-time data (permissions,
  // devices, sources) arrives. On a slow runner that can replace the Record
  // button between finding and clicking it, so the click hits a detached node.
  // Re-query and click until the record flow has actually started.
  const appendModeCallsBeforeClick = screenforge.getAppendMode.mock.calls.length;
  await waitFor(
    () => {
      fireEvent.click(screen.getByRole('button', { name: 'Record' }));
      expect(screenforge.getAppendMode.mock.calls.length).toBeGreaterThan(
        appendModeCallsBeforeClick,
      );
    },
    { timeout: ASYNC_UI_TIMEOUT_MS },
  );
}

async function finishCountdown(): Promise<void> {
  // Record awaits the append-mode and permission checks before the countdown
  // starts. Wait for it, or the timer advances below can run before it
  // exists (seen on slower CI runners) and recording never starts in time.
  await screen.findByText('Starting in', undefined, { timeout: ASYNC_UI_TIMEOUT_MS });

  // Countdown ticks once per second, three times, then recording starts.
  for (let i = 0; i < 4; i++) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1100);
    });
  }
}

async function waitForRecordingState(): Promise<void> {
  await screen.findByRole('button', { name: 'Stop recording' }, { timeout: ASYNC_UI_TIMEOUT_MS });
}

describe('FloatingToolbar recording widget', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
  });

  afterEach(() => {
    cleanup();
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  describe('recording', () => {
    beforeEach(() => installMocks());

    it('asks the app to record, and makes way', async () => {
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      expect(screenforge.startRecording).toHaveBeenCalledWith('screen:0', null);
      expect(screenforge.hideToolbar).toHaveBeenCalled();
    });

    const lastReportedBusy = () => screenforge.setToolbarRecording.mock.calls.at(-1)?.[0];

    it('counts as busy during the countdown, before recording starts', async () => {
      await clickRecord();
      await screen.findByText('Starting in', undefined, { timeout: ASYNC_UI_TIMEOUT_MS });
      expect(screenforge.startRecording).not.toHaveBeenCalled();
      expect(lastReportedBusy()).toBe(true);
    });

    it('stays busy after Stop until the recording reaches the editor', async () => {
      let finishStop: (value: unknown) => void = () => undefined;
      const stopResult = await screenforge.stopRecording();
      screenforge.stopRecording.mockClear();
      screenforge.stopRecording.mockImplementation(
        () =>
          new Promise((resolve) => {
            finishStop = resolve;
          }),
      );
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      fireEvent.click(screen.getByRole('button', { name: 'Stop recording' }));
      await waitFor(() => expect(screenforge.stopRecording).toHaveBeenCalled());
      expect(lastReportedBusy()).toBe(true);

      finishStop(stopResult);
      await waitFor(() => expect(screenforge.recordingFinished).toHaveBeenCalled());
      await waitFor(() => expect(lastReportedBusy()).toBe(false));
    });

    it('stops recording and reports the result to the editor', async () => {
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      fireEvent.click(screen.getByRole('button', { name: 'Stop recording' }));

      await waitFor(() => expect(screenforge.recordingFinished).toHaveBeenCalled());
      expect(screenforge.stopRecording).toHaveBeenCalledWith();
      expect(screenforge.recordingFinished).toHaveBeenCalledWith(
        expect.objectContaining({ filePath: '/tmp/final.mp4', duration: 3 }),
      );
      expect(screenforge.recordingFailed).not.toHaveBeenCalled();
    });

    // The bridge may put words of its own before an error.
    it('shows a failed stop in plain words and reports it', async () => {
      const message = 'Nothing was captured. Try again.';
      screenforge.stopRecording.mockRejectedValue(
        new Error(`Error invoking remote method 'recording:stop': Error: ${message}`),
      );
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      fireEvent.click(screen.getByRole('button', { name: 'Stop recording' }));

      await waitFor(() => expect(screenforge.recordingFailed).toHaveBeenCalledWith(message));
      expect(screenforge.recordingFinished).not.toHaveBeenCalled();
    });

    it('stops and explains why when the recorded display is disconnected', async () => {
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      const onSourceLost = screenforge.onRecordingSourceLost.mock.calls.at(-1)?.[0] as (info: {
        reason: 'display-removed';
      }) => void;
      act(() => onSourceLost({ reason: 'display-removed' }));

      await waitFor(() => expect(screenforge.recordingFinished).toHaveBeenCalled());
      expect(screenforge.stopRecording).toHaveBeenCalledTimes(1);
      expect(screenforge.systemWarning).toHaveBeenCalledWith(
        'The display you were recording was disconnected, so the recording stopped. Everything up to that point was kept.',
      );
    });

    it('stops only once when the display-removed event arrives twice', async () => {
      await clickRecordAndFinishCountdown();
      await waitForRecordingState();

      const onSourceLost = latestSourceLostHandler();
      act(() => {
        onSourceLost({ reason: 'display-removed' });
        onSourceLost({ reason: 'display-removed' });
      });

      await waitFor(() => expect(screenforge.recordingFinished).toHaveBeenCalled());
      expect(screenforge.stopRecording).toHaveBeenCalledTimes(1);
    });

    it('stops as soon as it starts when the display went away while starting', async () => {
      let finishStart: () => void = () => undefined;
      screenforge.startRecording.mockImplementationOnce(
        () =>
          new Promise<void>((resolve) => {
            finishStart = resolve;
          }),
      );
      await clickRecordAndFinishCountdown();
      await waitFor(() => expect(screenforge.startRecording).toHaveBeenCalled());

      const onSourceLost = latestSourceLostHandler();
      act(() => onSourceLost({ reason: 'display-removed' }));
      await act(async () => finishStart());

      await waitFor(() => expect(screenforge.recordingFinished).toHaveBeenCalled());
      expect(screenforge.stopRecording).toHaveBeenCalledTimes(1);
      expect(screenforge.systemWarning).toHaveBeenCalledWith(
        'The display you were recording was disconnected, so the recording stopped. Everything up to that point was kept.',
      );
    });

    it('ignores a disconnected display while not recording', async () => {
      render(<FloatingToolbar />);
      await waitFor(() => expect(screenforge.onRecordingSourceLost).toHaveBeenCalled());

      const onSourceLost = screenforge.onRecordingSourceLost.mock.calls.at(-1)?.[0] as (info: {
        reason: 'display-removed';
      }) => void;
      act(() => onSourceLost({ reason: 'display-removed' }));

      expect(screenforge.stopRecording).not.toHaveBeenCalled();
      expect(screenforge.systemWarning).not.toHaveBeenCalled();
    });
  });

  describe('microphone and camera', () => {
    beforeEach(() => installMocks());

    it('opens the microphone, and lets it go', async () => {
      screenforge.nativeDevices.microphones.mockResolvedValue([{ id: 'mic', label: 'Desk mic' }]);
      render(<FloatingToolbar />);
      await waitFor(() =>
        expect(screen.getByRole('button', { name: 'Microphone source' })).toBeEnabled(),
      );
      fireEvent.click(screen.getByRole('button', { name: 'Mic on' }));
      await waitFor(() =>
        expect(screenforge.nativeDevices.openMicrophone).toHaveBeenCalledWith('mic'),
      );
      fireEvent.click(await screen.findByRole('button', { name: 'Mic off' }));
      await waitFor(() => expect(screenforge.nativeDevices.closeMicrophone).toHaveBeenCalled());
    });
  });

  describe('a window', () => {
    beforeEach(() => installMocks());

    it('is pointed at on the screen when none was picked, and not recorded when none is', async () => {
      render(<FloatingToolbar />);
      fireEvent.click(await screen.findByRole('button', { name: 'Window' }));
      fireEvent.click(await screen.findByRole('button', { name: 'Record' }));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(5000);
      });
      expect(screenforge.startRecording).not.toHaveBeenCalled();
    });
  });

  describe('several monitors', () => {
    // Listed in OS order: the external monitor first, the main display second.
    const external: DisplayInfo = {
      id: 11,
      label: 'DELL U2720Q',
      width: 2560,
      height: 1440,
      isPrimary: false,
    };
    const builtIn: DisplayInfo = {
      id: 22,
      label: 'Built-in Retina Display',
      width: 1512,
      height: 982,
      isPrimary: true,
    };
    const sourceOf: Record<number, string> = { 11: 'screen:0:0', 22: 'screen:1:0' };

    beforeEach(() => {
      installMocks();
      screenforge.getDisplays.mockResolvedValue([external, builtIn]);
      screenforge.getScreenSourceForDisplay.mockImplementation(async (id: number) => sourceOf[id]);
    });

    const renderWithDisplays = async () => {
      render(<FloatingToolbar />);
      await waitFor(() => expect(screen.getByRole('button', { name: 'Display' })).toBeEnabled(), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
    };

    /** Presses Record on the toolbar already shown, until it prepares to record. */
    const pressRecord = async () => {
      const appendModeCalls = screenforge.getAppendMode.mock.calls.length;
      await waitFor(
        () => {
          fireEvent.click(screen.getByRole('button', { name: 'Record' }));
          expect(screenforge.getAppendMode.mock.calls.length).toBeGreaterThan(appendModeCalls);
        },
        { timeout: ASYNC_UI_TIMEOUT_MS },
      );
    };

    it('asks which monitor on Record, then records the one picked on its overlay', async () => {
      screenforge.pickDisplay.mockResolvedValue(external.id);
      await renderWithDisplays();
      await pressRecord();
      await finishCountdown();
      await waitForRecordingState();

      expect(screenforge.pickDisplay).toHaveBeenCalledWith('record');
      expect(screenforge.getScreenSourceForDisplay).toHaveBeenCalledWith(external.id);
      expect(screenforge.startRecording).toHaveBeenCalledWith('screen:0:0', null);
    });

    it('does not start when the overlays are cancelled', async () => {
      screenforge.pickDisplay.mockResolvedValue(null);
      await renderWithDisplays();
      await pressRecord();
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledWith('record'), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });

      expect(screen.queryByText('Starting in')).not.toBeInTheDocument();
      expect(screenforge.startRecording).not.toHaveBeenCalled();
    });

    it('does not ask on the Display tab itself', async () => {
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Display' }));

      expect(screenforge.pickDisplay).not.toHaveBeenCalled();
    });

    it('asks which monitor on Take screenshot, then captures the one picked', async () => {
      screenforge.pickDisplay.mockResolvedValue(external.id);
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Screenshot' }));
      fireEvent.click(screen.getByRole('button', { name: 'Take screenshot' }));

      await waitFor(
        () =>
          expect(screenforge.captureScreenshot).toHaveBeenCalledWith({
            kind: 'display',
            sourceId: 'screen:0:0',
          }),
        { timeout: ASYNC_UI_TIMEOUT_MS },
      );
      expect(screenforge.pickDisplay).toHaveBeenCalledWith('screenshot');
    });

    it('takes no screenshot when the overlays are cancelled', async () => {
      screenforge.pickDisplay.mockResolvedValue(null);
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Screenshot' }));
      fireEvent.click(screen.getByRole('button', { name: 'Take screenshot' }));

      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledWith('screenshot'), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
      expect(screenforge.captureScreenshot).not.toHaveBeenCalled();
    });

    it('stops, rather than record another monitor, when the picked one is gone', async () => {
      screenforge.pickDisplay.mockResolvedValue(external.id);
      // Unplugged during the countdown: no screen shows it any more.
      screenforge.getScreenSourceForDisplay.mockResolvedValue(null);
      await renderWithDisplays();
      await pressRecord();
      await finishCountdown();

      await waitFor(
        () =>
          expect(screenforge.systemWarning).toHaveBeenCalledWith(
            expect.stringMatching(/isn't available anymore/),
          ),
        { timeout: ASYNC_UI_TIMEOUT_MS },
      );
      expect(screenforge.startRecording).not.toHaveBeenCalled();
      expect(screen.getByRole('button', { name: 'Record' })).toBeInTheDocument();
    });

    it('takes no screenshot of another monitor when the picked one is gone', async () => {
      screenforge.pickDisplay.mockResolvedValue(external.id);
      screenforge.getScreenSourceForDisplay.mockResolvedValue(null);
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Screenshot' }));
      fireEvent.click(screen.getByRole('button', { name: 'Take screenshot' }));

      await waitFor(
        () =>
          expect(screenforge.systemWarning).toHaveBeenCalledWith(
            expect.stringMatching(/isn't available anymore/),
          ),
        { timeout: ASYNC_UI_TIMEOUT_MS },
      );
      expect(screenforge.captureScreenshot).not.toHaveBeenCalled();
    });

    it("keeps the first press's display when a second press finishes during its countdown", async () => {
      let pickFirst: (id: number) => void = () => undefined;
      screenforge.pickDisplay
        .mockImplementationOnce(() => new Promise<number>((resolve) => (pickFirst = resolve)))
        // The second press picks the other monitor, but only after the first one's countdown began.
        .mockResolvedValueOnce(builtIn.id);
      await renderWithDisplays();
      await pressRecord();
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledTimes(1), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });

      // The second press is held before its own pick until the first press has picked.
      let appendModeSecond: (value: boolean) => void = () => undefined;
      screenforge.getAppendMode.mockImplementationOnce(
        () => new Promise<boolean>((resolve) => (appendModeSecond = resolve)),
      );
      fireEvent.click(screen.getByRole('button', { name: 'Record' }));
      await act(async () => pickFirst(external.id));
      await screen.findByText('Starting in', undefined, { timeout: ASYNC_UI_TIMEOUT_MS });
      await act(async () => appendModeSecond(false));
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledTimes(2), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
      await finishCountdown();
      await waitForRecordingState();

      expect(screenforge.startRecording).toHaveBeenCalledTimes(1);
      expect(screenforge.startRecording).toHaveBeenCalledWith('screen:0:0', null);
    });

    it('keeps the first display when both presses finish before the next render', async () => {
      let pickFirst: (id: number) => void = () => undefined;
      let pickSecond: (id: number) => void = () => undefined;
      screenforge.pickDisplay
        .mockImplementationOnce(() => new Promise<number>((resolve) => (pickFirst = resolve)))
        .mockImplementationOnce(() => new Promise<number>((resolve) => (pickSecond = resolve)));
      await renderWithDisplays();
      await pressRecord();
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledTimes(1), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
      fireEvent.click(screen.getByRole('button', { name: 'Record' }));
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledTimes(2), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });

      // Both picks land in the same tick: neither preparation sees a render in between.
      await act(async () => {
        pickFirst(external.id);
        pickSecond(builtIn.id);
      });
      await finishCountdown();
      await waitForRecordingState();

      expect(screenforge.startRecording).toHaveBeenCalledTimes(1);
      expect(screenforge.startRecording).toHaveBeenCalledWith('screen:0:0', null);
    });

    it('records again after a pick was cancelled', async () => {
      screenforge.pickDisplay.mockResolvedValueOnce(null).mockResolvedValueOnce(builtIn.id);
      await renderWithDisplays();
      await pressRecord();
      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledTimes(1), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
      await pressRecord();
      await finishCountdown();
      await waitForRecordingState();

      expect(screenforge.startRecording).toHaveBeenCalledWith('screen:1:0', null);
    });

    it('asks which monitor before drawing a recording area, then draws on it', async () => {
      screenforge.pickDisplay.mockResolvedValue(external.id);
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Area' }));

      await waitFor(
        () => expect(screenforge.openAreaSelector).toHaveBeenCalledWith('record', external.id),
        { timeout: ASYNC_UI_TIMEOUT_MS },
      );
      expect(screenforge.pickDisplay).toHaveBeenCalledWith('area');
    });

    it('draws no area when the monitor overlays are cancelled', async () => {
      screenforge.pickDisplay.mockResolvedValue(null);
      await renderWithDisplays();
      fireEvent.click(screen.getByRole('button', { name: 'Area' }));

      await waitFor(() => expect(screenforge.pickDisplay).toHaveBeenCalledWith('area'), {
        timeout: ASYNC_UI_TIMEOUT_MS,
      });
      expect(screenforge.openAreaSelector).not.toHaveBeenCalled();
    });

    it('asks nothing with a single monitor', async () => {
      screenforge.getDisplays.mockResolvedValue([builtIn]);
      await renderWithDisplays();
      await pressRecord();
      await finishCountdown();
      await waitForRecordingState();

      expect(screenforge.pickDisplay).not.toHaveBeenCalled();
      expect(screenforge.getScreenSourceForDisplay).not.toHaveBeenCalled();
    });
  });

  describe('screenshot mode', () => {
    beforeEach(() => installMocks());

    const switchToScreenshot = async () => {
      render(<FloatingToolbar />);
      await waitFor(() => expect(screenforge.getSystemAudioSupport).toHaveBeenCalled());
      fireEvent.click(screen.getByRole('button', { name: 'Screenshot' }));
    };

    it('swaps Record for a shutter and hides the video-only controls', async () => {
      render(<FloatingToolbar />);
      await waitFor(() => expect(screenforge.getSystemAudioSupport).toHaveBeenCalled());
      expect(screen.getByRole('button', { name: 'More options' })).toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: 'Screenshot' }));
      expect(screen.getByRole('button', { name: 'Screenshot' })).toHaveAttribute(
        'aria-pressed',
        'true',
      );
      expect(screen.queryByRole('button', { name: 'Record' })).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Take screenshot' })).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'More options' })).not.toBeInTheDocument();
    });

    it('switches back to Video when the record shortcut is pressed', async () => {
      await switchToScreenshot();
      const onVideoMode = screenforge.onVideoModeRequested.mock.calls.at(-1)?.[0] as
        | (() => void)
        | undefined;
      act(() => onVideoMode?.());
      expect(screen.getByRole('button', { name: 'Video' })).toHaveAttribute('aria-pressed', 'true');
      expect(screen.getByRole('button', { name: 'Record' })).toBeInTheDocument();
    });

    it('names the global shortcut in the Screenshot tooltip', async () => {
      render(<FloatingToolbar />);
      await waitFor(() => expect(screenforge.getCaptureShortcuts).toHaveBeenCalled());
      // The shortcut reaches the tooltip after the toolbar mounts, and a focus that lands before
      // it can leave the tooltip closed: focus again until it shows.
      await waitFor(
        () => {
          const button = screen.getByRole('button', { name: 'Screenshot' });
          fireEvent.blur(button);
          fireEvent.focus(button);
          expect(screen.getAllByText('Alt+Shift+S')).not.toHaveLength(0);
        },
        { timeout: 4000 },
      );
    });

    it('captures the display', async () => {
      await switchToScreenshot();
      fireEvent.click(screen.getByRole('button', { name: 'Take screenshot' }));
      await waitFor(() =>
        expect(screenforge.captureScreenshot).toHaveBeenCalledWith({
          kind: 'display',
          sourceId: 'screen:0',
        }),
      );
      expect(screenforge.startRecording).not.toHaveBeenCalled();
    });

    it('opens the area selector in screenshot mode, then captures the area', async () => {
      screenforge.openAreaSelector.mockResolvedValue({ x: 1, y: 2, width: 300, height: 200 });
      await switchToScreenshot();
      fireEvent.click(screen.getByRole('button', { name: 'Area' }));
      await waitFor(() =>
        expect(screenforge.captureScreenshot).toHaveBeenCalledWith({
          kind: 'area',
          sourceId: 'screen:0',
          area: { x: 1, y: 2, width: 300, height: 200 },
        }),
      );
      expect(screenforge.openAreaSelector).toHaveBeenCalledWith('screenshot', null);
    });

    it('does nothing when the area selection is cancelled', async () => {
      await switchToScreenshot();
      fireEvent.click(screen.getByRole('button', { name: 'Area' }));
      await waitFor(() => expect(screenforge.openAreaSelector).toHaveBeenCalled());
      expect(screenforge.captureScreenshot).not.toHaveBeenCalled();
    });

    it('warns when the capture fails', async () => {
      screenforge.captureScreenshot.mockRejectedValue(new Error('boom'));
      await switchToScreenshot();
      fireEvent.click(screen.getByRole('button', { name: 'Take screenshot' }));
      await waitFor(() =>
        expect(screenforge.systemWarning).toHaveBeenCalledWith(
          expect.stringMatching(/couldn't take the screenshot/i),
        ),
      );
      expect(screenforge.writeDiagnosticLog).toHaveBeenCalledWith(
        'toolbar.screenshot.failed',
        expect.objectContaining({ kind: 'display', message: 'boom' }),
      );
    });
  });
});
