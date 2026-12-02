import type { CaptureShortcutAction } from '../lib/captureShortcuts';

// 'available' means a newer version exists that the user installs themselves
// (Linux, where the app can't update itself).
/**
 * Which pipeline captures the screen on this machine.
 * - native: ScreenCaptureKit (macOS 13+) or WGC (Windows) helper binary
 * - ffmpeg-x11: FFmpeg grab (Linux X11, macOS < 13 AVFoundation, Windows gdigrab)
 * - wayland-portal: renderer-side getDisplayMedia via PipeWire/xdg-desktop-portal
 * - unsupported: no capture backend available (e.g. Linux with unknown session)
 */
export type CaptureBackend = 'native' | 'ffmpeg-x11' | 'wayland-portal' | 'unsupported';

/** Whether what the computer plays can be recorded. */
export type SystemAudioSupport = { supported: boolean };

/** Why a recording had to stop on its own (sent to the toolbar). */
export type RecordingSourceLostReason = 'display-removed';

export interface DesktopSource {
  id: string;
  name: string;
  thumbnail: string | null;
  appIcon: string | null;
  appName?: string;
  windowTitle?: string;
  /** Screen sources: the id of the display it shows (Electron's `Display.id`), as a string. */
  displayId?: string;
}

/** An attached display, as the OS describes it. */
export interface DisplayInfo {
  /** Electron's `Display.id`. */
  id: number;
  /** The display's name from the OS (e.g. "DELL U2720Q"), when it gives one. */
  label: string | null;
  /** Its size in DIPs. */
  width: number;
  height: number;
  /** Whether it is the main display. */
  isPrimary: boolean;
}

/** What the display is picked for: its overlays name the action. */
export type DisplayPickerPurpose = 'record' | 'screenshot' | 'area';

/** What the display picker overlay on one monitor shows about it. */
export interface DisplayPickerTarget {
  display: DisplayInfo;
  /** Its number in the picker (1-based, OS order), also the key that picks it. */
  number: number;
  /** How many displays the picker covers. */
  count: number;
  purpose: DisplayPickerPurpose;
}

export type ScreenshotCaptureKind = 'display' | 'window' | 'area';

/** A rectangle picked in the area selector, in DIPs of the display it was drawn on. */
export interface SelectedArea {
  x: number;
  y: number;
  width: number;
  height: number;
  /** The display the selector covered, as it was then (DIP size). */
  display?: { id: number; width: number; height: number };
  /**
   * Wayland: the area was drawn on a still of the screen picked in the share dialog, in the
   * still's own pixels; this is the still's size, so the area can be found in the recorded video.
   */
  frame?: { width: number; height: number };
}

export interface ScreenshotCaptureRequest {
  kind: ScreenshotCaptureKind;
  /** Desktop source id ("screen:…" / "window:…"). Ignored for areas (their display decides). */
  sourceId: string;
  /** Area selection (from the area selector). */
  area?: SelectedArea | null;
}

/** A still as the main process sends it: PNG bytes, never base64. */
/** A screenshot taken, or a share dialog closed without a pick (Wayland). */
export type ScreenshotCaptureOutcome = 'taken' | 'cancelled';

export interface ScreenshotCaptureData {
  kind: ScreenshotCaptureKind;
  png: Uint8Array;
  width: number;
  height: number;
  /** A captured window's title, for its window bar. */
  windowTitle?: string;
  /** Image pixels per screen point (2 on a Retina display). */
  scaleFactor?: number;
}

/** A still image handed to the Screenshot editor. */
export interface ScreenshotCapture {
  /** Where it came from: a live capture, or the editor's current preview frame. */
  kind: ScreenshotCaptureKind | 'frame';
  /** PNG URL: a blob: URL (revoked when the editor lets go of it) or a data: URL. */
  imageUrl: string;
  width: number;
  height: number;
  /** The captured window's app and title at the moment of capture, for its window bar. */
  appName?: string;
  windowTitle?: string;
  /** Image pixels per screen point (2 on a Retina display); 1 when unknown. */
  scaleFactor?: number;
}

export interface WindowFocusTarget {
  appName?: string;
  windowTitle?: string;
  /** Desktop source id ("window:<id>:…") — used on Linux X11 to activate by X window id. */
  sourceId?: string;
}

export type CursorType = 'default' | 'pointer' | 'text' | 'crosshair' | 'grab' | 'resize';

export type KeyCategory =
  | 'character'
  | 'whitespace'
  | 'enter'
  | 'delete'
  | 'navigation'
  | 'modifier'
  | 'shortcut'
  | 'system'
  | 'unknown';

export interface KeyboardModifiers {
  meta: boolean;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
}

export interface CursorEvent {
  type: 'move' | 'mouseup' | 'mousedown' | 'scroll' | 'keydown' | 'keyup';
  x?: number;
  y?: number;
  deltaX?: number; // for scroll
  deltaY?: number; // for scroll
  button?: string | number;
  timestamp: number;
  cursorType?: CursorType; // populated by native cursor detection (future)
  keyCategory?: KeyCategory; // populated for keyboard events; plain typing never stores text
  keyLabel?: string; // optional safe display label for modifiers/shortcuts only
  modifiers?: KeyboardModifiers;
  repeat?: boolean;
}

export interface RecordingArea {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface RecordingBoundsSample extends RecordingArea {
  timestamp: number;
  scaleFactor?: number;
}

/**
 * The area selected for an area recording, in the recorded video's pixels.
 * The video holds the whole display; the editor opens it cropped to this.
 */
export interface AreaCrop {
  x: number;
  y: number;
  width: number;
  height: number;
  /** Size of the video these pixels are in. */
  sourceWidth: number;
  sourceHeight: number;
}

/**
 * How `concatRecordings` fits an appended clip, in pixels: `secondCrop` is the
 * appended area recording's area, `target` the project's crop in the first clip.
 */
export interface ConcatRecordingsOptions {
  secondCrop?: RecordingArea;
  target?: RecordingArea;
}

/**
 * What was recorded, as picked at the start: the window bar uses it to tell
 * a browser window (whose real toolbar should be cropped off) from a whole
 * screen, and to show the page's title.
 */
export interface RecordingCaptureSource {
  kind: 'display' | 'window' | 'area';
  /**
   * Wayland's screen-share picker: getDisplayMedia's displaySurface, which
   * says whether the person shared a tab, a window or a whole screen.
   */
  displaySurface?: 'browser' | 'window' | 'monitor';
  /** The recorded window's app ("Google Chrome") and title, when known. */
  appName?: string;
  windowTitle?: string;
}

export interface RecordingResult {
  filePath: string;
  mouseData: CursorEvent[];
  duration: number;
  startTime: number; // Date.now() when recording began — anchor for event timestamps
  recordingArea: RecordingArea; // logical-pixel bounds of the captured area at recording start
  captureBoundsTimeline?: RecordingBoundsSample[];
  areaCrop?: AreaCrop;
  hasEmbeddedAudio?: boolean;
  audioPath?: string;
  cameraPath?: string;
  isImported?: boolean; // true for user-imported videos (no native cursor data)
  /** Absent on recordings made before it was kept, and on imports. */
  captureSource?: RecordingCaptureSource;
}

export interface ProjectCursorSettings {
  enabled: boolean;
  style: import('../lib/effects/cursor/cursors').CursorStyle;
  clickEffect: import('../lib/effects/cursor/effects').CursorClickEffect;
  /** Cursor effect (highlight, spotlight, …). Missing in projects saved before it existed. */
  effect: import('../lib/effects/cursor/effects').CursorEffect;
  /** Deeper shrink on click. */
  clickShrink: boolean;
  /** Collaborator cursor colour. */
  color: string;
  /** Collaborator cursor name tag. */
  label: string;
  size: number;
  halflife: number;
  motionBlur: boolean;
  maxTilt: number;
  hideWhenIdle: boolean;
  idleHideSeconds: number;
  clickSound: 'none' | 'mouse' | 'mouse-2' | 'trackpad' | 'soft';
  clickSoundVolume: number;
  continuousTracking: boolean;
}

export type CameraShape = 'square' | 'horizontal' | 'vertical';

export type CameraLayoutPreset = 'pip' | 'full' | 'left' | 'right';

export interface ProjectCameraShadowSettings {
  blur: number;
  opacity: number;
}

export interface ProjectCameraSettings {
  enabled: boolean;
  x: number;
  y: number;
  size: number;
  shape: CameraShape;
  roundness: number;
  mirror: boolean;
  zoomResponse: number;
  shadow: ProjectCameraShadowSettings;
  backgroundBlur: number;
  /** Corner radius for left/right panel layouts, in px at 1080p. */
  fixedRadius: number;
  /** Scale multiplier applied to corner radius during zoom (1.0 = no change). */
  zoomRadiusScale: number;
  /** Inset gap for left/right panel layouts, in px at 1080p. */
  fixedPadding: number;
}

export type KeyboardCaptionSize = 'small' | 'medium' | 'large';
export type KeyboardCaptionBackground = 'dark' | 'light';

export interface ProjectKeyboardSettings {
  enabled: boolean;
  position: 'bottom-center';
  opacity: number;
  size: KeyboardCaptionSize;
  background: KeyboardCaptionBackground;
}

export interface SavedProject {
  id: string;
  name: string;
  result: RecordingResult;
  zoomClips: import('./timeline').ZoomClip[];
  cameraClips?: import('./timeline').CameraClip[];
  mediaSegments?: import('./timeline').MediaSegment[];
  cameraMediaSegments?: import('./timeline').MediaSegment[];
  frame: import('../lib/effects/frame').FrameSettings;
  cursor: ProjectCursorSettings;
  camera: ProjectCameraSettings;
  keyboard: ProjectKeyboardSettings;
  captions?: CaptionSettings;
  textClips?: TextClip[];
  musicClips?: import('../lib/timeline').MusicClip[];
  maskClips?: import('./timeline').MaskClip[];
  motionClips?: import('../lib/animation/motionClips').MotionClip[];
  /** Set once clip transitions have been converted to Motion (see migrateTransitions). */
  motionVersion?: number;
  background?: import('../lib/effects/frame').BackgroundSettings;
  savedAt: string;
  thumbnail: string; // base64 data URL, empty string if none
}

type DeepPartial<T> = {
  [K in keyof T]?: T[K] extends object ? DeepPartial<T[K]> : T[K];
};

export interface StoredProjectLike extends Omit<
  SavedProject,
  'frame' | 'cursor' | 'camera' | 'keyboard'
> {
  frame?: import('../lib/effects/frame').FrameSettings;
  cursor?: Partial<ProjectCursorSettings>;
  camera?: DeepPartial<ProjectCameraSettings>;
  keyboard?: Partial<ProjectKeyboardSettings>;
}

export type ExportFormat = 'mp4' | 'mov' | 'webm' | 'gif';
export type ExportResolution = '720p' | '1080p' | '4k';
export type ExportFps = 20 | 24 | 25 | 30 | 60;
export type ExportQuality = 'fast' | 'balanced' | 'high';

// ── Hidden-window capture params ───────────────────────────────────────────
// Passed from main window → main process → hidden BrowserWindow so that
// captureTimeline() runs in its own renderer process, off the UI thread.

export type EdgeSmoothing = 'msaa' | 'shader';

// Serialised form of WebCodecs VideoDecoderConfig — safe to transfer over IPC.
// A single encoded video chunk from VideoEncoder, serialised for IPC transfer.
export interface ExportSettings {
  quality: ExportQuality;
  format: ExportFormat;
  resolution: ExportResolution;
  fps: ExportFps;
  includeAudio: boolean;
  audioBitrateKbps: 96 | 128 | 192 | 256 | 320;
  burnCaptions?: boolean;
  // crf and encoderPreset removed — video encoding is now handled by VideoEncoder
}

// 'capturing' = rVFC + VideoEncoder phase (renderer-side)
// 'encoding'  = FFmpeg audio-mux phase (main-process-side, now very short)
// 'rendering' = legacy label kept for getExportStats backward compat
export type ExportPhase = 'capturing' | 'encoding' | 'rendering';

export interface ExportProgress {
  jobId: string;
  phase: ExportPhase;
  time: number;
  duration?: number;
  percent?: number;
}

export interface ExportResult {
  jobId: string;
  outputPath: string;
}

/** An export by the Rust app: it draws the project itself, with no page involved. */
export interface NativeExportRequest {
  jobId: string;
  outputPath: string;
  settings: ExportSettings;
  project: Omit<SavedProject, 'savedAt' | 'thumbnail' | 'cursor'> & {
    cursor: ProjectCursorSettings & { enabled: boolean };
  };
}

export interface ExportSourceInfo {
  fps: number | null;
  width: number | null;
  height: number | null;
  duration: number | null;
}

export interface ExportRuntimeStats {
  jobId?: string;
  phase: ExportPhase;
  cpuPercent?: number;
  memoryBytes?: number;
  sampledAt: number;
}

/** Interactive region of the toolbar window, in window (CSS pixel) coordinates. */
export interface ToolbarShapeRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type WhisperModel = 'tiny' | 'base' | 'small' | 'medium';

export interface CaptionWord {
  word: string;
  start: number;
  end: number;
}

export interface CaptionSegment {
  id: string;
  start: number;
  end: number;
  text: string;
  words: CaptionWord[];
  edited?: boolean;
}

export type CaptionPosition = 'bottom' | 'center' | 'top';

export interface CaptionAppearance {
  fontFamily: string;
  fontScale: number;
  bold: boolean;
  italic: boolean;
  textColor: string;
  highlightColor: string;
  textOpacity: number;
  backgroundEnabled: boolean;
  backgroundColor: string;
  backgroundOpacity: number;
  backgroundRadius: number;
  position: CaptionPosition;
}

export interface StylePreset {
  id: string;
  name: string;
  savedAt: string;
  background: import('../lib/effects/frame').BackgroundSettings;
  /** The window bar; absent on presets saved before it existed. */
  windowBar?: import('../lib/window-bar').WindowBarSettings;
  cursor: ProjectCursorSettings;
  camera: ProjectCameraSettings;
  keyboard: ProjectKeyboardSettings;
  captionsAppearance: CaptionAppearance;
}

export interface CaptionSettings {
  segments: CaptionSegment[];
  model: WhisperModel;
  language: string;
  captionsEnabled: boolean;
  // Appearance
  fontFamily: string;
  fontScale: number; // 0.5–2.0 multiplier on the auto-computed size
  bold: boolean;
  italic: boolean;
  textColor: string;
  highlightColor: string;
  textOpacity: number; // 0–100
  backgroundEnabled: boolean;
  backgroundColor: string;
  backgroundOpacity: number; // 0–100
  backgroundRadius: number; // px, 0–100 (clamped to half pill height at render)
  position: CaptionPosition;
}

export interface TextClip {
  id: string;
  start: number;
  end: number;
  content: string;

  // Position — normalized [0,1] relative to canvas dimensions
  x: number;
  y: number;
  width: number;
  height?: number; // normalized [0,1] relative to canvas height; undefined = auto-compute from content

  // Typography
  fontFamily: string;
  fontSize: number; // design px at 1080p reference; scaled by canvasHeight/1080 at render
  bold: boolean;
  italic: boolean;
  underline: boolean;
  align: 'left' | 'center' | 'right';
  verticalAlign: 'top' | 'middle' | 'bottom';

  // Text color
  color: string;
  colorOpacity: number; // 0–100

  // Background
  backgroundEnabled: boolean;
  backgroundColor: string;
  backgroundOpacity: number; // 0–100
  backgroundRadius: number; // design px at 1080p reference
  backgroundPadding: number; // design px at 1080p reference

  // Animation
  animationIn: 'none' | 'fade' | 'slide-up' | 'slide-down';
  animationInDuration: number;
  animationOut: 'none' | 'fade' | 'slide-up' | 'slide-down';
  animationOutDuration: number;
}

/** 'screenshot-still': Wayland, drawing on a still of the screen picked in the share dialog. */
export type AreaSelectorPurpose = 'record' | 'screenshot';

/** Global capture shortcuts that registered, as accelerators; one another app holds is missing. */
export type RegisteredCaptureShortcuts = Partial<Record<CaptureShortcutAction, string>>;

/** A microphone or camera. */
export interface NativeDevice {
  id: string;
  label: string;
}

export interface NativeDevices {
  microphones: () => Promise<NativeDevice[]>;
  /** The one with that id, or the usual one. It is in the recording from then on. */
  openMicrophone: (id: string | null) => Promise<{ id: string }>;
  closeMicrophone: () => Promise<void>;
  /** How loud the open microphone is, from 0 to 1, some times a second. */
  onLevel: (cb: (level: number) => void) => () => void;
  cameras: () => Promise<NativeDevice[]>;
  openCamera: (id: string | null) => Promise<{ id: string }>;
  closeCamera: () => Promise<void>;
}

/** A window an overlay covers, in the overlay's coordinates. */
export interface PickableWindow {
  address: string;
  app: string;
  title: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface WindowPickerApi {
  /** Topmost first. */
  windows: () => Promise<PickableWindow[]>;
  confirm: (address: string) => Promise<void>;
  cancel: () => void;
}

export interface PreviewCopiesApi {
  /** The file to show a recording with: itself, until `onReady` says that there is a copy. */
  source: (recording: string) => Promise<string>;
  onReady: (cb: (made: { recording: string; preview: string }) => void) => () => void;
}

export interface RenderedFrame {
  png: Uint8Array<ArrayBuffer>;
  width: number;
  height: number;
}

/** What another program asks of the project that is open. */
export type LiveRequest = { number: number; project: string } & (
  | { do: 'flush' }
  | { do: 'edit'; revision: string; operations: unknown[] }
  | { do: 'undo' }
);

export interface LiveEditsApi {
  onRequest: (cb: (request: LiveRequest) => void) => () => void;
  /** Projects that are not open were changed on disk. */
  onChanged: (cb: () => void) => () => void;
  /** Says that requests are heard from now on. */
  ready: () => void;
  /** A value, null when the project is not open, or what is wrong. */
  answer: (number: number, value: unknown, error?: string) => void;
  /** What the operations make of a project, without saving it. */
  apply: (
    project: SavedProject,
    operations: unknown[],
    revision: string,
  ) => Promise<{ project: SavedProject; done: string[]; duration: number }>;
  /** Saves what an edit made, keeping the version before. */
  save: (project: SavedProject, revision: string) => Promise<SavedProject>;
  /** Takes the last edit back on disk. */
  undo: (id: string) => Promise<SavedProject>;
}

export interface ScreenforgeAPI {
  getAppVersion: () => Promise<string>;
  writeDiagnosticLog: (scope: string, payload?: unknown) => void;
  getSources: () => Promise<DesktopSource[]>;
  /** The attached displays, in OS order. Cheap: it captures nothing. */
  getDisplays: () => Promise<DisplayInfo[]>;
  /** The screen source that shows a display, or null when the screens can't be listed. */
  getScreenSourceForDisplay: (displayId: number) => Promise<string | null>;
  /**
   * Several monitors: covers each with an overlay to click the one to record or screenshot. The
   * display picked, or null when cancelled.
   */
  pickDisplay: (purpose: DisplayPickerPurpose) => Promise<number | null>;
  /** Display picker overlay: the monitor this overlay covers. */
  getDisplayPickerTarget: () => Promise<DisplayPickerTarget | null>;
  /** Display picker overlay: picks this overlay's monitor, or the one with that number. */
  confirmDisplayPick: (number?: number) => Promise<void>;
  cancelDisplayPick: () => void;
  startRecording: (sourceId: string, cropArea?: SelectedArea | null) => Promise<void>;
  stopRecording: () => Promise<{
    mouseData: CursorEvent[];
    startTime: number;
    stopTime: number;
    durationMs: number;
    recordingArea: RecordingArea;
    captureBoundsTimeline?: RecordingBoundsSample[];
    hasEmbeddedAudio: boolean;
    filePath: string;
    areaCrop?: AreaCrop;
    /** The camera's recording. */
    cameraPath?: string | null;
  }>;
  pauseRecording: () => void;
  resumeRecording: () => void;
  discardRecording: () => Promise<void>;
  recordingFinished: (data: RecordingResult) => void;
  recordingFailed: (message: string) => void;
  recordingProcessing: () => void;
  hideToolbar: () => void;
  onRecordingLoad: (cb: (data: RecordingResult) => void) => () => void;
  onRecordingProcessing: (cb: () => void) => () => void;
  onRecordingFailed: (cb: (message: string) => void) => () => void;
  onStopRequested: (cb: () => void) => () => void;
  onRecordingSourceLost: (cb: (info: { reason: RecordingSourceLostReason }) => void) => () => void;
  getSystemAudioSupport: () => Promise<SystemAudioSupport>;
  activateAppendMode: () => void;
  getAppendMode: () => Promise<boolean>;
  clearAppendMode: () => Promise<void>;
  concatRecordings: (
    firstPath: string,
    secondPath: string,
    options?: ConcatRecordingsOptions,
  ) => Promise<string>;
  reencodeRecording: (filePath: string) => Promise<string>;
  saveProject: (project: SavedProject) => Promise<SavedProject>;
  getProjects: () => Promise<SavedProject[]>;
  importVideo: () => Promise<RecordingResult | null>;
  importVideoForInsert: () => Promise<RecordingResult | null>;
  onImportTriggeredFromTray: (cb: (result: RecordingResult) => void) => () => void;
  deleteProject: (id: string) => Promise<void>;
  resizeOnboardingWindow: (height: number) => void;
  /** Closes the first-run window and opens the recording toolbar or the editor. */
  finishOnboarding: (outcome: 'record' | 'editor') => void;
  /** Main window startup only: whether to open "What's new". Marks the running version as seen. */
  consumeWhatsNewOnLaunch: () => Promise<{
    show: boolean;
    sinceVersion: string | null;
    currentVersion: string;
  }>;
  getSettings: () => Promise<{ language: string }>;
  saveSettings: (patch: { language?: string }) => Promise<{ language: string }>;
  cancelExport: (jobId: string) => Promise<void>;
  pickExportPath: (
    defaultName: string,
    format: ExportFormat,
    preferredDir?: string,
  ) => Promise<string | null>;
  suggestExportPath: (
    defaultName: string,
    format: ExportFormat,
    preferredDir?: string,
  ) => Promise<string>;
  revealExportInFolder: (filePath: string) => Promise<void>;
  onExportProgress: (cb: (progress: ExportProgress) => void) => () => void;
  probeExportSource: (filePath: string) => Promise<ExportSourceInfo>;
  getExportStats: (jobId?: string) => Promise<ExportRuntimeStats>;
  checkFileExists: (filePath: string) => Promise<boolean>;
  checkFFmpegStatus: () => Promise<{ available: boolean }>;
  transcribeAudio: (
    videoPath: string,
    model: WhisperModel,
    language: string,
  ) => Promise<CaptionSegment[]>;
  onTranscribeProgress: (
    cb: (progress: { stage: 'model-load' | 'transcribing'; progress: number }) => void,
  ) => () => void;
  cancelTranscription: () => void;
  getWhisperModelStatus: (model: WhisperModel) => Promise<{ cached: boolean }>;
  saveMusic: (
    srcPath: string,
    projectId: string,
  ) => Promise<{ filePath: string; duration: number }>;
  getPathForFile: (file: File) => string;
  /** Where the media server serves local files from. */
  mediaBase: string;
  /** Microphones and cameras, which the app records. */
  nativeDevices: NativeDevices;
  /** Pick a window by pointing at it. Its source id, or null when cancelled. */
  pickWindow: () => Promise<string | null>;
  /** For the overlays `pickWindow` opens. */
  windowPicker: WindowPickerApi;
  /** The camera's picture after number `seen`, once there is one. */
  cameraPicture: (seen: number) => Promise<{ number: number; jpeg: string } | null>;
  /** The pause shortcut was pressed. */
  onPauseRequested: (cb: () => void) => () => void;
  /** Edits that another program, such as Claude, makes of the open project. */
  liveEdits: LiveEditsApi;
  /** Smaller copies of large recordings, to edit with. */
  previewCopies: PreviewCopiesApi;
  /** Draws a frame as an export would, as large as it was recorded. */
  renderFrame: (project: NativeExportRequest['project'], time: number) => Promise<RenderedFrame>;
  /** Draws and writes the video. Reports through onExportProgress. */
  renderProject: (request: NativeExportRequest) => Promise<ExportResult>;
  closeCameraPreview: () => void;
  setToolbarMouseInteractivity: (interactive: boolean) => void;
  setToolbarShape: (rects: ToolbarShapeRect[]) => void;
  focusWindow: (target: WindowFocusTarget) => void;
  showMain: () => void;
  showToolbar: () => void;
  openExternalUrl: (url: string) => void;
  systemWarning: (message: string) => void;
  /** Writes PNG bytes to Pictures/Screenforge; resolves with the file path. */
  saveScreenshot: (png: Uint8Array) => Promise<string>;
  /** 'cancelled': the share dialog was closed without a pick (Wayland). */
  captureScreenshot: (request: ScreenshotCaptureRequest) => Promise<ScreenshotCaptureOutcome>;
  copyScreenshotToClipboard: (png: Uint8Array) => Promise<void>;
  /** Selects an area and takes a screenshot, as the global shortcut does. */
  takeScreenshot: () => Promise<void>;
  onScreenshotCaptured: (cb: (capture: ScreenshotCaptureData) => void) => () => void;
  minimizeToDock: () => void;
  toggleTeleprompter: () => void;
  closeTeleprompter: () => void;
  onTeleprompterReady: (cb: () => void) => () => void;
  onTeleprompterClosed: (cb: () => void) => () => void;
  openSceneOverlay: () => void;
  closeSceneOverlay: () => void;
  resizeSceneOverlay: (height: number) => Promise<void>;
  updateSceneFromOverlay: (payload: { id: string; patch: { status: string } }) => void;
  onSceneOverlayReady: (cb: () => void) => () => void;
  onSceneOverlayClosed: (cb: () => void) => () => void;
  onSceneUpdatedFromOverlay: (
    cb: (payload: { id: string; patch: { status: string } }) => void,
  ) => () => void;
  openTeleprompterBelowOverlay: () => void;
  onSceneNextRequested: (cb: () => void) => () => void;
  onScenePrevRequested: (cb: () => void) => () => void;
  savePreset: (preset: StylePreset) => Promise<StylePreset>;
  getPresets: () => Promise<StylePreset[]>;
  deletePreset: (id: string) => Promise<void>;
  confirmAreaSelection: (area: {
    x: number;
    y: number;
    width: number;
    height: number;
  }) => Promise<void>;
  cancelAreaSelection: () => void;
  /**
   * `purpose` picks the confirm button: record (default) or take a screenshot. It opens on the
   * display with `displayId` (picked on its overlay), else on the main display.
   */
  openAreaSelector: (
    purpose?: AreaSelectorPurpose,
    displayId?: number | null,
  ) => Promise<SelectedArea | null>;
  getCaptureShortcuts: () => Promise<RegisteredCaptureShortcuts>;
  /** The record shortcut asks an open toolbar to switch back to Video. */
  onVideoModeRequested: (cb: () => void) => () => void;
  /** Tells main the toolbar is counting down or recording (true) or idle (false). */
  setToolbarRecording: (active: boolean) => void;
}

declare global {
  interface Window {
    screenforge: ScreenforgeAPI;
  }
}
