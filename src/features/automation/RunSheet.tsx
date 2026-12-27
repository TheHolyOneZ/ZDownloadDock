import { useEffect, useRef, useState } from 'react';
import { runRules } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Proposal, WhichRules } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { describeChange } from '@/lib/order';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Sheet } from '@/ui/Sheet';

const SHOWN = 100;

interface Run {
  which: WhichRules;
  name: string;
}

function Preview({ run, onDone }: { run: Run; onDone: () => void }) {
  const order = useDock((state) => state.order);
  const [found, setFound] = useState<Proposal[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { which } = run;
  const wordsOf = (error: unknown) => (error instanceof Error ? error.message : String(error));

  useEffect(() => {
    let current = true;
    ask(commands.tryRules(which)).then(
      (proposals) => current && setFound(proposals),
      (error: unknown) =>
        current && setProblem(error instanceof Error ? error.message : String(error)),
    );
    return () => {
      current = false;
    };
  }, [which]);

  const go = async () => {
    setBusy(true);
    try {
      await runRules(which);
      onDone();
    } catch (error) {
      setProblem(wordsOf(error));
      setBusy(false);
    }
  };

  return (
    <div className="grid gap-4">
      <p className="text-muted">
        {found === null
          ? 'Looking through your list'
          : found.length === 0
            ? 'Nothing to do. No download in your list would change.'
            : `This changes ${plural(found.length, 'download')}. Finished files are moved, and you can undo it.`}
      </p>
      {found && found.length > 0 && (
        <ul className="scroll-area -mx-2 max-h-[50vh] overflow-y-auto rounded-inner bg-raised px-4 py-1">
          {found.slice(0, SHOWN).map((proposal) => (
            <li key={proposal.download} className="border-t border-high py-2 first:border-0">
              <p className="truncate font-medium" title={proposal.name}>
                {proposal.name}
              </p>
              {proposal.changes.map((change) => (
                <p key={change.what} className="text-sm text-muted [overflow-wrap:anywhere]">
                  {describeChange(change, order)}
                </p>
              ))}
            </li>
          ))}
          {found.length > SHOWN && (
            <li className="border-t border-high py-2 text-muted">
              And {found.length - SHOWN} more
            </li>
          )}
        </ul>
      )}
      {problem && (
        <p role="alert" className="text-fail">
          {problem}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button onClick={onDone}>{found?.length === 0 ? 'Close' : 'Cancel'}</Button>
        {found && found.length > 0 && (
          <Button tone="main" onClick={() => void go()} disabled={busy}>
            {busy ? 'Working' : 'Do it'}
          </Button>
        )}
      </div>
    </div>
  );
}

export function RunSheet({ run, onClose }: { run: Run | null; onClose: () => void }) {
  const last = useRef(run);
  if (run) last.current = run;
  const shown = last.current;
  if (!shown) return null;
  return (
    <Sheet title={shown.name} open={run !== null} onClose={onClose}>
      <Preview key={`${shown.name} ${run !== null}`} run={shown} onDone={onClose} />
    </Sheet>
  );
}
