import {
  Globe,
  HardDrives,
  Plus,
  PuzzlePiece,
  ShieldCheck,
  Tag,
  Trash,
} from '@phosphor-icons/react';
import { type ReactNode, useEffect, useState } from 'react';
import { attempt } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Plugin, PluginAbout } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { IconButton } from '@/ui/IconButton';
import { Sheet } from '@/ui/Sheet';
import { Toggle } from '@/ui/Toggle';

const LISTED = new Intl.ListFormat('en', { type: 'conjunction' });

function sitesOf({ links = [] }: PluginAbout): string {
  const hosts = links.map((link) => link.split('/')[0] ?? link);
  return LISTED.format([...new Set(hosts)].filter((host) => !hosts.includes(host.slice(4))));
}

function Line({ icon, children }: { icon: ReactNode; children: ReactNode }) {
  return (
    <li className="flex gap-3">
      <span className="mt-0.5 shrink-0 text-muted">{icon}</span>
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </li>
  );
}

function Rights({ about }: { about: PluginAbout }) {
  const { links = [], hosts = [], finished } = about;
  return (
    <ul className="grid min-w-0 gap-2.5">
      {links.length > 0 && (
        <Line icon={<Globe size={17} />}>Finds the files behind links of {sitesOf(about)}.</Line>
      )}
      <Line icon={<HardDrives size={17} />}>
        {hosts.length > 0
          ? `Connects to ${LISTED.format(hosts)}, and to nothing else.`
          : 'Cannot connect to anything.'}
      </Line>
      {finished && (
        <Line icon={<Tag size={17} />}>
          Is told the name, size and website of every finished download, and may rename and tag it.
          {hosts.length > 0 && ' It could pass this on to the servers above.'}
        </Line>
      )}
      <Line icon={<ShieldCheck size={17} />}>
        Cannot read or change your files, passwords, settings or other downloads.
      </Line>
    </ul>
  );
}

function Offer({ onAdded }: { onAdded: (plugins: Plugin[]) => void }) {
  const offer = useDock((state) => state.pluginOffer);
  const setOffer = useDock((state) => state.setPluginOffer);
  const [busy, setBusy] = useState(false);
  const accept = async (sha256: string) => {
    setBusy(true);
    try {
      onAdded(await ask(commands.acceptPlugin(sha256)));
      setOffer(null);
    } catch (error) {
      attempt(Promise.reject(error));
    }
    setBusy(false);
  };
  return (
    <Sheet
      title={offer?.replaces ? 'Replace this plugin?' : 'Add this plugin?'}
      open={offer !== null}
      onClose={() => setOffer(null)}
    >
      {offer && (
        <div className="grid min-w-0 gap-5">
          <div className="flex min-w-0 items-center gap-3">
            <span className="grid size-10 shrink-0 place-items-center rounded-full bg-raised">
              <PuzzlePiece size={20} />
            </span>
            <div className="min-w-0">
              <p className="font-semibold wrap-anywhere">
                {offer.about.name}{' '}
                <span className="figure font-normal text-muted">
                  {offer.replaces && offer.replaces !== offer.about.version
                    ? `${offer.replaces} → ${offer.about.version}`
                    : offer.about.version}
                </span>
              </p>
              <p className="wrap-anywhere text-muted">{offer.about.about}</p>
            </div>
          </div>
          <Rights about={offer.about} />
          <div className="flex items-center justify-between gap-4">
            <p className="text-sm text-muted">Only add plugins from people you trust.</p>
            <Button tone="main" disabled={busy} onClick={() => void accept(offer.sha256)}>
              {offer.replaces ? 'Replace' : 'Add'}
            </Button>
          </div>
        </div>
      )}
    </Sheet>
  );
}

export function PluginsPage() {
  const [plugins, setPlugins] = useState<readonly Plugin[] | null>(null);
  const setOffer = useDock((state) => state.setPluginOffer);
  useEffect(() => {
    attempt(ask(commands.plugins()).then(setPlugins));
  }, []);
  const choose = () => attempt(ask(commands.choosePlugin()).then(setOffer));

  return (
    <Card title="Plugins" className="col-span-full">
      <div className="flex items-start justify-between gap-6 max-[900px]:flex-col">
        <p className="max-w-[64ch] text-muted">
          A plugin teaches ZDownloadDock a new website or does something with finished downloads. It
          runs locked in and can only do what is listed with it. Choose its file or drop it on this
          window.
        </p>
        <Button onClick={choose}>
          <Plus size={15} weight="bold" />
          Add a plugin
        </Button>
      </div>
      {plugins && plugins.length > 0 && (
        <ul aria-label="Plugins" className="mt-4 grid grid-cols-2 gap-2.5 max-[900px]:grid-cols-1">
          {plugins.map(({ about, enabled, problem }) => (
            <li
              key={about.id}
              className="grid min-w-0 grid-cols-1 content-start gap-4 rounded-inner bg-raised p-4 text-sm"
            >
              <div className="text-base">
                <Toggle
                  label={`${about.name} ${about.version}`}
                  hint={about.about}
                  checked={enabled}
                  onChange={(on) =>
                    attempt(ask(commands.switchPlugin(about.id, on)).then(setPlugins))
                  }
                />
              </div>
              {problem && <p className="text-fail">{problem}</p>}
              <div className="flex items-end justify-between gap-3">
                <Rights about={about} />
                <IconButton
                  label="Remove"
                  icon={<Trash size={16} />}
                  onClick={() => attempt(ask(commands.removePlugin(about.id)).then(setPlugins))}
                />
              </div>
            </li>
          ))}
        </ul>
      )}
      <Offer onAdded={setPlugins} />
    </Card>
  );
}
