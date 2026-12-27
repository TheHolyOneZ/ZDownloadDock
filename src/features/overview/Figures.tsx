import { CaretDown, CaretUp } from '@phosphor-icons/react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { Finished, Space } from '@/lib/bindings';
import { bytes, count, plural, speed } from '@/lib/format';
import { bucketsOf, type Period, sameMomentBefore, sumBetween } from '@/lib/statistics';
import { useTraffic } from '@/lib/traffic';
import { Card } from '@/ui/Card';
import { Rolling } from '@/ui/Rolling';

const SPACE_EVERY = 30_000;
const PULSES = 32;
const PULSE_NUMBERS = Array.from({ length: PULSES }, (_, index) => index);
const UNIT = 'text-xl font-medium text-muted';

interface FigureProps {
  name: string;
  order: number;
  note: ReactNode;
  children: ReactNode;
  aside?: ReactNode;
}

function Figure({ name, order, note, children, aside }: FigureProps) {
  return (
    <Card label={name} order={order} className="flex items-end justify-between gap-4 py-4!">
      <div className="min-w-0 shrink-0 max-w-full">
        <h2 className="text-muted">{name}</h2>
        <p className="value mt-1 text-2xl whitespace-nowrap">{children}</p>
        <p className="mt-1 flex items-center gap-1.5 truncate text-xs text-muted">{note}</p>
      </div>
      {aside}
    </Card>
  );
}

function Change({ now, before, period }: { now: number; before: number; period: Period }) {
  if (before === 0) {
    return now === 0 ? 'Nothing yet' : `None by this time last ${period}`;
  }
  const change = Math.round(((now - before) / before) * 100);
  if (change === 0) return `Same as last ${period}`;
  const Arrow = change > 0 ? CaretUp : CaretDown;
  const amount = change > 999 ? `${count(now / before)} times` : `${Math.abs(change)}%`;
  return (
    <>
      <Arrow size={10} weight="fill" className="shrink-0 text-text" />
      <span className="sr-only">{change > 0 ? 'Up' : 'Down'}</span>
      {amount} on last {period}
    </>
  );
}

function Pulses() {
  const history = useTraffic((state) => state.history);
  const shown = history.slice(-PULSES);
  const highest = Math.max(1, ...shown);
  return (
    <span
      aria-hidden="true"
      className="flex h-11 min-w-0 items-end justify-end gap-[2px] overflow-hidden"
    >
      {PULSE_NUMBERS.map((index) => (
        <span
          key={index}
          className="flex h-full w-[3px] shrink-0 items-end overflow-hidden rounded-full"
        >
          <span
            className={`block h-full w-full rounded-full transition-transform duration-500 ease-linear ${
              index === PULSES - 1 ? 'bg-ink' : 'bg-shade-4'
            }`}
            style={{
              transform: `translateY(${100 - Math.max(7, ((shown[index] ?? 0) / highest) * 100)}%)`,
            }}
          />
        </span>
      ))}
    </span>
  );
}

function SpeedFigure({ order }: { order: number }) {
  const now = useTraffic((state) => state.speed);
  const connections = useTraffic((state) => state.connections);
  const up = useTraffic((state) => state.up);
  const best = useTraffic((state) => Math.max(...state.history));
  const note =
    connections > 0
      ? `${plural(connections, 'connection')}${up > 0 ? `, ↑ ${speed(up)}` : ''}`
      : best > 0
        ? `Up to ${speed(best)} just now`
        : 'Nothing is downloading';
  return (
    <Figure name="Download speed" order={order} note={note} aside={<Pulses />}>
      <Rolling value={now} show={speed} unitClass={UNIT} />
    </Figure>
  );
}

function SpaceFigure({ order, finished }: { order: number; finished: number }) {
  const [seen, setSeen] = useState<{ finished: number; space: Space | null } | null>(null);
  useEffect(() => {
    let current = true;
    const read = () => {
      ask(commands.space()).then(
        (space) => current && setSeen({ finished, space }),
        () => current && setSeen({ finished, space: null }),
      );
    };
    read();
    const timer = setInterval(() => !document.hidden && read(), SPACE_EVERY);
    return () => {
      current = false;
      clearInterval(timer);
    };
  }, [finished]);
  const space = seen?.space ?? null;
  const used = space && space.total > 0 ? 1 - space.free / space.total : null;
  return (
    <Figure
      name="Free space"
      order={order}
      note={
        space && used !== null
          ? `${Math.floor(used * 100)}% of ${bytes(space.total)} is used`
          : seen
            ? 'The folder cannot be read'
            : 'Reading the disk'
      }
    >
      {space ? (
        <Rolling value={space.free} show={bytes} unitClass={UNIT} />
      ) : seen ? (
        'Unknown'
      ) : (
        ' '
      )}
    </Figure>
  );
}

export function Figures({ files, period }: { files: readonly Finished[]; period: Period }) {
  const { now, before } = useMemo(() => {
    const buckets = bucketsOf(period);
    const first = buckets[0];
    const last = buckets.at(-1);
    const empty = { bytes: 0, files: 0 };
    if (!first || !last) return { now: empty, before: empty };
    return {
      now: sumBetween(files, first.start, last.end),
      before: sumBetween(files, first.beforeStart, sameMomentBefore(period)),
    };
  }, [files, period]);

  return (
    <div className="grid shrink-0 grid-cols-4 gap-3.5 max-[1080px]:grid-cols-2">
      <Figure
        name="Downloaded"
        order={1}
        note={<Change now={now.bytes} before={before.bytes} period={period} />}
      >
        <Rolling value={now.bytes} show={bytes} unitClass={UNIT} />
      </Figure>
      <Figure
        name="Finished files"
        order={2}
        note={<Change now={now.files} before={before.files} period={period} />}
      >
        <Rolling value={now.files} show={count} />
      </Figure>
      <SpeedFigure order={3} />
      <SpaceFigure order={4} finished={files.length} />
    </div>
  );
}
