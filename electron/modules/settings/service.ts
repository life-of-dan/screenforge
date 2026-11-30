import { readFileSync } from 'node:fs';
import fs from 'node:fs/promises';
import path from 'node:path';
import { app } from 'electron';
import type { OnboardingRecord } from '../../../src/lib/onboarding/decision';

export interface AppSettings {
  language: string;
  /** Version whose release notes were last offered in "What's new"; absent before the first check. */
  lastSeenVersion?: string;
  /** First-run onboarding: done, or the step to reopen at; absent before it first ran. */
  onboarding?: OnboardingRecord;
  /** "Get early updates": this install reads the beta update feed; absent until set. */
  earlyUpdates?: boolean;
}

const DEFAULTS: AppSettings = {
  language: 'en',
};

const settingsPath = () => path.join(app.getPath('userData'), 'settings.json');

// Settings arrive over IPC and from a hand-editable file, so a "false" string must not read as on.
function isBoolean(value: unknown): value is boolean {
  return typeof value === 'boolean';
}

function isNonEmptyString(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0;
}

function toOnboardingRecord(value: unknown): OnboardingRecord | undefined {
  if (typeof value !== 'object' || value === null) {
    return undefined;
  }
  const { completed, resumeStep } = value as Record<string, unknown>;
  if (!isBoolean(completed)) {
    return undefined;
  }
  // A finished onboarding has nothing to resume.
  return !completed && resumeStep === 'permissions' ? { completed, resumeStep } : { completed };
}

/** Adds the optional fields that hold a valid value; leaves the rest out. */
function withOptionalFields(
  settings: AppSettings,
  values: {
    lastSeenVersion?: unknown;
    onboarding?: unknown;
    earlyUpdates?: unknown;
  },
): AppSettings {
  const next: AppSettings = { ...settings };
  if (isNonEmptyString(values.lastSeenVersion)) {
    next.lastSeenVersion = values.lastSeenVersion;
  }
  const onboarding = toOnboardingRecord(values.onboarding);
  if (onboarding) {
    next.onboarding = onboarding;
  }
  if (isBoolean(values.earlyUpdates)) {
    next.earlyUpdates = values.earlyUpdates;
  }
  return next;
}

function withDefaults(parsed: Partial<AppSettings>): AppSettings {
  return withOptionalFields(
    {
      language: parsed.language ?? DEFAULTS.language,
    },
    parsed,
  );
}

export async function getSettings(): Promise<AppSettings> {
  try {
    const raw = await fs.readFile(settingsPath(), 'utf8');
    return withDefaults(JSON.parse(raw) as Partial<AppSettings>);
  } catch {
    return withDefaults({});
  }
}

/** For startup, before the app is ready. */
export function getSettingsSync(): AppSettings {
  try {
    return withDefaults(JSON.parse(readFileSync(settingsPath(), 'utf8')) as Partial<AppSettings>);
  } catch {
    return withDefaults({});
  }
}

// Saves read the whole file and write it back, so they run one at a time: each reads what
// the previous one wrote.
let saveQueue: Promise<unknown> = Promise.resolve();

export function saveSettings(patch: Partial<AppSettings>): Promise<AppSettings> {
  const save = saveQueue.then(() => writeSettings(patch));
  // A failed save rejects for its caller only; the next one still runs.
  saveQueue = save.catch(() => undefined);
  return save;
}

async function writeSettings(patch: Partial<AppSettings>): Promise<AppSettings> {
  const current = await getSettings();
  const next: AppSettings = withOptionalFields(
    {
      language: patch.language ?? current.language,
    },
    {
      lastSeenVersion: isNonEmptyString(patch.lastSeenVersion)
        ? patch.lastSeenVersion
        : current.lastSeenVersion,
      onboarding: toOnboardingRecord(patch.onboarding) ?? current.onboarding,
      earlyUpdates: isBoolean(patch.earlyUpdates) ? patch.earlyUpdates : current.earlyUpdates,
    },
  );
  await fs.writeFile(settingsPath(), JSON.stringify(next), 'utf8');
  return next;
}
