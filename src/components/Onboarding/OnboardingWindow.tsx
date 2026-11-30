import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import i18n from '../../i18n';
import {
  IconAlertCircle,
  IconCheck,
  IconChevronLeft,
  IconDeviceDesktop,
  IconDownload,
  IconGlobe,
  IconLoading,
  IconPointer,
  IconX,
} from '../../lib/icons';
import { SUPPORTED_LANGUAGES, detectBrowserLanguage } from '../../lib/userProfile';
import {
  canDismissOnboarding,
  getNextStep,
  getOnboardingSteps,
  getOnboardingWindowHeight,
  getPreviousStep,
  getScreenPermissionView,
} from '../../lib/onboarding/flow';
import type { OnboardingOutcome, OnboardingStep } from '../../lib/onboarding/flow';
import type { OnboardingState, StartupPermissionMap } from '../../types';
import { OnboardingHero } from './OnboardingHero';
import { useTravellingDot } from './useTravellingDot';
import './onboarding.css';

type Direction = 'forward' | 'back';
type FfmpegState = 'unknown' | 'ready' | 'installing' | 'failed';
type Leaving = { step: OnboardingStep; direction: Direction; key: number };
type FooterAction = {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  busy?: boolean;
  secondary?: { label: string; onClick: () => void };
};

const LEAVE_MS = 260;

const toSupportedLanguage = (code: string): string => {
  const base = code.split('-')[0];
  return SUPPORTED_LANGUAGES.some((option) => option.code === base) ? base : 'en';
};

const formatBytes = (bytes: number): string =>
  bytes < 1024 * 1024
    ? `${(bytes / 1024).toFixed(0)} KB`
    : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;

/** The first-run window (`#onboarding`): its own compact window before the editor opens. */
export const OnboardingWindow = () => {
  const { t } = useTranslation('onboarding');
  const api = window.screenforge;

  const [ready, setReady] = useState(false);
  const [still, setStill] = useState(true);
  const [platform, setPlatform] = useState('');
  const [step, setStep] = useState<OnboardingStep>('welcome');
  const [direction, setDirection] = useState<Direction>('forward');
  const [leaving, setLeaving] = useState<Leaving | null>(null);
  const leaveKey = useRef(0);

  const [saving, setSaving] = useState(false);

  // Permissions (macOS)
  const [relaunched, setRelaunched] = useState(false);
  const [permissions, setPermissions] = useState<StartupPermissionMap | null>(null);
  const [screenRequested, setScreenRequested] = useState(false);
  const [relaunching, setRelaunching] = useState(false);

  // Preferences
  const systemLanguage = useMemo(() => toSupportedLanguage(detectBrowserLanguage()), []);
  const [language, setLanguage] = useState(() => toSupportedLanguage(i18n.language || 'en'));
  const [prefsSaveFailed, setPrefsSaveFailed] = useState(false);

  // FFmpeg, on the last step and only when it's missing
  const [ffmpeg, setFfmpeg] = useState<FfmpegState>('unknown');
  const [ffProgress, setFfProgress] = useState({ downloaded: 0, total: 0 });

  const steps = useMemo(() => getOnboardingSteps(platform), [platform]);
  const index = Math.max(0, steps.indexOf(step));
  const dotRef = useTravellingDot(index, ready);

  useEffect(() => {
    document.title = t('windowLabel');
  }, [t]);

  useEffect(() => {
    let cancelled = false;
    const load = async () => {
      // The platform and resume step decide the route, so they load on their own (tried twice).
      let state: OnboardingState | null = null;
      for (let attempt = 1; attempt <= 2 && !state; attempt += 1) {
        try {
          state = await api.getOnboardingState();
        } catch (error) {
          api.writeDiagnosticLog('onboarding.state-failed', { attempt, message: String(error) });
        }
      }
      if (cancelled) {
        return;
      }
      if (!state) {
        // Without them setup can't pick its steps; the editor still asks for access when recording.
        api.finishOnboarding('editor');
        return;
      }
      setPlatform(state.platform);
      if (state.resumeStep) {
        setStep(state.resumeStep);
        setRelaunched(true);
      }

      setReady(true);
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [api]);

  // Nothing animates on the first paint.
  useEffect(() => {
    if (!ready) {
      return;
    }
    let second = 0;
    const first = requestAnimationFrame(() => {
      second = requestAnimationFrame(() => setStill(false));
    });
    return () => {
      cancelAnimationFrame(first);
      cancelAnimationFrame(second);
    };
  }, [ready]);

  useEffect(() => {
    if (!leaving) {
      return;
    }
    const timer = window.setTimeout(() => setLeaving(null), LEAVE_MS);
    return () => window.clearTimeout(timer);
  }, [leaving]);

  const goTo = useCallback(
    (next: OnboardingStep, dir: Direction) => {
      if (next === step) {
        return;
      }
      leaveKey.current += 1;
      setLeaving({ step, direction: dir, key: leaveKey.current });
      setDirection(dir);
      setStep(next);
    },
    [step],
  );

  const goNext = useCallback(() => goTo(getNextStep(steps, step), 'forward'), [goTo, steps, step]);
  const goBack = useCallback(() => goTo(getPreviousStep(steps, step), 'back'), [goTo, steps, step]);

  const finish = useCallback(
    (outcome: OnboardingOutcome) => {
      api.finishOnboarding(outcome);
    },
    [api, step],
  );

  // ── Permissions ──
  // Each read starts a helper process on macOS; only the latest one started may update the view.
  const permissionRead = useRef(0);
  const refreshPermissions = useCallback(async () => {
    permissionRead.current += 1;
    const read = permissionRead.current;
    try {
      const next = await api.getStartupPermissionStatuses();
      if (read === permissionRead.current) {
        setPermissions(next);
      }
    } catch {
      // Keep the last known state.
    }
  }, [api]);

  // Read on arrival and whenever the window comes back to the front (from System Settings).
  useEffect(() => {
    if (step !== 'permissions') {
      return;
    }
    void refreshPermissions();
    const onFocus = () => {
      void refreshPermissions();
    };
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [step, refreshPermissions]);

  const screenView = getScreenPermissionView({
    status: permissions?.screen ?? 'not-determined',
    requested: screenRequested,
  });
  const accessibilityGranted = permissions?.accessibility === 'granted';
  const welcomeBack = relaunched && screenView === 'granted';

  const allowScreen = async () => {
    setScreenRequested(true);
    try {
      await api.requestOnboardingPermission('screen');
    } finally {
      void refreshPermissions();
    }
  };

  const openScreenSettings = () => {
    setScreenRequested(true);
    api.openSystemSettings('screen');
  };

  const allowAccessibility = async () => {
    try {
      await api.requestOnboardingPermission('accessibility');
    } finally {
      void refreshPermissions();
    }
  };

  const quitAndReopen = async () => {
    setRelaunching(true);
    try {
      await api.setOnboardingResumeStep('permissions');
    } catch (error) {
      // Without the saved step the reopened app would start over, so stay here and let them retry.
      api.writeDiagnosticLog('onboarding.resume-save-failed', { message: String(error) });
      setRelaunching(false);
      return;
    }
    api.relaunchApp();
  };

  // ── Preferences ──
  const changeLanguage = (code: string) => {
    setLanguage(code);
    void i18n.changeLanguage(code);
  };

  const savePreferences = async () => {
    setSaving(true);
    setPrefsSaveFailed(false);
    try {
      await api.saveSettings({ language });
    } catch (error) {
      // Don't move on until it's saved.
      api.writeDiagnosticLog('onboarding.preferences-save-failed', { message: String(error) });
      setPrefsSaveFailed(true);
      setSaving(false);
      return;
    }
    setSaving(false);
    goNext();
  };

  // ── FFmpeg ──
  const installFfmpeg = useCallback(() => {
    setFfmpeg('installing');
    setFfProgress({ downloaded: 0, total: 0 });
    api.installFFmpeg();
  }, [api]);

  useEffect(() => {
    if (step !== 'first-recording' || ffmpeg !== 'unknown') {
      return;
    }
    let cancelled = false;
    api
      .checkFFmpegStatus()
      .then(({ available }) => {
        if (cancelled) {
          return;
        }
        if (available) {
          setFfmpeg('ready');
        } else {
          installFfmpeg();
        }
      })
      .catch(() => {
        // Can't tell whether it's there: install it rather than open a recorder that may not save.
        if (!cancelled) {
          installFfmpeg();
        }
      });
    return () => {
      cancelled = true;
    };
  }, [api, step, ffmpeg, installFfmpeg]);

  useEffect(() => {
    if (ffmpeg !== 'installing') {
      return;
    }
    const offProgress = api.onInstallProgress(setFfProgress);
    const offDone = api.onInstallDone(({ success }) => setFfmpeg(success ? 'ready' : 'failed'));
    return () => {
      offProgress();
      offDone();
    };
  }, [api, ffmpeg]);

  // ── Footer ──
  const footer: FooterAction = (() => {
    switch (step) {
      case 'permissions':
        return screenView === 'pending'
          ? { label: t('quitAndReopen'), onClick: () => void quitAndReopen(), busy: relaunching }
          : { label: t('continue'), onClick: goNext, disabled: screenView !== 'granted' };
      case 'preferences':
        return { label: t('continue'), onClick: () => void savePreferences(), busy: saving };
      case 'first-recording':
        return {
          label: t('record_cta'),
          onClick: () => finish('record'),
          // Only once FFmpeg is confirmed: the toolbar opens straight away.
          disabled: ffmpeg !== 'ready',
          secondary: { label: t('exploreEditor'), onClick: () => finish('editor') },
        };
      default:
        return { label: t('welcome_cta'), onClick: goNext };
    }
  })();

  // Enter presses the main button; Esc goes back a step.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // Not before setup has loaded, and not while an input method is composing text.
      if (!ready || event.isComposing || event.keyCode === 229) {
        return;
      }
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (event.key === 'Escape') {
        if (index > 0 && !saving && !relaunching) {
          event.preventDefault();
          goBack();
        }
        return;
      }
      if (event.key !== 'Enter' || target?.closest('button, select, a, input[type="checkbox"]')) {
        return;
      }
      if (target?.id === 'ob-email') {
        setEmailTouched(true);
      }
      if (!footer.disabled && !footer.busy) {
        event.preventDefault();
        footer.onClick();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  });

  // ── Fit the window to the step ──
  const panesRef = useRef<HTMLDivElement>(null);
  const paneRef = useRef<HTMLElement>(null);
  const lastHeight = useRef(0);
  // Re-measure once the web font has loaded: it changes how the copy wraps.
  const [, setFontsReady] = useState(false);

  useEffect(() => {
    void document.fonts?.ready.then(() => setFontsReady(true));
  }, []);

  useLayoutEffect(() => {
    const pane = paneRef.current;
    if (!ready || !pane) {
      return;
    }
    let contentHeight = 0;
    for (const child of Array.from(pane.children) as HTMLElement[]) {
      if (child.offsetParent !== null) {
        contentHeight = Math.max(contentHeight, child.offsetTop + child.offsetHeight);
      }
    }
    if (panesRef.current) {
      panesRef.current.style.height = `${contentHeight}px`;
    }
    const height = getOnboardingWindowHeight({
      contentHeight,
      hasSecondaryAction: Boolean(footer.secondary),
    });
    if (height !== lastHeight.current) {
      lastHeight.current = height;
      api.resizeOnboardingWindow(height);
    }
  });

  // ── Step content ──
  const renderStep = (target: OnboardingStep, active: boolean): ReactNode => {
    const id = (value: string) => (active ? value : undefined);
    switch (target) {
      case 'permissions': {
        const granted = (
          <span className="ob-state">
            <IconCheck size={16} />
            {t('granted')}
          </span>
        );
        const screenControl = {
          ask: (
            <button type="button" className="ob-pill" onClick={() => void allowScreen()}>
              {t('allow')}
            </button>
          ),
          // Granted, waiting for the restart. Not reported granted yet: keep a way to turn it on.
          pending:
            permissions?.screen === 'granted' ? (
              <span className="ob-state">{t('needsReopen')}</span>
            ) : (
              <button type="button" className="ob-pill" onClick={openScreenSettings}>
                {t('openSettings')}
              </button>
            ),
          granted,
          denied: (
            <button type="button" className="ob-pill" onClick={openScreenSettings}>
              {t('openSettings')}
            </button>
          ),
        }[screenView];
        return (
          <>
            <div className="ob-copy">
              <h1 className="ob-title">
                {welcomeBack ? t('permissions_backTitle') : t('permissions_title')}
              </h1>
              <p className="ob-desc">
                {welcomeBack
                  ? t('permissions_backDesc')
                  : screenView === 'pending'
                    ? t('permissions_pendingDesc')
                    : t('permissions_desc')}
              </p>
            </div>
            <div className="ob-rows">
              <div className="ob-row">
                <IconDeviceDesktop size={18} />
                <div className="ob-row-text">
                  <span className="ob-row-name">{t('screen_name')}</span>
                  <span className="ob-row-sub">
                    {screenView === 'denied' && <IconAlertCircle size={16} />}
                    {screenView === 'pending'
                      ? permissions?.screen === 'granted'
                        ? t('screen_pendingDesc')
                        : t('screen_turnOnDesc')
                      : screenView === 'denied'
                        ? t('screen_deniedDesc')
                        : t('screen_desc')}
                  </span>
                </div>
                {screenControl}
              </div>
              <div className="ob-row">
                <IconPointer size={18} />
                <div className="ob-row-text">
                  <span className="ob-row-name">{t('accessibility_name')}</span>
                  <span className="ob-row-sub">{t('accessibility_desc')}</span>
                </div>
                {accessibilityGranted ? (
                  granted
                ) : (
                  <button
                    type="button"
                    className="ob-pill"
                    onClick={() => void allowAccessibility()}
                  >
                    {t('allow')}
                  </button>
                )}
              </div>
            </div>
          </>
        );
      }
      case 'preferences':
        return (
          <>
            <div className="ob-copy">
              <h1 className="ob-title">{t('prefs_title')}</h1>
              <p className="ob-desc">{t('prefs_desc')}</p>
            </div>
            <div className="ob-rows">
              <div className="ob-row">
                <IconGlobe size={18} />
                <div className="ob-row-text">
                  <span className="ob-row-name">{t('language_name')}</span>
                  {language === systemLanguage && (
                    <span className="ob-row-sub">{t('language_desc')}</span>
                  )}
                </div>
                <select
                  className="ob-select"
                  aria-label={t('language_name')}
                  value={language}
                  disabled={saving}
                  onChange={(event) => changeLanguage(event.target.value)}
                >
                  {SUPPORTED_LANGUAGES.map((option) => (
                    <option key={option.code} value={option.code}>
                      {option.label}
                    </option>
                  ))}
                </select>
              </div>
            </div>
            {prefsSaveFailed && (
              <p className="ob-row-sub ob-error" role="alert">
                <IconAlertCircle size={16} />
                {t('prefs_saveFailed')}
              </p>
            )}
          </>
        );
      case 'first-recording': {
        const failed = ffmpeg === 'failed';
        const percent =
          ffProgress.total > 0 ? Math.round((ffProgress.downloaded / ffProgress.total) * 100) : 0;
        return (
          <>
            <div className="ob-copy">
              <h1 className="ob-title">{t('record_title')}</h1>
              <p className="ob-desc">
                {ffmpeg === 'installing'
                  ? t('record_ffmpegDesc')
                  : failed
                    ? t('record_ffmpegFailedDesc')
                    : t('record_desc')}
              </p>
            </div>
            {(ffmpeg === 'installing' || failed) && (
              <div className="ob-rows">
                <div className="ob-row">
                  <IconDownload size={18} />
                  <div className="ob-row-text ob-row-stack">
                    <span className="ob-row-name" id={id('ob-ffmpeg-label')}>
                      {failed ? t('ffmpeg_failed') : t('ffmpeg_installing')}
                    </span>
                    <div
                      className="ob-progress"
                      data-tone={failed ? 'error' : undefined}
                      role="progressbar"
                      aria-labelledby={id('ob-ffmpeg-label')}
                      aria-valuenow={percent}
                      aria-valuemin={0}
                      aria-valuemax={100}
                    >
                      <i style={{ width: `${percent}%` }} />
                    </div>
                  </div>
                  {failed ? (
                    <button type="button" className="ob-pill" onClick={installFfmpeg}>
                      {t('tryAgain')}
                    </button>
                  ) : (
                    ffProgress.total > 0 && (
                      <span className="ob-meta">
                        {t('ffmpeg_progress', {
                          downloaded: formatBytes(ffProgress.downloaded),
                          total: formatBytes(ffProgress.total),
                        })}
                      </span>
                    )
                  )}
                </div>
              </div>
            )}
          </>
        );
      }
      default:
        return (
          <div className="ob-copy">
            <h1 className="ob-title">{t('welcome_title')}</h1>
            <p className="ob-desc">{t('welcome_desc')}</p>
          </div>
        );
    }
  };

  if (!ready) {
    return <main className="ob-root ob-still" aria-busy="true" />;
  }

  return (
    <main
      className={still ? 'ob-root ob-still' : 'ob-root'}
      data-platform={platform}
      aria-label={t('windowLabel')}
    >
      <OnboardingHero
        step={step}
        language={language}
        screenOn={screenView === 'granted' || screenView === 'pending'}
      />

      {index > 0 && (
        <button
          type="button"
          className="ob-corner ob-corner-back app-no-drag"
          aria-label={t('back')}
          disabled={saving || relaunching}
          onClick={goBack}
        >
          <IconChevronLeft size={16} />
        </button>
      )}
      {canDismissOnboarding(step) && (
        <button
          type="button"
          className="ob-corner ob-corner-close app-no-drag"
          aria-label={t('close')}
          onClick={() => finish('editor')}
        >
          <IconX size={16} />
        </button>
      )}

      <div
        className="ob-dots"
        role="img"
        aria-label={t('stepOf', { current: index + 1, total: steps.length })}
      >
        {steps.map((item) => (
          <i key={item} />
        ))}
        <span className="ob-dot-ind" ref={dotRef} />
      </div>

      <div className="ob-panes" ref={panesRef}>
        {leaving && (
          <section
            key={`leaving-${leaving.key}`}
            className="ob-pane"
            data-leave={leaving.direction}
            aria-hidden="true"
            inert
          >
            {renderStep(leaving.step, false)}
          </section>
        )}
        <section
          key={step}
          ref={paneRef}
          className="ob-pane"
          data-enter={still ? undefined : direction}
        >
          {renderStep(step, true)}
        </section>
      </div>

      <div className="ob-foot" data-secondary={Boolean(footer.secondary)}>
        <button
          type="button"
          data-testid="onboarding-primary"
          className="ob-cta"
          // Busy counts as disabled too, so a second Enter or click can't start it again.
          disabled={footer.disabled || footer.busy}
          aria-busy={footer.busy || undefined}
          onClick={footer.onClick}
        >
          <span className="ob-cta-label">{footer.label}</span>
          {footer.busy && <IconLoading size={16} className="ob-cta-spin" aria-hidden="true" />}
        </button>
        {footer.secondary && (
          <button type="button" className="ob-ghost" onClick={footer.secondary.onClick}>
            {footer.secondary.label}
          </button>
        )}
      </div>
    </main>
  );
};
