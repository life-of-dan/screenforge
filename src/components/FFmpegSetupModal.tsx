import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Terminal } from 'lucide-react';
import { Button, Dialog, DialogContent } from '../lib/ui';

interface FFmpegSetupModalProps {
  open: boolean;
  onReady: () => void;
}

/** Says that FFmpeg, which records and exports, is not installed. */
const FFmpegSetupModal = ({ open, onReady }: FFmpegSetupModalProps) => {
  const { t } = useTranslation('ffmpeg');
  const [stillMissing, setStillMissing] = useState(false);

  const tryAgain = async () => {
    const { available } = await window.screenforge.checkFFmpegStatus();
    setStillMissing(!available);
    if (available) {
      onReady();
    }
  };

  return (
    <Dialog open={open}>
      <DialogContent
        showCloseButton={false}
        className="w-[460px] max-w-[94vw] gap-0 overflow-hidden rounded-[14px] border-sf-border bg-sf-bg p-0 shadow-2xl"
        onOpenAutoFocus={(e) => e.preventDefault()}
        onInteractOutside={(e) => e.preventDefault()}
        onEscapeKeyDown={(e) => e.preventDefault()}
      >
        <div className="flex items-start gap-4 px-7 pb-5 pt-7">
          <div className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-white/5">
            <Terminal size={22} className="text-sf-secondary" />
          </div>
          <div className="flex flex-col gap-2">
            <h2 className="text-lg font-semibold">{t('title_missing')}</h2>
            <p className="text-sm text-sf-secondary">{t('desc_missing')}</p>
            <code className="select-text text-sm text-sf-primary">sudo pacman -S ffmpeg</code>
            {stillMissing && (
              <p role="alert" className="text-sm text-sf-red">
                {t('stillMissing')}
              </p>
            )}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-sf-border px-7 py-4">
          <Button
            variant="ghost"
            size="sm"
            className="text-sf-muted hover:text-sf-secondary"
            onClick={onReady}
          >
            {t('skipForNow')}
          </Button>
          <Button size="sm" onClick={() => void tryAgain()}>
            {t('tryAgain')}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
};

export { FFmpegSetupModal };
