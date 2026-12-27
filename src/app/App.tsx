import { Toast } from '@base-ui/react/toast';
import { MotionConfig } from 'motion/react';
import type { ComponentType } from 'react';
import { AccessDialogs } from '@/features/access/AccessDialogs';
import { AddSheet } from '@/features/add/AddSheet';
import { Catcher } from '@/features/add/Catcher';
import { PlaceSheet } from '@/features/add/PlaceSheet';
import { Welcome } from '@/features/add/Welcome';
import { ArchiveHeadline, Archives } from '@/features/archives/Archives';
import { UnlockSheet } from '@/features/archives/UnlockSheet';
import { Automation, AutomationHeadline } from '@/features/automation/Automation';
import { useCountdown, useUpdates } from '@/features/downloads/AfterAll';
import { Downloads } from '@/features/downloads/Downloads';
import { RenameSheet } from '@/features/downloads/RenameSheet';
import { Headline } from '@/features/headline/Headline';
import { NetworkHeadline, Networks } from '@/features/networks/Networks';
import { Overview } from '@/features/overview/Overview';
import { Schedule } from '@/features/schedule/Schedule';
import { Settings } from '@/features/settings/Settings';
import { notices } from '@/lib/actions';
import { useAppearance, useAwake } from '@/lib/appearance';
import { useHistory } from '@/lib/history';
import { type Page, useDock } from '@/lib/store';
import { Card } from '@/ui/Card';
import { Hints } from '@/ui/Hints';
import { Notices } from '@/ui/Notices';
import { PageHeader } from './PageHeader';
import { Rail } from './Rail';

const PAGES: Record<Page, { title: string; subtitle: ComponentType; content: ComponentType }> = {
  overview: { title: 'Overview', subtitle: Headline, content: Overview },
  downloads: { title: 'Downloads', subtitle: Headline, content: Downloads },
  archives: { title: 'Archives', subtitle: ArchiveHeadline, content: Archives },
  automation: { title: 'Automation', subtitle: AutomationHeadline, content: Automation },
  schedule: { title: 'Schedule', subtitle: Headline, content: Schedule },
  networks: { title: 'Networks', subtitle: NetworkHeadline, content: Networks },
  settings: {
    title: 'Settings',
    subtitle: () => <span className="truncate">Every change is saved at once</span>,
    content: Settings,
  },
};

function Pages() {
  const page = useDock((state) => state.page);
  const untouched = useDock((state) => state.downloads.length === 0);
  const fresh = useHistory((state) => state.files.length === 0 && state.problem === null);
  const { title, subtitle: Subtitle, content: Content } = PAGES[page];
  const welcome = untouched && (page === 'downloads' || (page === 'overview' && fresh));
  return (
    <>
      <PageHeader title={title} subtitle={<Subtitle />} />
      {welcome ? (
        <div className="flex min-h-0 flex-1 pt-5 pr-4 pb-4 pl-1.5">
          <Welcome />
        </div>
      ) : (
        <div key={page} className="flex min-h-0 flex-1 flex-col pt-5 max-short:pt-3">
          <Content />
        </div>
      )}
    </>
  );
}

export function App() {
  const phase = useDock((state) => state.phase);
  const problem = useDock((state) => state.problem);
  const settings = useDock((state) => state.settings);
  const { still } = useAppearance(settings);
  useAwake();
  useCountdown();
  useUpdates();

  return (
    <MotionConfig reducedMotion={still ? 'always' : 'never'}>
      <Toast.Provider toastManager={notices} timeout={6000} limit={2}>
        <div className="window-frame flex h-full overflow-hidden bg-ground">
          {phase === 'broken' && (
            <main className="grid flex-1 place-items-center p-10">
              <Card label="Problem" className="p-10! text-center">
                <div role="alert" className="max-w-[56ch]">
                  <h1 className="text-2xl font-medium">Your downloads could not be opened</h1>
                  <p className="selectable mt-3 text-muted">{problem}</p>
                  <p className="mt-2 text-muted">Nothing was changed or deleted.</p>
                </div>
              </Card>
            </main>
          )}
          {phase === 'ready' && (
            <>
              <Rail />
              <main className="flex min-w-0 flex-1 flex-col">
                <Pages />
              </main>
            </>
          )}
        </div>
        <AddSheet />
        <PlaceSheet />
        <AccessDialogs />
        <UnlockSheet />
        <RenameSheet />
        <Catcher />
        <Notices />
        <Hints />
      </Toast.Provider>
    </MotionConfig>
  );
}
