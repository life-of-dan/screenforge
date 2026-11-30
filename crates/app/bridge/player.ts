// WebKitGTK now and then stops a video it has just started, with everything it needs already here:
// it says "waiting" and waits for ever. It happens on the first video after a cold start, about one
// time in six. Pausing and playing again sets it going, and nothing else does.

/** How long a video that has what it needs may stand still before it is nudged. */
const PATIENCE_MS = 400;

const hasWhatItNeeds = (video: HTMLMediaElement): boolean => {
  const { buffered, currentTime, duration } = video;
  const until = Math.min(currentTime + 0.5, duration);
  for (let at = 0; at < buffered.length; at++) {
    if (buffered.start(at) <= currentTime && buffered.end(at) >= until) {
      return true;
    }
  }
  return false;
};

const watched = new WeakSet<HTMLMediaElement>();

export function keepGoing(video: HTMLMediaElement): void {
  if (watched.has(video)) {
    return;
  }
  watched.add(video);
  let timer: ReturnType<typeof setTimeout> | undefined;
  video.addEventListener('waiting', () => {
    clearTimeout(timer);
    const from = video.currentTime;
    timer = setTimeout(() => {
      const stuck = !video.paused && !video.ended && !video.seeking && video.currentTime === from;
      if (stuck && hasWhatItNeeds(video)) {
        video.pause();
        video.play().catch(() => undefined);
      }
    }, PATIENCE_MS);
  });
}

/** Watches every video and sound from the first time it plays, those outside the page too. */
export function watchPlayers(): void {
  const { play } = HTMLMediaElement.prototype;
  HTMLMediaElement.prototype.play = function watchedPlay(this: HTMLMediaElement) {
    keepGoing(this);
    return play.call(this);
  };
}
