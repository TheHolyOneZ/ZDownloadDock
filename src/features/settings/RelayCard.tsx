import { CheckCircle, Copy, WarningCircle } from '@phosphor-icons/react';
import { type FormEvent, useId, useState } from 'react';
import { attempt, copyText, noteVault } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { RelayCheck, RelayUse } from '@/lib/bindings';
import { nameOfKey } from '@/lib/networks';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CONTROL, Field } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';
import { Choice } from '@/ui/Segmented';
import { Sheet } from '@/ui/Sheet';
import type { SettingsPageProps } from './useSettings';

const USES: readonly { value: RelayUse; label: string }[] = [
  { value: 'when_needed', label: 'When a server allows only one connection' },
  { value: 'always', label: 'For every web download' },
  { value: 'never', label: 'Never' },
];

const START = 'zdd relay --host my-server.example.org';

function Step({ number, title, children }: { number: number; title: string; children: string }) {
  return (
    <li className="flex gap-3.5">
      <span className="figure grid size-7 shrink-0 place-items-center rounded-full bg-raised font-semibold">
        {number}
      </span>
      <div className="min-w-0 pt-0.5">
        <h3 className="font-medium">{title}</h3>
        <p className="text-muted">{children}</p>
      </div>
    </li>
  );
}

function Guide({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <Sheet wide title="Set up a relay" open={open} onClose={onClose}>
      <p className="text-muted">
        You need a server of your own with a fast line, for example a small rented Linux server.
      </p>
      <ol className="mt-5 grid gap-4">
        <Step number={1} title="Put zdd on the server">
          It is one single program and comes with ZDownloadDock. It needs no window and no special
          rights.
        </Step>
        <Step number={2} title="Start it there">
          Write the name or the address of your server instead of the example.
        </Step>
      </ol>
      <div className="mt-2.5 ml-10.5 flex items-center gap-2">
        <code className="selectable min-w-0 rounded-inner bg-raised px-4 py-2.5 font-mono text-xs leading-5 break-all">
          {START}
        </code>
        <IconButton
          label="Copy the command"
          icon={<Copy size={16} />}
          onClick={() => copyText(START)}
        />
      </div>
      <ol className="mt-4 grid gap-4">
        <Step number={3} title="Open port 8991">
          Allow it for TCP in the firewall of the server.
        </Step>
        <Step number={4} title="Paste the line it shows">
          It begins with zddrelay:// and contains a secret. Give it to nobody.
        </Step>
      </ol>
      <p className="mt-5 text-sm text-muted">
        The relay sees what you download through it, also logins for those downloads. Only use a
        server that belongs to you. It keeps files in memory for a moment and writes nothing to its
        disk.
      </p>
    </Sheet>
  );
}

function Checks({ checks }: { checks: readonly RelayCheck[] }) {
  const { networks } = useDock((state) => state.networks);
  return (
    <ul aria-label="Networks that reach the relay" className="grid gap-1.5">
      {checks.map(({ key, problem }) => (
        <li key={key} className="flex items-start gap-2">
          {problem ? (
            <WarningCircle size={17} className="mt-0.5 shrink-0 text-fail" />
          ) : (
            <CheckCircle size={17} className="mt-0.5 shrink-0" />
          )}
          <span className="min-w-0 wrap-anywhere">
            {key === '' ? 'This computer' : nameOfKey(key, networks)}
            <span className="text-muted">{problem ? `: ${problem}` : ' reaches it'}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

export function RelayCard({ settings, change }: SettingsPageProps) {
  const id = useId();
  const { relay, networks } = settings;
  const [line, setLine] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [checks, setChecks] = useState<readonly RelayCheck[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [guide, setGuide] = useState(false);

  const check = async () => {
    setBusy(true);
    try {
      setChecks(await ask(commands.checkRelay()));
    } catch (error) {
      attempt(Promise.reject(error));
    }
    setBusy(false);
  };
  const save = async (event: FormEvent) => {
    event.preventDefault();
    setProblem(null);
    try {
      noteVault(await ask(commands.saveRelay(line)));
      setLine('');
      await check();
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  const forget = () => {
    setChecks(null);
    attempt(ask(commands.saveRelay('')));
  };

  return (
    <Card title="Relay" order={3} className="col-span-full">
      <div className="grid gap-5">
        <p className="max-w-[72ch] text-muted">
          Several networks only add up when a server allows several connections. Many allow just
          one. A relay on a server of your own fetches such a file once and passes it on over all
          your networks at the same time.
        </p>
        {relay.site ? (
          <>
            <div className="flex flex-wrap items-center gap-2.5">
              <span className="selectable mr-auto min-w-0 truncate font-medium">{relay.site}</span>
              <Button onClick={() => void check()} disabled={busy}>
                {busy ? 'Checking' : 'Check it'}
              </Button>
              <Button onClick={forget}>Remove</Button>
            </div>
            {checks && <Checks checks={checks} />}
            <Choice
              label="Use it"
              value={relay.when}
              options={USES}
              onChange={(when) => change({ relay: { ...relay, when } })}
            />
            {!networks.several && (
              <p role="status" className="text-sm text-muted">
                It has nothing to do yet: turn on “Use several networks at once” on the Networks
                page.
              </p>
            )}
          </>
        ) : (
          <form onSubmit={(event) => void save(event)} className="max-w-[44rem]">
            <Field id={id} label="Line of your relay" problem={problem}>
              <div className="flex gap-2">
                <input
                  id={id}
                  value={line}
                  onChange={(event) => {
                    setLine(event.target.value);
                    setProblem(null);
                  }}
                  placeholder="zddrelay://"
                  autoComplete="off"
                  spellCheck={false}
                  className={`${CONTROL} w-full`}
                />
                {line.trim() !== '' && <Button type="submit">Save</Button>}
                <Button onClick={() => setGuide(true)}>How to set it up</Button>
              </div>
            </Field>
          </form>
        )}
      </div>
      <Guide open={guide} onClose={() => setGuide(false)} />
    </Card>
  );
}
