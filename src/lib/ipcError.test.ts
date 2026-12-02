import { describe, expect, it } from 'vitest';
import { readableErrorMessage } from './ipcError';

describe('readableErrorMessage', () => {
  it("shows an error's own words", () => {
    expect(readableErrorMessage(new Error('Nothing was captured.'), 'Failed')).toBe(
      'Nothing was captured.',
    );
  });

  it('falls back where there are none', () => {
    expect(readableErrorMessage(new Error(''), 'Failed')).toBe('Failed');
    expect(readableErrorMessage('boom', 'Failed')).toBe('Failed');
  });
});
