import { Check, Power } from '@phosphor-icons/react';
import { useEffect, useState } from 'react';
import { attempt, notices } from '@/lib/actions';
import { ask, commands, events } from '@/lib/backend';
import type { AfterAll as Choice, Newer } from '@/lib/bindings';
import { plural } from '@/lib/format';
import { Popup } from '@/ui/Popup';

const CHOICES: readonly { value: Choice; label: string; soon: string }[] = [
  { value: 'nothing', label: 'Do nothing', soon: '' },
  { value: 'quit', label: 'Quit ZDownloadDock', soon: 'ZDownloadDock quits' },
  { value: 'sleep', label: 'Put the computer to sleep', soon: 'The computer goes to sleep' },
  { value: 'shut_down', label: 'Shut the computer down', soon: 'The computer shuts down' },
];

const choose = (what: Choice) => attempt(ask(commands.setAfterAll(what)));

export function offerUpdate({ version, installsItself }: Newer): void {
  const notice = notices.add({
    title: `Version ${version} is here`,
    description: installsItself
      ? 'It is installed now and the app starts again. Your downloads go on.'
      : 'You can get it from the download page.',
    timeout: 30_000,
    actionProps: {
      children: installsItself ? 'Update' : 'Open',
      onClick: () => {
        notices.close(notice);
        attempt(ask(commands.installUpdate()));
      },
    },
  });
}

export function useUpdates(): void {
  useEffect(() => {
    const heard = events.updateFound.listen(({ payload }) => offerUpdate(payload));
    return () => void heard.then((stop) => stop());
  }, []);
}

export function useCountdown(): void {
  useEffect(() => {
    let notice = '';
    let clock: ReturnType<typeof setInterval> | undefined;
    const end = () => {
      clearInterval(clock);
      if (notice) notices.close(notice);
      notice = '';
    };
    const heard = events.afterAllChanged.listen(({ payload: { what, seconds } }) => {
      end();
      const soon = CHOICES.find(({ value }) => value === what)?.soon;
      if (seconds === null || !soon) return;
      const due = Date.now() + seconds * 1000;
      const title = () => {
        const left = Math.max(0, Math.ceil((due - Date.now()) / 1000));
        return `${soon} in ${plural(left, 'second')}`;
      };
      notice = notices.add({
        title: title(),
        description: 'Everything is finished.',
        timeout: seconds * 1000,
        priority: 'high',
        onClose: () => clearInterval(clock),
        actionProps: { children: 'Cancel', onClick: () => choose('nothing') },
      });
      clock = setInterval(() => notices.update(notice, { title: title() }), 1000);
    });
    return () => {
      end();
      void heard.then((stop) => stop());
    };
  }, []);
}

export function AfterAll() {
  const [what, setWhat] = useState<Choice>('nothing');
  useEffect(() => {
    attempt(ask(commands.afterAll()).then(setWhat));
    const heard = events.afterAllChanged.listen(({ payload }) => setWhat(payload.what));
    return () => void heard.then((stop) => stop());
  }, []);
  const on = what !== 'nothing';
  return (
    <Popup
      title="When everything is finished"
      className="w-68"
      trigger={
        <button
          type="button"
          aria-label="When everything is finished"
          data-hint="When everything is finished"
          className={`pressable grid size-9 shrink-0 place-items-center rounded-full ${
            on ? 'bg-ink text-on-ink' : 'bg-raised text-muted hover:bg-high hover:text-text'
          }`}
        >
          <Power size={17} />
        </button>
      }
    >
      {CHOICES.map(({ value, label }) => (
        <button
          key={value}
          type="button"
          aria-pressed={value === what}
          onClick={() => choose(value)}
          className="pressable flex h-8.5 w-full items-center gap-2.5 rounded-[0.7rem] px-3 text-left hover:bg-high"
        >
          <span className="flex-1">{label}</span>
          {value === what && <Check size={13} weight="bold" />}
        </button>
      ))}
    </Popup>
  );
}
