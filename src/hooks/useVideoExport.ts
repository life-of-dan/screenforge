import { useCallback, useEffect, useRef, useState } from 'react';
import { readableErrorMessage } from '../lib/ipcError';
import type { ExportResult, ExportRuntimeStats, ExportSettings } from '../types';
import { useStore } from '../store';
import { createNativeExportProject } from '../lib/project-snapshot';

export type ExportStatus = 'idle' | 'rendering' | 'encoding' | 'success' | 'error' | 'cancelled';

export interface ExportState {
  status: ExportStatus;
  progress: number;
  error: string | null;
  outputPath: string | null;
  resourceStats: ExportRuntimeStats | null;
  warnings: string[];
}

const INITIAL_STATE: ExportState = {
  status: 'idle',
  progress: 0,
  error: null,
  outputPath: null,
  resourceStats: null,
  warnings: [],
};

function smoothMetric(prev: number | null, next?: number): number | undefined {
  if (next == null || !Number.isFinite(next)) {
    return prev ?? undefined;
  }
  if (prev == null) {
    return next;
  }
  return prev * 0.7 + next * 0.3;
}

export function useVideoExport() {
  const [state, setState] = useState<ExportState>(INITIAL_STATE);
  const activeJobIdRef = useRef<string | null>(null);
  const cancelledJobIdsRef = useRef<Set<string>>(new Set());
  const smoothedCpuRef = useRef<number | null>(null);
  const smoothedMemRef = useRef<number | null>(null);
  const setIsExporting = useStore((s) => s.setIsExporting);

  useEffect(() => {
    setIsExporting(state.status === 'rendering' || state.status === 'encoding');
  }, [state.status, setIsExporting]);

  useEffect(() => {
    return window.screenforge.onExportProgress((progress) => {
      if (progress.jobId !== activeJobIdRef.current) {
        return;
      }
      setState((prev) => ({
        ...prev,
        status: 'encoding',
        progress:
          progress.percent != null ? Math.min(0.98, Math.max(0, progress.percent)) : prev.progress,
      }));
    });
  }, []);

  useEffect(() => {
    if (state.status !== 'rendering' && state.status !== 'encoding') {
      return;
    }

    let active = true;
    let timer: ReturnType<typeof setTimeout> | null = null;

    const poll = async (): Promise<void> => {
      try {
        const stats = await window.screenforge.getExportStats(activeJobIdRef.current ?? undefined);
        if (!active) {
          return;
        }

        const cpu = smoothMetric(smoothedCpuRef.current, stats.cpuPercent);
        const memory = smoothMetric(smoothedMemRef.current, stats.memoryBytes);
        smoothedCpuRef.current = cpu ?? null;
        smoothedMemRef.current = memory ?? null;

        setState((prev) => ({
          ...prev,
          resourceStats: {
            ...stats,
            cpuPercent: cpu,
            memoryBytes: memory,
          },
        }));
      } catch {
        // Stats are only shown, so a failed read is fine.
      } finally {
        if (active) {
          timer = setTimeout(() => void poll(), 750);
        }
      }
    };

    void poll();

    return () => {
      active = false;
      if (timer) {
        clearTimeout(timer);
      }
    };
  }, [state.status]);

  const reset = useCallback(() => {
    smoothedCpuRef.current = null;
    smoothedMemRef.current = null;
    setState(INITIAL_STATE);
  }, []);

  const cancelExport = useCallback(async () => {
    if (state.status !== 'rendering' && state.status !== 'encoding') {
      return;
    }
    const jobId = activeJobIdRef.current;
    if (!jobId) {
      return;
    }
    cancelledJobIdsRef.current.add(jobId);
    try {
      await window.screenforge.cancelExport(jobId);
    } finally {
      activeJobIdRef.current = null;
      setState((prev) =>
        prev.status === 'rendering' || prev.status === 'encoding'
          ? { ...prev, status: 'cancelled', progress: 0, error: null, outputPath: null }
          : prev,
      );
    }
  }, [state.status]);

  const runExport = useCallback(async (outputPath: string, settings: ExportSettings) => {
    if (!useStore.getState().recordingResult) {
      throw new Error('No recording loaded');
    }

    smoothedCpuRef.current = null;
    smoothedMemRef.current = null;

    const jobId = `export-${Date.now()}-${Math.floor(Math.random() * 100000)}`;
    activeJobIdRef.current = jobId;

    const assertNotCancelled = () => {
      if (cancelledJobIdsRef.current.has(jobId)) {
        throw new Error('Export cancelled');
      }
    };

    // The app draws the project itself, on the GPU, from what is saved of it.
    const render = async (): Promise<ExportResult> => {
      const project = createNativeExportProject(
        useStore.getState(),
        settings.burnCaptions === true,
      );
      if (!project) {
        throw new Error('No recording loaded');
      }
      setState({ ...INITIAL_STATE, status: 'encoding' });
      const result = await window.screenforge.renderProject({
        jobId,
        outputPath,
        settings,
        project,
      });
      assertNotCancelled();
      return result;
    };

    const succeed = (result: ExportResult): string => {
      activeJobIdRef.current = null;
      setState((prev) => ({
        ...prev,
        status: 'success',
        progress: 1,
        error: null,
        outputPath: result.outputPath,
      }));
      return result.outputPath;
    };

    try {
      return succeed(await render());
    } catch (error) {
      // Without the bridge's own words, so the person sees the actual reason.
      const message = readableErrorMessage(error, 'Export failed');
      // Treat as cancellation when the user cancelled this job, or the app says that it was.
      const isCancelled =
        cancelledJobIdsRef.current.has(jobId) || message.toLowerCase().includes('cancel');

      // Guard against clobbering a newer export that started while this one was
      // still cancelling. If a restart already set activeJobIdRef to a new jobId,
      // do not null it out and do not overwrite the new export's UI state.
      const isActiveJob = activeJobIdRef.current === jobId;
      if (isActiveJob) {
        activeJobIdRef.current = null;
      }

      // If superseded by a newer export, exit silently so we don't clobber its state.
      if (!isActiveJob) {
        throw new Error('Export cancelled');
      }

      setState((prev) => ({
        ...prev,
        status: isCancelled ? 'cancelled' : 'error',
        progress: 0,
        error: isCancelled ? null : message,
        outputPath: null,
      }));
      throw isCancelled ? new Error('Export cancelled') : error;
    } finally {
      cancelledJobIdsRef.current.delete(jobId);
    }
  }, []);

  return {
    state,
    runExport,
    cancelExport,
    reset,
    isExporting: state.status === 'rendering' || state.status === 'encoding',
  };
}
