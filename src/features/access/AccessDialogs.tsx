import { type FormEvent, useId, useRef, useState } from 'react';
import { logIn, triedLogin, trustServer } from '@/lib/actions';
import type { Download } from '@/lib/bindings';
import { host } from '@/lib/format';
import { useDock } from '@/lib/store';
import { Button } from '@/ui/Button';
import { Check } from '@/ui/Check';
import { CONTROL, Field } from '@/ui/Entry';
import { Sheet } from '@/ui/Sheet';

const OPEN_TO_OTHERS = /^(http|ftp):/i;

function userIn(url: string): string {
  try {
    return decodeURIComponent(new URL(url).username);
  } catch {
    return '';
  }
}

function LoginForm({ download, onDone }: { download: Download; onDone: () => void }) {
  const [user, setUser] = useState(() => userIn(download.url));
  const [password, setPassword] = useState('');
  const [remember, setRemember] = useState(true);
  const [busy, setBusy] = useState(false);
  const [again] = useState(() => triedLogin(download));
  const [userId, passwordId] = [useId(), useId()];

  const onSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    if (await logIn(download, user.trim(), password, remember)) onDone();
    setBusy(false);
  };

  return (
    <form onSubmit={onSubmit} className="grid gap-4">
      <p className="text-muted">
        {again
          ? 'The server did not accept the last login.'
          : 'This server only gives the file to people it knows.'}
        {OPEN_TO_OTHERS.test(download.url) &&
          ' The connection is not encrypted, so others in the network could read your password.'}
      </p>
      <Field label="User name" id={userId}>
        <input
          id={userId}
          value={user}
          onChange={(event) => setUser(event.target.value)}
          autoComplete="off"
          spellCheck={false}
          className={CONTROL}
        />
      </Field>
      <Field label="Password" id={passwordId}>
        <input
          id={passwordId}
          type="password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
          autoComplete="off"
          className={CONTROL}
        />
      </Field>
      <Check
        label="Remember it in this computer’s password store"
        checked={remember}
        onChange={setRemember}
      />
      <div className="mt-1 flex justify-end">
        <Button type="submit" tone="main" disabled={busy || !user.trim()}>
          Log in
        </Button>
      </div>
    </form>
  );
}

function TrustForm({ download, onDone }: { download: Download; onDone: () => void }) {
  const [busy, setBusy] = useState(false);
  const changed = download.failure?.kind === 'server_changed';
  const trust = async () => {
    setBusy(true);
    if (await trustServer(download)) onDone();
    setBusy(false);
  };
  return (
    <div className="grid gap-4">
      <p className="text-muted">
        {changed
          ? 'This is not the server you trusted before. It may have been reinstalled, or someone may be intercepting the connection. Only continue if its owner confirms this fingerprint.'
          : 'You have not connected to this server before. If its owner gave you a fingerprint, compare it with this one.'}
      </p>
      <code className="selectable figure rounded-inner bg-raised px-4 py-3 break-all">
        {download.failure?.detail}
      </code>
      <div className="flex justify-end gap-2">
        <Button onClick={onDone}>Cancel</Button>
        <Button tone="main" onClick={trust} disabled={busy}>
          {changed ? 'Trust the new identity' : 'Trust this server'}
        </Button>
      </div>
    </div>
  );
}

export function AccessDialogs() {
  const id = useDock((state) => state.asking);
  const setAsking = useDock((state) => state.setAsking);
  const current = useDock((state) => state.downloads.find((download) => download.id === id));
  const last = useRef<Download | null>(null);
  const kind = current?.failure?.kind;
  const login = kind === 'login_needed';
  const trust = kind === 'server_unknown' || kind === 'server_changed';
  if (current && (login || trust)) last.current = current;
  const shown = last.current;
  const close = () => setAsking(null);
  if (!shown) return null;

  const wasLogin = shown.failure?.kind === 'login_needed';
  const name = host(shown.url);
  const title = wasLogin
    ? `Log in to ${name}`
    : shown.failure?.kind === 'server_changed'
      ? `${name} has a new identity`
      : `Is this really ${name}?`;
  return (
    <Sheet title={title} open={login || trust} onClose={close}>
      {wasLogin ? (
        <LoginForm key={shown.id} download={shown} onDone={close} />
      ) : (
        <TrustForm key={shown.id} download={shown} onDone={close} />
      )}
    </Sheet>
  );
}
