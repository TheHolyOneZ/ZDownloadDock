import { useEffect, useState } from 'react';
import { ask, commands } from '@/lib/backend';
import type { Encryption, TorrentSettings } from '@/lib/bindings';
import { readMegabytes, readRatio, readWhole, showMegabytes, showRatio } from '@/lib/entry';
import { Card } from '@/ui/Card';
import { Entry } from '@/ui/Entry';
import { Choice } from '@/ui/Segmented';
import { Toggle } from '@/ui/Toggle';
import type { SettingsPageProps } from './useSettings';

const readPort = readWhole(0, 65535);
const readConnections = readWhole(10, 5000);
const readMinutes = readWhole(1, 525_600);

const ENCRYPTION: readonly { value: Encryption; label: string }[] = [
  { value: 'prefer', label: 'When possible' },
  { value: 'require', label: 'Always' },
  { value: 'off', label: 'Never' },
];

export function TorrentsPage({ settings, change }: SettingsPageProps) {
  const { torrents } = settings;
  const update = (part: Partial<TorrentSettings>) => change({ torrents: { ...torrents, ...part } });
  const [port, setPort] = useState<number | null>(null);
  useEffect(() => {
    ask(commands.torrentPort()).then(setPort, () => setPort(null));
  }, []);
  return (
    <>
      <Card title="Giving back" order={1}>
        <div className="grid gap-5">
          <Entry
            label="Seed until ratio"
            hint="1 means you gave back as much as you got. Empty means there is no such limit."
            value={torrents.ratioPercent}
            show={showRatio}
            read={readRatio}
            onSave={(ratioPercent) => update({ ratioPercent })}
            mistake="Write a number like 1.5, or leave it empty."
            placeholder="No limit"
          />
          <Entry
            label="Seed at most"
            value={torrents.seedMinutes}
            show={(minutes) => (minutes === null ? '' : String(minutes))}
            read={(text) => (text.trim() === '' ? null : readMinutes(text))}
            onSave={(seedMinutes) => update({ seedMinutes })}
            mistake="Write a number of minutes, or leave it empty."
            placeholder="No limit"
            unit="minutes"
          />
          <Entry
            label="Upload limit for all torrents"
            value={torrents.uploadLimit}
            show={showMegabytes}
            read={readMegabytes}
            onSave={(uploadLimit) => update({ uploadLimit })}
            mistake="Write a number like 2.5, or leave it empty."
            placeholder="None"
            unit="MB/s"
          />
        </div>
      </Card>
      <Card title="Finding others" order={2}>
        <div className="grid gap-5">
          <Toggle
            label="Use the network of peers"
            hint="Finds others without a tracker (DHT). Private torrents never use it."
            checked={torrents.findPeers}
            onChange={(findPeers) => update({ findPeers })}
          />
          <Toggle
            label="Look in the local network"
            checked={torrents.localPeers}
            onChange={(localPeers) => update({ localPeers })}
          />
          <Toggle
            label="Open the port on the router"
            hint="Lets others reach you, if the router allows it (UPnP, NAT-PMP)."
            checked={torrents.openPort}
            onChange={(openPort) => update({ openPort })}
          />
        </div>
      </Card>
      <Card title="Connections" order={3} className="col-span-full">
        <div className="flex flex-wrap items-start gap-x-10 gap-y-5">
          <Entry
            label="Port"
            hint={port ? `In use: ${port}. 0 picks a free one.` : '0 picks a free one.'}
            value={torrents.port}
            show={String}
            read={readPort}
            onSave={(next) => update({ port: next })}
            mistake="Write a number from 0 to 65535."
          />
          <Entry
            label="Connections for all torrents"
            value={torrents.connections}
            show={String}
            read={readConnections}
            onSave={(connections) => update({ connections })}
            mistake="Write a number from 10 to 5000."
          />
          <Choice
            label="Encrypt connections"
            hint="Hides the content from the network, not that you use torrents."
            value={torrents.encryption}
            options={ENCRYPTION}
            onChange={(encryption) => update({ encryption })}
          />
        </div>
      </Card>
    </>
  );
}
