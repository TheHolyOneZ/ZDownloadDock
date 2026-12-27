import { Copy, PencilSimple, Plus, Trash } from '@phosphor-icons/react';
import { type FormEvent, useCallback, useEffect, useId, useState } from 'react';
import { attempt, copyText, notices } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { HookEvent, HookReport, Webhook } from '@/lib/bindings';
import { moment } from '@/lib/format';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CONTROL, Field } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';
import { Pills } from '@/ui/Pills';
import { Sheet } from '@/ui/Sheet';

const EVENTS: readonly { value: HookEvent; label: string }[] = [
  { value: 'finished', label: 'Finished' },
  { value: 'failed', label: 'Failed' },
  { value: 'added', label: 'Added' },
];

function EditForm({ hook, onDone }: { hook: Webhook | null; onDone: (id: string) => void }) {
  const id = useId();
  const [address, setAddress] = useState('');
  const [secret, setSecret] = useState<string | null>(null);
  const [events, setEvents] = useState<HookEvent[]>(hook?.events ?? ['finished', 'failed']);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!hook) return;
    let current = true;
    ask(commands.webhookSecrets(hook.id)).then(
      (known) => {
        if (!current || !known) return;
        setAddress((typed) => typed || known.address);
        setSecret(known.secret);
      },
      () => undefined,
    );
    return () => {
      current = false;
    };
  }, [hook]);

  const save = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    try {
      const saved = await ask(commands.saveWebhook(hook?.id ?? null, address, events));
      if (!saved.kept) {
        notices.add({
          title: 'The address is only kept until you quit',
          description: 'This computer has no password store that works.',
        });
      }
      onDone(saved.id);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
      setBusy(false);
    }
  };

  return (
    <form onSubmit={(event) => void save(event)} className="grid gap-5">
      <Field
        id={id}
        label="Address"
        hint="Discord and Slack get a readable message, everything else gets JSON. The address is kept in the password store of this computer."
        problem={problem}
      >
        <input
          id={id}
          value={address}
          onChange={(event) => {
            setAddress(event.target.value);
            setProblem(null);
          }}
          aria-describedby={`${id}-note`}
          placeholder="https://"
          spellCheck={false}
          autoComplete="off"
          className={`${CONTROL} w-full`}
        />
      </Field>
      <div className="grid gap-2">
        <span className="font-medium">When a download is</span>
        <Pills label="When a download is" options={EVENTS} chosen={events} onChange={setEvents} />
      </div>
      {secret && (
        <div className="grid gap-1.5">
          <span className="font-medium">Secret for the signature</span>
          <div className="flex items-center gap-2">
            <code className="selectable figure min-w-0 rounded-[1.125rem] bg-raised px-4 py-2 text-sm break-all">
              {secret}
            </code>
            <IconButton
              label="Copy the secret"
              icon={<Copy size={16} />}
              onClick={() => copyText(secret)}
            />
          </div>
          <p className="text-sm text-muted">
            Your program can use it to make sure that a message really comes from here.
          </p>
        </div>
      )}
      <Button
        type="submit"
        tone="main"
        disabled={busy || address.trim() === '' || events.length === 0}
        className="justify-self-end"
      >
        Save
      </Button>
    </form>
  );
}

function wordsOf({ events }: Webhook): string {
  return EVENTS.filter(({ value }) => events.includes(value))
    .map(({ label }) => label)
    .join(', ');
}

export function Webhooks({ hooks }: { hooks: readonly Webhook[] }) {
  const [reports, setReports] = useState<readonly HookReport[]>([]);
  const [open, setOpen] = useState<Webhook | 'new' | null>(null);
  const [trying, setTrying] = useState<string | null>(null);
  const load = useCallback(() => attempt(ask(commands.webhookReports()).then(setReports)), []);

  useEffect(load, [load]);

  const test = async (id: string) => {
    setTrying(id);
    try {
      const report = await ask(commands.tryWebhook(id));
      setReports((known) => [...known.filter((one) => one.id !== id), report]);
    } catch (error) {
      attempt(Promise.reject(error));
    }
    setTrying(null);
  };

  return (
    <Card title="Webhooks" order={5} className="col-span-full">
      <div className="flex items-start justify-between gap-6 max-[900px]:flex-col">
        <p className="max-w-[64ch] text-muted">
          ZDownloadDock can send a message to an address on the web when a download is finished or
          has failed. Use it for a chat, a home server or your own program.
        </p>
        <Button onClick={() => setOpen('new')}>
          <Plus size={15} weight="bold" />
          Add
        </Button>
      </div>
      {hooks.length > 0 && (
        <ul aria-label="Webhooks" className="mt-4 grid gap-2.5">
          {hooks.map((hook) => {
            const report = reports.find(({ id }) => id === hook.id);
            return (
              <li
                key={hook.id}
                className="flex min-h-14 items-center gap-2 rounded-inner bg-raised py-2 pr-2.5 pl-4"
              >
                <div className="min-w-0 flex-1">
                  <p className="truncate font-medium">{hook.site}</p>
                  <p
                    className={`wrap-anywhere text-sm ${report?.problem ? 'text-fail' : 'text-muted'}`}
                  >
                    {report?.problem ?? (report ? `Worked at ${moment(report.at)}` : wordsOf(hook))}
                  </p>
                </div>
                <Button
                  onClick={() => void test(hook.id)}
                  disabled={trying !== null}
                  className="bg-high"
                >
                  {trying === hook.id ? 'Sending' : 'Send a test'}
                </Button>
                <IconButton
                  label="Edit"
                  icon={<PencilSimple size={16} />}
                  onClick={() => setOpen(hook)}
                />
                <IconButton
                  label="Remove"
                  icon={<Trash size={16} />}
                  onClick={() => attempt(ask(commands.removeWebhook(hook.id)))}
                />
              </li>
            );
          })}
        </ul>
      )}
      <Sheet
        title={open === 'new' ? 'New webhook' : 'Webhook'}
        open={open !== null}
        onClose={() => setOpen(null)}
      >
        {open !== null && (
          <EditForm
            hook={open === 'new' ? null : open}
            onDone={(id) => {
              setOpen(null);
              setReports((known) => known.filter((one) => one.id !== id));
            }}
          />
        )}
      </Sheet>
    </Card>
  );
}
