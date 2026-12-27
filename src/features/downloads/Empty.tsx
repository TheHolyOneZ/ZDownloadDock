import { NO_FILTER, useDock, type View } from '@/lib/store';
import { Button } from '@/ui/Button';

const WORDS: Record<View, { title: string; text: string }> = {
  all: { title: 'No downloads', text: 'Paste a link anywhere in the window to add one.' },
  active: { title: 'Nothing is downloading', text: 'Running downloads show up here.' },
  queued: { title: 'The queue is empty', text: 'Downloads that wait for their turn show up here.' },
  paused: { title: 'Nothing is paused', text: 'Paused downloads keep what they already have.' },
  done: { title: 'Nothing finished yet', text: 'Finished files show up here.' },
  failed: { title: 'Nothing failed', text: 'If a download has a problem, you find it here.' },
  favorites: { title: 'No favorites', text: 'Right-click a download to add it.' },
};

export function Empty({ view }: { view: View }) {
  const search = useDock((state) => state.search.trim());
  const filter = useDock((state) => state.filter);
  const filtered = search !== '' || Object.values(filter).some((value) => value !== null);
  const { title, text } = WORDS[view];
  return (
    <div className="rise grid flex-1 place-content-center justify-items-center gap-1.5 p-8 text-center">
      <h3 className="text-xl font-medium">{filtered ? 'Nothing matches' : title}</h3>
      <p className="max-w-[44ch] text-muted">
        {search
          ? `No download here contains “${search}”.`
          : filtered
            ? 'No download here fits the filter.'
            : text}
      </p>
      {filtered && (
        <Button
          className="mt-3"
          onClick={() => {
            const { setSearch, setFilter } = useDock.getState();
            setSearch('');
            setFilter(NO_FILTER);
          }}
        >
          Show everything
        </Button>
      )}
    </div>
  );
}
