import { type CSSProperties, Fragment, type PointerEvent, useEffect, useState } from 'react';
import type { Schedule } from '@/lib/bindings';
import { showClock } from '@/lib/entry';
import { Card } from '@/ui/Card';
import { DAYS, HOURS, openShare, span } from './hours';

interface WeekProps {
  schedule: Schedule;
  change: (part: Partial<Schedule>) => void;
}

function useNow(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), 30_000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

function hourAt(event: PointerEvent): number | null {
  const found = document
    .elementFromPoint(event.clientX, event.clientY)
    ?.closest<HTMLElement>('[data-hour]');
  return found ? Number(found.dataset.hour) : null;
}

export function Week({ schedule, change }: WeekProps) {
  const now = useNow();
  const [drag, setDrag] = useState<{ first: number; last: number } | null>(null);
  const shown = drag ? { ...schedule, ...span(drag.first, drag.last) } : schedule;
  const lit = schedule.enabled || drag !== null;
  const today = (now.getDay() + 6) % 7;

  const begin = (event: PointerEvent) => {
    const hour = hourAt(event);
    if (hour === null || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    setDrag({ first: hour, last: hour });
  };
  const move = (event: PointerEvent) => {
    if (!drag) return;
    const hour = hourAt(event);
    if (hour !== null && hour !== drag.last) setDrag({ ...drag, last: hour });
  };
  const end = () => {
    if (!drag) return;
    change({ ...span(drag.first, drag.last), enabled: true });
    setDrag(null);
  };
  const toggleDay = (day: number) =>
    change({
      days: schedule.days.includes(day)
        ? schedule.days.filter((other) => other !== day)
        : [...schedule.days, day].sort((a, b) => a - b),
    });

  return (
    <Card
      title="Your week"
      order={1}
      className="flex flex-col"
      aside={
        <span className={`figure ${drag ? 'value text-text' : 'text-muted'}`}>
          {lit ? `${showClock(shown.from)} to ${showClock(shown.to)}` : 'Downloads run at any time'}
        </span>
      }
    >
      <div className="grid grid-cols-[3.25rem_repeat(24,minmax(0,1fr))] items-center gap-x-[3px] gap-y-1.5">
        {DAYS.map(({ short, name }, day) => {
          const chosen = schedule.days.includes(day);
          return (
            <Fragment key={short}>
              <button
                type="button"
                aria-pressed={chosen}
                aria-label={`Downloads start on ${name}`}
                onClick={() => toggleDay(day)}
                className={`pressable mr-2 h-7 rounded-full font-medium ${
                  chosen && lit ? 'bg-high text-text' : 'text-faint hover:bg-raised'
                }`}
              >
                {short}
              </button>
              <div
                aria-hidden="true"
                onPointerDown={begin}
                onPointerMove={move}
                onPointerUp={end}
                onPointerCancel={() => setDrag(null)}
                className="col-span-24 grid touch-none grid-cols-[repeat(24,minmax(0,1fr))]"
              >
                {HOURS.map((hour) => {
                  const share = openShare(shown, day, hour);
                  const current = day === today && hour === now.getHours();
                  return (
                    <span key={hour} data-hour={hour} className="px-[1.5px]">
                      <span
                        className={`cell-in block h-7 rounded-full transition-[background-color] duration-150 ${
                          current ? 'outline-2 outline-offset-1 outline-text' : ''
                        }`}
                        style={
                          {
                            background: `color-mix(in oklab, var(--shade-2) ${Math.round(share * (lit ? 100 : 22))}%, var(--empty))`,
                            '--order': day + hour / 2,
                          } as CSSProperties
                        }
                      />
                    </span>
                  );
                })}
              </div>
            </Fragment>
          );
        })}
        <span />
        {HOURS.map((hour) => (
          <span key={hour} className="figure text-xs text-faint">
            {hour % 3 === 0 ? String(hour).padStart(2, '0') : ''}
          </span>
        ))}
      </div>
      <p className="mt-4 text-muted">
        Drag across the hours to change them. Drag backwards for a night, for example from 23 to 6.
        The outlined hour is now.
      </p>
    </Card>
  );
}
