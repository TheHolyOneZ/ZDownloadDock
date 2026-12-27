import {
  ArrowClockwise,
  CaretDoubleDown,
  CaretDoubleUp,
  CaretUp,
  DownloadSimple,
  FolderOpen,
  FolderSimple,
  Key,
  Pause,
  Play,
  ShieldWarning,
  Star,
} from '@phosphor-icons/react';
import { type ReactNode, useState } from 'react';
import { canPause, downloadAgain, needsAccess, pause, resume, showInFolder } from '@/lib/actions';
import type { Download, ExtractionState, Flow, Status } from '@/lib/bindings';
import { explainExtraction, extractionOf, isLocked } from '@/lib/extractions';
import { bytes, host, percent, remaining, speed } from '@/lib/format';
import { useMoments } from '@/lib/moments';
import { NEWEST, type Sort, type SortKey, useDock } from '@/lib/store';
import { useTraffic } from '@/lib/traffic';
import { Bar } from '@/ui/Bar';
import { IconButton } from '@/ui/IconButton';
import { Marks } from './Marks';
import { explain, explainSwarm, waitsForSchedule } from './words';

export const COLUMNS =
  'grid items-center gap-5 px-3 grid-cols-[minmax(0,2.1fr)_minmax(0,0.9fr)_4.5rem_5rem_minmax(7rem,1.35fr)_minmax(0,1.6fr)_4.25rem] @max-[58rem]:grid-cols-[minmax(0,1.9fr)_4.5rem_5rem_minmax(6rem,1fr)_minmax(0,1.4fr)_4.25rem] @max-[46rem]:grid-cols-[minmax(0,1.6fr)_4.5rem_minmax(6rem,0.8fr)_minmax(0,1.3fr)_4.25rem] @max-[46rem]:gap-4';

const FROM = '@max-[58rem]:hidden';
const SPEED = '@max-[46rem]:hidden';

const DOTS: Record<Status, string> = {
  queued: 'bg-shade-4',
  connecting: 'live-dot bg-ink',
  active: 'live-dot bg-ink',
  paused: 'bg-shade-4',
  verifying: 'live-dot bg-ink',
  seeding: 'live-dot bg-ink',
  completed: 'bg-shade-2',
  failed: 'bg-fail',
};

const UNPACK_DOTS: Record<ExtractionState, string> = {
  waiting: 'bg-shade-4',
  queued: 'bg-shade-4',
  running: 'live-dot bg-ink',
  done: 'bg-shade-2',
  failed: 'bg-fail',
  stopped: 'bg-shade-2',
};

const BARS: Record<Status, string> = {
  queued: 'bg-shade-4',
  connecting: 'bg-ink',
  active: 'bg-ink',
  paused: 'bg-shade-3',
  verifying: 'bg-ink',
  seeding: 'bg-ink',
  completed: 'bg-shade-2',
  failed: 'bg-shade-4',
};

export function ColumnNames() {
  return (
    <div aria-hidden="true" className={`${COLUMNS} h-8 shrink-0 text-xs text-faint`}>
      <span>Name</span>
      <span className={FROM}>From</span>
      <span className="text-right">Size</span>
      <span className={`text-right ${SPEED}`}>Speed</span>
      <span>Progress</span>
      <span>Status</span>
    </div>
  );
}

function SortBy({
  by,
  children,
  className = '',
}: {
  by: SortKey;
  children: string;
  className?: string;
}) {
  const sort = useDock((state) => state.sort);
  const setSort = useDock((state) => state.setSort);
  const on = sort.by === by;
  const next: Sort = !on ? { by, down: false } : sort.down ? NEWEST : { by, down: true };
  return (
    <button
      type="button"
      aria-label={`Sort by ${children.toLowerCase()}`}
      aria-pressed={on}
      onClick={() => setSort(next)}
      className={`-mx-2 flex h-6.5 items-center gap-1 rounded-full px-2 hover:bg-raised hover:text-text ${on ? 'text-text' : ''} ${className}`}
    >
      {children}
      {on && (
        <CaretUp
          size={9}
          weight="bold"
          className={`transition-transform duration-200 ${sort.down ? 'rotate-180' : ''}`}
        />
      )}
    </button>
  );
}

export function SortableColumns() {
  return (
    <div className={`${COLUMNS} h-8 shrink-0 text-xs text-faint`}>
      <SortBy by="name" className="justify-self-start">
        Name
      </SortBy>
      <SortBy by="site" className={`justify-self-start ${FROM}`}>
        From
      </SortBy>
      <SortBy by="size" className="justify-self-end">
        Size
      </SortBy>
      <span className={`text-right ${SPEED}`}>Speed</span>
      <SortBy by="progress" className="justify-self-start">
        Progress
      </SortBy>
      <SortBy by="status" className="justify-self-start">
        Status
      </SortBy>
    </div>
  );
}

export function MainAction({ download }: { download: Download }) {
  const extraction = useDock((state) => extractionOf(state.unpacking, download));
  if (extraction && isLocked(extraction)) {
    return (
      <IconButton
        label="Enter the password"
        icon={<Key size={17} />}
        onClick={() => useDock.getState().setUnlocking(extraction.id)}
        className="text-text!"
      />
    );
  }
  if (download.status === 'completed' || download.status === 'seeding') {
    return (
      <IconButton
        label="Show in folder"
        icon={<FolderOpen size={17} />}
        onClick={() => showInFolder(download)}
      />
    );
  }
  if (canPause(download)) {
    return (
      <IconButton
        label="Pause"
        icon={<Pause size={15} weight="fill" />}
        onClick={() => pause([download])}
      />
    );
  }
  if (download.asksPlace && download.status === 'paused') {
    return (
      <IconButton
        label="Choose where to save it"
        icon={<FolderSimple size={17} />}
        onClick={() => useDock.getState().setPlacing([download.id])}
        className="text-text!"
      />
    );
  }
  if (needsAccess(download)) {
    const login = download.failure?.kind === 'login_needed';
    return (
      <IconButton
        label={login ? 'Log in' : 'Check the server'}
        icon={login ? <Key size={17} /> : <ShieldWarning size={17} />}
        onClick={() => useDock.getState().setAsking(download.id)}
        className="text-text!"
      />
    );
  }
  if (download.failure?.kind === 'duplicate') {
    return (
      <IconButton
        label="Download anyway"
        icon={<DownloadSimple size={17} />}
        onClick={() => downloadAgain(download)}
      />
    );
  }
  const failed = download.status === 'failed';
  return (
    <IconButton
      label={failed ? 'Try again' : 'Resume'}
      icon={failed ? <ArrowClockwise size={16} /> : <Play size={15} weight="fill" />}
      onClick={() => resume([download])}
    />
  );
}

function timeLeft(download: Download, flow: Flow | undefined): string {
  if (download.status !== 'active' || !flow || flow.speed <= 0 || !download.totalBytes) return '';
  return remaining((download.totalBytes - flow.doneBytes) / flow.speed);
}

interface CellsProps {
  download: Download;
  name: ReactNode;
  more?: ReactNode;
}

export function Cells({ download, name, more }: CellsProps) {
  const flow = useTraffic((state) => state.flows.get(download.id));
  const fresh = useMoments((state) => state.finished.has(download.id));
  const extraction = useDock((state) => extractionOf(state.unpacking, download));
  const gate = useDock((state) => state.gate);
  const { status, totalBytes } = download;
  const told = extraction && extraction.state !== 'stopped' ? extraction : undefined;
  const [born] = useState(status);
  const done = flow?.doneBytes ?? download.doneBytes;
  const finished = status === 'completed' || status === 'seeding';
  const waiting = status === 'queued' || status === 'paused';
  const moving = status === 'active' && flow !== undefined && flow.speed > 0;
  const share = finished ? 1 : totalBytes ? done / totalBytes : null;
  const words = told
    ? explainExtraction(told)
    : (flow?.swarm && explainSwarm(flow.swarm)) ||
      waitsForSchedule(download, gate) ||
      explain(download);
  const seeding = status === 'seeding';

  return (
    <>
      <div className="flex min-w-0 items-center gap-2">
        {name}
        <Marks download={download} />
        {waiting && download.priority !== 'normal' && (
          <span className="shrink-0 text-muted" title={`Priority ${download.priority}`}>
            {download.priority === 'high' ? (
              <CaretDoubleUp size={12} />
            ) : (
              <CaretDoubleDown size={12} />
            )}
          </span>
        )}
        {download.favorite && (
          <Star size={12} weight="fill" className="shrink-0 text-muted" aria-label="Favorite" />
        )}
      </div>
      <span className={`truncate text-muted ${FROM}`}>{host(download.url)}</span>
      <span className={`figure text-right ${totalBytes === null ? 'text-muted' : ''}`}>
        {totalBytes !== null ? bytes(totalBytes) : done > 0 ? bytes(done) : 'Unknown'}
      </span>
      <span className={`figure text-right ${SPEED}`}>
        {moving ? speed(flow.speed) : seeding && flow?.swarm?.up ? `↑ ${speed(flow.swarm.up)}` : ''}
      </span>
      <span className="flex items-center gap-3">
        <Bar share={share} tone={BARS[status]} moving={status === 'active' || fresh} />
        <span className="figure w-9 shrink-0 text-right">
          {finished ? '100%' : percent(done, totalBytes)}
        </span>
      </span>
      <span
        key={status}
        className={`flex min-w-0 items-center gap-2.5 ${status === born ? '' : 'flip flex!'}`}
        title={download.failure?.detail ?? told?.problem?.detail ?? words}
      >
        <span
          className={`size-[7px] shrink-0 rounded-full ${told ? UNPACK_DOTS[told.state] : DOTS[status]} ${fresh ? 'pop-in' : ''}`}
        />
        <span className="figure truncate">{timeLeft(download, flow) || words}</span>
      </span>
      <span className="relative z-1 flex justify-end">
        <MainAction download={download} />
        {more}
      </span>
    </>
  );
}
