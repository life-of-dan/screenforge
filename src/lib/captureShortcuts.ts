/**
 * Capture shortcuts, as the app names them. Hyprland holds the keys: the app offers the actions as
 * global shortcuts, and the person binds keys to them (see the README).
 */
export type CaptureShortcutAction = 'screenshot' | 'record';

/** Splits a shortcut into the keys to press. */
export const shortcutKeys = (accelerator: string): string[] => accelerator.split('+');

/** A shortcut as one label, such as "Alt+Shift+S". */
export const formatShortcut = (accelerator: string): string => shortcutKeys(accelerator).join('+');
