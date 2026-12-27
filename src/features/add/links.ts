export const LOOKS_LIKE_LINKS = /^\s*<?((https?|ftp|ftps|ftpes|sftp):\/\/|magnet:\?)\S+/i;

export function countLinks(text: string): number {
  return new Set(text.split(/\s+/).filter((word) => LOOKS_LIKE_LINKS.test(word))).size;
}
