/**
 * Turns the sound of a video that plays off-screen off or on. WebKitGTK stops a muted video it thinks
 * no one can see, so its volume is turned down instead.
 */
export function silence(video: HTMLMediaElement, silent: boolean): void {
  video.volume = silent ? 0 : 1;
}
