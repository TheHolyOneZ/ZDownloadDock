import { X } from '@phosphor-icons/react';
import { type CSSProperties, type ReactNode, useEffect, useState } from 'react';
import { advise, explain, explainSwarm, waitsForSchedule } from '@/features/downloads/words';
import {
  actOnExtraction,
  canExtract,
  downloadAgain,
  extract,
  needsAccess,
  showExtraction,
} from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Download, Details as DownloadDetails } from '@/lib/bindings';
import {
  adviseExtraction,
  contents,
  explainExtraction,
  extractionOf,
  isLocked,
  partComes,
} from '@/lib/extractions';
import { bytes, count, moment, percent, speed } from '@/lib/format';
import { nameOfKey } from '@/lib/networks';
import { useDock } from '@/lib/store';
import { useTraffic } from '@/lib/traffic';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { IconButton } from '@/ui/IconButton';
import { Segmented } from '@/ui/Segmented';
import { DetailsForm } from './DetailsForm';
import { OrderPart } from './OrderPart';
import { TorrentPart, type TorrentView } from './TorrentParts';

const KINDS = {
  http: 'Web',
  ftp: 'FTP',
  sftp: 'SFTP',
  torrent: 'Torrent',
  stream: 'Video stream',
} as const;

const CELLS = 200;
const SCALE = 10_000;
const CELL_NUMBERS = Array.from({ length: CELLS }, (_, cell) => cell);

function Pieces({ pieces }: { pieces: readonly (readonly [number, number])[] }) {
  const width = SCALE / CELLS;
  return (
    <div
      role="img"
      aria-label="Finished parts of the file"
      className="grid max-w-90 grid-cols-[repeat(20,minmax(0,1fr))] gap-[3px]"
    >
      {CELL_NUMBERS.map((cell) => {
        const from = cell * width;
        const covered = pieces.reduce(
          (sum, [start, end]) =>
            sum + Math.max(0, Math.min(end, from + width) - Math.max(start, from)),
          0,
        );
        const share = covered / width;
        return (
          <span
            key={cell}
            className="dot-in aspect-square rounded-full transition-[background-color] duration-400"
            style={
              {
                background:
                  share === 0
                    ? 'var(--empty)'
                    : `color-mix(in oklab, var(--ink) ${Math.round(25 + share * 75)}%, var(--empty))`,
                '--order': cell / 3,
              } as CSSProperties
            }
          />
        );
      })}
    </div>
  );
}

function Now({ download }: { download: Download }) {
  const swarm = useTraffic((state) => state.flows.get(download.id)?.swarm ?? null);
  const gate = useDock((state) => state.gate);
  return (
    <p className={download.failure ? 'text-fail' : 'text-muted'}>
      {(swarm && explainSwarm(swarm)) || waitsForSchedule(download, gate) || explain(download)}
    </p>
  );
}

function Unpacking({ download }: { download: Download }) {
  const extraction = useDock((state) => extractionOf(state.unpacking, download));
  const comes = useDock(
    (state) => extraction !== undefined && partComes(extraction, state.downloads),
  );
  const setUnlocking = useDock((state) => state.setUnlocking);
  if (!extraction) {
    if (!canExtract(download)) return null;
    return (
      <Button className="w-fit" onClick={() => extract(download)}>
        {download.kind === 'torrent' ? 'Extract its archives' : 'Extract'}
      </Button>
    );
  }
  const { state, problem } = extraction;
  const missing = state === 'waiting' && problem;
  const again = state === 'failed' || state === 'stopped' || (missing && !comes);
  return (
    <div className="grid gap-2.5">
      <div>
        <p className={state === 'failed' ? 'text-fail' : ''}>
          {state === 'done'
            ? `Extracted: ${contents(extraction)}`
            : missing
              ? `${comes ? 'Waiting for' : 'Missing:'} ${problem.detail}`
              : explainExtraction(extraction)}
        </p>
        {state === 'failed' && (
          <p className="selectable text-muted [overflow-wrap:anywhere]">
            {adviseExtraction(extraction)}
          </p>
        )}
      </div>
      <div className="flex flex-wrap gap-2">
        {isLocked(extraction) ? (
          <Button tone="main" onClick={() => setUnlocking(extraction.id)}>
            Enter password
          </Button>
        ) : (
          again &&
          problem?.kind !== 'dangerous' && (
            <Button
              onClick={() =>
                actOnExtraction(
                  extraction,
                  problem?.kind === 'suspicious' ? 'start_anyway' : 'start',
                )
              }
            >
              {problem?.kind === 'suspicious'
                ? 'Extract anyway'
                : state === 'stopped'
                  ? 'Extract'
                  : 'Try again'}
            </Button>
          )
        )}
        {state === 'done' && (
          <Button onClick={() => showExtraction(extraction)}>Show the files</Button>
        )}
        {state === 'running' && (
          <Button onClick={() => actOnExtraction(extraction, 'stop')}>Stop</Button>
        )}
      </div>
    </div>
  );
}

function LongFact({ name, children }: { name: string; children: string }) {
  return (
    <div className="mb-1 grid gap-0.5">
      <dt className="text-muted">{name}</dt>
      <dd className="selectable [overflow-wrap:anywhere]">{children}</dd>
    </div>
  );
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-3">
      <dt className="text-muted">{name}</dt>
      <dd className="selectable break-words">{children}</dd>
    </div>
  );
}

function Facts({ download, details }: { download: Download; details: DownloadDetails | null }) {
  const flow = useTraffic((state) => state.flows.get(download.id));
  const { networks } = useDock((state) => state.networks);
  const pieces = flow?.pieces ?? details?.pieces ?? [];
  const carried = flow?.shares.filter(([, amount]) => amount > 0) ?? [];
  const done = flow?.doneBytes ?? download.doneBytes;
  const total = download.totalBytes;
  return (
    <>
      {download.status !== 'completed' && total !== null && done > 0 && (
        <div className="grid gap-3">
          <div className="figure flex items-baseline justify-between">
            <span className="value text-3xl">{percent(done, total)}</span>
            <span className="text-muted">
              {bytes(done)} of {bytes(total)}
            </span>
          </div>
          {pieces.length > 0 && <Pieces pieces={pieces} />}
        </div>
      )}
      <dl className="grid gap-1.5">
        {flow && download.status === 'active' && <Fact name="Speed">{speed(flow.speed)}</Fact>}
        {flow && !flow.swarm && download.status === 'active' && (
          <Fact name="Connections">{flow.connections}</Fact>
        )}
        {flow?.swarm && (
          <>
            <Fact name="Others">
              {`${count(flow.swarm.peers)} connected, ${count(flow.swarm.seeds)} complete`}
            </Fact>
            <Fact name="Uploaded">
              {`${bytes(flow.swarm.uploaded)}${total ? `, ratio ${(flow.swarm.uploaded / total).toFixed(2)}` : ''}`}
            </Fact>
            {flow.swarm.up > 0 && <Fact name="Upload speed">{speed(flow.swarm.up)}</Fact>}
          </>
        )}
        {carried.length > 1 &&
          carried.map(([key, amount]) => (
            <Fact key={key} name={nameOfKey(key, networks)}>
              {bytes(amount)}
            </Fact>
          ))}
        {total !== null && download.status === 'completed' && (
          <Fact name="Size">{bytes(total)}</Fact>
        )}
        <LongFact name={`${KINDS[download.kind]} link`}>{download.url}</LongFact>
        <LongFact name="Folder">{download.directory}</LongFact>
        <Fact name="Added">{moment(download.createdAt)}</Fact>
        {download.startedAt !== null && <Fact name="Started">{moment(download.startedAt)}</Fact>}
        {download.finishedAt !== null && (
          <Fact name={download.status === 'failed' ? 'Failed' : 'Finished'}>
            {moment(download.finishedAt)}
          </Fact>
        )}
        {details?.resumable === false && download.status !== 'completed' && (
          <Fact name="Resuming">This server cannot continue a stopped download.</Fact>
        )}
      </dl>
    </>
  );
}

const TORRENT_VIEWS: readonly { value: TorrentView; label: string }[] = [
  { value: 'info', label: 'Info' },
  { value: 'files', label: 'Files' },
  { value: 'peers', label: 'Peers' },
  { value: 'trackers', label: 'Trackers' },
];

function Panel({ download }: { download: Download }) {
  const showDetails = useDock((state) => state.showDetails);
  const setAsking = useDock((state) => state.setAsking);
  const [loaded, setLoaded] = useState<{ stamp: string; details: DownloadDetails } | null>(null);
  const details = loaded?.details ?? null;
  const [problem, setProblem] = useState<string | null>(null);
  const [view, setView] = useState<TorrentView>('info');
  const { id, status, failure, category, directory, name } = download;
  const stamp = [status, category, directory, name].join('|');

  useEffect(() => {
    let current = true;
    ask(commands.details(id)).then(
      (found) => {
        if (!current) return;
        setLoaded({ stamp, details: found });
        setProblem(null);
      },
      (error: unknown) => current && setProblem(String(error)),
    );
    return () => {
      current = false;
    };
  }, [id, stamp]);

  return (
    <Card
      label={`Details of ${download.name}`}
      className="slide-in flex w-80 shrink-0 flex-col overflow-hidden p-0! max-[960px]:w-auto max-[960px]:flex-1"
    >
      <div className="flex items-start gap-3 pt-4.5 pr-3 pb-2 pl-5">
        <h2 className="selectable min-w-0 flex-1 text-lg font-semibold break-words">
          {download.name}
        </h2>
        <IconButton
          label="Close details"
          icon={<X size={15} />}
          onClick={() => showDetails(false)}
          className="-mt-1.5"
        />
      </div>
      <div className="scroll-area grid flex-1 content-start gap-5 overflow-y-auto px-5 pt-1 pb-5">
        <div className="grid gap-2.5">
          <Now download={download} />
          {failure && <p className="selectable text-muted">{advise(failure)}</p>}
          {needsAccess(download) && (
            <Button tone="main" className="w-fit" onClick={() => setAsking(id)}>
              {failure?.kind === 'login_needed' ? 'Log in' : 'Check the server'}
            </Button>
          )}
          {failure?.kind === 'duplicate' && (
            <Button className="w-fit" onClick={() => downloadAgain(download)}>
              Download anyway
            </Button>
          )}
          {(status === 'completed' || status === 'seeding') && <Unpacking download={download} />}
        </div>
        {download.kind === 'torrent' && (
          <Segmented label="Torrent" value={view} options={TORRENT_VIEWS} onChange={setView} />
        )}
        {download.kind === 'torrent' && view !== 'info' && (
          <TorrentPart download={download} view={view} />
        )}
        {view === 'info' && <Facts download={download} details={details} />}
        {problem && (
          <p role="alert" className="text-sm text-fail">
            {problem}
          </p>
        )}
        {view === 'info' && (
          <OrderPart key={`order ${id}`} download={download} activity={details?.activity ?? []} />
        )}
        {details && view === 'info' && status !== 'completed' && (
          <DetailsForm
            key={id}
            download={download}
            details={details}
            onSaved={(saved) => setLoaded({ stamp, details: saved })}
          />
        )}
      </div>
    </Card>
  );
}

export function Details() {
  const open = useDock((state) => state.detailsOpen);
  const download = useDock((state) => state.downloads.find((item) => item.id === state.selected));
  return open && download ? <Panel download={download} /> : null;
}
