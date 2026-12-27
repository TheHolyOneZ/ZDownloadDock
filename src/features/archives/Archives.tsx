import { FolderOpen, Plus } from '@phosphor-icons/react';
import { useMemo } from 'react';
import { useSettings } from '@/features/settings/useSettings';
import { chooseArchives, clearExtractions } from '@/lib/actions';
import { byUrgency, needsYou, shareOf } from '@/lib/extractions';
import { count, plural } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { DotArrow } from '@/ui/DotArrow';
import { Toggle } from '@/ui/Toggle';
import { Extracted } from './Extracted';
import { OpenArchive } from './OpenArchive';

export function ArchiveHeadline() {
  const extractions = useDock((state) => state.extractions);
  const downloads = useDock((state) => state.downloads);
  const running = extractions.filter(({ state }) => state === 'running');
  const queued = extractions.filter(({ state }) => state === 'queued').length;
  const asking = extractions.filter((extraction) => needsYou(extraction, downloads)).length;
  const [first] = running;
  const share = first && shareOf(first);
  const words = [
    running.length === 0 && asking === 0 && queued === 0 && 'Nothing is being extracted',
    running.length === 1 && first && `Extracting ${first.name}${share ? `, ${share}` : ''}`,
    running.length > 1 && `Extracting ${running.length} archives`,
    queued > 0 && `${count(queued)} waiting`,
    asking > 0 && `${plural(asking, 'archive')} ${asking === 1 ? 'needs' : 'need'} you`,
  ];
  return <span className="figure truncate">{words.filter(Boolean).join(', ')}</span>;
}

function Automatic() {
  const { settings, change, problem } = useSettings();
  const openSettings = useDock((state) => state.openSettings);
  if (!settings) return null;
  const { archives } = settings;
  return (
    <Card label="Automatic extraction" order={1} className="shrink-0">
      <Toggle
        label="Extract finished downloads by themselves"
        hint={
          archives.removeAfter
            ? 'Archives that came in several parts wait until all parts are there. Afterwards the archive is deleted.'
            : 'Archives that came in several parts wait until all parts are there. The archive itself stays.'
        }
        checked={archives.automatic}
        onChange={(automatic) => change({ archives: { ...archives, automatic } })}
      />
      <div className="mt-4 flex items-center gap-2.5 border-t border-line pt-4">
        <FolderOpen size={17} className="shrink-0 text-muted" />
        <p className="min-w-0 flex-1 truncate text-muted" title={archives.place ?? undefined}>
          {archives.place ?? 'Files go next to their archive'}
        </p>
        <Button onClick={() => openSettings('archives')}>Folder and passwords</Button>
      </div>
      {problem && (
        <p role="alert" className="mt-3 text-fail">
          {problem}
        </p>
      )}
    </Card>
  );
}

export function Archives() {
  const extractions = useDock((state) => state.extractions);
  const open = useMemo(
    () => extractions.filter(({ state }) => state !== 'done').toSorted(byUrgency),
    [extractions],
  );
  const done = useMemo(
    () =>
      extractions
        .filter(({ state }) => state === 'done')
        .toSorted((a, b) => (b.finishedAt ?? 0) - (a.finishedAt ?? 0) || b.id - a.id),
    [extractions],
  );

  return (
    <div className="scroll-area flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto pr-4 pb-4 pl-1.5">
      <Automatic />
      <Card
        table
        title="Now"
        order={2}
        className={`flex shrink-0 flex-col ${done.length === 0 ? 'flex-1' : ''}`}
        aside={
          <Button className="-my-2" onClick={chooseArchives}>
            <Plus size={13} weight="bold" />
            Extract a file
          </Button>
        }
      >
        {open.length > 0 ? (
          <ul>
            {open.map((extraction) => (
              <OpenArchive key={extraction.id} extraction={extraction} />
            ))}
          </ul>
        ) : done.length > 0 ? (
          <p className="px-3 pb-2.5 text-muted">Everything is extracted.</p>
        ) : (
          <div className="rise grid flex-1 place-content-center justify-items-center gap-1.5 p-8 text-center">
            <DotArrow size={9} />
            <h3 className="mt-3 text-xl font-medium">No archives yet</h3>
            <p className="max-w-[52ch] text-muted">
              Right-click a finished download to extract it, or choose a file from your disk. ZIP,
              RAR, 7z and TAR work, also with a password or in several parts.
            </p>
          </div>
        )}
      </Card>
      {done.length > 0 && <Extracted done={done} onClear={clearExtractions} />}
    </div>
  );
}
