// @vitest-environment node

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const electronMock = vi.hoisted(() => ({
  app: { getPath: vi.fn<[string], string>() },
}));

vi.mock('electron', () => ({ app: electronMock.app }));

import { getSettings, getSettingsSync, saveSettings } from './service';

describe('settings service', () => {
  let userData: string;

  beforeEach(() => {
    vi.clearAllMocks();
    userData = fs.mkdtempSync(path.join(os.tmpdir(), 'screenforge-settings-'));
    electronMock.app.getPath.mockReturnValue(userData);
  });

  afterEach(() => {
    fs.rmSync(userData, { recursive: true, force: true });
  });

  it('applies saves started together one after another, so none is lost', async () => {
    await Promise.all([
      saveSettings({ earlyUpdates: true }),
      saveSettings({ onboarding: { completed: true } }),
      saveSettings({ language: 'de' }),
    ]);

    const settings = await getSettings();
    expect(settings.earlyUpdates).toBe(true);
    expect(settings.onboarding).toEqual({ completed: true });
    expect(settings.language).toBe('de');
  });

  it('keeps saving after a save fails', async () => {
    const writeFile = vi
      .spyOn(fs.promises, 'writeFile')
      .mockRejectedValueOnce(new Error('disk full'));

    await expect(saveSettings({ language: 'fr' })).rejects.toThrow('disk full');
    writeFile.mockRestore();
    await saveSettings({ language: 'ja' });

    expect((await getSettings()).language).toBe('ja');
  });

  it('drops the profile and usage sharing choice of versions that had telemetry', async () => {
    fs.writeFileSync(
      path.join(userData, 'settings.json'),
      JSON.stringify({
        profile: { name: 'Ada', email: 'ada@example.com' },
        language: 'fr',
        telemetryEnabled: true,
        productUpdates: true,
      }),
    );

    expect(await getSettings()).toEqual({ language: 'fr' });
    await saveSettings({ language: 'de' });
    expect(fs.readFileSync(path.join(userData, 'settings.json'), 'utf8')).not.toContain('Ada');
  });

  it('keeps lastSeenVersion across unrelated saves and ignores empty values', async () => {
    await saveSettings({ lastSeenVersion: '0.8.0' });
    await saveSettings({ language: 'ja' });
    await saveSettings({ lastSeenVersion: '' });

    expect(await getSettings()).toMatchObject({ language: 'ja', lastSeenVersion: '0.8.0' });
  });

  it('leaves lastSeenVersion out until one has been recorded', async () => {
    expect(await getSettings()).not.toHaveProperty('lastSeenVersion');
  });

  it('leaves onboarding and productUpdates out until they are recorded', async () => {
    const settings = await getSettings();
    expect(settings).not.toHaveProperty('onboarding');
    expect(settings).not.toHaveProperty('productUpdates');
  });

  it('keeps the onboarding record and early updates choice across unrelated saves', async () => {
    await saveSettings({ onboarding: { completed: false, resumeStep: 'permissions' } });
    await saveSettings({ earlyUpdates: true });
    await saveSettings({ language: 'de' });

    expect(await getSettings()).toMatchObject({
      language: 'de',
      onboarding: { completed: false, resumeStep: 'permissions' },
      earlyUpdates: true,
    });
    expect(getSettingsSync()).toMatchObject({ earlyUpdates: true });
  });

  it('drops a resume step once onboarding is completed', async () => {
    await saveSettings({ onboarding: { completed: false, resumeStep: 'permissions' } });
    await saveSettings({ onboarding: { completed: true } });

    expect((await getSettings()).onboarding).toEqual({ completed: true });
  });

  it('leaves early updates out until the user turns them on or off', async () => {
    expect(await getSettings()).not.toHaveProperty('earlyUpdates');
  });

  it('remembers early updates across unrelated saves and ignores a non-boolean', async () => {
    await saveSettings({ earlyUpdates: true });
    await saveSettings({ language: 'de' });
    await saveSettings({ earlyUpdates: 'false' as unknown as boolean });

    expect(await getSettings()).toMatchObject({ language: 'de', earlyUpdates: true });
    expect(getSettingsSync().earlyUpdates).toBe(true);

    await saveSettings({ earlyUpdates: false });
    expect((await getSettings()).earlyUpdates).toBe(false);
  });

  it('ignores a malformed onboarding record or product updates value in the file', async () => {
    fs.writeFileSync(
      path.join(userData, 'settings.json'),
      JSON.stringify({
        onboarding: { completed: 'yes', resumeStep: 'elsewhere' },
        productUpdates: 1,
      }),
    );

    const settings = await getSettings();
    expect(settings).not.toHaveProperty('onboarding');
    expect(settings).not.toHaveProperty('productUpdates');
  });
});
