import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { OnboardingWindow } from './OnboardingWindow';

const makeApi = ({ ffmpegAvailable = true, saveFails = false } = {}) => ({
  saveSettings: saveFails
    ? vi.fn().mockRejectedValue(new Error('disk full'))
    : vi.fn().mockResolvedValue({}),
  checkFFmpegStatus: vi.fn().mockResolvedValue({ available: ffmpegAvailable }),
  finishOnboarding: vi.fn(),
  resizeOnboardingWindow: vi.fn(),
  writeDiagnosticLog: vi.fn(),
});

let api: ReturnType<typeof makeApi>;

const mount = (options?: Parameters<typeof makeApi>[0]) => {
  api = makeApi(options);
  Object.defineProperty(window, 'screenforge', { value: api, configurable: true, writable: true });
  return render(<OnboardingWindow />);
};

const primary = () => screen.getByTestId('onboarding-primary');

describe('OnboardingWindow', () => {
  beforeEach(() => {
    vi.useRealTimers();
  });

  afterEach(() => {
    cleanup();
  });

  it('leads from welcome to their first recording', async () => {
    const user = userEvent.setup();
    mount();

    expect(
      await screen.findByRole('heading', { name: 'Welcome to Screenforge' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Back' })).not.toBeInTheDocument();
    await user.click(primary());

    expect(await screen.findByRole('heading', { name: 'Make it yours' })).toBeInTheDocument();
    await user.click(primary());
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalledWith({ language: 'en' }));

    expect(
      await screen.findByRole('heading', { name: 'Record your first video' }),
    ).toBeInTheDocument();
    // Record waits until FFmpeg is confirmed.
    await waitFor(() => expect(primary()).toBeEnabled());
    await user.click(primary());
    expect(api.finishOnboarding).toHaveBeenCalledWith('record');
  });

  it('stays on Preferences when they could not be saved', async () => {
    const user = userEvent.setup();
    mount({ saveFails: true });
    await user.click(await screen.findByTestId('onboarding-primary'));
    await screen.findByRole('heading', { name: 'Make it yours' });

    await user.click(primary());
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't save your preferences. Try again.",
    );
    expect(screen.getByRole('heading', { name: 'Make it yours' })).toBeInTheDocument();
    expect(primary()).toBeEnabled();
  });

  it('closes setup into the editor from the close button', async () => {
    const user = userEvent.setup();
    mount();
    await user.click(await screen.findByRole('button', { name: 'Skip setup' }));
    expect(api.finishOnboarding).toHaveBeenCalledWith('editor');
  });

  it('says what to install on the last step when FFmpeg is missing', async () => {
    const user = userEvent.setup();
    mount({ ffmpegAvailable: false });
    await user.click(await screen.findByTestId('onboarding-primary'));
    await screen.findByRole('heading', { name: 'Make it yours' });
    await user.click(primary());

    expect(await screen.findByText('sudo pacman -S ffmpeg')).toBeInTheDocument();
    expect(primary()).toBeDisabled();

    api.checkFFmpegStatus.mockResolvedValue({ available: true });
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(primary()).toBeEnabled());
  });
});
