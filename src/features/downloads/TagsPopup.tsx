import { Check, Minus } from '@phosphor-icons/react';
import { type FormEvent, type ReactElement, useMemo, useState } from 'react';
import { changeTags } from '@/lib/actions';
import type { Download } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Popup } from '@/ui/Popup';

const MOST = 60;

export function useKnownTags(): string[] {
  const downloads = useDock((state) => state.downloads);
  return useMemo(() => {
    const found = new Set(downloads.flatMap((download) => download.tags));
    return [...found].sort((a, b) => a.localeCompare(b)).slice(0, MOST);
  }, [downloads]);
}

function TagChoices({ downloads }: { downloads: readonly Download[] }) {
  const known = useKnownTags();
  const [text, setText] = useState('');
  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim()) changeTags(downloads, text.split(','), []);
    setText('');
  };
  return (
    <>
      <form onSubmit={onSubmit} className="p-1">
        <input
          aria-label="New tag"
          value={text}
          onChange={(event) => setText(event.target.value)}
          placeholder="New tag"
          autoComplete="off"
          spellCheck={false}
          className="field h-9 w-full bg-high! px-3.5"
        />
      </form>
      {known.map((tag) => {
        const amount = downloads.filter((download) => download.tags.includes(tag)).length;
        const all = amount === downloads.length;
        return (
          <button
            key={tag}
            type="button"
            aria-pressed={all}
            onClick={() =>
              all ? changeTags(downloads, [], [tag]) : changeTags(downloads, [tag], [])
            }
            className="pressable flex h-8 w-full items-center gap-2.5 rounded-[0.7rem] px-3 text-left hover:bg-high"
          >
            <span className="min-w-0 flex-1 truncate">{tag}</span>
            {all ? (
              <Check size={13} weight="bold" />
            ) : (
              amount > 0 && <Minus size={13} weight="bold" className="text-muted" />
            )}
          </button>
        );
      })}
    </>
  );
}

export function TagsPopup({
  downloads,
  trigger,
  side,
}: {
  downloads: readonly Download[];
  trigger: ReactElement;
  side?: 'top' | 'bottom';
}) {
  return (
    <Popup trigger={trigger} side={side} align="center" className="w-56">
      <TagChoices downloads={downloads} />
    </Popup>
  );
}
