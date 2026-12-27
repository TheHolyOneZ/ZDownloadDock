import { CaretRight } from '@phosphor-icons/react';
import { useDeferredValue, useEffect, useMemo, useState } from 'react';
import licences from '@/assets/licences.json?url';
import { count } from '@/lib/format';
import { Sheet } from '@/ui/Sheet';

interface Part {
  name: string;
  version: string;
  licence: string;
  texts: number[];
}

interface Library {
  list: Part[];
  texts: string[];
}

function Row({ part, texts }: { part: Part; texts: readonly string[] }) {
  const [open, setOpen] = useState(false);
  return (
    <li className="border-t border-high first:border-0 [content-visibility:auto] [contain-intrinsic-size:auto_2.25rem]">
      <button
        type="button"
        aria-expanded={open}
        disabled={part.texts.length === 0}
        onClick={() => setOpen(!open)}
        className="flex min-h-9 w-full items-center gap-2 py-1.5 text-left"
      >
        <CaretRight
          size={10}
          weight="bold"
          className={`shrink-0 text-muted transition-transform duration-200 ${open ? 'rotate-90' : ''} ${part.texts.length === 0 ? 'invisible' : ''}`}
        />
        <span className="min-w-0 flex-1 truncate">
          {part.name} <span className="text-faint">{part.version}</span>
        </span>
        <span className="max-w-1/2 truncate text-sm text-muted" title={part.licence}>
          {part.licence}
        </span>
      </button>
      {open &&
        part.texts.map((text) => (
          <pre
            key={text}
            className="selectable mb-3 max-h-80 overflow-y-auto rounded-inner bg-ground p-3 text-xs whitespace-pre-wrap text-muted [overflow-wrap:anywhere]"
          >
            {texts[text]}
          </pre>
        ))}
    </li>
  );
}

function List() {
  const [library, setLibrary] = useState<Library | null>(null);
  const [search, setSearch] = useState('');
  const wanted = useDeferredValue(search.trim().toLowerCase());
  useEffect(() => {
    void fetch(licences)
      .then((answer) => answer.json())
      .then(setLibrary);
  }, []);
  const shown = useMemo(
    () =>
      library?.list.filter(({ name, licence }) =>
        `${name} ${licence}`.toLowerCase().includes(wanted),
      ) ?? [],
    [library, wanted],
  );
  return (
    <div className="grid gap-3">
      <p className="text-muted">
        ZDownloadDock is free software under the GNU General Public License, version 3 or later. It
        contains the work of others{library ? ` in ${count(library.list.length)} parts` : ''}.
      </p>
      <input
        type="search"
        aria-label="Search the licences"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
        placeholder="Search"
        className="field h-9 px-3.5"
      />
      <ul className="scroll-area h-[46vh] overflow-y-auto rounded-inner bg-raised px-3.5">
        {library &&
          shown.map((part) => (
            <Row key={`${part.name} ${part.version}`} part={part} texts={library.texts} />
          ))}
      </ul>
    </div>
  );
}

export function Licences({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Sheet wide title="Licences" open={open} onClose={onClose}>
      <List />
    </Sheet>
  );
}
