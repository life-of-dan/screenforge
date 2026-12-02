import { useTranslation } from 'react-i18next';
import wallpaperSrc from '../../assets/wallpapers/wallpaper-13.webp';
import appIconSrc from '../../assets/app-icon.png';
import {
  IconAppWindow,
  IconCheck,
  IconCrop,
  IconDeviceDesktop,
  IconGrip,
  IconMicrophone,
  IconVideo,
  IconX,
} from '../../lib/icons';
import { SUPPORTED_LANGUAGES } from '../../lib/userProfile';
import type { OnboardingStep } from '../../lib/onboarding/flow';

// Where the "camera" sits on the wallpaper for each step.
const FRAMING: Record<OnboardingStep, string> = {
  welcome: 'scale(1)',
  preferences: 'scale(1.25) translate(-5%, -7%)',
  'first-recording': 'scale(1.08) translate(0, 3%)',
};

type OnboardingHeroProps = {
  step: OnboardingStep;
  language: string;
};

/** The picture at the top: a screen with one piece of Screenforge on it per step. */
export const OnboardingHero = ({ step, language }: OnboardingHeroProps) => {
  const { t } = useTranslation('onboarding');
  return (
    <div className="ob-hero app-drag" aria-hidden="true">
      <div className="ob-display">
        <img className="ob-wall" src={wallpaperSrc} alt="" style={{ transform: FRAMING[step] }} />
        <div className="ob-scene" data-on={step === 'welcome'}>
          <img className="ob-app-icon" src={appIconSrc} alt="" />
        </div>

        <div className="ob-scene ob-scene-menu" data-on={step === 'preferences'}>
          <div className="ob-glass ob-menu">
            {SUPPORTED_LANGUAGES.map((option) => (
              <div
                key={option.code}
                className="ob-menu-item"
                data-selected={option.code === language}
              >
                {option.label}
                {option.code === language && <IconCheck size={16} />}
              </div>
            ))}
          </div>
        </div>

        <div className="ob-scene" data-on={step === 'first-recording'}>
          <div className="ob-toolbar">
            <IconGrip size={16} />
            <span className="ob-toolbar-ic">
              <IconX size={16} />
            </span>
            <span className="ob-toolbar-div" />
            <span className="ob-toolbar-seg">
              <span className="ob-toolbar-ic" data-selected="true">
                <IconDeviceDesktop size={16} />
              </span>
              <span className="ob-toolbar-ic">
                <IconAppWindow size={16} />
              </span>
              <span className="ob-toolbar-ic">
                <IconCrop size={16} />
              </span>
            </span>
            <span className="ob-toolbar-div" />
            <span className="ob-toolbar-ic">
              <IconMicrophone size={16} />
            </span>
            <span className="ob-toolbar-ic">
              <IconVideo size={16} />
            </span>
            <span className="ob-toolbar-rec">
              <i />
              {t('scene_record')}
            </span>
          </div>
        </div>
      </div>
    </div>
  );
};
