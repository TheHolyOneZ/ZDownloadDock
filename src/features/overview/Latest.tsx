import { CaretRight } from '@phosphor-icons/react';
import { type CSSProperties, useMemo } from 'react';
import { Cells, COLUMNS, ColumnNames } from '@/features/downloads/Cells';
import type { Download } from '@/lib/bindings';
import { belongs, NO_FILTER, useDock } from '@/lib/store';
import { Card } from '@/ui/Card';

const SHOWN = 7;

function touched(download: Download): number {
  return Math.max(download.createdAt, download.startedAt ?? 0, download.finishedAt ?? 0);
}

export function Latest() {
  const downloads = useDock((state) => state.downloads);
  const latest = useMemo(
    () =>
      downloads
        .toSorted(
          (a, b) =>
            Number(belongs(b, 'active')) - Number(belongs(a, 'active')) || touched(b) - touched(a),
        )
        .slice(0, SHOWN),
    [downloads],
  );
  const open = (download: Download) => {
    const { setView, setFilter, setSearch, select, showDetails } = useDock.getState();
    setSearch('');
    setFilter(NO_FILTER);
    setView('all');
    select(download.id);
    showDetails(true);
  };

  return (
    <Card
      title="Latest"
      order={8}
      table
      aside={
        <button
          type="button"
          onClick={() => useDock.getState().setView('all')}
          className="pressable -my-1 flex h-8 items-center gap-1.5 rounded-full px-3 font-medium hover:bg-raised"
        >
          All downloads
          <CaretRight size={12} className="text-muted" />
        </button>
      }
    >
      {latest.length === 0 ? (
        <p className="px-3 pb-2.5 text-muted">Your list is empty. What you add shows up here.</p>
      ) : (
        <>
          <ColumnNames />
          <ul>
            {latest.map((download, index) => (
              <li
                key={download.id}
                className={`rise row-line group relative h-10.5 rounded-[0.7rem] transition-colors duration-100 hover:bg-raised ${COLUMNS}`}
                style={{ '--order': index + 8 } as CSSProperties}
              >
                <Cells
                  download={download}
                  name={
                    <button
                      type="button"
                      title={download.name}
                      onClick={() => open(download)}
                      className="min-w-0 truncate font-semibold after:absolute after:inset-0"
                    >
                      {download.name}
                    </button>
                  }
                />
              </li>
            ))}
          </ul>
        </>
      )}
    </Card>
  );
}
