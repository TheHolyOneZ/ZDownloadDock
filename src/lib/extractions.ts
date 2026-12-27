import type {
  ArchiveProblem,
  ArchiveTrouble,
  Download,
  Extraction,
  ExtractionState,
} from './bindings';
import { bytes, percent, plural } from './format';

const URGENCY: Record<ExtractionState, number> = {
  running: 0,
  failed: 1,
  waiting: 2,
  queued: 3,
  stopped: 4,
  done: 5,
};

function mostUrgent(a: Extraction, b: Extraction): Extraction {
  return (URGENCY[a.state] - URGENCY[b.state] || b.id - a.id) <= 0 ? a : b;
}

const SETS: readonly [RegExp, string][] = [
  [/^(.+)\.part\d+\.rar$/, 'part'],
  [/^(.+)\.(?:rar|[r-y]\d\d)$/, 'rar'],
  [/^(.+)\.(?:zip|z\d\d)$/, 'zip'],
  [/^(.+)\.\d{3}$/, 'split'],
];

function setOf(path: string): string | null {
  const plain = path.replaceAll('\\', '/').toLowerCase();
  for (const [ending, family] of SETS) {
    const base = ending.exec(plain)?.[1];
    if (base) return `${family} ${base}`;
  }
  return null;
}

export interface Unpacking {
  downloads: ReadonlyMap<number, Extraction>;
  sets: ReadonlyMap<string, Extraction>;
}

export function gather(extractions: readonly Extraction[]): Unpacking {
  const downloads = new Map<number, Extraction>();
  const sets = new Map<string, Extraction>();
  const keep = <K>(map: Map<K, Extraction>, key: K | null, extraction: Extraction) => {
    if (key === null) return;
    const other = map.get(key);
    map.set(key, other ? mostUrgent(other, extraction) : extraction);
  };
  for (const extraction of extractions) {
    keep(downloads, extraction.download, extraction);
    if (extraction.parts > 1 || extraction.state === 'waiting') {
      keep(sets, setOf(extraction.path), extraction);
    }
  }
  return { downloads, sets };
}

export function extractionOf(
  { downloads, sets }: Unpacking,
  download: Download | undefined,
): Extraction | undefined {
  if (!download || (download.status !== 'completed' && download.status !== 'seeding')) return;
  const own = downloads.get(download.id);
  if (own || sets.size === 0) return own;
  const set = setOf(`${download.directory}/${download.name}`);
  return set === null ? undefined : sets.get(set);
}

export function byUrgency(a: Extraction, b: Extraction): number {
  return URGENCY[a.state] - URGENCY[b.state] || a.id - b.id;
}

const TROUBLE: Record<ArchiveTrouble, string> = {
  needs_password: 'Needs a password',
  wrong_password: 'No password fits',
  missing_part: 'A part is missing',
  damaged: 'Damaged archive',
  unsupported: 'Not supported',
  dangerous: 'Stopped, not safe',
  suspicious: 'Looks suspicious',
  no_room: 'Not enough space',
  disk: 'Files not written',
  gone: 'Archive is gone',
  internal: 'Something went wrong',
};

function isAboutPassword(problem: ArchiveProblem | null): boolean {
  return problem?.kind === 'needs_password' || problem?.kind === 'wrong_password';
}

export function isLocked(extraction: Extraction): boolean {
  return extraction.state === 'failed' && isAboutPassword(extraction.problem);
}

export function shareOf({ progress }: Extraction): string | null {
  return progress && percent(progress.done, progress.total);
}

export function explainExtraction(extraction: Extraction): string {
  switch (extraction.state) {
    case 'running': {
      const share = shareOf(extraction);
      return share ? `Extracting, ${share}` : 'Extracting';
    }
    case 'queued':
      return 'Extracts soon';
    case 'waiting':
      return 'Waiting for more parts';
    case 'done':
      return 'Extracted';
    case 'stopped':
      return 'Extraction stopped';
    case 'failed':
      return extraction.problem ? TROUBLE[extraction.problem.kind] : 'Not extracted';
  }
}

export function contents(extraction: Extraction): string {
  return `${plural(extraction.files, 'file')}, ${bytes(extraction.bytes)}`;
}

const ADVICE: Partial<Record<ArchiveTrouble, string>> = {
  needs_password: 'Enter the password to extract it.',
  wrong_password: 'If you are sure about the password, the archive is damaged.',
  damaged: 'Nothing was extracted. Download it again, it may have been damaged on the way.',
  dangerous: 'Nothing was extracted.',
  suspicious: 'Only continue if you trust the place it came from.',
  no_room: 'Make some space, then try again.',
};

function sentence(text: string): string {
  return /[.!?]$/.test(text) || text === '' ? text : `${text}.`;
}

export function adviseExtraction({ problem }: Extraction): string {
  if (!problem) return '';
  return [isAboutPassword(problem) ? '' : sentence(problem.detail), ADVICE[problem.kind]]
    .filter(Boolean)
    .join(' ');
}

export function partComes(extraction: Extraction, downloads: readonly Download[]): boolean {
  const name = extraction.problem?.detail.toLowerCase();
  return downloads.some(
    (download) =>
      download.name.toLowerCase() === name &&
      ['queued', 'connecting', 'active', 'paused', 'verifying'].includes(download.status),
  );
}

export function needsYou(extraction: Extraction, downloads: readonly Download[]): boolean {
  return (
    extraction.state === 'failed' ||
    (extraction.state === 'waiting' && !partComes(extraction, downloads))
  );
}
