import { CircleNotch } from '@phosphor-icons/react';
import { type FormEvent, type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { addFound, addLinks, chooseTorrents, NO_WISHES } from '@/lib/actions';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Sheet } from '@/ui/Sheet';
import { AddOptions } from './AddOptions';
import { FoundPicker, totalOf } from './FoundPicker';
import { countLinks, LOOKS_LIKE_LINKS } from './links';
import { StreamPicker } from './StreamPicker';
import { TokenForm } from './TokenForm';
import { useLook } from './useLook';

function AddForm({ start, onDone }: { start: string; onDone: () => void }) {
  const id = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useState(start);
  const [busy, setBusy] = useState(false);
  const [wishes, setWishes] = useState(NO_WISHES);
  const amount = countLinks(text);
  const { look, chosen, setChosen, lookAgain } = useLook(text);
  const found = look.is === 'found' ? look.found : null;
  const stream = look.is === 'stream' ? look.stream : null;
  const files = found?.files.filter(({ path }) => chosen.has(path)) ?? [];
  const ready = found ? files.length > 0 : text.trim() !== '' && look.is !== 'looking';

  useEffect(() => {
    field.current?.focus();
    if (start) return;
    let current = true;
    navigator.clipboard?.readText().then(
      (copied) => {
        if (!current || !LOOKS_LIKE_LINKS.test(copied)) return;
        setText((typed) => typed || copied.trim());
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [start]);

  const write = (next: string) => {
    setText(next);
    setWishes((current) => ({ ...current, name: null, stream: null }));
  };
  const submit = async () => {
    if (!ready || busy) return;
    setBusy(true);
    if (found) {
      const added = await addFound(files, found.folder, wishes);
      setBusy(false);
      if (added) onDone();
      return;
    }
    const { leftover } = await addLinks(
      text,
      stream ? wishes : { ...wishes, name: null, stream: null },
    );
    setBusy(false);
    if (leftover) setText(leftover);
    else onDone();
  };
  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    void submit();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== 'Enter' || event.shiftKey) return;
    event.preventDefault();
    void submit();
  };

  return (
    <form onSubmit={onSubmit} className="grid gap-4">
      <div className="grid gap-2">
        <label htmlFor={id} className="text-muted">
          One link or many: web, FTP, SFTP, magnet or video stream.
        </label>
        <textarea
          ref={field}
          id={id}
          aria-label="Links to download"
          rows={found || stream ? 1 : 5}
          value={text}
          onChange={(event) => write(event.target.value)}
          onKeyDown={onKeyDown}
          placeholder="https://"
          spellCheck={false}
          className="field scroll-area w-full resize-none px-4 py-3 break-all"
        />
      </div>
      {look.is === 'looking' && (
        <p role="status" className="flex items-center gap-2.5 text-muted">
          <CircleNotch size={17} className="shrink-0 animate-spin" />
          Looking at the link
        </p>
      )}
      {look.is === 'problem' && (
        <p role="alert" className="text-fail">
          {look.why}
        </p>
      )}
      {look.is === 'needs_token' && (
        <TokenForm key={look.site} site={look.site} hadOne={look.hadOne} onSaved={lookAgain} />
      )}
      {found && (
        <FoundPicker found={found} chosen={chosen} onChoose={setChosen} onVersion={setText} />
      )}
      {stream && (
        <StreamPicker
          menu={stream}
          name={wishes.name ?? null}
          wish={wishes.stream ?? null}
          onChange={(change) => setWishes((current) => ({ ...current, ...change }))}
        />
      )}
      <AddOptions
        wishes={wishes}
        onChange={(change) => setWishes((current) => ({ ...current, ...change }))}
      />
      <div className="sticky -bottom-6 -mx-6 -mb-6 flex flex-wrap items-center justify-between gap-3 bg-card px-6 pt-2 pb-6">
        <Button onClick={() => void chooseTorrents(wishes).then((added) => added > 0 && onDone())}>
          Torrent file
        </Button>
        {found && <p className="figure ml-auto text-muted">{totalOf(files)}</p>}
        <Button type="submit" tone="main" disabled={busy || !ready}>
          {wishes.paused ? 'Add' : amount > 1 ? `Download ${amount} files` : 'Download'}
        </Button>
      </div>
    </form>
  );
}

export function AddSheet() {
  const adding = useDock((state) => state.adding);
  const setAdding = useDock((state) => state.setAdding);
  const close = () => setAdding(null);
  return (
    <Sheet wide title="Add downloads" open={adding !== null} onClose={close}>
      <AddForm start={adding ?? ''} onDone={close} />
    </Sheet>
  );
}
