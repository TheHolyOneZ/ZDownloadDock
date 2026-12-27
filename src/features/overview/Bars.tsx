import { type CSSProperties, useMemo } from 'react';
import type { Finished } from '@/lib/bindings';
import { axis, bytes, plural } from '@/lib/format';
import { bucketsOf, type Period, sumBetween, ticksOf } from '@/lib/statistics';
import { Card } from '@/ui/Card';
import { HiddenTable } from '@/ui/Table';
import { Tip, useTip } from '@/ui/Tip';

const TITLES: Record<Period, string> = {
  week: 'Downloaded each day',
  month: 'Downloaded each day',
  year: 'Downloaded each month',
};

function Key({ mark, children }: { mark: string; children: string }) {
  return (
    <span className="flex items-center gap-1.5 text-xs text-muted">
      <span className={`rounded-full ${mark}`} />
      {children}
    </span>
  );
}

export function Bars({ files, period }: { files: readonly Finished[]; period: Period }) {
  const { bars, ticks, top, now } = useMemo(() => {
    const now = Date.now();
    const bars = bucketsOf(period).map((bucket) => ({
      ...bucket,
      now: sumBetween(files, bucket.start, bucket.end),
      before: sumBetween(files, bucket.beforeStart, bucket.beforeEnd),
    }));
    const ticks = ticksOf(
      Math.max(...bars.map((bar) => Math.max(bar.now.bytes, bar.before.bytes))),
    );
    return { bars, ticks, top: ticks.at(-1) ?? 0, now };
  }, [files, period]);
  const { tip, area } = useTip();
  const pointed = tip ? bars[Number(tip.mark)] : undefined;
  const height = (value: number) => (top > 0 ? (value / top) * 100 : 0);

  return (
    <Card
      title={TITLES[period]}
      order={6}
      className="flex flex-col"
      aside={
        <span className="flex gap-3.5">
          <Key mark="h-2 w-3.5 bg-shade-2">{`This ${period}`}</Key>
          <Key mark="h-[2px] w-3.5 bg-text">{`Last ${period}`}</Key>
        </span>
      }
    >
      <HiddenTable
        caption={TITLES[period]}
        head={['When', `This ${period}`, `Last ${period}`]}
        rows={bars.map((bar) => [bar.name, bytes(bar.now.bytes), bytes(bar.before.bytes)])}
      />
      <div aria-hidden="true" className="relative min-h-48 flex-1 pt-1.5 pb-6 pl-13" {...area}>
        <div className="relative h-full">
          {ticks.map((tick) => (
            <div
              key={tick}
              className="absolute inset-x-0 h-px bg-line"
              style={{ bottom: `${height(tick)}%` }}
            >
              <span className="figure absolute right-full mr-2.5 -translate-y-1/2 text-xs whitespace-nowrap text-faint">
                {axis(tick)}
              </span>
            </div>
          ))}
          <div key={period} className="absolute inset-0 grid auto-cols-fr grid-flow-col">
            {bars.map((bar, index) => {
              const current = now >= bar.start && now < bar.end;
              return (
                <div key={bar.start} data-mark={index} className="group relative">
                  <div
                    data-top={bar.now.bytes >= bar.before.bytes ? '' : undefined}
                    className={`grow-up absolute bottom-0 left-1/2 -ml-[min(0.875rem,36%)] w-[min(1.75rem,72%)] rounded-t-full transition-[height,background-color] duration-300 group-hover:bg-ink ${
                      current ? 'bg-ink' : 'bg-shade-2'
                    }`}
                    style={
                      {
                        height: bar.now.bytes > 0 ? `max(4px, ${height(bar.now.bytes)}%)` : 0,
                        '--order': index,
                      } as CSSProperties
                    }
                  />
                  {bar.before.bytes > 0 && (
                    <div
                      data-top={bar.before.bytes > bar.now.bytes ? '' : undefined}
                      className="cell-in absolute left-1/2 -ml-[min(1.0625rem,46%)] h-[2px] w-[min(2.125rem,92%)] rounded-full bg-text ring-2 ring-card"
                      style={
                        {
                          bottom: `max(0px, calc(${height(bar.before.bytes)}% - 1px))`,
                          '--order': index + 12,
                        } as CSSProperties
                      }
                    />
                  )}
                  <span
                    className={`figure absolute top-full left-1/2 mt-1.5 -translate-x-1/2 text-xs whitespace-nowrap ${
                      current ? 'font-semibold text-text' : 'text-faint'
                    }`}
                  >
                    {bar.label}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
        {tip && pointed && (
          <Tip place={tip}>
            <div className="font-semibold">{pointed.name}</div>
            <div className="figure text-muted">
              {bytes(pointed.now.bytes)} in {plural(pointed.now.files, 'file')}
            </div>
            <div className="figure text-muted">
              Last {period}: {bytes(pointed.before.bytes)}
            </div>
          </Tip>
        )}
      </div>
    </Card>
  );
}
