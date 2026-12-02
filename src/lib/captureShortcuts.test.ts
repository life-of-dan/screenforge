import { describe, expect, it } from 'vitest';
import { formatShortcut, shortcutKeys } from './captureShortcuts';

describe('capture shortcuts', () => {
  it('are the keys to press', () => {
    expect(shortcutKeys('Alt+Shift+S')).toEqual(['Alt', 'Shift', 'S']);
    expect(formatShortcut('Alt+Shift+R')).toBe('Alt+Shift+R');
  });
});
