import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TopNav } from './TopNav';

let recordingResult: { filePath: string } | null = { filePath: '/tmp/recording.mp4' };
let isSaving = true;
let isTitleRequired = false;

vi.mock('sonner', () => ({
  toast: Object.assign(vi.fn(), {
    success: vi.fn(),
    error: vi.fn(),
  }),
}));

vi.mock('../../hooks/useVideoExport', () => ({
  useVideoExport: () => ({
    state: { status: 'idle', progress: 0, error: null, warnings: [] },
    runExport: vi.fn(),
    cancelExport: vi.fn(),
    reset: vi.fn(),
    isExporting: false,
  }),
}));

vi.mock('../../store', () => ({
  useStore: (
    selector: (state: {
      recordingResult: { filePath: string } | null;
      recordingName: string;
      currentProjectId: string;
      savedProjects: never[];
      frame: { aspectRatioId: string };
      mediaSegments: never[];
      commitEdit: ReturnType<typeof vi.fn>;
      requestPauseAndSeekTo: ReturnType<typeof vi.fn>;
    }) => unknown,
  ) =>
    selector({
      recordingResult,
      recordingName: 'Untitled recording',
      currentProjectId: 'project-1',
      savedProjects: [],
      frame: { aspectRatioId: 'original' },
      mediaSegments: [],
      commitEdit: vi.fn(),
      requestPauseAndSeekTo: vi.fn(),
    }),
}));

vi.mock('../ProjectPersistenceProvider', () => ({
  useProjectPersistence: () => ({
    closeTitleEditor: vi.fn(),
    flushPendingSave: vi.fn().mockResolvedValue(true),
    isSaving,
    isTitleRequired,
    openTitleEditor: vi.fn(),
    submitTitle: vi.fn().mockResolvedValue(true),
    titlePopoverOpen: false,
  }),
}));

vi.mock('../ExportModal', () => ({
  default: ({ open, onClose }: { open: boolean; onClose: () => void }) =>
    open ? (
      <button type="button" onClick={onClose}>
        close export
      </button>
    ) : null,
}));

beforeEach(() => {
  recordingResult = { filePath: '/tmp/recording.mp4' };
  isSaving = true;
  isTitleRequired = false;

  Object.defineProperty(window, 'screenforge', {
    value: {
      revealExportInFolder: vi.fn().mockResolvedValue(undefined),
      getPresets: vi.fn().mockResolvedValue([]),
    },
    writable: true,
    configurable: true,
  });
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('TopNav', () => {
  it('says that it is saving', () => {
    render(<TopNav onOpenFFmpegSetup={vi.fn()} />);
    expect(screen.getByText('Autosaving...')).toBeInTheDocument();
  });

  it('says nothing of saving without a recording', () => {
    recordingResult = null;
    render(<TopNav onOpenFFmpegSetup={vi.fn()} />);
    expect(screen.queryByText('Autosaving...')).not.toBeInTheDocument();
  });

  it('opens the export window', async () => {
    render(<TopNav onOpenFFmpegSetup={vi.fn()} />);
    await userEvent.click(screen.getByRole('button', { name: /^export$/i }));
    expect(screen.getByRole('button', { name: 'close export' })).toBeInTheDocument();
  });
});
