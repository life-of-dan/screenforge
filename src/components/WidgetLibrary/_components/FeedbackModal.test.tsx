import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FeedbackModal } from './FeedbackModal';

vi.mock('sonner', () => ({
  toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }),
}));

const openExternalUrl = vi.fn();

beforeEach(() => {
  Object.defineProperty(window, 'screenforge', {
    value: { getAppVersion: vi.fn().mockResolvedValue('1.2.3'), openExternalUrl },
    writable: true,
    configurable: true,
  });
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('FeedbackModal', () => {
  it('opens a filled-in GitHub issue instead of sending anything itself', async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    render(<FeedbackModal open onClose={onClose} />);

    await user.type(screen.getByLabelText('Details'), 'Export froze at 90% on a long clip');
    await user.click(screen.getByRole('button', { name: 'Send report' }));

    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(openExternalUrl).toHaveBeenCalledTimes(1);
    const url = new URL(openExternalUrl.mock.calls[0][0] as string);
    expect(url.hostname).toBe('github.com');
    expect(url.searchParams.get('title')).toBe('[bug] Export froze at 90% on a long clip');
    expect(url.searchParams.get('body')).toContain('Screenforge 1.2.3');
  });
});
