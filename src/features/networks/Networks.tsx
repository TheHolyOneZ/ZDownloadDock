import { useSettings } from '@/features/settings/useSettings';
import type { NetworkRule } from '@/lib/bindings';
import { moment, speed } from '@/lib/format';
import { nameOfKey, networkName } from '@/lib/networks';
import { useDock } from '@/lib/store';
import { useTraffic } from '@/lib/traffic';
import { Card } from '@/ui/Card';
import { Toggle } from '@/ui/Toggle';
import { Carried } from './Carried';
import { NetworkCard } from './NetworkCard';
import { WifiCard } from './WifiCard';

const NOTES_SHOWN = 6;

function useNetworkWords(): string {
  const { networks } = useDock((state) => state.networks);
  const several = useDock((state) => state.settings?.networks.several ?? false);
  const total = useTraffic((state) => state.speed);
  const lanes = useTraffic((state) => state.lanes);
  const ready = networks.filter((network) => network.state === 'ready');
  if (ready.length === 0) return 'No network is connected';
  const busy = ready.filter((network) => (lanes.get(network.key)?.connections ?? 0) > 0);
  if (busy.length > 1) return `${busy.length} networks together, ${speed(total)}`;
  const [only] = busy;
  if (only) return `Downloading over ${networkName(only, networks)}`;
  if (!several) {
    const usual = networks.find((network) => network.isDefault);
    return usual
      ? `Downloads use ${networkName(usual, networks)}`
      : 'Your system picks the network';
  }
  const used = ready.filter((network) => network.role !== 'off');
  return used.length === 1 && used[0]
    ? `Ready to use ${networkName(used[0], networks)}`
    : `Ready to use ${used.length} networks`;
}

export function NetworkHeadline() {
  return <span className="truncate">{useNetworkWords()}</span>;
}

function Changes() {
  const { networks, notes } = useDock((state) => state.networks);
  return (
    <Card title="Changes" order={3} className="flex flex-col">
      {notes.length === 0 ? (
        <p className="text-muted">
          If a network drops out, you see it here. Its part of a download moves to the others.
        </p>
      ) : (
        <ul>
          {notes.slice(0, NOTES_SHOWN).map((note) => (
            <li
              key={`${note.at} ${note.key} ${note.change}`}
              className="flex h-9 items-center gap-2.5 border-t border-line first:border-0"
            >
              <span
                className={`size-[7px] shrink-0 rounded-full ${note.change === 'lost' ? 'bg-fail' : 'bg-shade-2'}`}
              />
              <span className="min-w-0 flex-1 truncate">
                {nameOfKey(note.key, networks)} {note.change === 'lost' ? 'dropped out' : 'is back'}
              </span>
              <span className="figure text-muted">{moment(note.at)}</span>
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}

export function Networks() {
  const { networks } = useDock((state) => state.networks);
  const { settings, change, problem } = useSettings();
  if (!settings) return null;
  const { several, rules } = settings.networks;
  const setRule = (next: NetworkRule) =>
    change({
      networks: { several, rules: [...rules.filter((rule) => rule.key !== next.key), next] },
    });
  const shown = networks.toSorted(
    (a, b) => Number(a.state === 'disconnected') - Number(b.state === 'disconnected'),
  );

  return (
    <div className="scroll-area flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto pr-4 pb-4 pl-1.5">
      <Card label="Several networks" order={1} className="shrink-0">
        <Toggle
          label="Use several networks at once"
          hint="Every download is split over your networks, and a network that drops out is replaced. Each connection still uses one network."
          checked={several}
          onChange={(on) => change({ networks: { several: on, rules } })}
        />
        {problem && (
          <p role="alert" className="mt-3 text-fail">
            {problem}
          </p>
        )}
      </Card>
      <div className="grid shrink-0 grid-cols-[minmax(0,2fr)_minmax(0,1fr)] gap-3.5 max-[1000px]:grid-cols-1">
        <Carried networks={networks} />
        <Changes />
      </div>
      {shown.length === 0 ? (
        <Card label="Networks" order={4}>
          <p className="text-muted">No network adapter was found.</p>
        </Card>
      ) : (
        <div className="grid shrink-0 grid-cols-[repeat(auto-fit,minmax(20rem,1fr))] items-start gap-3.5">
          {shown.map((network, index) => (
            <NetworkCard
              key={network.key}
              network={network}
              networks={networks}
              several={several}
              order={index + 4}
              onRule={setRule}
            />
          ))}
        </div>
      )}
      <WifiCard order={shown.length + 4} />
    </div>
  );
}
