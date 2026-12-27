import { ArrowCounterClockwise, CaretRight } from '@phosphor-icons/react';
import { type CSSProperties, useEffect, useMemo, useState } from 'react';
import { attempt, undoBatch } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import { moment, plural } from '@/lib/format';
import { type Batch, batches, describeChange, list } from '@/lib/order';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';

const PAGE = 40;
const CASCADE = 12;
const ENTRIES = 50;

function Row({ batch, order }: { batch: Batch; order: number }) {
  const [open, setOpen] = useState(false);
  const names = useDock((state) => state.order);
  const [first] = batch.entries;
  if (!first) return null;
  const alone = batch.entries.length === 1;
  const words = first.changes.map((change) => describeChange(change, names)).join(', ');
  return (
    <li className="rise row-line relative" style={{ '--order': order } as CSSProperties}>
      <div className="flex min-h-14 items-center gap-3 px-3 py-2">
        <button
          type="button"
          aria-expanded={open}
          aria-label={open ? 'Show less' : 'Show more'}
          onClick={() => setOpen(!open)}
          className="flex min-w-0 flex-1 items-center gap-3 text-left"
        >
          <CaretRight
            size={12}
            weight="bold"
            className={`shrink-0 text-muted transition-transform duration-200 ${open ? 'rotate-90' : ''}`}
          />
          <span className={`min-w-0 flex-1 ${batch.undone ? 'opacity-55' : ''}`}>
            <span className="block truncate font-semibold">
              {alone ? first.name : plural(batch.entries.length, 'download')}
            </span>
            <span className="block truncate text-muted">
              {batch.because.length > 0 ? list(batch.because, 'and') : 'By you'}: {words}
            </span>
          </span>
        </button>
        <span className="figure shrink-0 text-muted">{moment(batch.at)}</span>
        {batch.undone ? (
          <span className="w-21 shrink-0 text-center text-muted">Undone</span>
        ) : (
          <Button className="w-21" onClick={() => undoBatch(batch.id)}>
            <ArrowCounterClockwise size={13} weight="bold" />
            Undo
          </Button>
        )}
      </div>
      {open && (
        <ul className="rise mb-3 ml-9 grid gap-2 pr-3">
          {batch.entries.slice(0, ENTRIES).map((entry) => (
            <li key={entry.id}>
              <p className="font-medium [overflow-wrap:anywhere]">{entry.name}</p>
              {entry.changes.map((change) => (
                <p key={change.what} className="text-sm text-muted [overflow-wrap:anywhere]">
                  {describeChange(change, names)}
                </p>
              ))}
            </li>
          ))}
          {batch.entries.length > ENTRIES && (
            <li className="text-muted">And {batch.entries.length - ENTRIES} more</li>
          )}
        </ul>
      )}
    </li>
  );
}

export function History() {
  const activity = useDock((state) => state.activity);
  const all = useMemo(() => batches(activity ?? []), [activity]);
  const [shown, setShown] = useState(PAGE);

  useEffect(() => {
    attempt(ask(commands.activity()).then((found) => useDock.setState({ activity: found })));
  }, []);

  if (activity === null) return null;
  return (
    <Card
      table
      title={all.length > 0 ? 'What was changed' : undefined}
      label="History"
      order={1}
      className={all.length > 0 ? 'shrink-0' : 'flex flex-1 flex-col'}
      aside={
        <Button
          className="-my-2"
          onClick={() =>
            attempt(ask(commands.clearActivity()).then(() => useDock.setState({ activity: [] })))
          }
        >
          Clear
        </Button>
      }
    >
      {all.length === 0 ? (
        <div className="rise grid flex-1 place-content-center justify-items-center gap-1.5 p-8 text-center">
          <h3 className="text-xl font-medium">Nothing was changed yet</h3>
          <p className="max-w-[52ch] text-muted">
            Everything your rules and categories do shows up here, and you can take it back.
          </p>
        </div>
      ) : (
        <>
          <ul>
            {all.slice(0, shown).map((batch, index) => (
              <Row key={batch.id} batch={batch} order={Math.min(index, CASCADE)} />
            ))}
          </ul>
          {all.length > shown && (
            <button
              type="button"
              onClick={() => setShown(shown + PAGE)}
              className="pressable mt-1 h-9 w-full rounded-[0.7rem] font-medium text-muted hover:bg-raised hover:text-text"
            >
              Show more
            </button>
          )}
        </>
      )}
    </Card>
  );
}
