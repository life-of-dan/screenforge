/** A local file as the page may load it: the Rust app serves files over its own address. */
export const createScreenforgeFileUrl = (filePath: string): string =>
  `${window.screenforge?.mediaBase ?? 'screenforge://local/'}${encodeURIComponent(filePath)}`;
