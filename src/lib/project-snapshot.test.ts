import { beforeEach, describe, expect, it } from 'vitest';
import { useStore } from '../store';
import { createNativeExportProject } from './project-snapshot';

const initial = useStore.getState();

beforeEach(() => {
  useStore.setState(initial, true);
});

const load = () =>
  useStore.getState().loadRecordingSession({
    filePath: '/tmp/a.mp4',
    mouseData: [],
    duration: 10,
    startTime: 0,
    recordingArea: { x: 0, y: 0, width: 100, height: 100 },
  });

describe('createNativeExportProject', () => {
  it('has nothing without a recording', () => {
    expect(createNativeExportProject(useStore.getState(), true)).toBeNull();
  });

  it('is what the editor shows, unsaved settings included', () => {
    load();
    useStore.setState({ cursorEnabled: false });
    const project = createNativeExportProject(useStore.getState(), true);
    expect(project?.result.filePath).toBe('/tmp/a.mp4');
    expect(project?.mediaSegments).toHaveLength(1);
    expect(project?.motionClips).toHaveLength(1);
    expect(project?.motionVersion).toBe(1);
    expect(project?.cursor.enabled).toBe(false);
    expect(project?.captions?.captionsEnabled).toBe(true);
  });

  it('leaves out captions that are not burned in and motion that is hidden', () => {
    load();
    useStore.setState((state) => ({ hiddenLayers: { ...state.hiddenLayers, motion: true } }));
    const project = createNativeExportProject(useStore.getState(), false);
    expect(project?.captions?.captionsEnabled).toBe(false);
    expect(project?.motionClips).toEqual([]);
  });
});
