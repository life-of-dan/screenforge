import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { AnimatePresence, motion } from 'motion/react';
import { toast } from 'sonner';
import { useShallow } from 'zustand/react/shallow';
import { useStore } from 'src/store';
import {
  Button,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  Slider,
  Spinner,
  ToggleGroup,
  ToggleGroupItem,
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from 'src/lib/ui';
import {
  IconAiMagic,
  IconAlignBottom,
  IconAlignMiddle,
  IconAlignTop,
  IconCaptions,
  IconCheck,
  IconChip,
  IconInfo,
  IconMicrophoneOff,
  IconPencil,
  IconTextBold,
  IconTextItalic,
  IconX,
} from 'src/lib/icons';
import {
  WIDGET_EMPTY_STATE_CLASS,
  WIDGET_EMPTY_TITLE_CLASS,
  WIDGET_PANEL_HEADER_CLASS,
  WIDGET_SECTION_HEADING_CLASS,
} from 'src/components/layout';
import { cn, formatTime } from 'src/lib/utils';
import { WidgetEnabledGate } from '../WidgetEnabledGate';
import type { CaptionPosition, CaptionSegment, CaptionWord, WhisperModel } from 'src/types/index';

const WHISPER_MODELS: { value: WhisperModel; label: string; sizeMb: number; quality: string }[] = [
  { value: 'tiny', label: 'Tiny', sizeMb: 39, quality: 'Fastest' },
  { value: 'base', label: 'Base', sizeMb: 74, quality: 'Fast' },
  { value: 'small', label: 'Small', sizeMb: 244, quality: 'Accurate' },
  { value: 'medium', label: 'Medium', sizeMb: 769, quality: 'Precise' },
];

const CURATED_FONTS = [
  'system-ui',
  'Helvetica Neue',
  'Instrument Sans',
  'Inter',
  'Geist',
  'Georgia',
  'Playfair Display',
  'JetBrains Mono',
  'Impact',
  'Arial Black',
  'Trebuchet MS',
  'Courier New',
] as const;

const DEFAULT_CAPTION_APPEARANCE = {
  fontFamily: 'system-ui',
  fontScale: 1.0,
  bold: true,
  italic: false,
  textColor: '#ffffff',
  highlightColor: '#ffffff',
  textOpacity: 100,
  backgroundEnabled: true,
  backgroundColor: '#0a0a0c',
  backgroundOpacity: 60,
  backgroundRadius: 30,
  position: 'bottom',
} as const;

type TranscribeStage = 'model-load' | 'transcribing';

const LiveBadge = () => {
  const { t } = useTranslation('captions');
  return (
    <span className="rounded-full border border-sf-border-lt/70 bg-sf-border-lt/10 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-[0.12em] text-sf-primary">
      {t('live')}
    </span>
  );
};

const ColorSwatch = ({ color, onChange }: { color: string; onChange: (v: string) => void }) => {
  const ref = useRef<HTMLInputElement>(null);
  return (
    <>
      <button
        type="button"
        className="size-7 shrink-0 rounded border border-sf-border transition-[border-color] hover:border-sf-border-lt"
        style={{ backgroundColor: color }}
        onClick={() => ref.current?.click()}
        aria-label="Pick color"
      />
      <input
        ref={ref}
        type="color"
        value={color}
        onChange={(e) => onChange(e.target.value)}
        className="sr-only"
        tabIndex={-1}
      />
    </>
  );
};

const CaptionSegmentCard = ({
  segment,
  index,
  isActive,
  onDelete,
  onSeekToWord,
  onEditConfirm,
}: {
  segment: CaptionSegment;
  index: number;
  isActive: boolean;
  onDelete: () => void;
  onSeekToWord: (start: number) => void;
  onEditConfirm: (id: string, newText: string) => void;
}) => {
  const { t } = useTranslation('captions');
  const [isEditing, setIsEditing] = useState(false);
  const [editText, setEditText] = useState(segment.text);
  const [prevText, setPrevText] = useState(segment.text);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  // Sync editText when the segment text changes externally (undo/redo) — update during render,
  // not in an effect, so React can batch without an extra commit.
  if (segment.text !== prevText) {
    setPrevText(segment.text);
    if (!isEditing) {
      setEditText(segment.text);
    }
  }

  // Focus and move cursor to end when entering edit mode
  useEffect(() => {
    if (isEditing && textareaRef.current) {
      textareaRef.current.focus();
      const len = textareaRef.current.value.length;
      textareaRef.current.setSelectionRange(len, len);
    }
  }, [isEditing]);

  // Auto-resize textarea as content changes
  useEffect(() => {
    if (isEditing && textareaRef.current) {
      textareaRef.current.style.height = 'auto';
      textareaRef.current.style.height = `${textareaRef.current.scrollHeight}px`;
    }
  }, [editText, isEditing]);

  const confirmEdit = () => {
    const trimmed = editText.trim();
    if (trimmed && trimmed !== segment.text) {
      onEditConfirm(segment.id, trimmed);
    }
    setIsEditing(false);
  };

  const cancelEdit = () => {
    setEditText(segment.text);
    setIsEditing(false);
  };

  // Each card subscribes to its own highlighted word, so playback re-renders a
  // card only when that word changes, and never the cards it isn't in.
  const activeWordIndex = useStore((state) =>
    isEditing || state.currentTime < segment.start || state.currentTime > segment.end
      ? -1
      : segment.words.findIndex((w) => state.currentTime >= w.start && state.currentTime < w.end),
  );

  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <div
          className={cn(
            'group overflow-hidden rounded-md border transition-[border-color,box-shadow,background-color] duration-150',
            isEditing
              ? 'border-primary/25 bg-[#151519]'
              : isActive
                ? 'border-sf-border-lt bg-[#151519] shadow-[0_0_0_1px_var(--color-sf-border-lt),0_10px_24px_rgba(0,0,0,0.18)]'
                : 'border-sf-border hover:border-sf-border-lt',
          )}
        >
          {/* Header */}
          <div className="flex items-center gap-1.5 px-2.5 py-2">
            <div className="flex flex-1 items-center gap-2 min-w-full">
              <span
                className={cn(
                  'text-sm font-medium',
                  isActive || isEditing ? 'text-sf-primary' : 'text-sf-secondary',
                )}
              >
                {t('line', { index: index + 1 })}
              </span>
              {isActive && !isEditing && <LiveBadge />}
              <span className="ml-auto font-mono text-xs text-sf-muted ml-auto">
                {formatTime(segment.start)} → {formatTime(segment.end)}
              </span>
            </div>

            {isEditing ? (
              <div className="flex items-center gap-0.5">
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={t('ariaConfirmEdit')}
                  className="text-primary hover:bg-primary/10 hover:text-primary"
                  onClick={confirmEdit}
                >
                  <IconCheck size={13} />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={t('ariaCancelEdit')}
                  onClick={cancelEdit}
                >
                  <IconX size={13} />
                </Button>
              </div>
            ) : (
              <div className="flex items-center gap-0.5">
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={t('ariaEditCaption')}
                  className="opacity-40 transition-opacity group-hover:opacity-100"
                  onClick={() => setIsEditing(true)}
                >
                  <IconPencil size={13} />
                </Button>
                <Button
                  variant="ghost"
                  size="icon-xs"
                  aria-label={t('ariaDeleteCaption')}
                  className={cn(
                    'transition-opacity group-hover:opacity-100',
                    isActive ? 'opacity-40' : 'opacity-0',
                  )}
                  onClick={onDelete}
                >
                  <IconX size={13} />
                </Button>
              </div>
            )}
          </div>

          {/* Body — edit mode or read mode */}
          {isEditing ? (
            <div className="px-3 pb-3">
              <textarea
                ref={textareaRef}
                value={editText}
                rows={1}
                onChange={(e) => setEditText(e.target.value)}
                onBlur={confirmEdit}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !e.shiftKey) {
                    e.preventDefault();
                    confirmEdit();
                  } else if (e.key === 'Escape') {
                    cancelEdit();
                  }
                }}
                className="w-full resize-none bg-transparent text-sm leading-relaxed text-sf-primary outline-none"
              />
              <motion.p
                initial={{ opacity: 0, y: -2 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{ duration: 0.15 }}
                className="mt-1 text-[10px] text-sf-muted"
              >
                {t('editHint')}
              </motion.p>
            </div>
          ) : (
            <div
              className="relative cursor-text px-3 pb-3 text-sm leading-relaxed text-sf-secondary"
              onDoubleClick={() => setIsEditing(true)}
            >
              {segment.words.map((word: CaptionWord, i: number) => (
                <span
                  key={i}
                  role="button"
                  tabIndex={0}
                  onClick={(e) => {
                    e.stopPropagation();
                    onSeekToWord(word.start);
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      onSeekToWord(word.start);
                    }
                  }}
                  className={cn(
                    'cursor-pointer rounded transition-colors duration-100 hover:text-sf-primary',
                    i === activeWordIndex ? 'font-medium text-primary' : '',
                  )}
                >
                  {word.word}{' '}
                </span>
              ))}
              <span className="pointer-events-auto absolute bottom-2 right-2 opacity-0 transition-opacity duration-150 group-hover:opacity-50">
                <Tooltip>
                  <TooltipTrigger asChild>
                    <button
                      type="button"
                      className="cursor-default"
                      aria-label={t('ariaHowToEdit')}
                    >
                      <IconInfo size={13} className="text-sf-muted" stroke={1.5} />
                    </button>
                  </TooltipTrigger>
                  <TooltipContent side="right">
                    <div className="flex flex-col gap-0.5">
                      <span>{t('doubleClickToEdit')}</span>
                      <span>{t('rightClickToDelete')}</span>
                    </div>
                  </TooltipContent>
                </Tooltip>
              </span>
            </div>
          )}
        </div>
      </ContextMenuTrigger>
      <ContextMenuContent>
        <ContextMenuItem
          className="text-red-300 focus:bg-red-500/15 focus:text-red-100"
          onClick={onDelete}
        >
          {t('deleteSegment')}
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
};

export const CaptionWidget = () => {
  const { t } = useTranslation('captions');
  const {
    recordingResult,
    captions,
    setCaptions,
    commitEdit,
    activeSegmentId,
    requestSeekTo,
    currentProjectId,
  } = useStore(
    useShallow((state) => ({
      recordingResult: state.recordingResult,
      captions: state.captions,
      setCaptions: state.setCaptions,
      commitEdit: state.commitEdit,
      // Only the segment under the playhead, not the time itself: playback
      // updates currentTime every frame, the list only changes with this.
      activeSegmentId:
        state.captions.segments.find(
          (s) => state.currentTime >= s.start && state.currentTime <= s.end,
        )?.id ?? null,
      requestSeekTo: state.requestSeekTo,
      currentProjectId: state.currentProjectId,
    })),
  );

  // Always read segments from the live store so that appearance-only updates
  // (font, color, etc.) never overwrite caption edits committed via commitEdit
  // before React has had a chance to re-render this component.
  const liveCaption = () => useStore.getState().captions;

  const [selectedModel, setSelectedModel] = useState<WhisperModel>(captions.model);
  const [isTranscribing, setIsTranscribing] = useState(false);
  const [transcribeStage, setTranscribeStage] = useState<TranscribeStage | null>(null);
  const [transcribeProgress, setTranscribeProgress] = useState(0);
  const [isModelCached, setIsModelCached] = useState(true);
  const [canShowDownload, setCanShowDownload] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const segmentRefs = useRef<Record<string, HTMLDivElement | null>>({});
  const isTranscribingRef = useRef(false);

  const hasAudio = !!(recordingResult?.audioPath || recordingResult?.hasEmbeddedAudio);

  useEffect(() => {
    if (!activeSegmentId) {
      return;
    }
    segmentRefs.current[activeSegmentId]?.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }, [activeSegmentId]);

  useEffect(() => {
    isTranscribingRef.current = isTranscribing;
  }, [isTranscribing]);

  useEffect(() => {
    if (!isTranscribingRef.current) {
      return;
    }
    window.screenforge.cancelTranscription();
    setIsTranscribing(false);
    setTranscribeStage(null);
    setCanShowDownload(false);
  }, [currentProjectId]);

  useEffect(() => {
    const unsub = window.screenforge.onTranscribeProgress(({ stage, progress }) => {
      setTranscribeStage(stage);
      setTranscribeProgress(progress);
    });
    return unsub;
  }, []);

  useEffect(() => {
    if (!isTranscribing) {
      setCanShowDownload(false);
      return;
    }
    const timer = window.setTimeout(() => setCanShowDownload(true), 1800);
    return () => window.clearTimeout(timer);
  }, [isTranscribing]);

  const handleTranscribe = async () => {
    if (!recordingResult || !hasAudio) {
      return;
    }

    const { cached } = await window.screenforge.getWhisperModelStatus(selectedModel);
    setIsModelCached(cached);
    setIsTranscribing(true);
    setTranscribeProgress(0);
    setTranscribeStage('model-load');

    try {
      const segments = await window.screenforge.transcribeAudio(
        recordingResult.filePath,
        selectedModel,
        'en',
      );
      setCaptions({ ...captions, segments, model: selectedModel });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!msg.includes('cancelled')) {
        console.error('[captions] transcription failed:', msg);
        const userMsg =
          msg.includes('exited with code') || msg.includes('crashed')
            ? t('transcriptionCrashed')
            : msg;
        toast.error(userMsg);
      }
    } finally {
      setIsTranscribing(false);
      setTranscribeStage(null);
    }
  };

  const handleCancel = () => {
    window.screenforge.cancelTranscription();
    setIsTranscribing(false);
    setTranscribeStage(null);
  };

  const handleDeleteSegment = (id: string) => {
    commitEdit('Delete caption', (state) => ({
      captions: {
        ...state.captions,
        segments: state.captions.segments
          .filter((s) => s.id !== id)
          .map((seg) => ({ ...seg, words: seg.words.map((w) => ({ ...w })) })),
      },
    }));
  };

  const handleEditSegment = (id: string, newText: string) => {
    commitEdit('Edit caption', (state) => ({
      captions: {
        ...state.captions,
        segments: state.captions.segments.map((s) => {
          if (s.id !== id) {
            return { ...s, words: s.words.map((w) => ({ ...w })) };
          }
          const wordStrings = newText.split(/\s+/).filter(Boolean);
          const duration = s.end - s.start;
          const totalChars = wordStrings.reduce((sum, w) => sum + w.length, 0) || 1;
          let cursor = s.start;
          const words: CaptionWord[] = wordStrings.map((word) => {
            const share = (word.length / totalChars) * duration;
            const start = cursor;
            const end = cursor + share;
            cursor = end;
            return { word, start, end };
          });
          return { ...s, text: newText, words, edited: true };
        }),
      },
    }));
  };

  const modelInfo = WHISPER_MODELS.find((m) => m.value === selectedModel) ?? WHISPER_MODELS[2];

  const transcribeLabel = (() => {
    if (transcribeStage === 'transcribing') {
      return t('transcribing');
    }
    if (!isModelCached && canShowDownload && transcribeProgress > 0 && transcribeProgress < 1) {
      return t('downloading', { percent: Math.round(transcribeProgress * 100) });
    }
    return t('preparing');
  })();

  if (!recordingResult) {
    return (
      <div className="flex h-full min-h-0 flex-col">
        <div className={WIDGET_PANEL_HEADER_CLASS}>
          <IconCaptions className="size-4.5" />
          {t('header')}
        </div>
        <div className={`${WIDGET_EMPTY_STATE_CLASS} flex-1`}>
          <IconCaptions size={34} className="text-sf-muted" />
          <div className={WIDGET_EMPTY_TITLE_CLASS}>{t('noRecordingSelected')}</div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col">
      <WidgetEnabledGate
        title={t('header')}
        icon={<IconCaptions className="size-4.5" />}
        enabled={captions.captionsEnabled}
        onToggle={(checked) => {
          setCaptions({ ...liveCaption(), captionsEnabled: checked });
        }}
      >
        <div className="flex shrink-0 flex-col gap-3 px-3">
          {/* Engine block */}
          <div className="flex flex-col gap-3 rounded-md border border-sf-border bg-sf-panel p-3">
            <span className="flex items-center gap-1.5 text-sm font-semibold text-sf-muted">
              <IconChip size={20} />
              {t('onDeviceEngine')}
            </span>

            <Select
              value={selectedModel}
              onValueChange={(v) => setSelectedModel(v as WhisperModel)}
              disabled={isTranscribing}
            >
              <SelectTrigger className="h-9 border-sf-border bg-transparent">
                <div className="flex min-w-0 flex-1 items-center gap-2">
                  <span className="text-sm font-medium text-sf-primary">{modelInfo.label}</span>
                  <span className="text-[11px] text-sf-muted">{modelInfo.quality}</span>
                  <span className="ml-auto font-mono text-[11px] text-sf-muted">
                    {modelInfo.sizeMb} MB
                  </span>
                </div>
              </SelectTrigger>
              <SelectContent>
                {WHISPER_MODELS.map((m) => (
                  <SelectItem
                    key={m.value}
                    value={m.value}
                    className="pl-3 [&>span:first-child]:hidden [&>span:last-child]:flex-1"
                  >
                    <div className="flex w-full items-center">
                      <span className="text-sm">{m.label}</span>
                      <span className="ml-2 text-[11px] text-sf-muted">{m.quality}</span>
                      <span className="ml-auto font-mono text-[11px] text-sf-muted">
                        {m.sizeMb} MB
                      </span>
                    </div>
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>

            <p className="-mt-2 text-xs text-sf-muted">{t('whisperDesc')}</p>
          </div>

          {/* Transcribe / no-audio / progress */}
          {!hasAudio ? (
            <div className="flex items-start gap-2.5 rounded-md border border-sf-border bg-sf-panel p-3">
              <IconMicrophoneOff size={16} className="mt-0.5 shrink-0 text-sf-muted" />
              <div className="flex flex-col gap-0.5">
                <span className="text-sm font-medium text-sf-secondary">{t('noAudioTrack')}</span>
                <span className="text-xs text-sf-muted">{t('noAudioTrackDesc')}</span>
              </div>
            </div>
          ) : !isTranscribing ? (
            <Button size="md" className="w-full gap-2" onClick={handleTranscribe}>
              <IconAiMagic size={16} />
              {t('transcribe')}
            </Button>
          ) : (
            <div className="flex flex-col items-center gap-1.5">
              <Button size="md" className="w-full gap-2" disabled>
                <Spinner className="relative -top-[1px] size-3.5 fill-white text-white/30" />
                {transcribeLabel}
              </Button>
              <button
                type="button"
                onClick={handleCancel}
                className="text-xs text-sf-muted/40 transition-colors hover:text-sf-muted"
              >
                {t('cancel')}
              </button>
            </div>
          )}

          {captions.segments.length > 0 && (
            <p className="mt-2 text-xs text-sf-muted">
              {t('whisperModel', { model: modelInfo.label })}
              {' · '}
              {t('lineCount', { count: captions.segments.length })}
            </p>
          )}
        </div>

        {/* Scrollable area: appearance card + segment list */}
        <div className="mt-3 min-h-0 flex-1 overflow-y-auto px-3 pb-6">
          {/* Appearance card — only when transcription exists */}
          {captions.segments.length > 0 && (
            <div
              className={cn(
                'mb-3 overflow-hidden rounded-md border bg-sf-panel transition-[border-color,box-shadow,background-color]',
                appearanceOpen
                  ? 'border-sf-border-lt bg-[#151519] shadow-[0_0_0_1px_var(--color-sf-border-lt),0_10px_24px_rgba(0,0,0,0.18)]'
                  : 'border-sf-border hover:border-sf-border-lt',
              )}
            >
              <button
                type="button"
                onClick={() => setAppearanceOpen((o) => !o)}
                className="flex w-full items-center gap-2 px-3 py-2.5 text-left"
              >
                <span className="flex-1 text-sm font-medium text-sf-secondary">
                  {t('appearance')}
                </span>
                <motion.span
                  animate={{ rotate: appearanceOpen ? 180 : 0 }}
                  transition={{ duration: 0.2, ease: 'easeOut' }}
                  className="text-sf-muted"
                >
                  <svg width="12" height="12" viewBox="0 0 12 12" fill="none">
                    <path
                      d="M2 4L6 8L10 4"
                      stroke="currentColor"
                      strokeWidth="1.5"
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                </motion.span>
              </button>

              <AnimatePresence initial={false}>
                {appearanceOpen && (
                  <motion.div
                    key="appearance-panel"
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: 'auto', opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.2, ease: 'easeOut' }}
                    style={{ overflow: 'hidden' }}
                  >
                    <div className="flex flex-col gap-4 border-t border-sf-border px-3 py-3">
                      {/* Font */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('font')}</div>
                        <Select
                          value={captions.fontFamily}
                          onValueChange={(v) => setCaptions({ ...liveCaption(), fontFamily: v })}
                        >
                          <SelectTrigger className="w-full">
                            <span className="text-sm text-sf-primary">{captions.fontFamily}</span>
                          </SelectTrigger>
                          <SelectContent>
                            {CURATED_FONTS.map((f) => (
                              <SelectItem key={f} value={f}>
                                {f}
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                        <Slider
                          min={0.5}
                          max={2.0}
                          step={0.05}
                          inlineLabel={t('size')}
                          valueLabel={`${Math.round(captions.fontScale * 100)}%`}
                          value={[captions.fontScale]}
                          onValueChange={([v]) => setCaptions({ ...liveCaption(), fontScale: v })}
                        />
                      </div>

                      {/* Format */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('format')}</div>
                        <ToggleGroup
                          type="multiple"
                          size="sm"
                          value={[
                            captions.bold ? 'bold' : '',
                            captions.italic ? 'italic' : '',
                          ].filter(Boolean)}
                          onValueChange={(vals) =>
                            setCaptions({
                              ...liveCaption(),
                              bold: vals.includes('bold'),
                              italic: vals.includes('italic'),
                            })
                          }
                        >
                          <ToggleGroupItem value="bold" aria-label="Bold" className="size-7">
                            <IconTextBold size={14} />
                          </ToggleGroupItem>
                          <ToggleGroupItem value="italic" aria-label="Italic" className="size-7">
                            <IconTextItalic size={14} />
                          </ToggleGroupItem>
                        </ToggleGroup>
                      </div>

                      {/* Text color */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('color')}</div>
                        <div className="flex items-center gap-2">
                          <ColorSwatch
                            color={captions.textColor}
                            onChange={(v) => setCaptions({ ...liveCaption(), textColor: v })}
                          />
                          <input
                            type="text"
                            value={captions.textColor.toUpperCase()}
                            onChange={(e) => {
                              const v = e.target.value;
                              if (/^#[0-9A-Fa-f]{0,6}$/.test(v)) {
                                setCaptions({ ...liveCaption(), textColor: v });
                              }
                            }}
                            className="h-8 flex-1 rounded-md border border-sf-border bg-sf-bg px-2.5 font-mono text-xs text-sf-primary outline-none transition-[border-color] focus:border-sf-border-lt"
                          />
                        </div>
                        <Slider
                          min={0}
                          max={100}
                          step={1}
                          inlineLabel={t('opacity')}
                          valueLabel={`${captions.textOpacity}%`}
                          value={[captions.textOpacity]}
                          onValueChange={([v]) => setCaptions({ ...liveCaption(), textOpacity: v })}
                        />
                      </div>

                      {/* Highlight color */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('highlight')}</div>
                        <div className="flex items-center gap-2">
                          <ColorSwatch
                            color={captions.highlightColor}
                            onChange={(v) => setCaptions({ ...liveCaption(), highlightColor: v })}
                          />
                          <input
                            type="text"
                            value={captions.highlightColor.toUpperCase()}
                            onChange={(e) => {
                              const v = e.target.value;
                              if (/^#[0-9A-Fa-f]{0,6}$/.test(v)) {
                                setCaptions({ ...liveCaption(), highlightColor: v });
                              }
                            }}
                            className="h-8 flex-1 rounded-md border border-sf-border bg-sf-bg px-2.5 font-mono text-xs text-sf-primary outline-none transition-[border-color] focus:border-sf-border-lt"
                          />
                        </div>
                      </div>

                      {/* Background */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('background')}</div>
                        <div className="flex items-center gap-2">
                          <ColorSwatch
                            color={captions.backgroundColor}
                            onChange={(v) => setCaptions({ ...liveCaption(), backgroundColor: v })}
                          />
                          <input
                            type="text"
                            value={captions.backgroundColor.toUpperCase()}
                            onChange={(e) => {
                              const v = e.target.value;
                              if (/^#[0-9A-Fa-f]{0,6}$/.test(v)) {
                                setCaptions({ ...liveCaption(), backgroundColor: v });
                              }
                            }}
                            className="h-8 flex-1 rounded-md border border-sf-border bg-sf-bg px-2.5 font-mono text-xs text-sf-primary outline-none transition-[border-color] focus:border-sf-border-lt"
                          />
                        </div>
                        <Slider
                          min={0}
                          max={100}
                          step={1}
                          inlineLabel={t('opacity')}
                          valueLabel={`${captions.backgroundOpacity}%`}
                          value={[captions.backgroundOpacity]}
                          onValueChange={([v]) =>
                            setCaptions({ ...liveCaption(), backgroundOpacity: v })
                          }
                        />
                        <Slider
                          min={0}
                          max={100}
                          step={1}
                          inlineLabel={t('radius')}
                          valueLabel={`${captions.backgroundRadius}px`}
                          value={[captions.backgroundRadius]}
                          onValueChange={([v]) =>
                            setCaptions({ ...liveCaption(), backgroundRadius: v })
                          }
                        />
                      </div>

                      {/* Position */}
                      <div className="flex flex-col gap-2">
                        <div className={WIDGET_SECTION_HEADING_CLASS}>{t('position')}</div>
                        <ToggleGroup
                          type="single"
                          size="sm"
                          value={captions.position}
                          onValueChange={(v) => {
                            if (v) {
                              setCaptions({ ...liveCaption(), position: v as CaptionPosition });
                            }
                          }}
                        >
                          <ToggleGroupItem
                            value="top"
                            aria-label={t('positionTop')}
                            className="size-7"
                          >
                            <IconAlignTop size={14} />
                          </ToggleGroupItem>
                          <ToggleGroupItem
                            value="center"
                            aria-label={t('positionCenter')}
                            className="size-7"
                          >
                            <IconAlignMiddle size={14} />
                          </ToggleGroupItem>
                          <ToggleGroupItem
                            value="bottom"
                            aria-label={t('positionBottom')}
                            className="size-7"
                          >
                            <IconAlignBottom size={14} />
                          </ToggleGroupItem>
                        </ToggleGroup>
                      </div>

                      <div className="flex justify-end border-t border-sf-border pt-2">
                        {(() => {
                          const isDefault = (
                            Object.keys(DEFAULT_CAPTION_APPEARANCE) as Array<
                              keyof typeof DEFAULT_CAPTION_APPEARANCE
                            >
                          ).every((k) => captions[k] === DEFAULT_CAPTION_APPEARANCE[k]);
                          return (
                            <Tooltip>
                              <TooltipTrigger asChild>
                                <button
                                  type="button"
                                  disabled={isDefault}
                                  onClick={() =>
                                    setCaptions({ ...liveCaption(), ...DEFAULT_CAPTION_APPEARANCE })
                                  }
                                  className="cursor-pointer text-xs text-sf-muted transition-colors hover:text-sf-primary disabled:cursor-default disabled:text-sf-muted/30 disabled:hover:text-sf-muted/30"
                                >
                                  {t('reset')}
                                </button>
                              </TooltipTrigger>
                              <TooltipContent side="left">
                                {isDefault ? t('resetAlreadyDefault') : t('resetToDefaults')}
                              </TooltipContent>
                            </Tooltip>
                          );
                        })()}
                      </div>
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          )}

          {/* Segment list */}
          <div className="space-y-1.5">
            <AnimatePresence initial={false}>
              {captions.segments.map((seg, index) => (
                <motion.div
                  key={seg.id}
                  ref={(node) => {
                    segmentRefs.current[seg.id] = node;
                  }}
                  initial={{ opacity: 0, y: -4 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, height: 0 }}
                  transition={{ duration: 0.15 }}
                >
                  <CaptionSegmentCard
                    segment={seg}
                    index={index}
                    isActive={activeSegmentId === seg.id}
                    onDelete={() => handleDeleteSegment(seg.id)}
                    onSeekToWord={(start) => requestSeekTo(start)}
                    onEditConfirm={handleEditSegment}
                  />
                </motion.div>
              ))}
            </AnimatePresence>
          </div>
        </div>
      </WidgetEnabledGate>
    </div>
  );
};
