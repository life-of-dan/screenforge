/**
 * Turns the sound of a video that plays off-screen off or on. WebKitGTK, which shows the Rust app's
 * pages, stops a muted video it thinks no one can see, so there its volume is turned down instead.
 */
export function silence(video: HTMLMediaElement, silent: boolean): void {
  if (window.screenforge?.mediaBase) {
    video.volume = silent ? 0 : 1;
  } else {
    video.muted = silent;
  }
}
