import { useMemo } from 'react';
import { Details } from '@/features/details/Details';
import { count } from '@/lib/format';
import { belongs, useDock, type View } from '@/lib/store';
import { Segmented } from '@/ui/Segmented';
import { AfterAll } from './AfterAll';
import { AllButton } from './AllButton';
import { DownloadList } from './DownloadList';

const VIEWS: readonly { value: View; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'active', label: 'Active' },
  { value: 'queued', label: 'Queued' },
  { value: 'paused', label: 'Paused' },
  { value: 'done', label: 'Done' },
  { value: 'failed', label: 'Failed' },
  { value: 'favorites', label: 'Favorites' },
];

export function Downloads() {
  const downloads = useDock((state) => state.downloads);
  const view = useDock((state) => state.view);
  const setView = useDock((state) => state.setView);
  const detailed = useDock(
    (state) => state.detailsOpen && state.downloads.some(({ id }) => id === state.selected),
  );
  const options = useMemo(
    () =>
      VIEWS.map((option) => {
        const amount = downloads.filter((download) => belongs(download, option.value)).length;
        return { ...option, note: amount > 0 ? count(amount) : undefined };
      }),
    [downloads],
  );

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3.5 pr-4 pb-4 pl-1.5">
      <div className="flex shrink-0 items-center justify-between gap-3">
        <Segmented label="Show" value={view} options={options} onChange={setView} />
        <div className="flex items-center gap-2">
          <AfterAll />
          <AllButton />
        </div>
      </div>
      <div className="flex min-h-0 flex-1 gap-3.5">
        <DownloadList className={detailed ? 'max-[960px]:hidden' : ''} />
        <Details />
      </div>
    </div>
  );
}
