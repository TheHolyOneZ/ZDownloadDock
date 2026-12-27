import {
  ArrowUpRight,
  BookOpen,
  Bug,
  Code,
  GameController,
  type Icon,
  User,
  Wrench,
} from '@phosphor-icons/react';
import { useState } from 'react';
import logo from '@/assets/logo.webp';
import { offerUpdate } from '@/features/downloads/AfterAll';
import { attempt, notices } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Page } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { Toggle } from '@/ui/Toggle';
import { Licences } from './Licences';
import type { SettingsPageProps } from './useSettings';

const LINKS: readonly { page: Page; icon: Icon; title: string; address: string }[] = [
  { page: 'author', icon: User, title: 'Made by TheHolyOneZ', address: 'github.com/TheHolyOneZ' },
  { page: 'tools', icon: Wrench, title: 'More tools', address: 'zsync.eu' },
  { page: 'mods', icon: GameController, title: 'Mods for games', address: 'zlogic.eu/mods' },
  { page: 'manual', icon: BookOpen, title: 'Manual', address: 'zsync.eu/zdownloaddock/docs' },
  { page: 'source', icon: Code, title: 'Source code', address: 'TheHolyOneZ/ZDownloadDock' },
  { page: 'problems', icon: Bug, title: 'Report a problem', address: 'Opens GitHub' },
];

const open = (page: Page) => attempt(ask(commands.openPage(page)));

async function lookNow(): Promise<void> {
  const newer = await ask(commands.lookForUpdate());
  if (newer) offerUpdate(newer);
  else notices.add({ title: 'You have the newest version' });
}

export function AboutPage({ settings, change }: SettingsPageProps) {
  const version = useDock((state) => state.version);
  const [licences, setLicences] = useState(false);
  return (
    <>
      <Card label="About ZDownloadDock" order={1} className="col-span-full">
        <div className="flex items-center gap-7 max-[700px]:flex-col max-[700px]:items-start max-[700px]:gap-4">
          <img src={logo} alt="" width={128} height={128} className="size-32 shrink-0" />
          <div className="min-w-0">
            <h2 className="text-3xl font-semibold">ZDownloadDock</h2>
            <p className="figure mt-1 text-muted">Version {version}</p>
            <p className="mt-3 max-w-[58ch]">
              Downloads files, torrents and video streams, unpacks them and puts them where they
              belong. It uses all your networks at once if you want it to.
            </p>
            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Button tone="main" onClick={() => open('home')}>
                zsync.eu/zdownloaddock
                <ArrowUpRight size={15} weight="bold" />
              </Button>
              <Button onClick={() => setLicences(true)}>Licences</Button>
            </div>
          </div>
        </div>
      </Card>
      <Card title="Links" order={2} className="col-span-full">
        <ul className="grid grid-cols-3 gap-2.5 max-[1080px]:grid-cols-2 max-[700px]:grid-cols-1">
          {LINKS.map(({ page, icon: Sign, title, address }) => (
            <li key={page} className="min-w-0">
              <button
                type="button"
                onClick={() => open(page)}
                className="group pressable flex w-full items-center gap-3 rounded-inner bg-raised p-3 pr-4 text-left hover:bg-high"
              >
                <span className="grid size-10 shrink-0 place-items-center rounded-full bg-high group-hover:bg-ink group-hover:text-on-ink">
                  <Sign size={19} />
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate font-medium">{title}</span>
                  <span className="block truncate text-sm text-muted">{address}</span>
                </span>
                <ArrowUpRight
                  size={16}
                  className="shrink-0 text-muted transition-transform duration-200 group-hover:translate-x-0.5 group-hover:-translate-y-0.5"
                />
              </button>
            </li>
          ))}
        </ul>
      </Card>
      <Card title="Updates" order={3} className="col-span-full">
        <div className="grid gap-5">
          <Toggle
            label="Look for updates"
            hint="Asks GitHub once a day for the newest version. Nothing about you is sent."
            checked={settings.system.lookForUpdates}
            onChange={(lookForUpdates) =>
              change({ system: { ...settings.system, lookForUpdates } })
            }
          />
          <Button onClick={() => attempt(lookNow())} className="justify-self-start">
            Look now
          </Button>
        </div>
      </Card>
      <p className="col-span-full px-1 text-sm text-muted">
        Free software under the GNU GPL, version 3 or later. It comes without any warranty.
      </p>
      <Licences open={licences} onClose={() => setLicences(false)} />
    </>
  );
}
