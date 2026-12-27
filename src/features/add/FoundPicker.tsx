import { GithubLogo, MagnifyingGlass, PuzzlePiece, Robot, SealCheck } from '@phosphor-icons/react';
import { useMemo, useState } from 'react';
import type { Found, FoundFile } from '@/lib/bindings';
import { bytes, count, plural } from '@/lib/format';
import { Check } from '@/ui/Check';
import { Picker } from '@/ui/Picker';

const MOST_ROWS = 400;
const SIGNS = { github: GithubLogo, hugging_face: Robot, plugin: PuzzlePiece };

export function totalOf(files: readonly FoundFile[]): string {
  const known = files.reduce((sum, file) => sum + (file.size ?? 0), 0);
  const words = plural(files.length, 'file');
  return known > 0 ? `${words}, ${bytes(known)}` : words;
}

export function firstChoice(found: Found): ReadonlySet<string> {
  return new Set(found.files.filter((file) => file.suggested).map((file) => file.path));
}

interface FoundPickerProps {
  found: Found;
  chosen: ReadonlySet<string>;
  onChoose: (chosen: ReadonlySet<string>) => void;
  onVersion: (link: string) => void;
}

export function FoundPicker({ found, chosen, onChoose, onVersion }: FoundPickerProps) {
  const [search, setSearch] = useState('');
  const shown = useMemo(() => {
    const words = search.toLowerCase().split(/\s+/).filter(Boolean);
    return found.files.filter((file) =>
      words.every((word) => file.path.toLowerCase().includes(word)),
    );
  }, [found, search]);
  const all = shown.length > 0 && shown.every((file) => chosen.has(file.path));
  const toggle = (path: string, on: boolean) => {
    const next = new Set(chosen);
    if (on) next.add(path);
    else next.delete(path);
    onChoose(next);
  };
  const toggleShown = () => {
    const next = new Set(chosen);
    for (const { path } of shown) {
      if (all) next.delete(path);
      else next.add(path);
    }
    onChoose(next);
  };
  const Site = SIGNS[found.site];

  return (
    <section aria-label="Files to choose from" className="grid min-w-0 gap-3">
      <div className="flex items-center gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-full bg-raised">
          <Site size={20} />
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="truncate font-semibold">{found.title}</h3>
          <p className="truncate text-sm text-muted">{found.about}</p>
        </div>
        {found.versions.length > 1 && (
          <Picker
            label="Version"
            value={found.versions.find(({ name }) => name === found.version)?.link ?? ''}
            options={found.versions.map(({ name, link }) => ({ value: link, label: name }))}
            onChange={onVersion}
          />
        )}
      </div>
      <div className="flex items-center gap-2">
        <div className="relative min-w-0 flex-1">
          <MagnifyingGlass
            size={15}
            className="pointer-events-none absolute top-1/2 left-3.5 -translate-y-1/2 text-muted"
          />
          <input
            type="search"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="Filter"
            aria-label="Filter the files"
            className="field h-9 w-full pr-3 pl-9"
          />
        </div>
        <button
          type="button"
          onClick={toggleShown}
          disabled={shown.length === 0}
          className="pressable h-9 shrink-0 rounded-full px-3 font-medium hover:bg-raised disabled:opacity-45"
        >
          {all ? 'Select none' : search ? 'Select these' : 'Select all'}
        </button>
      </div>
      <ul className="scroll-area max-h-[min(21rem,38vh)] overflow-y-auto rounded-inner bg-raised px-3 py-1">
        {shown.slice(0, MOST_ROWS).map((file) => (
          <li
            key={file.path}
            className="flex items-center gap-3 border-t border-line py-1.5 first:border-0"
          >
            <div className="min-w-0 flex-1 break-all">
              <Check
                label={file.path}
                checked={chosen.has(file.path)}
                onChange={(on) => toggle(file.path, on)}
              />
            </div>
            {file.checksum && (
              <SealCheck
                size={15}
                className="shrink-0 text-muted"
                aria-label="Is checked after the download"
              />
            )}
            <span className="figure w-18 shrink-0 text-right text-muted">
              {file.size === null ? '' : bytes(file.size)}
            </span>
          </li>
        ))}
        {shown.length === 0 && <li className="py-3 text-muted">No file fits.</li>}
        {shown.length > MOST_ROWS && (
          <li className="border-t border-line py-2.5 text-muted">
            And {count(shown.length - MOST_ROWS)} more. Use the filter to see them.
          </li>
        )}
      </ul>
    </section>
  );
}
