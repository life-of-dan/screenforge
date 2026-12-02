import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { toast } from 'sonner';
import { SUPPORTED_LANGUAGES } from 'src/lib/userProfile';
import { IconX } from 'src/lib/icons';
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
} from '../../../lib/ui';

type Props = {
  open: boolean;
  onClose: () => void;
};

export const SettingsModal = ({ open, onClose }: Props) => {
  const { t } = useTranslation('settings');
  const [isSaving, setIsSaving] = useState(false);

  // Seeded from i18n, which has the saved language already.
  const initialLang = i18n.language.split('-')[0];
  const [currentLang, setCurrentLang] = useState<string>(initialLang);
  const [savedLang, setSavedLang] = useState<string>(initialLang);

  useEffect(() => {
    if (!open) {
      return;
    }
    window.screenforge.getSettings().then((s) => {
      const lang = s.language.split('-')[0];
      setCurrentLang(lang);
      setSavedLang(lang);
    });
  }, [open]);

  const handleSave = async () => {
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
  };

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent
        showCloseButton={false}
        className="flex w-[420px] max-w-[calc(100%-2rem)] flex-col gap-0 overflow-hidden rounded-lg border-sf-border bg-sf-bg p-0 shadow-none sm:max-w-[420px]"
      >
        <DialogHeader className="gap-0 border-b border-sf-border/70 px-5 py-4">
          <div className="flex items-start justify-between">
            <div>
              <DialogTitle className="text-lg font-semibold tracking-tight text-sf-primary">
                {t('language_title')}
              </DialogTitle>
              <DialogDescription className="mt-1 text-sm text-sf-secondary">
                {t('language_description')}
              </DialogDescription>
            </div>
            <Button variant="ghost" size="icon-sm" onClick={onClose}>
              <IconX size={14} />
            </Button>
          </div>
        </DialogHeader>

        <div className="grid gap-2 px-5 py-5">
          <label htmlFor="settings-language" className="text-sm font-medium text-sf-primary">
            {t('interfaceLanguage')}
          </label>
          <Select value={currentLang} onValueChange={setCurrentLang}>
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

        <DialogFooter className="items-center justify-end border-t border-sf-border/60 px-5 py-3">
          <div className="flex shrink-0 items-center gap-2">
            <Button variant="ghost" size="sm" onClick={onClose}>
              {t('cancel')}
            </Button>
            <Button
              size="sm"
              disabled={currentLang === savedLang || isSaving}
              className="gap-1.5 shadow-none transition-transform active:scale-[0.98]"
              onClick={() => void handleSave()}
            >
              {isSaving && <Spinner className="size-3.5 fill-white text-white/30" />}
              {t('save')}
            </Button>
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};
