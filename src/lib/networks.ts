import type { Network, NetworkKind, NetworkRole } from './bindings';

export const NETWORK_KINDS: Record<NetworkKind, string> = {
  ethernet: 'Ethernet',
  wifi: 'Wi-Fi',
  mobile: 'Mobile',
  phone: 'Phone',
  vpn: 'VPN',
  virtual: 'Virtual',
};

export const ROLES: readonly { value: NetworkRole; label: string }[] = [
  { value: 'preferred', label: 'Use first' },
  { value: 'normal', label: 'Use' },
  { value: 'backup', label: 'Only as backup' },
  { value: 'off', label: 'Do not use' },
];

export function networkName(network: Network, all: readonly Network[]): string {
  const label = NETWORK_KINDS[network.kind];
  const alone = all.filter((other) => other.kind === network.kind).length === 1;
  return alone ? label : `${label} (${network.name})`;
}

export function nameOfKey(key: string, all: readonly Network[]): string {
  const found = all.find((network) => network.key === key);
  return found ? networkName(found, all) : key || 'Network';
}

export function explainNetwork(network: Network, all: readonly Network[]): string | null {
  if (network.state === 'disconnected') return 'Not connected.';
  if (network.state === 'no_internet') return 'Connected, but it has no way to the internet.';
  if (network.state === 'resting') return 'It failed several times and gets a short break.';
  switch (network.reason) {
    case 'beside_vpn':
      return 'Off while your VPN is on, so nothing goes around it.';
    case 'side_vpn':
      return 'This VPN does not carry your normal traffic.';
    case 'virtual':
      return 'A virtual network of this computer.';
    case 'metered':
      return 'Metered, so it only helps when nothing else works.';
    case 'replies_blocked':
      return 'Linux throws away the replies on this network, because its rp_filter setting is strict (1). It has to be 2.';
    case 'same_router': {
      const twin = all.find((other) => other.key !== network.key && other.role !== 'off');
      return `Same router as ${twin ? networkName(twin, all) : 'another network'}, so it would not add speed.`;
    }
    case null:
      return null;
  }
}
