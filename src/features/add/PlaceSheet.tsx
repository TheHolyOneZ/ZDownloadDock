import { FolderSimple } from '@phosphor-icons/react';
import { type FormEvent, useMemo, useState } from 'react';
import { attempt, remove } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { Download } from '@/lib/bindings';
import { bytes, plural } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Check } from '@/ui/Check';
import { Picker } from '@/ui/Picker';
import { Sheet } from '@/ui/Sheet';

const AUTOMATIC = '0';
const FEW = 5;

function lastPart(folder: string): string {
  return folder.split(/[/\\]/).findLast(Boolean) ?? folder;
}

function useUsedFolders(current: string): string[] {
  const downloads = useDock((state) => state.downloads);
  const usual = useDock((state) => state.settings?.downloadDirectory ?? state.folder);
  return useMemo(() => {
    const used = downloads.filter((one) => !one.asksPlace).map((one) => one.directory);
    return [...new Set([current, usual, ...used])].slice(0, FEW);
  }, [downloads, usual, current]);
}

function PlaceForm({ downloads, onDone }: { downloads: Download[]; onDone: () => void }) {
  const [first] = downloads;
  const categories = useDock((state) => state.order.categories);
  const changeSettings = useDock((state) => state.changeSettings);
  const [suggested] = useState(first?.directory ?? '');
  const [folder, setFolder] = useState<string | null>(null);
  const [category, setCategory] = useState(AUTOMATIC);
  const [silent, setSilent] = useState(false);
  const [busy, setBusy] = useState(false);
  const known = useUsedFolders(suggested);
  const chosen = folder ?? (category === AUTOMATIC ? suggested : null);
  const ids = downloads.map(({ id }) => id);
  const total = downloads.reduce((sum, one) => sum + (one.totalBytes ?? 0), 0);

  const browse = async () => {
    const next = await commands.chooseFolder();
    if (next) setFolder(next);
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    const place = commands.placeDownloads(
      ids,
      folder,
      category === AUTOMATIC ? null : Number(category),
    );
    attempt(
      ask(place)
        .then(() => (silent ? changeSettings({ askFolder: false }) : undefined))
        .then(onDone)
        .finally(() => setBusy(false)),
    );
  };

  return (
    <form onSubmit={submit} className="grid gap-4">
      <p className="text-muted">
        <span className="font-medium break-all text-text">{first?.name}</span>
        {downloads.length > 1 && ` and ${plural(downloads.length - 1, 'more file')}`}
        {total > 0 && `, ${bytes(total)}`}
      </p>
      <div className="flex items-center gap-1 rounded-[1.125rem] bg-raised pr-1 pl-3.5">
        <FolderSimple size={16} className="shrink-0 text-muted" />
        <p className="selectable min-w-0 flex-1 px-2 py-2 break-all">
          {chosen ?? 'The folder of the category'}
        </p>
        <button
          type="button"
          onClick={() => void browse()}
          className="pressable h-7 shrink-0 rounded-full px-3 font-medium hover:bg-high"
        >
          Change
        </button>
      </div>
      {known.length > 1 && (
        <fieldset className="flex flex-wrap gap-1.5">
          <legend className="sr-only">Folders you used</legend>
          {known.map((one) => (
            <button
              key={one}
              type="button"
              title={one}
              aria-pressed={one === chosen}
              onClick={() => setFolder(one)}
              className="pressable h-8 max-w-44 truncate rounded-full bg-raised px-3 font-medium hover:bg-high aria-pressed:bg-ink aria-pressed:text-on-ink"
            >
              {lastPart(one)}
            </button>
          ))}
        </fieldset>
      )}
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        {categories.length > 0 && (
          <Picker
            label="Category"
            value={category}
            options={[
              { value: AUTOMATIC, label: 'No other category' },
              ...categories.map(({ id, plan }) => ({ value: String(id), label: plan.name })),
            ]}
            onChange={(next) => {
              setCategory(next);
              setFolder(null);
            }}
          />
        )}
        <Check label="Do not ask again" checked={silent} onChange={setSilent} />
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Button
          onClick={() => {
            remove(downloads);
            onDone();
          }}
        >
          Do not download
        </Button>
        <Button type="submit" tone="main" disabled={busy} autoFocus>
          Download
        </Button>
      </div>
    </form>
  );
}

export function PlaceSheet() {
  const placing = useDock((state) => state.placing);
  const setPlacing = useDock((state) => state.setPlacing);
  const downloads = useDock((state) => state.downloads);
  const asking = useMemo(
    () => downloads.filter((one) => one.asksPlace && placing.includes(one.id)),
    [downloads, placing],
  );
  const [shown, setShown] = useState<Download[]>([]);
  if (asking.length > 0 && asking !== shown) setShown(asking);
  const close = () => setPlacing([]);
  return (
    <Sheet title="Where should it go?" open={asking.length > 0} onClose={close}>
      <PlaceForm key={shown.map(({ id }) => id).join()} downloads={shown} onDone={close} />
    </Sheet>
  );
}
