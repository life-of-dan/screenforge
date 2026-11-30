import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useStore } from '../store';
import type { SavedProject } from '../types';
import { normalizeSavedProject } from './effects/frame';
import { answerLiveRequest, type LiveEditor } from './live-edits';
import { createProjectSnapshotFromState } from './project-snapshot';

const saved = (): SavedProject =>
  normalizeSavedProject({
    id: 'p',
    name: 'A project',
    savedAt: '1',
    thumbnail: '',
    motionVersion: 1,
    zoomClips: [],
    result: {
      filePath: '/a.mp4',
      duration: 10,
      startTime: 0,
      mouseData: [],
      recordingArea: { x: 0, y: 0, width: 100, height: 100 },
    },
  } as unknown as Parameters<typeof normalizeSavedProject>[0]);

const project = (): SavedProject => {
  const snapshot = createProjectSnapshotFromState(useStore.getState());
  if (!snapshot) {
    throw new Error('nothing is open');
  }
  return {
    ...saved(),
    ...snapshot,
    name: snapshot.recordingName,
    result: snapshot.recordingResult,
  };
};

const zoomed = (base: SavedProject): SavedProject => ({
  ...base,
  zoomClips: [
    {
      ...{ id: 'z', start: 1, end: 2, scale: 2, cx: 0.5, cy: 0.5 },
      ...{ easeIn: 0.2, easeOut: 0.2, mode: 'auto', preset: 'standard' },
    } as SavedProject['zoomClips'][number],
  ],
});

let editor: LiveEditor;
const api = {
  apply: vi.fn(),
  save: vi.fn(),
  undo: vi.fn(),
};
const edit = { number: 1, project: 'p', do: 'edit', revision: '1', operations: [] } as const;

beforeEach(() => {
  vi.resetAllMocks();
  useStore.getState().loadProjectSession(saved());
  editor = {
    state: useStore.getState,
    isOpen: (id) => id === 'p',
    project,
    saveAll: vi.fn(async () => true),
    saved: vi.fn(),
    tell: vi.fn(),
  };
  api.apply.mockImplementation(async (base: SavedProject) => ({
    project: zoomed(base),
    done: ['added zoom z'],
    duration: 10,
  }));
  api.save.mockImplementation(async (made: SavedProject) => ({ ...made, savedAt: '2' }));
});

describe('answerLiveRequest', () => {
  it('leaves projects that are not open alone', async () => {
    const other = { number: 1, project: 'other', do: 'flush' } as const;
    expect(await answerLiveRequest(other, editor, api)).toBeNull();
    expect(editor.saveAll).not.toHaveBeenCalled();
  });

  it('makes an edit that can be undone, and saves it', async () => {
    const answer = await answerLiveRequest(edit, editor, api);
    expect(answer).toEqual({ revision: '2', duration: 10, done: ['added zoom z'] });
    expect(useStore.getState().zoomClips.map((clip) => clip.id)).toEqual(['z']);
    expect(api.save.mock.calls[0][0].zoomClips).toHaveLength(1);
    expect(editor.saved).toHaveBeenCalledWith(
      expect.objectContaining({ savedAt: '2' }),
      useStore.getState().editVersion,
    );
    expect(editor.tell).toHaveBeenCalled();
    useStore.getState().undo();
    expect(useStore.getState().zoomClips).toEqual([]);
  });

  it('refuses when the person changes something meanwhile', async () => {
    api.apply.mockImplementation(async (base: SavedProject) => {
      useStore.getState().commitEdit('A change', () => ({ cursorSize: 33 }));
      return { project: zoomed(base), done: [], duration: 10 };
    });
    await expect(answerLiveRequest(edit, editor, api)).rejects.toThrow('just now');
    expect(useStore.getState().zoomClips).toEqual([]);
    expect(useStore.getState().cursorSize).toBe(33);
    expect(api.save).not.toHaveBeenCalled();
  });

  it('does not edit what cannot be saved first', async () => {
    editor.saveAll = async () => false;
    await expect(answerLiveRequest(edit, editor, api)).rejects.toThrow('could not be saved');
    expect(api.apply).not.toHaveBeenCalled();
  });

  it('takes an edit back', async () => {
    useStore.getState().commitEdit('Claude', () => ({ zoomClips: zoomed(project()).zoomClips }));
    api.undo.mockResolvedValue({ ...saved(), savedAt: '3' });
    const undo = { number: 2, project: 'p', do: 'undo' } as const;
    expect(await answerLiveRequest(undo, editor, api)).toEqual({ revision: '3' });
    expect(useStore.getState().zoomClips).toEqual([]);
  });

  it('keeps the playhead inside a video that became shorter', async () => {
    useStore.getState().setCurrentTime(9);
    api.apply.mockImplementation(async (base: SavedProject) => ({
      project: {
        ...base,
        mediaSegments: [{ ...base.mediaSegments[0], timelineEnd: 4, sourceEnd: 4 }],
      },
      done: [],
      duration: 4,
    }));
    await answerLiveRequest(edit, editor, api);
    expect(useStore.getState().currentTime).toBe(4);
  });
});
