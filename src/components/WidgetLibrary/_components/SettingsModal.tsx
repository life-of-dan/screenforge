import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { toast } from 'sonner';
import { SUPPORTED_LANGUAGES } from 'src/lib/userProfile';
import { IconDownload, IconGlobe, IconLink, IconX } from 'src/lib/icons';
import type { SettingsSection } from 'src/lib/settingsNavigation';
import { DirectorInfoTip } from '../../Director/DirectorInfoTip';
import { DirectorAccountPanel } from './DirectorAccountPanel';
import { useFeatureFlags } from '../../../hooks/useFeatureFlags';
import i18n from '../../../i18n';
import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Spinner,
  Switch,
  SwitchThumb,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '../../../lib/ui';

type Props = {
  open: boolean;
  /** The section to open on; the last one used when not given. */
  section?: SettingsSection;
  onClose: () => void;
};

export const SettingsModal = ({ open, section, onClose }: Props) => {
  const { t } = useTranslation('settings');
  const [activeSection, setActiveSection] = useState<SettingsSection>('language');

  const sectionMeta: Record<SettingsSection, { title: string; description: string }> = {
    language: { title: t('language_title'), description: t('language_description') },
    director: { title: t('director_title'), description: t('director_description') },
    updates: { title: t('updates_title'), description: t('updates_description') },
  };

  const [isSaving, setIsSaving] = useState(false);

  // Language state — seed from i18n (already applied from saved settings on mount)
  const initialLang = i18n.language.split('-')[0];
  const [currentLang, setCurrentLang] = useState<string>(initialLang);
  const [savedLang, setSavedLang] = useState<string>(initialLang);

  // Updates state
  const [earlyUpdates, setEarlyUpdates] = useState(false);
  const [savedEarlyUpdates, setSavedEarlyUpdates] = useState(false);

  const { directorSharing } = useFeatureFlags();

  useEffect(() => {
    if (open && section) {
      setActiveSection(section);
    }
  }, [open, section]);

  // Account is hidden while the director-sharing flag is off.
  useEffect(() => {
    if (!directorSharing && activeSection === 'director') {
      setActiveSection('language');
    }
  }, [directorSharing, activeSection]);

  // Load persisted settings from main process when modal opens
  useEffect(() => {
    if (!open) {
      return;
    }
    window.screenforge.getSettings().then((s) => {
      const lang = s.language.split('-')[0];
      setCurrentLang(lang);
      setSavedLang(lang);
      setEarlyUpdates(s.earlyUpdates === true);
      setSavedEarlyUpdates(s.earlyUpdates === true);
    });
  }, [open]);

  const langDirty = currentLang !== savedLang;
  const earlyUpdatesDirty = earlyUpdates !== savedEarlyUpdates;
  const isDirty = {
    language: langDirty,
    updates: earlyUpdatesDirty,
    // Account has no Save: signing in and out apply at once.
    director: false,
  }[activeSection];

  const handleLangChange = (code: string) => {
    setCurrentLang(code);
  };

  const handleSave = async () => {
    if (activeSection === 'updates') {
      setIsSaving(true);
      try {
        await Promise.all([
          window.screenforge.saveSettings({ earlyUpdates }),
          new Promise((r) => setTimeout(r, 500)),
        ]);
        setSavedEarlyUpdates(earlyUpdates);
        toast.success(t('saved'));
        // The new feed applies at the next check: run it now.
        void window.screenforge.checkForUpdatesNow().catch(() => undefined);
      } finally {
        setIsSaving(false);
      }
      return;
    }

    if (activeSection === 'language') {
      setIsSaving(true);
      try {
        await Promise.all([
          window.screenforge.saveSettings({ language: currentLang }),
          new Promise((r) => setTimeout(r, 500)),
        ]);
        void i18n.changeLanguage(currentLang);
        setSavedLang(currentLang);
        toast.success(t('saved'));
      } finally {
        setIsSaving(false);
      }
      return;
    }
  };

  const { title, description } = sectionMeta[activeSection];

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        showCloseButton={false}
        className="flex h-[460px] w-[560px] max-w-[calc(100%-2rem)] sm:max-w-[560px] overflow-hidden rounded-lg border-sf-border bg-sf-bg p-0 gap-0 shadow-none"
      >
        <Tabs
          value={activeSection}
          onValueChange={(v) => setActiveSection(v as SettingsSection)}
          orientation="vertical"
          className="flex flex-1 overflow-hidden"
        >
          {/* Left sidebar */}
          <div className="flex w-[160px] shrink-0 flex-col border-r border-sf-border px-2 py-4">
            <p className="mb-3 px-2 text-sm font-semibold text-sf-primary">{t('sidebarTitle')}</p>
            <TabsList>
              <TabsTrigger value="language">
                <span data-tab-icon="">
                  <IconGlobe size={15} />
                </span>
                {t('tabs_language')}
              </TabsTrigger>
              {directorSharing && (
                <TabsTrigger value="director">
                  <span data-tab-icon="">
                    <IconLink size={15} />
                  </span>
                  {t('tabs_director')}
                </TabsTrigger>
              )}
              <TabsTrigger value="updates">
                <span data-tab-icon="">
                  <IconDownload size={15} />
                </span>
                {t('tabs_updates')}
              </TabsTrigger>
            </TabsList>
          </div>

          {/* Right panel */}
          <div className="flex flex-1 flex-col overflow-hidden">
            <DialogHeader className="gap-0 border-b border-sf-border/70 px-5 py-4">
              <div className="flex items-start justify-between">
                <div>
                  <div className="flex items-center gap-1.5">
                    <DialogTitle className="text-lg font-semibold tracking-tight text-sf-primary">
                      {title}
                    </DialogTitle>
                    {activeSection === 'director' ? <DirectorInfoTip /> : null}
                  </div>
                  <DialogDescription className="mt-1 text-sm text-sf-secondary">
                    {description}
                  </DialogDescription>
                </div>
                <Button variant="ghost" size="icon-sm" onClick={onClose}>
                  <IconX size={14} />
                </Button>
              </div>
            </DialogHeader>

            <TabsContent value="language" className="flex-1 overflow-y-auto px-5 py-5">
              <div className="grid gap-2">
                <label htmlFor="settings-language" className="text-sm font-medium text-sf-primary">
                  {t('interfaceLanguage')}
                </label>
                <Select value={currentLang} onValueChange={handleLangChange}>
                  <SelectTrigger
                    id="settings-language"
                    className="h-9 border-sf-border text-sm text-sf-primary focus:ring-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {SUPPORTED_LANGUAGES.map(({ code, label }) => (
                      <SelectItem key={code} value={code} className="text-sm">
                        {label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            </TabsContent>

            <TabsContent value="director" className="flex-1 overflow-y-auto px-5 py-5">
              {directorSharing && activeSection === 'director' && <DirectorAccountPanel />}
            </TabsContent>

            <TabsContent value="updates" className="flex-1 overflow-y-auto px-5 py-5">
              <label
                htmlFor="settings-early-updates"
                className="flex cursor-pointer items-center justify-between gap-3 rounded-md border border-sf-border/50 bg-[#111116] px-3 py-2.5 transition-colors hover:border-sf-border-lt hover:bg-[#15151b]"
              >
                <div className="grid gap-0.5">
                  <span className="text-sm font-medium leading-none text-sf-primary">
                    {t('earlyUpdates_label')}
                  </span>
                  <span className="text-xs leading-4 text-sf-muted">{t('earlyUpdates_desc')}</span>
                </div>
                <Switch
                  id="settings-early-updates"
                  size="xs"
                  checked={earlyUpdates}
                  disabled={isSaving}
                  onCheckedChange={setEarlyUpdates}
                  className="shrink-0"
                >
                  <SwitchThumb />
                </Switch>
              </label>
            </TabsContent>

            <DialogFooter className="items-center justify-end border-t border-sf-border/60 px-5 py-3">
              <div className="flex shrink-0 items-center gap-2">
                <Button variant="ghost" size="sm" onClick={onClose}>
                  {t('cancel')}
                </Button>
                {activeSection !== 'director' && (
                  <Button
                    size="sm"
                    disabled={!isDirty || isSaving}
                    className="gap-1.5 shadow-none transition-transform active:scale-[0.98]"
                    onClick={() => void handleSave()}
                  >
                    {isSaving && <Spinner className="size-3.5 fill-white text-white/30" />}
                    {t('save')}
                  </Button>
                )}
              </div>
            </DialogFooter>
          </div>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
};
