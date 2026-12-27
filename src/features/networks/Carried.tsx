import { useMemo } from 'react';
import type { Network } from '@/lib/bindings';
import { bytes, speed } from '@/lib/format';
import { networkName } from '@/lib/networks';
import { LANE_TRAIL, SAMPLE_SECONDS, useTraffic } from '@/lib/traffic';
import { Card } from '@/ui/Card';
import { Tip, useTip } from '@/ui/Tip';

const SHADES = ['bg-dot-1', 'bg-dot-3', 'bg-dot-2', 'bg-dot-4', 'bg-dot-5'];
const COLUMNS = Array.from({ length: LANE_TRAIL }, (_, index) => index);

export function shadeOf(key: string, networks: readonly Network[]): string {
  const at = networks.findIndex((network) => network.key === key);
  return SHADES[Math.max(0, at) % SHADES.length] ?? 'bg-dot-1';
}

export function Carried({ networks }: { networks: readonly Network[] }) {
  const trail = useTraffic((state) => state.laneTrail);
  const lanes = useTraffic((state) => state.lanes);
  const used = networks.filter(
    (network) =>
      (lanes.get(network.key)?.received ?? 0) > 0 ||
      trail.some((sample) => (sample.get(network.key) ?? 0) > 0),
  );
  const highest = useMemo(
    () => Math.max(1, ...trail.map((sample) => [...sample.values()].reduce((a, b) => a + b, 0))),
    [trail],
  );
  const total = used.reduce((sum, network) => sum + (lanes.get(network.key)?.received ?? 0), 0);
  const { tip, area } = useTip();
  const pointed = tip ? trail[Number(tip.mark)] : undefined;

  return (
    <Card title="Who carries the traffic" order={2} className="flex flex-col">
      <div className="relative" {...area}>
        <div aria-hidden="true" className="flex h-32 items-end gap-[2px]">
          {COLUMNS.map((column) => (
            <div
              key={column}
              data-mark={column}
              className="flex h-full min-w-0 flex-1 flex-col justify-end gap-[2px] overflow-hidden rounded-full"
            >
              {used.toReversed().map((network) => {
                const value = trail[column]?.get(network.key) ?? 0;
                return (
                  <span
                    key={network.key}
                    className={`w-full shrink-0 rounded-full transition-[height] duration-500 ease-linear ${shadeOf(network.key, networks)}`}
                    style={{ height: value > 0 ? `${Math.max(2, (value / highest) * 94)}%` : 0 }}
                  />
                );
              })}
              {(trail[column]?.size ?? 0) === 0 ||
              [...(trail[column]?.values() ?? [])].every((value) => value === 0) ? (
                <span className="h-[3px] w-full shrink-0 rounded-full bg-(--empty)" />
              ) : null}
            </div>
          ))}
        </div>
        {tip && pointed && (
          <Tip place={tip}>
            <div className="font-semibold">
              {Math.round((LANE_TRAIL - 1 - Number(tip.mark)) * SAMPLE_SECONDS)} s ago
            </div>
            {used.map((network) => (
              <div key={network.key} className="figure text-muted">
                {networkName(network, networks)}: {speed(pointed.get(network.key) ?? 0)}
              </div>
            ))}
          </Tip>
        )}
      </div>
      {used.length === 0 ? (
        <p className="mt-4 text-muted">Start a download to see which network it uses.</p>
      ) : (
        <ul className="mt-4 flex flex-wrap gap-x-7 gap-y-2">
          {used.map((network) => {
            const received = lanes.get(network.key)?.received ?? 0;
            return (
              <li key={network.key} className="flex items-center gap-2.5">
                <span
                  className={`size-2 shrink-0 rounded-[3px] ${shadeOf(network.key, networks)}`}
                />
                <span>{networkName(network, networks)}</span>
                <span className="figure text-muted">{bytes(received)}</span>
                <span className="value">
                  {total > 0 ? `${Math.round((received / total) * 100)}%` : ''}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}
