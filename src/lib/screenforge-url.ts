/** A local file as the page may load it: from the app's own media server. */
export const createScreenforgeFileUrl = (filePath: string): string =>
  `${window.screenforge.mediaBase}${encodeURIComponent(filePath)}`;
