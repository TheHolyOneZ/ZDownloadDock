import type { ComponentType } from 'react';
import { type SettingsPart, useDock } from '@/lib/store';
import { type Segment, Segmented } from '@/ui/Segmented';
import { AboutPage } from './AboutPage';
import { ArchivesPage } from './ArchivesPage';
import { DownloadsPage } from './DownloadsPage';
import { LookPage } from './LookPage';
import { NetworkPage } from './NetworkPage';
import { PluginsPage } from './PluginsPage';
import { SystemPage } from './SystemPage';
import { TorrentsPage } from './TorrentsPage';
import { type SettingsPageProps, useSettings } from './useSettings';

const PARTS: readonly Segment<SettingsPart>[] = [
  { value: 'downloads', label: 'Downloads' },
  { value: 'archives', label: 'Archives' },
  { value: 'torrents', label: 'Torrents' },
  { value: 'network', label: 'Network' },
  { value: 'system', label: 'System' },
  { value: 'plugins', label: 'Plugins' },
  { value: 'look', label: 'Look and data' },
  { value: 'about', label: 'About' },
];

const PAGES: Record<SettingsPart, ComponentType<SettingsPageProps>> = {
  downloads: DownloadsPage,
  archives: ArchivesPage,
  torrents: TorrentsPage,
  network: NetworkPage,
  system: SystemPage,
  plugins: PluginsPage,
  look: LookPage,
  about: AboutPage,
};

export function Settings() {
  const { settings, change, problem } = useSettings();
  const part = useDock((state) => state.settingsPart);
  const setPart = useDock((state) => state.openSettings);
  const Page = PAGES[part];
  if (!settings) return null;
  return (
    <div className="scroll-area min-h-0 flex-1 overflow-y-auto pr-4 pb-4 pl-1.5">
      <Segmented label="Settings" value={part} options={PARTS} onChange={setPart} />
      {problem && (
        <p role="alert" className="mt-3 text-fail">
          {problem}
        </p>
      )}
      <div
        key={part}
        className="mt-3.5 grid max-w-[84rem] grid-cols-2 items-start gap-3.5 max-[900px]:grid-cols-1"
      >
        <Page settings={settings} change={change} />
      </div>
    </div>
  );
}
