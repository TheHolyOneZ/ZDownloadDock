import { type CSSProperties, Fragment, useMemo } from 'react';
import type { Finished } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { bucketsOf, HOUR_CELLS, hoursOf, type Period } from '@/lib/statistics';
import { Card } from '@/ui/Card';
import { HiddenTable } from '@/ui/Table';
import { Tip, useTip } from '@/ui/Tip';

const DAYS = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const HOURS = 24 / HOUR_CELLS;
const CELLS = Array.from({ length: HOUR_CELLS }, (_, cell) => cell);
const clock = (cell: number) => `${String((cell * HOURS) % 24).padStart(2, '0')}:00`;

export function Hours({ files, period }: { files: readonly Finished[]; period: Period }) {
  const cells = useMemo(() => {
    const buckets = bucketsOf(period);
    const start = buckets[0]?.start ?? 0;
    const end = buckets.at(-1)?.end ?? 0;
    return hoursOf(files.filter((file) => file.at >= start && file.at < end));
  }, [files, period]);
  const highest = Math.max(1, ...cells.flat());
  const { tip, area } = useTip();
  const [day, cell] = (tip?.mark ?? '0-0').split('-').map(Number) as [number, number];

  return (
    <Card title="Busiest hours" order={7} className="flex flex-col">
      <HiddenTable
        caption="Finished files by weekday and time"
        head={['Day', ...CELLS.map(clock)]}
        rows={cells.map((row, index) => [DAYS[index] ?? '', ...row.map(String)])}
      />
      <div aria-hidden="true" className="relative" {...area}>
        <div
          key={period}
          className="grid grid-cols-[1.75rem_repeat(8,minmax(0,1fr))] items-center gap-[3px]"
        >
          {cells.map((row, dayIndex) => (
            <Fragment key={DAYS[dayIndex]}>
              <span className="text-xs text-faint">{DAYS[dayIndex]}</span>
              {row.map((amount, cellIndex) => (
                <span
                  key={clock(cellIndex)}
                  data-mark={`${dayIndex}-${cellIndex}`}
                  className="cell-in h-[1.3125rem] rounded-full transition-[background-color] duration-300 hover:outline-[1.5px] hover:outline-text"
                  style={
                    {
                      background:
                        amount === 0
                          ? 'var(--empty)'
                          : `color-mix(in oklab, var(--shade-2) ${Math.round((amount / highest) * 100)}%, var(--shade-5))`,
                      '--order': dayIndex + cellIndex,
                    } as CSSProperties
                  }
                />
              ))}
            </Fragment>
          ))}
          <span />
          {CELLS.map((index) => (
            <span key={index} className="figure text-center text-xs text-faint">
              {index % 2 === 0 ? clock(index).slice(0, 2) : ''}
            </span>
          ))}
        </div>
        {tip && (
          <Tip place={tip}>
            <div className="font-semibold">
              {DAYS[day]}, {clock(cell)} to {clock(cell + 1)}
            </div>
            <div className="figure text-muted">{plural(cells[day]?.[cell] ?? 0, 'file')}</div>
          </Tip>
        )}
      </div>
    </Card>
  );
}
