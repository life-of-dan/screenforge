/**
 * The names of what the pages ask of the app and hear from it. Each that they ask has its handler in
 * `crates/app/src/router.rs`, which a test there holds.
 */
export const CH = {
  sources: {
    GET: 'sources:get',
    DISPLAYS: 'sources:displays',
    SOURCE_FOR_DISPLAY: 'sources:source-for-display',
  },
  recording: {
    START: 'recording:start',
    STOP: 'recording:stop',
    PAUSE: 'recording:pause',
    RESUME: 'recording:resume',
    FINISHED: 'recording:finished',
    FAILED: 'recording:failed',
    LOAD: 'recording:load',
    PROCESSING: 'recording:processing',
    HIDE_TOOLBAR: 'recording:hide-toolbar',
    STOP_REQUESTED: 'recording:stop-requested',
    DISCARD: 'recording:discard',
    ACTIVATE_APPEND_MODE: 'recording:activate-append-mode',
    GET_APPEND_MODE: 'recording:get-append-mode',
    CLEAR_APPEND_MODE: 'recording:clear-append-mode',
    CONCAT: 'recording:concat',
    REENCODE: 'recording:reencode',
    GET_SYSTEM_AUDIO_SUPPORT: 'recording:get-system-audio-support',
    SOURCE_LOST: 'recording:source-lost',
  },
  library: {
    SAVE: 'library:save',
    GET_ALL: 'library:get-all',
    DELETE: 'library:delete',
  },
  export: {
    CANCEL: 'export:cancel',
    PICK_PATH: 'export:pick-path',
    SUGGEST_PATH: 'export:suggest-path',
    REVEAL_IN_FOLDER: 'export:reveal-in-folder',
    PROGRESS: 'export:progress',
    PROBE_SOURCE: 'export:probe-source',
    GET_STATS: 'export:get-stats',
    FILE_EXISTS: 'export:file-exists',
  },
  ffmpeg: {
    SETUP_STATUS: 'ffmpeg:setup-status',
  },
  captions: {
    TRANSCRIBE: 'captions:transcribe',
    PROGRESS: 'captions:progress',
    CANCEL: 'captions:cancel',
    MODEL_STATUS: 'captions:model-status',
  },
  teleprompter: {
    TOGGLE: 'teleprompter:toggle',
    CLOSE: 'teleprompter:close',
    CLOSED: 'teleprompter:closed',
    READY: 'teleprompter:ready',
  },
  sceneOverlay: {
    OPEN: 'scene-overlay:open',
    CLOSE: 'scene-overlay:close',
    CLOSED: 'scene-overlay:closed',
    READY: 'scene-overlay:ready',
    RESIZE: 'scene-overlay:resize',
    UPDATE_SCENE: 'scene-overlay:update-scene',
    ON_SCENE_UPDATED: 'scene-overlay:on-scene-updated',
    OPEN_TELEPROMPTER_BELOW: 'scene-overlay:open-teleprompter-below',
    NEXT_SCENE: 'scene-overlay:next-scene',
    PREV_SCENE: 'scene-overlay:prev-scene',
  },
  settings: {
    GET: 'settings:get',
    SAVE: 'settings:save',
  },
  onboarding: {
    RESIZE: 'onboarding:resize',
    FINISH: 'onboarding:finish',
  },
  presets: {
    SAVE: 'presets:save',
    GET_ALL: 'presets:get-all',
    DELETE: 'presets:delete',
  },
  music: {
    SAVE: 'music:save',
  },
  import: {
    PICK: 'import:pick',
    PICK_FOR_INSERT: 'import:pick-for-insert',
    TRIGGER: 'import:trigger',
  },
  cameraPreview: {
    CLOSE: 'camera-preview:close',
  },
  displayPicker: {
    // Toolbar → main: cover each monitor with an overlay to pick the one to record
    OPEN: 'display-picker:open',
    // Overlay → main
    GET_TARGET: 'display-picker:get-target',
    CONFIRM: 'display-picker:confirm',
    CANCEL: 'display-picker:cancel',
  },
  areaSelector: {
    OPEN: 'area-selector:open',
    CONFIRM: 'area-selector:confirm',
    CANCEL: 'area-selector:cancel',
  },
  captureShortcuts: {
    // Renderer → main: which global capture shortcuts are live
    GET: 'capture-shortcuts:get',
    // Main → toolbar: the record shortcut was pressed, switch to Video
    VIDEO_MODE_REQUESTED: 'capture-shortcuts:video-mode-requested',
    // Toolbar → main: counting down or recording, so screenshots must wait
    TOOLBAR_RECORDING: 'capture-shortcuts:toolbar-recording',
  },
  screenshot: {
    // Toolbar → main: hide the toolbar, grab a still, hand it to the main window
    CAPTURE: 'screenshot:capture',
    // Main → main window: a still is ready for the Screenshot editor
    CAPTURED: 'screenshot:captured',
    // Renderer → main: put a rendered PNG on the system clipboard
    COPY: 'screenshot:copy',
    // Main window → main: select an area and take a screenshot, as the shortcut does
    TAKE_AREA: 'screenshot:take-area',
  },
  app: {
    SAVE_SCREENSHOT: 'app:save-screenshot',
    MINIMIZE_TO_DOCK: 'app:minimize-to-dock',
    SHOW_MAIN: 'app:show-main',
    SHOW_TOOLBAR: 'app:show-toolbar',
    SET_TOOLBAR_MOUSE_INTERACTIVITY: 'app:set-toolbar-mouse-interactivity',
    SET_TOOLBAR_SHAPE: 'app:set-toolbar-shape',
    FOCUS_WINDOW: 'app:focus-window',
    SYSTEM_WARNING: 'app:system-warning',
    GET_APP_VERSION: 'app:get-app-version',
    WRITE_DIAGNOSTIC_LOG: 'app:write-diagnostic-log',
    OPEN_EXTERNAL_URL: 'app:open-external-url',
  },
} as const;
