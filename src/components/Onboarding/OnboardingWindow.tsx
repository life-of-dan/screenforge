import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import i18n from '../../i18n';
import {
  IconAlertCircle,
  IconChevronLeft,
  IconDownload,
  IconGlobe,
  IconLoading,
  IconX,
} from '../../lib/icons';
import { SUPPORTED_LANGUAGES, detectBrowserLanguage } from '../../lib/userProfile';
import {
  getNextStep,
  getOnboardingWindowHeight,
  getPreviousStep,
  ONBOARDING_STEPS,
} from '../../lib/onboarding/flow';
import type { OnboardingOutcome, OnboardingStep } from '../../lib/onboarding/flow';
import { OnboardingHero } from './OnboardingHero';
import { useTravellingDot } from './useTravellingDot';
import './onboarding.css';

type Direction = 'forward' | 'back';
type FfmpegState = 'unknown' | 'ready' | 'missing';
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

/** The first-run window (`#onboarding`): its own compact window before the editor opens. */
export const OnboardingWindow = () => {
  const { t } = useTranslation('onboarding');
  const api = window.screenforge;

  const [ready, setReady] = useState(false);
  const [still, setStill] = useState(true);
  const [step, setStep] = useState<OnboardingStep>('welcome');
  const [direction, setDirection] = useState<Direction>('forward');
  const [leaving, setLeaving] = useState<Leaving | null>(null);
  const leaveKey = useRef(0);

  const [saving, setSaving] = useState(false);

  // Preferences
  const systemLanguage = useMemo(() => toSupportedLanguage(detectBrowserLanguage()), []);
  const [language, setLanguage] = useState(() => toSupportedLanguage(i18n.language || 'en'));
  const [prefsSaveFailed, setPrefsSaveFailed] = useState(false);

  // FFmpeg, on the last step
  const [ffmpeg, setFfmpeg] = useState<FfmpegState>('unknown');

  const steps = ONBOARDING_STEPS;
  const index = Math.max(0, steps.indexOf(step));
  const dotRef = useTravellingDot(index, ready);

  useEffect(() => {
    document.title = t('windowLabel');
  }, [t]);

  useEffect(() => {
    setReady(true);
  }, []);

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
    [api],
  );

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
  const checkFfmpeg = useCallback(
    () =>
      api
        .checkFFmpegStatus()
        .catch(() => ({ available: false }))
        .then(({ available }) => setFfmpeg(available ? 'ready' : 'missing')),
    [api],
  );

  useEffect(() => {
    if (step === 'first-recording') {
      void checkFfmpeg();
    }
  }, [step, checkFfmpeg]);

  // ── Footer ──
  const footer: FooterAction = (() => {
    switch (step) {
      case 'preferences':
        return { label: t('continue'), onClick: () => void savePreferences(), busy: saving };
      case 'first-recording':
        return {
          label: t('record_cta'),
          onClick: () => finish('record'),
          // Only with FFmpeg: the toolbar opens straight away.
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
        if (index > 0 && !saving) {
          event.preventDefault();
          goBack();
        }
        return;
      }
      if (event.key !== 'Enter' || target?.closest('button, select, a, input[type="checkbox"]')) {
        return;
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
  const renderStep = (target: OnboardingStep): ReactNode => {
    switch (target) {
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
        return (
          <>
            <div className="ob-copy">
              <h1 className="ob-title">{t('record_title')}</h1>
              <p className="ob-desc">
                {ffmpeg === 'missing' ? t('record_ffmpegDesc') : t('record_desc')}
              </p>
            </div>
            {ffmpeg === 'missing' && (
              <div className="ob-rows">
                <div className="ob-row">
                  <IconDownload size={18} />
                  <div className="ob-row-text">
                    <code className="ob-row-name select-text">sudo pacman -S ffmpeg</code>
                  </div>
                  <button type="button" className="ob-pill" onClick={() => void checkFfmpeg()}>
                    {t('tryAgain')}
                  </button>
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
    <main className={still ? 'ob-root ob-still' : 'ob-root'} aria-label={t('windowLabel')}>
      <OnboardingHero step={step} language={language} />

      {index > 0 && (
        <button
          type="button"
          className="ob-corner ob-corner-back app-no-drag"
          aria-label={t('back')}
          disabled={saving}
          onClick={goBack}
        >
          <IconChevronLeft size={16} />
        </button>
      )}
      <button
        type="button"
        className="ob-corner ob-corner-close app-no-drag"
        aria-label={t('close')}
        onClick={() => finish('editor')}
      >
        <IconX size={16} />
      </button>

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
            {renderStep(leaving.step)}
          </section>
        )}
        <section
          key={step}
          ref={paneRef}
          className="ob-pane"
          data-enter={still ? undefined : direction}
        >
          {renderStep(step)}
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
