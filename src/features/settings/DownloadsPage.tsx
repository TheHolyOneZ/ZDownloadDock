import { commands } from '@/lib/backend';
import type { ClipboardWatch } from '@/lib/bindings';
import { readMegabytes, readWhole, showMegabytes } from '@/lib/entry';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { Entry } from '@/ui/Entry';
import { Choice } from '@/ui/Segmented';
import { Toggle } from '@/ui/Toggle';
import type { SettingsPageProps } from './useSettings';

const CLIPBOARD: readonly { value: ClipboardWatch; label: string }[] = [
  { value: 'off', label: 'Do nothing' },
  { value: 'ask', label: 'Ask me' },
  { value: 'add', label: 'Download it' },
];

const readSimultaneous = readWhole(1, 50);
const readConnections = readWhole(1, 32);
const readRetries = readWhole(0, 1000);
const readSeconds = readWhole(1, 3600);

export function DownloadsPage({ settings, change }: SettingsPageProps) {
  const folder = useDock((state) => state.folder);
  const chosen = settings.downloadDirectory;
  const choose = async () => {
    const next = await commands.chooseFolder();
    if (next) change({ downloadDirectory: next });
  };
  return (
    <>
      <Card title="Folder" order={1} className="col-span-full">
        <div className="flex flex-wrap items-center gap-2.5">
          <p className="selectable min-w-60 flex-1 rounded-[1.125rem] bg-raised px-4 py-2 break-all">
            {chosen ?? folder}
          </p>
          <Button onClick={() => void choose()}>Choose a folder</Button>
          {chosen && (
            <Button onClick={() => change({ downloadDirectory: null })}>Use the default</Button>
          )}
        </div>
        <div className="mt-5">
          <Toggle
            label="Always ask where to save"
            hint="Also for downloads from your browser and for links and torrents you open. They wait until you answer."
            checked={settings.askFolder}
            onChange={(askFolder) => change({ askFolder })}
          />
        </div>
      </Card>
      <Card title="Speed" order={2}>
        <div className="grid gap-5">
          <Entry
            label="Speed limit for everything"
            value={settings.speedLimit}
            show={showMegabytes}
            read={readMegabytes}
            onSave={(speedLimit) => change({ speedLimit })}
            mistake="Write a number like 2.5, or leave it empty."
            placeholder="None"
            unit="MB/s"
          />
          <Entry
            label="Downloads at the same time"
            value={settings.simultaneousDownloads}
            show={String}
            read={readSimultaneous}
            onSave={(simultaneousDownloads) => change({ simultaneousDownloads })}
            mistake="Write a number from 1 to 50."
          />
          <Entry
            label="Connections per download"
            hint="More can be faster. Some servers only allow a few."
            value={settings.connectionsPerDownload}
            show={String}
            read={readConnections}
            onSave={(connectionsPerDownload) => change({ connectionsPerDownload })}
            mistake="Write a number from 1 to 32."
          />
        </div>
      </Card>
      <Card title="Copied links and duplicates" order={4} className="col-span-full">
        <div className="grid gap-5">
          <Choice
            label="When you copy a download link"
            hint="Only links that lead to a file, a magnet or a server are noticed. Nothing else you copy is read or kept."
            value={settings.clipboard}
            options={CLIPBOARD}
            onChange={(clipboard) => change({ clipboard })}
          />
          <Toggle
            label="Ask before downloading a file twice"
            hint="Same name and size as a file you already have."
            checked={settings.askTwice}
            onChange={(askTwice) => change({ askTwice })}
          />
        </div>
      </Card>
      <Card title="Lost connections" order={3}>
        <div className="grid gap-5">
          <Entry
            label="Tries before giving up"
            hint="Any progress starts the count again."
            value={settings.retries}
            show={String}
            read={readRetries}
            onSave={(retries) => change({ retries })}
            mistake="Write a number from 0 to 1000."
          />
          <Entry
            label="Longest wait between tries"
            value={settings.longestWaitSeconds}
            show={String}
            read={readSeconds}
            onSave={(longestWaitSeconds) => change({ longestWaitSeconds })}
            mistake="Write a number from 1 to 3600."
            unit="seconds"
          />
        </div>
      </Card>
    </>
  );
}
