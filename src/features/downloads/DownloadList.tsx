import { ContextMenu } from '@base-ui/react/context-menu';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import { canPause, canResume, pause, remove, resume } from '@/lib/actions';
import { count } from '@/lib/format';
import { belongs, nextFirst, passes, sorted, useDock, type View } from '@/lib/store';
import { Card } from '@/ui/Card';
import { Flip } from '@/ui/Flip';
import { SortableColumns } from './Cells';
import { DownloadMenu } from './DownloadMenu';
import { DownloadRow, ROW_HEIGHT } from './DownloadRow';
import { Empty } from './Empty';
import { ActiveFilters, FilterButton } from './FilterButton';
import { SelectionBar } from './SelectionBar';
import { useLeaving } from './useLeaving';

const CASCADE_ROWS = 18;
const CASCADE_TIME = 700;

export const VIEW_NAMES: Record<View, string> = {
  all: 'All downloads',
  active: 'Active',
  queued: 'Queued',
  paused: 'Paused',
  done: 'Done',
  failed: 'Failed',
  favorites: 'Favorites',
};

export function DownloadList({ className = '' }: { className?: string }) {
  const downloads = useDock((state) => state.downloads);
  const view = useDock((state) => state.view);
  const filter = useDock((state) => state.filter);
  const sort = useDock((state) => state.sort);
  const search = useDock((state) => state.search);
  const selected = useDock((state) => state.selected);
  const chosen = useDock((state) => state.chosen);
  const select = useDock((state) => state.select);
  const choose = useDock((state) => state.choose);
  const scroller = useRef<HTMLDivElement>(null);
  const scope = [view, ...Object.values(filter), sort.by, sort.down].join('|');
  const [entry, setEntry] = useState({ scope, cascading: true });
  if (entry.scope !== scope) setEntry({ scope, cascading: true });
  const known = useRef<Set<number>>(new Set(downloads.map((download) => download.id)));

  const inView = useMemo(
    () => downloads.filter((download) => belongs(download, view)),
    [downloads, view],
  );
  const visible = useMemo(() => {
    const words = search.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    const found = inView.filter((download) => {
      if (!passes(download, filter)) return false;
      if (words.length === 0) return true;
      const text = [download.name, download.url, ...download.tags].join(' ').toLocaleLowerCase();
      return words.every((word) => text.includes(word));
    });
    if (sort.by !== 'added') return sorted(found, sort);
    return view === 'queued' ? found.sort(nextFirst) : found;
  }, [inView, view, filter, search, sort]);
  const picked = useMemo(
    () => visible.filter((download) => chosen.has(download.id)),
    [visible, chosen],
  );
  const latest = useRef({ visible, selected, chosen });
  latest.current = { visible, selected, chosen };
  const leaving = useLeaving(visible, `${scope}|${search}`);

  useEffect(() => {
    if (!entry.cascading) return;
    const timer = setTimeout(
      () => setEntry({ scope: entry.scope, cascading: false }),
      CASCADE_TIME,
    );
    return () => clearTimeout(timer);
  }, [entry]);
  useEffect(() => {
    const timer = setTimeout(() => {
      known.current = new Set(downloads.map((download) => download.id));
    }, CASCADE_TIME);
    return () => clearTimeout(timer);
  }, [downloads]);

  const virtual = useVirtualizer({
    count: visible.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 8,
    getItemKey: (index) => visible[index]?.id ?? index,
  });

  const first = useRef<number | null>(null);
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current) return;
    opened.current = true;
    const wanted = useDock.getState().selected;
    const at = wanted === null ? -1 : visible.findIndex((download) => download.id === wanted);
    if (at >= 0) virtual.scrollToIndex(at);
  }, [visible, virtual]);

  const range = useCallback(
    (to: number) => {
      const { visible: rows, selected: anchor, chosen: before } = latest.current;
      const at = rows.findIndex((download) => download.id === to);
      const edge = first.current ?? anchor ?? to;
      const start = Math.max(
        0,
        rows.findIndex((download) => download.id === edge),
      );
      if (before.size <= 1) first.current = rows[start]?.id ?? to;
      const [low, high] = at < start ? [at, start] : [start, at];
      choose(
        rows.slice(low, high + 1).map((download) => download.id),
        to,
      );
    },
    [choose],
  );

  const onSelect = useCallback(
    (id: number, event?: MouseEvent) => {
      const { chosen: before, selected: current } = latest.current;
      if (event?.shiftKey) {
        event.preventDefault();
        range(id);
        return;
      }
      first.current = id;
      if (event && (event.ctrlKey || event.metaKey)) {
        const next = new Set(before);
        if (next.delete(id))
          choose([...next], current === id ? ([...next].at(-1) ?? null) : current);
        else choose([...next, id], id);
        return;
      }
      if (event?.button === 2 && before.has(id)) {
        choose([...before], id);
        return;
      }
      select(id);
    },
    [choose, range, select],
  );

  const onKeyDown = (event: KeyboardEvent) => {
    const at = visible.findIndex((download) => download.id === selected);
    const current = visible[at];
    if (!(event.target instanceof Element && event.target.closest('button'))) {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'a') {
        event.preventDefault();
        choose(
          visible.map((download) => download.id),
          selected ?? visible[0]?.id ?? null,
        );
        return;
      }
      if (event.key === 'Escape' && picked.length > 1) {
        event.preventDefault();
        select(selected);
        return;
      }
      if (event.key === ' ' && picked.length > 0) {
        event.preventDefault();
        const running = picked.filter(canPause);
        if (running.length > 0) pause(running);
        else resume(picked.filter(canResume));
        return;
      }
      if (event.key === 'Delete' && picked.length > 0) {
        event.preventDefault();
        remove(picked, event.shiftKey);
        const last = visible.findLastIndex((download) => chosen.has(download.id));
        const rest = visible.slice(last + 1).find((download) => !chosen.has(download.id));
        const before = visible.findLast((download) => !chosen.has(download.id));
        select((rest ?? before)?.id ?? null);
        return;
      }
      if (current && event.key === 'Enter') {
        event.preventDefault();
        useDock.getState().showDetails(true);
        return;
      }
      if (current && event.key === 'F2' && current.kind !== 'torrent') {
        event.preventDefault();
        useDock.getState().setRenaming(current.id);
        return;
      }
    }
    const page = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 0) / ROW_HEIGHT) - 1);
    const steps: Record<string, number> = {
      ArrowDown: at + 1,
      ArrowUp: at < 0 ? visible.length - 1 : at - 1,
      PageDown: at + page,
      PageUp: at - page,
      Home: 0,
      End: visible.length - 1,
    };
    const wanted = steps[event.key];
    if (wanted === undefined || visible.length === 0) return;
    event.preventDefault();
    const index = Math.min(visible.length - 1, Math.max(0, wanted));
    const next = visible[index];
    if (!next) return;
    if (event.shiftKey) range(next.id);
    else {
      first.current = next.id;
      select(next.id);
    }
    virtual.scrollToIndex(index);
  };

  const motionOf = (id: number, index: number) => {
    if (!known.current.has(id)) return 'row row-new';
    return entry.cascading && index < CASCADE_ROWS ? 'row row-cascade' : 'row';
  };

  return (
    <Card
      table
      label={VIEW_NAMES[view]}
      order={1}
      className={`relative flex flex-1 flex-col overflow-hidden ${className}`}
      title={
        <>
          <Flip>{VIEW_NAMES[view]}</Flip>
          {visible.length > 0 && (
            <span className="figure ml-2 font-normal text-faint">{count(visible.length)}</span>
          )}
        </>
      }
      aside={
        <div className="flex min-w-0 items-center gap-1.5">
          <ActiveFilters />
          <FilterButton downloads={inView} />
        </div>
      }
    >
      {visible.length === 0 && leaving.length === 0 ? (
        <Empty key={scope} view={view} />
      ) : (
        <ContextMenu.Root>
          <SortableColumns />
          <ContextMenu.Trigger
            ref={scroller}
            role="listbox"
            aria-label="Downloads"
            aria-multiselectable="true"
            aria-activedescendant={selected === null ? undefined : `download-${selected}`}
            tabIndex={0}
            onKeyDown={onKeyDown}
            className="scroll-area min-h-0 flex-1 overflow-x-hidden overflow-y-auto outline-none"
          >
            <div key={scope} className="relative" style={{ height: virtual.getTotalSize() }}>
              {leaving.map(({ download, index }) => (
                <div
                  key={`gone-${download.id}`}
                  aria-hidden="true"
                  className="row-gone absolute inset-x-0 top-0"
                  style={{ height: ROW_HEIGHT, transform: `translateY(${index * ROW_HEIGHT}px)` }}
                >
                  <DownloadRow download={download} selected={false} onSelect={onSelect} />
                </div>
              ))}
              {virtual.getVirtualItems().map((item) => {
                const download = visible[item.index];
                return (
                  download && (
                    <div
                      key={item.key}
                      className={`${motionOf(download.id, item.index)} absolute inset-x-0 top-0`}
                      style={
                        {
                          height: ROW_HEIGHT,
                          transform: `translateY(${item.start}px)`,
                          '--order': item.index,
                        } as CSSProperties
                      }
                    >
                      <DownloadRow
                        download={download}
                        selected={chosen.has(download.id)}
                        onSelect={onSelect}
                      />
                    </div>
                  )
                );
              })}
            </div>
          </ContextMenu.Trigger>
          <DownloadMenu downloads={picked} />
        </ContextMenu.Root>
      )}
      <SelectionBar downloads={picked} />
    </Card>
  );
}
