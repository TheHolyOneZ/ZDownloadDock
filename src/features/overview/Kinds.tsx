import { type CSSProperties, useMemo } from 'react';
import type { Finished } from '@/lib/bindings';
import { bytes, percent } from '@/lib/format';
import { bucketsOf, type Period, type Share, sharesOf, sumBetween } from '@/lib/statistics';
import { Card } from '@/ui/Card';
import { Tip, useTip } from '@/ui/Tip';

const SHADES = ['bg-dot-1', 'bg-dot-2', 'bg-dot-3', 'bg-dot-4', 'bg-dot-5'];
const DOTS = Array.from({ length: 100 }, (_, index) => index);

function ownersOf(shares: readonly Share[]): (number | null)[] {
  const owners = shares.flatMap((share, index) => Array.from({ length: share.dots }, () => index));
  return DOTS.map((dot) => owners[dot] ?? null);
}

export function Kinds({ files, period }: { files: readonly Finished[]; period: Period }) {
  const shares = useMemo(() => {
    const buckets = bucketsOf(period);
    const start = buckets[0]?.start ?? 0;
    const end = buckets.at(-1)?.end ?? 0;
    return sumBetween(files, start, end).files === 0
      ? []
      : sharesOf(files.filter((file) => file.at >= start && file.at < end));
  }, [files, period]);
  const owners = useMemo(() => ownersOf(shares), [shares]);
  const { tip, area } = useTip();
  const pointed = tip ? shares[Number(tip.mark)] : undefined;

  return (
    <Card title="What you download" order={5} className="flex flex-col">
      <div className="relative" {...area}>
        <div
          key={period}
          aria-hidden="true"
          className="grid grid-cols-[repeat(20,minmax(0,1fr))] gap-[3px]"
        >
          {DOTS.map((dot) => {
            const owner = owners[dot] ?? null;
            return (
              <span
                key={dot}
                data-mark={owner === null ? undefined : owner}
                className={`dot-in aspect-square rounded-full transition-[background-color,opacity] duration-300 ${
                  owner === null ? 'bg-(--empty)' : SHADES[owner]
                } ${tip && owner !== Number(tip.mark) ? 'opacity-35' : ''}`}
                style={{ '--order': dot } as CSSProperties}
              />
            );
          })}
        </div>
        {tip && pointed && (
          <Tip place={tip}>
            <div className="font-semibold">{pointed.label}</div>
            <div className="figure text-muted">{bytes(pointed.bytes)}</div>
          </Tip>
        )}
      </div>
      {shares.length === 0 ? (
        <p className="mt-4 text-muted">Nothing finished this {period} yet.</p>
      ) : (
        <ul className="mt-4 grid gap-2">
          {shares.map((share, index) => (
            <li key={share.key} className="flex items-center gap-2.5">
              <span className={`size-2 shrink-0 rounded-[3px] ${SHADES[index]}`} />
              <span className="min-w-0 flex-1 truncate">{share.label}</span>
              <span className="figure text-muted">{bytes(share.bytes)}</span>
              <span className="value w-9 text-right">
                {share.share < 0.01 ? '<1%' : percent(share.share, 1)}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
