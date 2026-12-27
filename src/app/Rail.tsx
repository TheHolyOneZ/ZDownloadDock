import {
  Archive,
  CalendarBlank,
  DownloadSimple,
  FlowArrow,
  GearSix,
  HouseSimple,
  type Icon,
  ShareNetwork,
  SidebarSimple,
} from '@phosphor-icons/react';
import { motion } from 'motion/react';
import { type PointerEvent, useCallback, useEffect, useRef } from 'react';
import { attempt } from '@/lib/actions';
import { useMedia } from '@/lib/appearance';
import { belongs, type Page, useDock } from '@/lib/store';
import { useTraffic } from '@/lib/traffic';
import { IconButton } from '@/ui/IconButton';
import { Mark } from '@/ui/Mark';

const PAGES: readonly { page: Page; label: string; icon: Icon }[] = [
  { page: 'overview', label: 'Overview', icon: HouseSimple },
  { page: 'downloads', label: 'Downloads', icon: DownloadSimple },
  { page: 'archives', label: 'Archives', icon: Archive },
  { page: 'automation', label: 'Automation', icon: FlowArrow },
  { page: 'schedule', label: 'Schedule', icon: CalendarBlank },
  { page: 'networks', label: 'Networks', icon: ShareNetwork },
  { page: 'settings', label: 'Settings', icon: GearSix },
];

const ROUND = 2 * Math.PI * 15;
const PULL = 36;
const LABEL = 'truncate font-medium transition-opacity duration-150';

function Running({ wide }: { wide: boolean }) {
  const downloads = useDock((state) => state.downloads);
  const setView = useDock((state) => state.setView);
  const flows = useTraffic((state) => state.flows);
  const running = downloads.filter((download) => belongs(download, 'active'));
  if (running.length === 0) return null;
  const sized = running.filter((download) => download.totalBytes !== null);
  const total = sized.reduce((sum, download) => sum + (download.totalBytes ?? 0), 0);
  const done = sized.reduce(
    (sum, download) => sum + (flows.get(download.id)?.doneBytes ?? download.doneBytes),
    0,
  );
  const share = total > 0 ? Math.min(1, done / total) : 0;
  const words = `${running.length} downloading, ${Math.floor(share * 100)}% done`;
  return (
    <div className="pop-in flex w-full items-center">
      <IconButton
        label={words}
        onClick={() => setView('active')}
        className="relative mx-0.5 size-10!"
        icon={
          <>
            <svg viewBox="0 0 36 36" className="absolute inset-0 -rotate-90" aria-hidden="true">
              <circle
                cx="18"
                cy="18"
                r="15"
                fill="var(--raised)"
                stroke="var(--line)"
                strokeWidth="2.5"
              />
              <circle
                cx="18"
                cy="18"
                r="15"
                fill="none"
                stroke="var(--ink)"
                strokeWidth="2.5"
                strokeLinecap="round"
                strokeDasharray={ROUND}
                strokeDashoffset={ROUND * (1 - share)}
                className="transition-[stroke-dashoffset] duration-500 ease-linear"
              />
            </svg>
            <span className="value relative text-xs text-text">{running.length}</span>
          </>
        }
      />
      {wide && (
        <span aria-hidden="true" className={`${LABEL} pl-1 text-sm text-muted`}>
          {Math.floor(share * 100)}% done
        </span>
      )}
    </div>
  );
}

function Edge({ wide, onChange }: { wide: boolean; onChange: (wide: boolean) => void }) {
  const from = useRef<number | null>(null);
  const move = (event: PointerEvent<HTMLDivElement>) => {
    if (from.current === null) return;
    const pulled = event.clientX - from.current;
    if (Math.abs(pulled) < PULL || pulled > 0 === wide) return;
    from.current = event.clientX;
    onChange(pulled > 0);
  };
  const end = () => {
    from.current = null;
  };
  return (
    <div
      aria-hidden="true"
      onPointerDown={(event) => {
        from.current = event.clientX;
        event.currentTarget.setPointerCapture(event.pointerId);
      }}
      onPointerMove={move}
      onPointerUp={end}
      onPointerCancel={end}
      onDoubleClick={() => onChange(!wide)}
      className="group absolute inset-y-0 -right-1 w-3 cursor-ew-resize touch-none"
    >
      <span className="absolute top-1/2 left-1/2 h-10 w-1 -translate-1/2 rounded-full bg-high opacity-0 transition-opacity duration-150 group-hover:opacity-100" />
    </div>
  );
}

export function Rail() {
  const current = useDock((state) => state.page);
  const setPage = useDock((state) => state.setPage);
  const wanted = useDock((state) => state.settings?.wideRail ?? false);
  const changeSettings = useDock((state) => state.changeSettings);
  const small = useMedia('(max-width: 899px)');
  const wide = wanted && !small;
  const change = useCallback(
    (wideRail: boolean) => attempt(changeSettings({ wideRail })),
    [changeSettings],
  );

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey)) return;
      if (event.key.toLowerCase() === 'b' && !small) {
        event.preventDefault();
        change(!wide);
        return;
      }
      const chosen = PAGES[Number(event.key) - 1];
      if (!chosen) return;
      event.preventDefault();
      setPage(chosen.page);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [setPage, change, wide, small]);

  return (
    <nav
      aria-label="Pages"
      className={`relative flex shrink-0 flex-col px-4 pt-5 pb-4 transition-[width] duration-250 ease-(--ease-snap) ${
        wide ? 'w-54' : 'w-19'
      }`}
    >
      <div data-tauri-drag-region className="flex h-9 items-center">
        <span className="pointer-events-none grid w-11 shrink-0 place-items-center">
          <Mark />
        </span>
        <span className={`pointer-events-none ${LABEL} ${wide ? '' : 'opacity-0'} font-semibold`}>
          ZDownloadDock
        </span>
      </div>
      <ul className="mt-4 grid gap-1">
        {PAGES.map(({ page, label, icon: PageIcon }) => {
          const selected = page === current;
          return (
            <li key={page} className="relative">
              {selected && (
                <motion.span
                  layoutId="page"
                  layoutDependency={page}
                  transition={{ type: 'spring', stiffness: 520, damping: 40 }}
                  className="pointer-events-none absolute inset-0 rounded-full bg-high"
                />
              )}
              <button
                type="button"
                aria-label={label}
                aria-current={selected ? 'page' : undefined}
                data-hint={wide ? undefined : label}
                onClick={() => setPage(page)}
                className={`pressable relative flex h-11 w-full items-center overflow-hidden rounded-full text-left ${
                  selected ? 'text-text' : 'text-muted hover:bg-raised hover:text-text'
                }`}
              >
                <span className="grid w-11 shrink-0 place-items-center">
                  <PageIcon size={19} weight={selected ? 'fill' : 'regular'} />
                </span>
                <span aria-hidden="true" className={`${LABEL} ${wide ? '' : 'opacity-0'}`}>
                  {label}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <div className="mt-auto grid justify-items-start gap-1.5">
        <Running wide={wide} />
        {!small && (
          <IconButton
            label={wide ? 'Hide the names' : 'Show the names'}
            icon={<SidebarSimple size={18} weight={wide ? 'fill' : 'regular'} />}
            onClick={() => change(!wide)}
            className="size-11!"
          />
        )}
      </div>
      {!small && <Edge wide={wide} onChange={change} />}
    </nav>
  );
}
