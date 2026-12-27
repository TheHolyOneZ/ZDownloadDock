import { type FormEvent, useEffect, useId, useRef, useState } from 'react';
import { unlockArchive } from '@/lib/actions';
import type { Extraction } from '@/lib/bindings';
import { isLocked } from '@/lib/extractions';
import { count } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Check } from '@/ui/Check';
import { CONTROL, Field } from '@/ui/Entry';
import { Sheet } from '@/ui/Sheet';

const PATIENCE = 6000;

function UnlockForm({ extraction, onDone }: { extraction: Extraction; onDone: () => void }) {
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(true);
  const [tried, setTried] = useState<{ at: number | null } | null>(null);
  const [wrong, setWrong] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const others = useDock((state) => state.extractions.filter(isLocked).length - 1);
  const id = useId();
  const { state, finishedAt, progress } = extraction;

  useEffect(() => {
    if (!tried) return;
    if (state === 'failed') {
      if (finishedAt === tried.at) return;
      setTried(null);
      if (!isLocked(extraction)) onDone();
      else {
        setWrong(true);
        field.current?.select();
      }
    } else if (state === 'done' || progress) onDone();
  }, [tried, extraction, state, finishedAt, progress, onDone]);

  useEffect(() => {
    if (!tried) return;
    const timer = setTimeout(onDone, PATIENCE);
    return () => clearTimeout(timer);
  }, [tried, onDone]);

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setWrong(false);
    setTried({ at: finishedAt });
    if (!(await unlockArchive(extraction, password, remember))) setTried(null);
  };

  return (
    <form onSubmit={onSubmit} className="grid gap-4">
      <p className="text-muted [overflow-wrap:anywhere]">{extraction.name}</p>
      <Field
        label="Password"
        id={id}
        problem={wrong ? 'This password does not fit.' : null}
        hint={
          others > 0
            ? `It is also tried on the other ${others === 1 ? 'locked archive' : `${count(others)} locked archives`}.`
            : undefined
        }
      >
        <input
          ref={field}
          id={id}
          type="password"
          value={password}
          onChange={(event) => {
            setPassword(event.target.value);
            setWrong(false);
          }}
          aria-invalid={wrong}
          autoComplete="off"
          className={CONTROL}
        />
      </Field>
      <Check
        label="Remember it for other archives, in this computer’s password store"
        checked={remember}
        onChange={setRemember}
      />
      <div className="mt-1 flex justify-end">
        <Button type="submit" tone="main" disabled={tried !== null || !password}>
          {tried ? 'Trying it' : 'Extract'}
        </Button>
      </div>
    </form>
  );
}

export function UnlockSheet() {
  const id = useDock((state) => state.unlocking);
  const setUnlocking = useDock((state) => state.setUnlocking);
  const current = useDock((state) => state.extractions.find((extraction) => extraction.id === id));
  const last = useRef<Extraction | null>(null);
  const close = useRef(() => setUnlocking(null)).current;
  if (current) last.current = current;
  const shown = last.current;
  if (!shown) return null;
  return (
    <Sheet title="This archive is locked" open={current !== undefined} onClose={close}>
      <UnlockForm key={shown.id} extraction={shown} onDone={close} />
    </Sheet>
  );
}
