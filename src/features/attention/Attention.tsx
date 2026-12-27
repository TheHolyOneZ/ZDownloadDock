import { Popover } from '@base-ui/react/popover';
import { Bell } from '@phosphor-icons/react';
import { useMemo, useState } from 'react';
import { explain } from '@/features/downloads/words';
import { needsAccess } from '@/lib/actions';
import { explainExtraction, isLocked, needsYou } from '@/lib/extractions';
import { count } from '@/lib/format';
import { useDock } from '@/lib/store';

const SHOWN = 6;

interface Need {
  key: string;
  at: number;
  name: string;
  why: string;
  open: () => void;
}

export function Attention() {
  const downloads = useDock((state) => state.downloads);
  const setView = useDock((state) => state.setView);
  const select = useDock((state) => state.select);
  const showDetails = useDock((state) => state.showDetails);
  const setAsking = useDock((state) => state.setAsking);
  const [open, setOpen] = useState(false);
  const setPage = useDock((state) => state.setPage);
  const setUnlocking = useDock((state) => state.setUnlocking);
  const extractions = useDock((state) => state.extractions);
  const needs = useMemo((): Need[] => {
    const failed = downloads
      .filter((download) => download.status === 'failed')
      .map((download) => ({
        key: `download ${download.id}`,
        at: download.finishedAt ?? 0,
        name: download.name,
        why: explain(download),
        open: () => {
          setView('failed');
          select(download.id);
          if (needsAccess(download)) setAsking(download.id);
          else showDetails(true);
        },
      }));
    const stuck = extractions
      .filter((extraction) => needsYou(extraction, downloads))
      .map((extraction) => ({
        key: `archive ${extraction.id}`,
        at: extraction.finishedAt ?? extraction.createdAt,
        name: extraction.name,
        why: extraction.state === 'waiting' ? 'A part is missing' : explainExtraction(extraction),
        open: () => {
          setPage('archives');
          if (isLocked(extraction)) setUnlocking(extraction.id);
        },
      }));
    return [...failed, ...stuck].sort((a, b) => b.at - a.at);
  }, [downloads, extractions, select, setAsking, setPage, setUnlocking, setView, showDetails]);
  const [all, setAll] = useState(false);

  return (
    <Popover.Root
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) setAll(false);
      }}
    >
      <Popover.Trigger
        aria-label={needs.length === 0 ? 'Nothing needs you' : `${needs.length} need you`}
        className="pressable relative grid size-9 shrink-0 place-items-center rounded-full text-muted hover:bg-raised hover:text-text data-popup-open:bg-raised"
      >
        <Bell size={18} />
        {needs.length > 0 && (
          <span className="pop-in absolute top-1.5 right-1.5 size-2 rounded-full bg-fail ring-2 ring-ground" />
        )}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={8} className="z-50">
          <Popover.Popup className="sheet w-80 rounded-card p-2 outline-none">
            <Popover.Title className="px-3 pt-2.5 pb-2 text-lg font-semibold">
              {needs.length === 0 ? 'Nothing needs you' : 'Needs your attention'}
            </Popover.Title>
            {needs.length === 0 && (
              <p className="px-3 pb-3 text-muted">
                Failed downloads, login requests and locked archives show up here.
              </p>
            )}
            <ul className="scroll-area max-h-[60vh] overflow-y-auto">
              {(all ? needs : needs.slice(0, SHOWN)).map((need) => (
                <li key={need.key}>
                  <button
                    type="button"
                    onClick={() => {
                      setOpen(false);
                      need.open();
                    }}
                    className="pressable grid w-full gap-0.5 rounded-inner px-3 py-2 text-left hover:bg-high"
                  >
                    <span className="truncate font-semibold">{need.name}</span>
                    <span className="truncate text-muted">{need.why}</span>
                  </button>
                </li>
              ))}
            </ul>
            {!all && needs.length > SHOWN && (
              <button
                type="button"
                onClick={() => setAll(true)}
                className="pressable mt-1 w-full rounded-inner px-3 py-2 text-left font-medium hover:bg-high"
              >
                Show all {count(needs.length)}
              </button>
            )}
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
