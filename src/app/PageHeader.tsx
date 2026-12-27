import { CornersIn, CornersOut, MagnifyingGlass, Minus, Plus, X } from '@phosphor-icons/react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Attention } from '@/features/attention/Attention';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Flip } from '@/ui/Flip';
import { IconButton } from '@/ui/IconButton';

function Search() {
  const search = useDock((state) => state.search);
  const setSearch = useDock((state) => state.setSearch);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'f') {
        event.preventDefault();
        field.current?.select();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return (
    <div className="relative">
      <MagnifyingGlass
        size={15}
        className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
      />
      <input
        ref={field}
        type="search"
        value={search}
        onChange={(event) => setSearch(event.target.value)}
        onKeyDown={(event) => event.key === 'Escape' && setSearch('')}
        placeholder="Search"
        aria-label="Search downloads"
        className={`field h-9 border-high! pr-3 pl-9 transition-[width] duration-300 ease-(--ease-snap) focus:w-56 [&::-webkit-search-cancel-button]:hidden ${
          search ? 'w-56' : 'w-26'
        }`}
      />
    </div>
  );
}

function useMaximized(): boolean {
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const look = () => void getCurrentWindow().isMaximized().then(setMaximized);
    look();
    window.addEventListener('resize', look);
    return () => window.removeEventListener('resize', look);
  }, []);
  return maximized;
}

export function PageHeader({ title, subtitle }: { title: string; subtitle: ReactNode }) {
  const setAdding = useDock((state) => state.setAdding);
  const maximized = useMaximized();
  return (
    <header
      data-tauri-drag-region
      className="grid shrink-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2.5 pt-5 pr-4 pl-1.5"
    >
      <h1 className="pointer-events-none truncate text-3xl font-medium">
        <Flip>{title}</Flip>
      </h1>
      <div className="flex items-center gap-2.5">
        <Search />
        <Attention />
        <Button tone="main" onClick={() => setAdding('')} aria-label="Add">
          <Plus size={15} weight="bold" />
          <span className="max-[820px]:hidden">Add links</span>
        </Button>
        <div className="ml-1 flex h-9 items-center">
          <IconButton
            label="Minimize"
            icon={<Minus size={15} />}
            onClick={() => void getCurrentWindow().minimize()}
          />
          <IconButton
            label={maximized ? 'Restore' : 'Maximize'}
            icon={maximized ? <CornersIn size={15} /> : <CornersOut size={15} />}
            onClick={() => void getCurrentWindow().toggleMaximize()}
          />
          <IconButton
            label="Close"
            icon={<X size={15} />}
            onClick={() => void getCurrentWindow().close()}
          />
        </div>
      </div>
      <div className="pointer-events-none col-span-2 flex min-w-0 text-muted">{subtitle}</div>
    </header>
  );
}
