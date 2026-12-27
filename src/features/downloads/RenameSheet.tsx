import { type FormEvent, useId, useRef, useState } from 'react';
import { renameFile } from '@/lib/actions';
import type { Download } from '@/lib/bindings';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { CONTROL, Field } from '@/ui/Entry';
import { Sheet } from '@/ui/Sheet';

function RenameForm({ download, onDone }: { download: Download; onDone: () => void }) {
  const id = useId();
  const [name, setName] = useState(download.name);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    if (name.trim() === download.name) {
      onDone();
      return;
    }
    setBusy(true);
    try {
      await renameFile(download, name.trim());
      onDone();
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
      setBusy(false);
    }
  };
  return (
    <form onSubmit={onSubmit} className="grid gap-4">
      <Field label="File name" id={id} problem={problem}>
        <input
          id={id}
          value={name}
          onChange={(event) => {
            setName(event.target.value);
            setProblem(null);
          }}
          onFocus={(event) => {
            const end = download.name.lastIndexOf('.');
            event.target.setSelectionRange(0, end > 0 ? end : download.name.length);
          }}
          aria-invalid={problem !== null}
          autoComplete="off"
          spellCheck={false}
          className={CONTROL}
        />
      </Field>
      <div className="flex justify-end">
        <Button type="submit" tone="main" disabled={busy || !name.trim()}>
          Rename
        </Button>
      </div>
    </form>
  );
}

export function RenameSheet() {
  const id = useDock((state) => state.renaming);
  const setRenaming = useDock((state) => state.setRenaming);
  const current = useDock((state) => state.downloads.find((download) => download.id === id));
  const last = useRef<Download | null>(null);
  if (current) last.current = current;
  const shown = last.current;
  const close = () => setRenaming(null);
  if (!shown) return null;
  return (
    <Sheet title="Rename" open={current !== undefined} onClose={close}>
      <RenameForm key={shown.id} download={shown} onDone={close} />
    </Sheet>
  );
}
