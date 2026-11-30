import { createProjectSession } from '../store/editor-session';
import type { AppStore, EditableStorePatch } from '../store/types';
import type { LiveEditsApi, LiveRequest, SavedProject } from '../types';

/** What an edit may change of the editor: everything that can be undone but the recording. */
const EDITED = [
  'zoomClips',
  'mediaSegments',
  'cameraMediaSegments',
  'cursorStyle',
  'cursorClickEffect',
  'cursorSize',
  'cursorHalflife',
  'cursorMotionBlur',
  'cursorMaxTilt',
  'cursorHideWhenIdle',
  'cursorIdleHideSeconds',
  'cursorEffect',
  'cursorClickShrink',
  'cursorColor',
  'cursorLabel',
  'cursorClickSound',
  'cursorClickSoundVolume',
  'cursorContinuousTracking',
  'camera',
  'keyboard',
  'frame',
  'captions',
  'textClips',
  'musicClips',
  'cameraClips',
  'maskClips',
  'motionClips',
] as const;

/** An edited project as a change of the editor. */
export function patchOf(project: SavedProject): EditableStorePatch {
  const session = createProjectSession(project);
  const patch: EditableStorePatch = Object.fromEntries(EDITED.map((key) => [key, session[key]]));
  // Projects do not always say, and then the editor's own stays.
  if (project.cursor.enabled !== undefined) {
    patch.cursorEnabled = project.cursor.enabled;
  }
  return patch;
}

export interface LiveEditor {
  state: () => AppStore;
  /** Whether the project is open and has been saved before. */
  isOpen: (id: string) => boolean;
  /** The open project as it would be saved. */
  project: () => SavedProject | null;
  /** Saves all changes. False when that failed. */
  saveAll: () => Promise<boolean>;
  /** The project was saved as it was at `version`. */
  saved: (project: SavedProject, version: number) => void;
  /** Tells the person. */
  tell: () => void;
}

/** Puts an edited project in the editor, as one step that can be undone. */
function show(editor: LiveEditor, label: string, project: SavedProject): number {
  const state = editor.state();
  state.commitEdit(label, () => patchOf(project));
  if (project.name !== state.recordingName) {
    state.setRecordingName(project.name);
  }
  const { currentTime, mediaSegments, setCurrentTime } = editor.state();
  const end = Math.max(0, ...mediaSegments.map((segment) => segment.timelineEnd));
  if (currentTime > end) {
    setCurrentTime(end);
  }
  editor.tell();
  return editor.state().editVersion;
}

/** Does what another program asks of the open project. Null when it is not open. */
export async function answerLiveRequest(
  request: LiveRequest,
  editor: LiveEditor,
  api: Pick<LiveEditsApi, 'apply' | 'save' | 'undo'>,
): Promise<unknown> {
  if (!editor.isOpen(request.project)) {
    return null;
  }
  if (!(await editor.saveAll())) {
    throw new Error('what the person changed could not be saved');
  }
  if (request.do === 'flush') {
    return { open: true };
  }
  if (request.do === 'undo') {
    const project = await api.undo(request.project);
    editor.saved(project, show(editor, 'Undo Claude', project));
    return { revision: project.savedAt };
  }
  const { editVersion } = editor.state();
  const before = editor.project();
  if (!before) {
    return null;
  }
  const made = await api.apply(before, request.operations, request.revision);
  if (editor.state().editVersion !== editVersion || editor.state().activeGroup) {
    throw new Error('the person is changing the project just now; read it again');
  }
  const version = show(editor, 'Claude', made.project);
  const after = editor.project();
  if (!after) {
    return null;
  }
  const saved = await api.save(after, request.revision);
  editor.saved(saved, version);
  return { revision: saved.savedAt, duration: made.duration, done: made.done };
}
