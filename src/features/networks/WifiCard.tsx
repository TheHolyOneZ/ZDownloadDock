import {
  ArrowsClockwise,
  LockSimple,
  WifiHigh,
  WifiLow,
  WifiMedium,
  WifiSlash,
} from '@phosphor-icons/react';
import { type FormEvent, useCallback, useEffect, useId, useRef, useState } from 'react';
import { notices } from '@/lib/actions';
import { ask, commands } from '@/lib/backend';
import type { WifiPlace, WifiView } from '@/lib/bindings';
import { Button } from '@/ui/Button';
import { Card } from '@/ui/Card';
import { CONTROL } from '@/ui/Entry';
import { IconButton } from '@/ui/IconButton';

const LOOK_EVERY = 20_000;
const SHORTEST = 8;

function Strength({ value }: { value: number }) {
  const Sign = value > 66 ? WifiHigh : value > 33 ? WifiMedium : WifiLow;
  return <Sign size={19} aria-label={`Signal ${value}%`} />;
}

function about(place: WifiPlace): string {
  if (place.joined) return 'Connected';
  if (place.needsAccount) return 'Needs an account, connect in the settings of your system';
  if (place.saved) return 'Known';
  return place.locked ? 'Needs a password' : 'Open, everybody nearby can listen';
}

interface PlaceRowProps {
  place: WifiPlace;
  busy: string | null;
  onJoin: (place: WifiPlace, password: string | null) => Promise<string | null>;
  onLeave: () => void;
}

function PlaceRow({ place, busy, onJoin, onLeave }: PlaceRowProps) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const [password, setPassword] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const working = busy === place.name;
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) field.current?.focus();
  }, [open]);

  const join = async (given: string | null) => {
    setProblem(null);
    const wrong = await onJoin(place, given);
    setProblem(wrong);
    if (wrong && place.locked) setOpen(true);
    if (!wrong) {
      setOpen(false);
      setPassword('');
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void join(password);
  };

  return (
    <li className="border-t border-line py-2 first:border-0">
      <div className="flex min-h-10 items-center gap-3">
        <span
          className={`grid size-9 shrink-0 place-items-center rounded-full ${
            place.joined ? 'bg-ink text-on-ink' : 'bg-raised text-muted'
          }`}
        >
          <Strength value={place.strength} />
        </span>
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-1.5 font-medium">
            <span className="truncate">{place.name}</span>
            {place.locked && <LockSimple size={13} className="shrink-0 text-muted" />}
          </p>
          <p className="truncate text-sm text-muted">{working ? 'Connecting' : about(place)}</p>
        </div>
        {place.joined ? (
          <Button onClick={onLeave} disabled={busy !== null}>
            Disconnect
          </Button>
        ) : (
          !open && (
            <Button
              disabled={busy !== null || place.needsAccount}
              onClick={() => (place.locked && !place.saved ? setOpen(true) : void join(null))}
            >
              Connect
            </Button>
          )
        )}
      </div>
      {open && !place.joined && (
        <form onSubmit={submit} className="mt-2 flex flex-wrap items-center gap-2 pl-12">
          <label htmlFor={id} className="sr-only">
            Password for {place.name}
          </label>
          <input
            ref={field}
            id={id}
            type="password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            placeholder="Password"
            autoComplete="off"
            className={`${CONTROL} min-w-40 flex-1`}
          />
          <Button onClick={() => setOpen(false)} disabled={working}>
            Cancel
          </Button>
          <Button type="submit" tone="main" disabled={busy !== null || password.length < SHORTEST}>
            Connect
          </Button>
        </form>
      )}
      {problem && (
        <p role="alert" className="mt-2 pl-12 text-fail">
          {problem}
        </p>
      )}
    </li>
  );
}

export function WifiCard({ order }: { order: number }) {
  const [view, setView] = useState<WifiView | null>(null);
  const [looking, setLooking] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const look = useCallback(async (scan: boolean) => {
    setLooking(scan);
    try {
      setView(await ask(commands.wifiLook(scan)));
      setProblem(null);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setLooking(false);
    }
  }, []);

  useEffect(() => {
    void look(false).then(() => look(true));
    const timer = setInterval(() => void look(false), LOOK_EVERY);
    return () => clearInterval(timer);
  }, [look]);

  const join = async (place: WifiPlace, password: string | null) => {
    setBusy(place.name);
    try {
      await ask(commands.wifiJoin(place.name, password));
      notices.add({ title: `Connected to ${place.name}` });
      await look(false);
      return null;
    } catch (error) {
      return error instanceof Error ? error.message : String(error);
    } finally {
      setBusy(null);
    }
  };
  const leave = async () => {
    setBusy('');
    try {
      await ask(commands.wifiLeave());
      await look(false);
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(null);
    }
  };

  if (!view?.hasAdapter) return null;
  return (
    <Card label="Wi-Fi in reach" order={order} className="shrink-0">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-lg font-semibold">Wi-Fi in reach</h2>
          <p className="mt-1 max-w-[70ch] text-muted">
            Your cable stays connected. A Wi-Fi only adds speed if it uses another internet line,
            for example the hotspot of a phone.
          </p>
        </div>
        <IconButton
          label="Look again"
          icon={<ArrowsClockwise size={17} className={looking ? 'animate-spin' : undefined} />}
          onClick={() => void look(true)}
          disabled={looking || !view.isOn}
        />
      </div>
      {problem && (
        <p role="alert" className="mt-3 text-fail">
          {problem}
        </p>
      )}
      {!view.isOn && (
        <p className="mt-4 flex items-center gap-3">
          <WifiSlash size={19} className="shrink-0 text-muted" />
          Wi-Fi is turned off on this computer.
        </p>
      )}
      {view.isOn && view.places.length === 0 && (
        <p className="mt-4 text-muted">{looking ? 'Looking around' : 'No Wi-Fi is in reach.'}</p>
      )}
      {view.places.length > 0 && (
        <ul className="mt-3">
          {view.places.map((place) => (
            <PlaceRow
              key={place.name}
              place={place}
              busy={busy}
              onJoin={join}
              onLeave={() => void leave()}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}
