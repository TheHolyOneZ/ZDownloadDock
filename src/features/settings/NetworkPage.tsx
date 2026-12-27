import { Trash } from '@phosphor-icons/react';
import { type FormEvent, useEffect, useId, useState } from 'react';
import { noteVault } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { ProxyKind, ProxySettings, SavedLogin } from '@/lib/bindings';
import { readWhole } from '@/lib/entry';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CONTROL, Entry, Field } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';
import { Choice } from '@/ui/Segmented';
import { RelayCard } from './RelayCard';
import type { SettingsPageProps } from './useSettings';

const PROXIES: readonly { value: ProxyKind; label: string }[] = [
  { value: 'none', label: 'No proxy' },
  { value: 'http', label: 'HTTP' },
  { value: 'socks5', label: 'SOCKS5' },
];

const readPort = readWhole(1, 65535);
const readHost = (text: string) => (/^[^\s/@]*$/.test(text.trim()) ? text.trim() : undefined);

function ProxyPassword() {
  const id = useId();
  const [password, setPassword] = useState('');
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    try {
      noteVault(await ask(commands.saveProxyPassword(password)));
      setPassword('');
      setSaved(true);
      setProblem(null);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    }
  };
  return (
    <form onSubmit={onSubmit}>
      <Field
        label="Password"
        hint={saved ? 'The new password is in use.' : undefined}
        problem={problem}
        id={id}
      >
        <div className="flex gap-2">
          <input
            id={id}
            type="password"
            value={password}
            onChange={(event) => {
              setPassword(event.target.value);
              setSaved(false);
            }}
            autoComplete="off"
            className={`${CONTROL} w-full`}
          />
          {password && <Button type="submit">Save</Button>}
        </div>
      </Field>
    </form>
  );
}

function ProxyServer({ settings, change }: SettingsPageProps) {
  const { proxy } = settings;
  const update = (part: Partial<ProxySettings>) => change({ proxy: { ...proxy, ...part } });
  const incomplete = proxy.kind !== 'none' && (!proxy.host || !proxy.port);
  return (
    <Card title="Proxy" order={1}>
      <div className="grid gap-4">
        <Choice
          label="Send downloads through"
          value={proxy.kind}
          options={PROXIES}
          onChange={(kind) => update({ kind })}
        />
        {proxy.kind !== 'none' && (
          <>
            <div className="grid grid-cols-[minmax(0,1fr)_7rem] gap-4">
              <Entry
                label="Server"
                value={proxy.host}
                show={String}
                read={readHost}
                onSave={(host) => update({ host })}
                mistake="Write only the name or address, without http://."
                placeholder="proxy.example.org"
                className="w-full"
              />
              <Entry
                label="Port"
                value={proxy.port}
                show={(port) => (port ? String(port) : '')}
                read={(text) => (text.trim() === '' ? 0 : readPort(text))}
                onSave={(port) => update({ port })}
                mistake="1 to 65535."
                className="w-full"
              />
            </div>
            {incomplete && (
              <p role="status" className="text-sm text-fail">
                Downloads wait until the proxy has a server and a port.
              </p>
            )}
            <div className="grid grid-cols-2 gap-4">
              <Entry
                label="User name"
                value={proxy.user}
                show={String}
                read={(text) => text.trim()}
                onSave={(user) => update({ user })}
                mistake=""
                placeholder="Not needed"
                className="w-full"
              />
              {proxy.user && <ProxyPassword />}
            </div>
          </>
        )}
      </div>
    </Card>
  );
}

function Logins() {
  const [logins, setLogins] = useState<SavedLogin[] | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    ask(commands.logins()).then(setLogins, (error: unknown) => setProblem(String(error)));
  }, []);
  const forget = async (login: SavedLogin) => {
    try {
      await ask(commands.forgetLogin(login.id));
      setLogins((current) => current?.filter((item) => item.id !== login.id) ?? null);
    } catch (error) {
      setProblem(String(error));
    }
  };
  return (
    <Card title="Remembered logins" order={4} className="col-span-full">
      {logins?.length === 0 && (
        <p className="max-w-[64ch] text-muted">
          None yet. ZDownloadDock asks when a server wants a login, and keeps passwords in this
          computer’s password store.
        </p>
      )}
      {logins && logins.length > 0 && (
        <ul className="grid">
          {logins.map((login) => (
            <li
              key={login.id}
              className="flex h-11 items-center gap-3 border-t border-line first:border-0"
            >
              <span className="selectable min-w-0 flex-1 truncate">{login.server}</span>
              <span className="selectable max-w-48 truncate text-muted">{login.user}</span>
              <IconButton
                label={`Forget the login for ${login.server}`}
                icon={<Trash size={16} />}
                onClick={() => void forget(login)}
              />
            </li>
          ))}
        </ul>
      )}
      {problem && (
        <p role="alert" className="text-sm text-fail">
          {problem}
        </p>
      )}
    </Card>
  );
}

export function NetworkPage({ settings, change }: SettingsPageProps) {
  return (
    <>
      <ProxyServer settings={settings} change={change} />
      <Card title="Identity" order={2}>
        <Entry
          label="User agent"
          hint="The name websites see. Some only allow downloads from a browser."
          value={settings.userAgent}
          show={(agent) => agent ?? ''}
          read={(text) => (/^[\x20-\x7e]*$/.test(text) ? text.trim() || null : undefined)}
          onSave={(userAgent) => change({ userAgent })}
          mistake="Only plain letters, numbers and signs are allowed."
          placeholder="ZDownloadDock"
          className="w-full"
        />
      </Card>
      <RelayCard settings={settings} change={change} />
      <Logins />
    </>
  );
}
