import {
  DeviceMobile,
  type Icon,
  Network as NetworkIcon,
  Plugs,
  ShieldCheck,
  Stack,
  WifiHigh,
  WifiSlash,
} from '@phosphor-icons/react';
import type { Network, NetworkKind, NetworkRole, NetworkRule } from '@/lib/bindings';
import { readMegabytes, showMegabytes } from '@/lib/entry';
import { plural, speed } from '@/lib/format';
import { explainNetwork, NETWORK_KINDS, networkName, ROLES } from '@/lib/networks';
import { useTraffic } from '@/lib/traffic';
import { Card } from '@/ui/Card';
import { Entry } from '@/ui/Entry';
import { Picker } from '@/ui/Picker';
import { Rolling } from '@/ui/Rolling';

const ICONS: Record<NetworkKind, Icon> = {
  ethernet: Plugs,
  wifi: WifiHigh,
  mobile: DeviceMobile,
  phone: DeviceMobile,
  vpn: ShieldCheck,
  virtual: Stack,
};

const MEGA = 1_000_000;

function linkSpeed(bits: number): string {
  return bits >= 1000 * MEGA
    ? `${Number((bits / (1000 * MEGA)).toFixed(1))} Gbit/s link`
    : `${Math.round(bits / MEGA)} Mbit/s link`;
}

function Fact({ name, children }: { name: string; children: string }) {
  return (
    <div>
      <dt className="text-xs text-faint">{name}</dt>
      <dd className="figure">{children}</dd>
    </div>
  );
}

interface NetworkCardProps {
  network: Network;
  networks: readonly Network[];
  several: boolean;
  order: number;
  onRule: (rule: NetworkRule) => void;
}

export function NetworkCard({ network, networks, several, order, onRule }: NetworkCardProps) {
  const lane = useTraffic((state) => state.lanes.get(network.key));
  const ready = network.state === 'ready';
  const inUse = several ? ready && network.role !== 'off' : network.isDefault;
  const offline = network.state === 'disconnected';
  const Sign =
    offline && network.kind === 'wifi' ? WifiSlash : (ICONS[network.kind] ?? NetworkIcon);
  const automatic = ROLES.find((role) => role.value === network.role)?.label ?? '';
  const note = several || !ready ? explainNetwork(network, networks) : null;
  const rule = (part: Partial<NetworkRule>) =>
    onRule({
      key: network.key,
      role: network.chosen,
      speedLimit: network.speedLimit,
      ...part,
    });

  return (
    <Card
      label={networkName(network, networks)}
      order={order}
      className={`flex flex-col gap-4 transition-opacity duration-300 ${offline ? 'opacity-60' : ''}`}
    >
      <div className="flex items-center gap-3">
        <span
          className={`grid size-10 shrink-0 place-items-center rounded-full transition-colors duration-300 ${
            inUse ? 'bg-ink text-on-ink' : 'bg-raised text-muted'
          }`}
        >
          <Sign size={19} />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-lg font-semibold">{NETWORK_KINDS[network.kind]}</h2>
          <p className="truncate text-muted">
            {[network.name, network.address].filter(Boolean).join(', ')}
          </p>
        </div>
        {several && !offline && (
          <Picker<NetworkRole | 'automatic'>
            label={`How to use ${networkName(network, networks)}`}
            value={network.chosen ?? 'automatic'}
            options={[{ value: 'automatic', label: 'Automatic', note: automatic }, ...ROLES]}
            onChange={(role) => rule({ role: role === 'automatic' ? null : role })}
          />
        )}
      </div>

      {!offline && (
        <>
          <div>
            <p className="value text-3xl whitespace-nowrap">
              <Rolling
                value={lane?.speed ?? 0}
                show={speed}
                unitClass="text-xl font-medium text-muted"
              />
            </p>
            <p className="mt-1 text-muted">
              {(lane?.connections ?? 0) > 0
                ? plural(lane?.connections ?? 0, 'connection')
                : inUse
                  ? 'Ready'
                  : 'Not used'}
            </p>
          </div>
          <dl className="grid grid-cols-3 gap-3">
            <Fact name="Best so far">
              {network.bestSpeed > 0 ? speed(network.bestSpeed) : 'Not measured'}
            </Fact>
            <Fact name="Answer time">
              {network.latency === null ? 'Not measured' : `${network.latency} ms`}
            </Fact>
            <Fact name="Hardware">
              {network.linkSpeed === null ? 'Unknown' : linkSpeed(network.linkSpeed)}
            </Fact>
          </dl>
          {several && network.role !== 'off' && (
            <Entry
              label="Speed limit"
              value={network.speedLimit}
              show={showMegabytes}
              read={readMegabytes}
              onSave={(speedLimit) => rule({ speedLimit })}
              mistake="Write a number like 2.5, or leave it empty."
              placeholder="None"
              unit="MB/s"
            />
          )}
        </>
      )}
      {(note || network.failures > 0) && (
        <p className="text-muted">
          {[note, network.failures > 0 && `${plural(network.failures, 'lost connection')} so far.`]
            .filter(Boolean)
            .join(' ')}
        </p>
      )}
    </Card>
  );
}
