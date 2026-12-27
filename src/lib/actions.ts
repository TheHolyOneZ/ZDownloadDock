import { Toast } from '@base-ui/react/toast';
import { ask, commands } from './backend';
import type {
  Added,
  Download,
  Extraction,
  ExtractionAction,
  FoundFile,
  Priority,
  Sorted,
  WhichRules,
  Wishes,
} from './bindings';
import { count, plural } from './format';
import { isArchive } from './kinds';
import { onNews, useDock } from './store';

export const notices = Toast.createToastManager();

const UNDO_SHOWN = 9000;

export const NO_WISHES: Wishes = {
  folder: null,
  category: null,
  tags: [],
  paused: false,
  headers: [],
  name: null,
  stream: null,
};

export function attempt(work: Promise<unknown>): void {
  work.catch((error: unknown) =>
    notices.add({
      title: 'That did not work',
      description: error instanceof Error ? error.message : String(error),
      type: 'problem',
      priority: 'high',
    }),
  );
}

export function pause(downloads: readonly Download[]): void {
  attempt(ask(commands.pause(downloads.map((download) => download.id))));
}

export function resume(downloads: readonly Download[]): void {
  attempt(ask(commands.resume(downloads.map((download) => download.id))));
}

let undoLast: (() => void) | null = null;

export function undoLatest(): void {
  const undo = undoLast;
  undoLast = null;
  undo?.();
}

const offered = new Map<number, string>();

export function offerUndo(title: string, undo: () => void, description?: string): string {
  let notice = '';
  const once = () => {
    if (undoLast === once) undoLast = null;
    notices.close(notice);
    undo();
  };
  undoLast = once;
  notice = notices.add({
    title,
    description,
    timeout: UNDO_SHOWN,
    actionProps: { children: 'Undo', onClick: once },
    onClose: () => {
      if (undoLast === once) undoLast = null;
    },
  });
  return notice;
}

export function remove(downloads: readonly Download[], withFiles = false): void {
  const [first] = downloads;
  if (!first) return;
  const ids = downloads.map((download) => download.id);
  const what = downloads.length === 1 ? first.name : plural(downloads.length, 'download');
  const finished = downloads.some(({ status }) => status === 'completed' || status === 'seeding');
  attempt(
    ask(commands.remove(ids, withFiles)).then(() =>
      offerUndo(
        withFiles ? `Deleted ${what}` : `Removed ${what}`,
        () => attempt(ask(commands.restore(ids))),
        finished
          ? withFiles
            ? 'Finished files go to the trash.'
            : 'Finished files stay in their folder.'
          : undefined,
      ),
    ),
  );
}

interface Offer {
  title: string;
  description?: string;
  timeout: number;
  action: string;
  onAction: () => void;
}

function offer({ title, description, timeout, action, onAction }: Offer): void {
  const notice = notices.add({
    title,
    description,
    timeout,
    actionProps: {
      children: action,
      onClick: () => {
        notices.close(notice);
        onAction();
      },
    },
  });
}

function report(sorted: Sorted, title: (done: number) => string): void {
  const [problem, ...others] = sorted.problems;
  if (sorted.batch !== null && sorted.done > 0) {
    const { batch } = sorted;
    offered.set(
      batch,
      offerUndo(title(sorted.done), () => undoBatch(batch)),
    );
  }
  if (problem) {
    notices.add({
      title: others.length === 0 ? problem.text : `${others.length + 1} files were left alone`,
      description: problem.reason,
      type: 'problem',
    });
  }
}

export function undoBatch(batch: number): void {
  const notice = offered.get(batch);
  if (notice) notices.close(notice);
  offered.delete(batch);
  attempt(
    ask(commands.undo(batch)).then(({ done, problems }) => {
      const [problem] = problems;
      notices.add(
        problem
          ? {
              title:
                done > 0 ? `${count(done)} undone, ${count(problems.length)} not` : 'Not undone',
              description: `${problem.text}: ${problem.reason}`,
              type: 'problem',
            }
          : { title: 'Undone' },
      );
    }),
  );
}

function idsOf(downloads: readonly Download[]): number[] {
  return downloads.map((download) => download.id);
}

export function setCategory(downloads: readonly Download[], category: number | null): void {
  const { order, folder } = useDock.getState();
  const plan = order.categories.find((known) => known.id === category)?.plan;
  const movable = downloads.filter(({ status }) => status === 'completed');
  attempt(
    ask(commands.setCategory(idsOf(downloads), category)).then((sorted) => {
      report(sorted, (done) =>
        plan ? `${plural(done, 'download')} in ${plan.name}` : 'Taken out of the category',
      );
      if (!plan?.folder || movable.length === 0 || sorted.done === 0) return;
      const where = /^([/\\]|[a-z]:)/i.test(plan.folder) ? plan.folder : `${folder}/${plan.folder}`;
      const [first] = movable;
      if (movable.length === 1 && first?.directory === where) return;
      offer({
        title: movable.length === 1 ? 'Move the file too?' : `Move ${movable.length} files too?`,
        description: where,
        timeout: 12_000,
        action: 'Move',
        onAction: () =>
          attempt(
            ask(commands.moveToCategory(idsOf(movable))).then((moved) =>
              report(moved, (done) => `Moved ${plural(done, 'file')}`),
            ),
          ),
      });
    }),
  );
}

export function changeTags(
  downloads: readonly Download[],
  add: readonly string[],
  remove: readonly string[],
): void {
  attempt(ask(commands.changeTags(idsOf(downloads), [...add], [...remove])));
}

export function moveFiles(downloads: readonly Download[]): void {
  attempt(
    commands.chooseFolder().then(async (folder) => {
      if (!folder) return;
      const moved = await ask(commands.moveFiles(idsOf(downloads), folder));
      report(moved, (done) => `Moved ${plural(done, 'file')}`);
    }),
  );
}

export async function renameFile(download: Download, name: string): Promise<void> {
  report(await ask(commands.renameFile(download.id, name)), () => `Renamed to ${name}`);
}

export async function runRules(which: WhichRules): Promise<void> {
  report(await ask(commands.runRules(which)), (done) => `Sorted ${plural(done, 'download')}`);
}

export function downloadAgain(download: Download): void {
  attempt(
    ask(commands.details(download.id))
      .then(({ options }) =>
        ask(commands.setOptions(download.id, { ...options, again: true }, download.startAt)),
      )
      .then(() => ask(commands.resume([download.id]))),
  );
}

export function listenForNews(): () => void {
  return onNews((news) => {
    if (news.type === 'notice') {
      notices.add({ title: news.title, description: news.detail });
      return;
    }
    const { links } = news;
    const [first = ''] = links;
    offer({
      title: links.length === 1 ? 'Download the copied link?' : `Download ${links.length} links?`,
      description: links.length === 1 ? first : undefined,
      timeout: 15_000,
      action: 'Download',
      onAction: () => {
        const { settings, setAdding } = useDock.getState();
        const text = links.join('\n');
        if (settings?.askFolder) setAdding(text);
        else void addLinks(text);
      },
    });
  });
}

export function showInFolder(download: Download): void {
  attempt(ask(commands.showInFolder(download.id)));
}

export function setFavorite(download: Download, favorite: boolean): void {
  attempt(ask(commands.setFavorite(download.id, favorite)));
}

export function setPriority(downloads: readonly Download[], priority: Priority): void {
  attempt(ask(commands.setPriority(idsOf(downloads), priority)));
}

export function moveInQueue(downloads: readonly Download[], first: boolean): void {
  attempt(ask(commands.moveInQueue(idsOf(downloads), first)));
}

const HELD_FOR_BROWSER = 6000;

export function startsLater(download: Download): boolean {
  return (
    download.status === 'queued' &&
    download.startAt !== null &&
    download.startAt > Date.now() + HELD_FOR_BROWSER
  );
}

export function startNow(download: Download): void {
  attempt(
    ask(commands.details(download.id)).then(({ options }) =>
      ask(commands.setOptions(download.id, options, null)),
    ),
  );
}

export function skipSchedule(skip: boolean): void {
  attempt(ask(commands.skipSchedule(skip)));
}

export function copyLink(download: Download): void {
  attempt(
    navigator.clipboard.writeText(download.url).then(() => notices.add({ title: 'Link copied' })),
  );
}

const tried = new Set<number>();

export function triedLogin(download: Download): boolean {
  return tried.has(download.id);
}

let vaultNoted = false;

export function noteVault(kept: boolean): void {
  if (kept || vaultNoted) return;
  vaultNoted = true;
  notices.add({
    title: 'The password was not stored',
    description:
      'This computer’s password store is not available. ZDownloadDock knows the password until you close it.',
    type: 'problem',
  });
}

export async function logIn(
  download: Download,
  user: string,
  password: string,
  remember: boolean,
): Promise<boolean> {
  tried.add(download.id);
  const work = ask(commands.logIn(download.id, user, password, remember));
  attempt(work);
  return work.then(
    (kept) => {
      if (remember && password) noteVault(kept);
      return true;
    },
    () => false,
  );
}

export async function trustServer(download: Download): Promise<boolean> {
  const work = ask(commands.trustServer(download.id, download.failure?.detail ?? ''));
  attempt(work);
  return work.then(
    () => true,
    () => false,
  );
}

function tell(result: Added): { added: number; leftover: string } {
  const [refused] = result.rejected;
  if (refused) {
    notices.add({
      title:
        result.rejected.length === 1
          ? `Not added: ${refused.text}`
          : `${result.rejected.length} entries were not added`,
      description: refused.reason,
      type: 'problem',
    });
  } else if (result.downloads.length === 0 && result.alreadyThere.length > 0) {
    notices.add({ title: 'Already in your list' });
  }
  return {
    added: result.downloads.length,
    leftover: result.rejected.map((entry) => entry.text).join(' '),
  };
}

export async function addLinks(
  text: string,
  wishes = NO_WISHES,
): Promise<{ added: number; leftover: string }> {
  try {
    return tell(await ask(commands.addLinks(text, wishes)));
  } catch (error) {
    attempt(Promise.reject(error));
    return { added: 0, leftover: text };
  }
}

export async function addFound(
  files: readonly FoundFile[],
  folder: string | null,
  wishes = NO_WISHES,
): Promise<boolean> {
  try {
    const { downloads } = await ask(commands.addFound([...files], folder, wishes));
    if (downloads.length > 1)
      notices.add({ title: `${plural(downloads.length, 'download')} added` });
    return true;
  } catch (error) {
    attempt(Promise.reject(error));
    return false;
  }
}

export async function addTorrentFiles(files: readonly File[]): Promise<void> {
  for (const file of files) {
    attempt(
      file
        .arrayBuffer()
        .then((data) =>
          ask(commands.addTorrentFile(file.name, [...new Uint8Array(data)], NO_WISHES)),
        )
        .then(tell),
    );
  }
}

export async function offerPlugin(file: File): Promise<void> {
  try {
    const data = await file.arrayBuffer();
    const offer = await ask(commands.offerPlugin([...new Uint8Array(data)]));
    const { openSettings, setPluginOffer } = useDock.getState();
    openSettings('plugins');
    setPluginOffer(offer);
  } catch (error) {
    attempt(Promise.reject(error));
  }
}

export async function chooseTorrents(wishes = NO_WISHES): Promise<number> {
  try {
    return tell(await ask(commands.chooseTorrents(wishes))).added;
  } catch (error) {
    attempt(Promise.reject(error));
    return 0;
  }
}

export function needsAccess(download: Download): boolean {
  return ['login_needed', 'server_unknown', 'server_changed'].includes(
    download.failure?.kind ?? '',
  );
}

export function canPause(download: Download): boolean {
  return ['queued', 'connecting', 'active', 'seeding'].includes(download.status);
}

export function canResume(download: Download): boolean {
  return download.status === 'paused' || download.status === 'failed';
}

export function canExtract(download: Download): boolean {
  return (
    (download.status === 'completed' || download.status === 'seeding') &&
    (download.kind === 'torrent' || isArchive(download.name))
  );
}

export function extract(download: Download): void {
  attempt(ask(commands.extractDownload(download.id)));
}

export function actOnExtraction(extraction: Extraction, action: ExtractionAction): void {
  attempt(ask(commands.actOnExtraction(extraction.id, action)));
}

export function clearExtractions(): void {
  attempt(ask(commands.clearExtractions()));
}

export function showExtraction(extraction: Extraction): void {
  attempt(ask(commands.showExtraction(extraction.id)));
}

export function chooseArchives(): void {
  attempt(
    ask(commands.chooseArchives()).then(([refused, ...others]) => {
      if (!refused) return;
      notices.add({
        title:
          others.length === 0
            ? `Not extracted: ${refused.text}`
            : `${others.length + 1} files were not extracted`,
        description: refused.reason,
        type: 'problem',
      });
    }),
  );
}

export async function unlockArchive(
  extraction: Extraction,
  password: string,
  remember: boolean,
): Promise<boolean> {
  const work = ask(commands.unlockArchive(extraction.id, password, remember));
  attempt(work);
  return work.then(
    (kept) => {
      if (remember) noteVault(kept);
      return true;
    },
    () => false,
  );
}

export function copyText(text: string): void {
  attempt(navigator.clipboard.writeText(text).then(() => notices.add({ title: 'Copied' })));
}
