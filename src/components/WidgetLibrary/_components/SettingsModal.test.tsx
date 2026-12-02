import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import i18n from '../../../i18n';
import { SettingsModal } from './SettingsModal';

beforeEach(() => {
  Object.defineProperty(window, 'screenforge', {
    value: {
      getSettings: vi.fn().mockResolvedValue({ language: 'en' }),
      saveSettings: vi.fn().mockResolvedValue(undefined),
    },
    writable: true,
    configurable: true,
  });
});

afterEach(async () => {
  cleanup();
  await i18n.changeLanguage('en');
});

describe('SettingsModal', () => {
  it('saves a new language and uses it at once', async () => {
    render(<SettingsModal open onClose={vi.fn()} />);
    const save = screen.getByRole('button', { name: /save/i });
    expect(save).toBeDisabled();

    await userEvent.click(screen.getByRole('combobox'));
    await userEvent.click(await screen.findByRole('option', { name: 'Deutsch' }));
    await userEvent.click(save);

    await waitFor(() =>
      expect(window.screenforge.saveSettings).toHaveBeenCalledWith({ language: 'de' }),
    );
    await waitFor(() => expect(i18n.language).toBe('de'));
  });
});
