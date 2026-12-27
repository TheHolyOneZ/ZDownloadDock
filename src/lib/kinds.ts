import { type Download, type FileKind, KIND_ENDINGS } from './bindings';

export type { FileKind };

export const KIND_NAMES: Record<FileKind, string> = {
  archives: 'Archives',
  video: 'Video',
  music: 'Music',
  images: 'Images',
  documents: 'Documents',
  programs: 'Programs',
  other: 'Other',
};

export const KINDS = Object.keys(KIND_NAMES) as FileKind[];

const LOOKUP = new Map<string, FileKind>(
  KIND_ENDINGS.flatMap(([kind, endings]) =>
    endings.split(' ').map((ending) => [ending, kind] as const),
  ),
);

export function endingsOf(kind: FileKind): string[] {
  return KIND_ENDINGS.find(([known]) => known === kind)?.[1].split(' ') ?? [];
}

const known = new WeakMap<Download, FileKind>();

export function kindOfEnding(ending: string): FileKind {
  return LOOKUP.get(ending) ?? (/^([rsz]|[0-2])\d\d$/.test(ending) ? 'archives' : 'other');
}

export function kindOf(download: Download): FileKind {
  let kind = known.get(download);
  if (!kind) {
    kind = kindOfEnding(download.name.slice(download.name.lastIndexOf('.') + 1).toLowerCase());
    known.set(download, kind);
  }
  return kind;
}

const UNPACKS =
  /.\.(zip|rar|7z|tar|gz|bz2|xz|zst|lzma|lz|tgz|tbz2?|txz|tzst|tlz|[r-y]\d\d|z(0[1-9]|[1-9]\d)|\d{3})$/i;

export function isArchive(name: string): boolean {
  return UNPACKS.test(name);
}
