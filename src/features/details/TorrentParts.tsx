import { Check, Minus } from '@phosphor-icons/react';
import { useCallback, useEffect, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { Download, TorrentAction, TorrentDetails, TorrentFile } from '@/lib/bindings';
import { bytes, count, speed } from '@/lib/format';
import { Bar } from '@/ui/Bar';
import { Button } from '@/ui/Button';

export type TorrentView = 'info' | 'files' | 'peers' | 'trackers';

const LOOK_EVERY = 1500;
const USUAL = 4;
const PEERS_SHOWN = 60;

function useTorrent(id: number) {
  const [details, setDetails] = useState<TorrentDetails | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const look = useCallback(
    () =>
      ask(commands.torrentDetails(id)).then(
        (found) => {
          setDetails(found);
          setProblem(null);
        },
        (error: unknown) => setProblem(error instanceof Error ? error.message : String(error)),
      ),
    [id],
  );
  useEffect(() => {
    void look();
    const timer = setInterval(() => !document.hidden && void look(), LOOK_EVERY);
    return () => clearInterval(timer);
  }, [look]);
  const act = (work: Promise<unknown>) =>
    work.then(look, (error: unknown) =>
      setProblem(error instanceof Error ? error.message : String(error)),
    );
  return { details, problem, act };
}

function FileList({
  files,
  locked,
  onChoose,
}: {
  files: readonly TorrentFile[];
  locked: boolean;
  onChoose: (priorities: number[]) => void;
}) {
  const chosen = files.filter((file) => file.priority > 0);
  const all = chosen.length === files.length;
  const set = (change: (file: TorrentFile, index: number) => number) => onChoose(files.map(change));
  if (files.length === 0) {
    return <p className="text-muted">The file list arrives as soon as someone shares it.</p>;
  }
  return (
    <div className="grid gap-1">
      <div className="flex items-center justify-between gap-3 pb-1">
        <span className="figure text-muted">
          {count(chosen.length)} of {count(files.length)},{' '}
          {bytes(chosen.reduce((sum, file) => sum + file.size, 0))}
        </span>
        {!locked && files.length > 1 && !all && (
          <Button className="h-7.5!" onClick={() => set(() => USUAL)}>
            Take all
          </Button>
        )}
      </div>
      {files.map((file, index) => {
        const name = file.path.split(/[\\/]/).at(-1) ?? file.path;
        const taken = file.priority > 0;
        const last = taken && chosen.length === 1;
        return (
          <button
            key={file.path}
            type="button"
            aria-pressed={taken}
            aria-label={file.path}
            title={file.path}
            disabled={locked || last}
            onClick={() =>
              set((other, at) => (at === index ? (taken ? 0 : USUAL) : other.priority))
            }
            className="pressable grid grid-cols-[1.25rem_minmax(0,1fr)_auto] items-center gap-x-2.5 gap-y-1.5 rounded-inner px-2 py-2 text-left hover:bg-raised disabled:hover:bg-transparent"
          >
            <span
              className={`grid size-5 place-items-center rounded-[0.4rem] ${
                taken ? 'bg-ink text-on-ink' : 'bg-high text-muted'
              } ${locked ? 'opacity-50' : ''}`}
            >
              {taken ? <Check size={12} weight="bold" /> : <Minus size={12} />}
            </span>
            <span className={`truncate ${taken ? '' : 'text-muted'}`}>{name}</span>
            <span className="figure text-muted">{bytes(file.size)}</span>
            <span className="col-span-2 col-start-2">
              <Bar share={file.size > 0 ? file.done / file.size : 1} tone="bg-shade-2" />
            </span>
          </button>
        );
      })}
    </div>
  );
}

function PeerList({ details }: { details: TorrentDetails }) {
  if (details.peers.length === 0) {
    return <p className="text-muted">Nobody is connected right now.</p>;
  }
  return (
    <ul className="grid">
      {details.peers.slice(0, PEERS_SHOWN).map((peer) => (
        <li
          key={peer.address}
          className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-3 gap-y-0.5 border-t border-line py-2 first:border-0"
        >
          <span className="selectable figure truncate">{peer.address}</span>
          <span className="figure text-right">
            {[peer.down > 0 && speed(peer.down), peer.up > 0 && `↑ ${speed(peer.up)}`]
              .filter(Boolean)
              .join('  ')}
          </span>
          <span className="truncate text-muted">
            {[peer.client, peer.encrypted && 'encrypted'].filter(Boolean).join(', ')}
          </span>
          <span className="figure text-right text-muted">{Math.floor(peer.progress / 100)}%</span>
        </li>
      ))}
      {details.peers.length > PEERS_SHOWN && (
        <li className="pt-2 text-muted">And {count(details.peers.length - PEERS_SHOWN)} more.</li>
      )}
    </ul>
  );
}

function TrackerList({
  details,
  onAct,
}: {
  details: TorrentDetails;
  onAct: (action: TorrentAction) => void;
}) {
  return (
    <div className="grid gap-3">
      {details.trackers.length === 0 ? (
        <p className="text-muted">No tracker. Others are found through the network of peers.</p>
      ) : (
        <ul>
          {details.trackers.map((tracker) => (
            <li key={tracker.url} className="border-t border-line py-2 first:border-0">
              <div className="flex items-center gap-2.5">
                <span
                  className={`size-[7px] shrink-0 rounded-full ${
                    tracker.working ? 'bg-ink' : tracker.message ? 'bg-fail' : 'bg-shade-4'
                  }`}
                />
                <span className="selectable min-w-0 truncate" title={tracker.url}>
                  {tracker.url}
                </span>
              </div>
              <p className="pl-4.5 text-muted">
                {tracker.working
                  ? tracker.seeds === null
                    ? 'Working'
                    : `${count(tracker.seeds)} complete, ${count(tracker.peers ?? 0)} downloading`
                  : tracker.message || (tracker.tried ? 'Asked, no answer yet' : 'Not asked yet')}
              </p>
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-2">
        <Button onClick={() => onAct('ask_trackers')}>Ask again now</Button>
        <Button onClick={() => onAct('recheck')}>Check the files</Button>
      </div>
    </div>
  );
}

export function TorrentPart({ download, view }: { download: Download; view: TorrentView }) {
  const { details, problem, act } = useTorrent(download.id);
  return (
    <div className="grid gap-3">
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
      {details && view === 'files' && (
        <FileList
          files={details.files}
          locked={download.status === 'completed'}
          onChoose={(priorities) =>
            void act(ask(commands.chooseTorrentFiles(download.id, priorities)))
          }
        />
      )}
      {details && view === 'peers' && <PeerList details={details} />}
      {details && view === 'trackers' && (
        <TrackerList
          details={details}
          onAct={(action) => void act(ask(commands.torrentAction(download.id, action)))}
        />
      )}
    </div>
  );
}
