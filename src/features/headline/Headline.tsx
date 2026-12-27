import { skipSchedule } from '@/lib/actions';
import { count, remaining } from '@/lib/format';
import { opening } from '@/lib/gate';
import { belongs, useDock } from '@/lib/store';
import { useTraffic } from '@/lib/traffic';

function Act({ children, onClick }: { children: string; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="pressable pointer-events-auto shrink-0 rounded-full px-1.5 font-medium text-text underline decoration-shade-4 underline-offset-3 hover:decoration-text"
    >
      {children}
    </button>
  );
}

export function useRunning(): string {
  const running = useDock(
    (state) => state.downloads.filter((download) => belongs(download, 'active')).length,
  );
  const seeding = useDock(
    (state) => state.downloads.filter((download) => download.status === 'seeding').length,
  );
  const unpacking = useDock(
    (state) => state.extractions.filter((extraction) => extraction.state === 'running').length,
  );
  const speed = useTraffic((state) => state.speed);
  const left = useDock((state) =>
    state.downloads.reduce(
      (sum, download) =>
        belongs(download, 'active') && download.totalBytes !== null
          ? sum + download.totalBytes
          : sum,
      0,
    ),
  );
  const done = useTraffic((state) =>
    [...state.flows.values()].reduce((sum, flow) => sum + flow.doneBytes, 0),
  );
  const more = [
    unpacking > 0 && `, ${count(unpacking)} extracting`,
    seeding > 0 && running === 0 && `, ${count(seeding)} seeding`,
  ]
    .filter(Boolean)
    .join('');
  if (running === 0) return `Nothing is downloading${more}`;
  const time = speed > 0 && left > done ? remaining((left - done) / speed) : '';
  return `${count(running)} downloading${time ? `, ${time}` : ''}${more}`;
}

export function Headline() {
  const gate = useDock((state) => state.gate);
  const running = useRunning();
  const until = opening(gate);
  if (gate.state === 'closed') {
    return (
      <>
        <span className="truncate">
          {until ? `Waiting until ${until}` : 'Waiting, because no day is allowed'}
        </span>
        <Act onClick={() => skipSchedule(true)}>Download now</Act>
      </>
    );
  }
  if (gate.state === 'slow') {
    return (
      <>
        <span className="truncate">
          {running}, slowed down{until ? ` until ${until}` : ''}
        </span>
        <Act onClick={() => skipSchedule(true)}>Full speed now</Act>
      </>
    );
  }
  if (gate.state === 'skipped') {
    return (
      <>
        <span className="truncate">{running}</span>
        <Act onClick={() => skipSchedule(false)}>Follow the schedule</Act>
      </>
    );
  }
  return <span className="truncate">{running}</span>;
}
