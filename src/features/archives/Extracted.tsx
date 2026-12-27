import { FolderOpen, X } from '@phosphor-icons/react';
import { type CSSProperties, useState } from 'react';
import { actOnExtraction, showExtraction } from '@/lib/actions';
import type { Extraction } from '@/lib/bindings';
import { bytes, count, moment, plural } from '@/lib/format';
import { useMoments } from '@/lib/moments';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { IconButton } from '@/ui/IconButton';

const PAGE = 50;
const CASCADE = 12;

const COLUMNS =
  'grid items-center gap-5 px-3 grid-cols-[minmax(0,2fr)_minmax(0,1.5fr)_6rem_5rem_6.5rem_4.25rem] @max-[52rem]:grid-cols-[minmax(0,1fr)_5.5rem_5rem_6.5rem_4.25rem] @max-[52rem]:gap-4';

const WHERE = '@max-[52rem]:hidden';

function Row({ extraction, order }: { extraction: Extraction; order: number }) {
  const fresh = useMoments((state) => state.unpacked.has(extraction.id));
  const { skipped, removed, place } = extraction;
  return (
    <li
      className={`rise row-line group relative h-10.5 rounded-[0.7rem] transition-colors duration-100 hover:bg-raised ${COLUMNS} ${fresh ? 'just-done' : ''}`}
      style={{ '--order': order } as CSSProperties}
    >
      <span className="flex min-w-0 items-baseline gap-2.5">
        <span className="truncate font-semibold" title={extraction.path}>
          {extraction.name}
        </span>
        {removed && <span className="shrink-0 text-xs text-faint">archive deleted</span>}
      </span>
      <span className={`truncate text-muted ${WHERE}`} title={place ?? undefined}>
        {place}
      </span>
      <span
        className="figure truncate text-right"
        title={
          skipped > 0
            ? `${plural(skipped, 'entry').replace('entrys', 'entries')} left out: links or devices that have no place in a folder.`
            : undefined
        }
      >
        {plural(extraction.files, 'file')}
        {skipped > 0 && '*'}
      </span>
      <span className="figure text-right">{bytes(extraction.bytes)}</span>
      <span className="figure truncate text-right text-muted">
        {extraction.finishedAt !== null && moment(extraction.finishedAt)}
      </span>
      <span className="flex justify-end">
        <IconButton
          label="Show in folder"
          icon={<FolderOpen size={17} />}
          onClick={() => showExtraction(extraction)}
        />
        <IconButton
          label="Remove from list"
          icon={<X size={15} />}
          onClick={() => actOnExtraction(extraction, 'remove')}
          className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
        />
      </span>
    </li>
  );
}

export function Extracted({ done, onClear }: { done: readonly Extraction[]; onClear: () => void }) {
  const [shown, setShown] = useState(PAGE);
  return (
    <Card
      table
      label="Extracted"
      order={3}
      className="shrink-0"
      title={
        <>
          Extracted
          <span className="figure ml-2 font-normal text-faint">{count(done.length)}</span>
        </>
      }
      aside={
        <Button className="-my-2" onClick={onClear}>
          Clear the list
        </Button>
      }
    >
      <div aria-hidden="true" className={`${COLUMNS} h-8 text-xs text-faint`}>
        <span>Name</span>
        <span className={WHERE}>Extracted to</span>
        <span className="text-right">Content</span>
        <span className="text-right">Size</span>
        <span className="text-right">When</span>
      </div>
      <ul>
        {done.slice(0, shown).map((extraction, index) => (
          <Row key={extraction.id} extraction={extraction} order={Math.min(index, CASCADE)} />
        ))}
      </ul>
      {done.length > shown && (
        <button
          type="button"
          onClick={() => setShown(shown + PAGE)}
          className="pressable mt-1 h-9 w-full rounded-[0.7rem] font-medium text-muted hover:bg-raised hover:text-text"
        >
          Show more
        </button>
      )}
    </Card>
  );
}
