import * as React from 'react';
import { createScreenforgeFileUrl } from 'src/lib/screenforge-url';

/**
 * Where the preview plays a recording from. The Rust app makes smaller copies of large ones, which a
 * webview can keep up with; the preview moves over to one when it is there and nothing is playing.
 */
export function usePreviewSource(
  recording: string | undefined,
  videoRef: React.RefObject<HTMLVideoElement | null>,
): string | undefined {
  const copies = window.screenforge.previewCopies;
  const [shown, setShown] = React.useState<{ recording: string; file: string } | null>(null);
  // Where the copy has to go on from.
  const resumeAtRef = React.useRef<number | null>(null);
  const brokenRef = React.useRef(new Set<string>());

  React.useEffect(() => {
    if (!copies || !recording) {
      return;
    }
    let isOver = false;
    let stopWaiting: (() => void) | undefined;
    const show = (file: string) => {
      if (!isOver) {
        setShown({ recording, file: brokenRef.current.has(file) ? recording : file });
      }
    };
    copies.source(recording).then(show, () => show(recording));
    const offReady = copies.onReady((made) => {
      const video = videoRef.current;
      if (made.recording !== recording) {
        return;
      }
      const move = () => {
        resumeAtRef.current = video?.currentTime ?? null;
        show(made.preview);
      };
      if (!video || video.paused) {
        move();
        return;
      }
      video.addEventListener('pause', move, { once: true });
      stopWaiting = () => video.removeEventListener('pause', move);
    });
    return () => {
      isOver = true;
      stopWaiting?.();
      offReady();
    };
  }, [copies, recording, videoRef]);

  const file = copies ? (shown?.recording === recording ? shown?.file : undefined) : recording;

  React.useEffect(() => {
    const video = videoRef.current;
    if (!video || !file) {
      return;
    }
    const resumeAt = resumeAtRef.current;
    resumeAtRef.current = null;
    const resume = () => {
      if (resumeAt !== null) {
        video.currentTime = resumeAt;
      }
    };
    // A copy that does not play is done without.
    const giveUp = () => {
      if (recording && file !== recording) {
        brokenRef.current.add(file);
        setShown({ recording, file: recording });
      }
    };
    video.addEventListener('loadedmetadata', resume, { once: true });
    video.addEventListener('error', giveUp);
    return () => {
      video.removeEventListener('loadedmetadata', resume);
      video.removeEventListener('error', giveUp);
    };
  }, [file, recording, videoRef]);

  return file && createScreenforgeFileUrl(file);
}
