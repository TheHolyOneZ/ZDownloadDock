import { Eye, EyeSlash, Trash } from '@phosphor-icons/react';
import { type ClipboardEvent, type FormEvent, useEffect, useId, useState } from 'react';
import { noteVault } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { ArchiveSettings, OwnFolder } from '@/lib/bindings';
import { readWhole } from '@/lib/entry';
import { count } from '@/lib/format';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CONTROL, Entry, Field } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';
import { Choice } from '@/ui/Segmented';
import { Toggle } from '@/ui/Toggle';
import type { SettingsPageProps } from './useSettings';

const readAtOnce = readWhole(1, 4);

const OWN_FOLDER: readonly { value: OwnFolder; label: string }[] = [
  { value: 'auto', label: 'When needed' },
  { value: 'always', label: 'Always' },
  { value: 'never', label: 'Never' },
];

const FOLDER_HINTS: Record<OwnFolder, string> = {
  auto: 'Only if the archive holds several loose files.',
  always: 'Every archive gets a folder with its name.',
  never: 'Files land directly in the folder above. Nothing is overwritten.',
};

function wordsOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function Passwords() {
  const id = useId();
  const [list, setList] = useState<readonly string[] | null>(null);
  const [typed, setTyped] = useState('');
  const [open, setOpen] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    ask(commands.archivePasswords()).then(setList, (error: unknown) => setProblem(wordsOf(error)));
  }, []);

  const save = async (next: readonly string[]) => {
    try {
      const kept = await ask(commands.saveArchivePasswords([...next]));
      if (next.length > 0) noteVault(kept);
      setList(next);
      setProblem(null);
      return true;
    } catch (error) {
      setProblem(wordsOf(error));
      return false;
    }
  };
  const add = async (more: readonly string[]) => {
    const known = list ?? [];
    const fresh = [...new Set(more)].filter((password) => password && !known.includes(password));
    if (fresh.length === 0 || (await save([...fresh, ...known]))) setTyped('');
  };
  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    void add([typed]);
  };
  const onPaste = (event: ClipboardEvent) => {
    const lines = event.clipboardData.getData('text/plain').split(/\r?\n/).filter(Boolean);
    if (lines.length < 2) return;
    event.preventDefault();
    void add(lines);
  };

  return (
    <Card
      title="Passwords to try"
      order={3}
      className="col-span-full"
      aside={
        list &&
        list.length > 0 && (
          <IconButton
            label={open ? 'Hide the passwords' : 'Show the passwords'}
            icon={open ? <EyeSlash size={17} /> : <Eye size={17} />}
            onClick={() => setOpen(!open)}
            className="-my-1.5"
          />
        )
      }
    >
      <form onSubmit={onSubmit}>
        <Field
          label="Add a password"
          id={id}
          problem={problem}
          hint="Locked archives are tried with all of them. You can paste many at once, one per line. They stay in this computer’s password store."
        >
          <div className="flex max-w-120 gap-2">
            <input
              id={id}
              value={typed}
              onChange={(event) => setTyped(event.target.value)}
              onPaste={onPaste}
              autoComplete="off"
              spellCheck={false}
              className={`${CONTROL} w-full`}
            />
            <Button type="submit" disabled={!typed || list === null}>
              Add
            </Button>
          </div>
        </Field>
      </form>
      {list && list.length > 0 && (
        <>
          <p className="mt-5 text-muted">{count(list.length)} saved</p>
          <ul className="scroll-area mt-1 max-h-72 overflow-y-auto">
            {list.map((password) => (
              <li
                key={password}
                className="flex min-h-10 items-center gap-3 border-t border-line first:border-0"
              >
                <span
                  className={`min-w-0 flex-1 py-1.5 [overflow-wrap:anywhere] ${open ? 'selectable' : 'text-muted'}`}
                >
                  {open ? password : '••••••••'}
                </span>
                <IconButton
                  label="Delete this password"
                  icon={<Trash size={16} />}
                  onClick={() => void save(list.filter((other) => other !== password))}
                />
              </li>
            ))}
          </ul>
        </>
      )}
    </Card>
  );
}

export function ArchivesPage({ settings, change }: SettingsPageProps) {
  const { archives } = settings;
  const update = (part: Partial<ArchiveSettings>) => change({ archives: { ...archives, ...part } });
  const choose = async () => {
    const next = await commands.chooseFolder();
    if (next) update({ place: next });
  };
  return (
    <>
      <Card title="After a download" order={1}>
        <div className="grid gap-5">
          <Toggle
            label="Extract finished downloads by themselves"
            hint="You can change this for a single download in its details."
            checked={archives.automatic}
            onChange={(automatic) => update({ automatic })}
          />
          <Toggle
            label="Delete the archive afterwards"
            hint="Only when every file was extracted and checked. Torrents keep theirs, so they can go on seeding."
            checked={archives.removeAfter}
            onChange={(removeAfter) => update({ removeAfter })}
          />
          <Entry
            label="Archives at the same time"
            value={archives.atOnce}
            show={String}
            read={readAtOnce}
            onSave={(atOnce) => update({ atOnce })}
            mistake="Write a number from 1 to 4."
          />
        </div>
      </Card>
      <Card title="Where the files go" order={2}>
        <div className="grid gap-5">
          <div className="grid gap-2.5">
            <p className="selectable rounded-[1.125rem] bg-raised px-4 py-2 break-all">
              {archives.place ?? 'Next to the archive'}
            </p>
            <div className="flex flex-wrap gap-2.5">
              <Button onClick={() => void choose()}>Choose a folder</Button>
              {archives.place && (
                <Button onClick={() => update({ place: null })}>Next to the archive</Button>
              )}
            </div>
          </div>
          <Choice
            label="Make a folder for each archive"
            hint={FOLDER_HINTS[archives.ownFolder]}
            value={archives.ownFolder}
            options={OWN_FOLDER}
            onChange={(ownFolder) => update({ ownFolder })}
          />
        </div>
      </Card>
      <Passwords />
    </>
  );
}
