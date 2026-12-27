import type { Schedule } from '@/lib/bindings';

export const HOURS = Array.from({ length: 24 }, (_, hour) => hour);
export const DAYS = [
  { short: 'Mon', name: 'Monday' },
  { short: 'Tue', name: 'Tuesday' },
  { short: 'Wed', name: 'Wednesday' },
  { short: 'Thu', name: 'Thursday' },
  { short: 'Fri', name: 'Friday' },
  { short: 'Sat', name: 'Saturday' },
  { short: 'Sun', name: 'Sunday' },
] as const;

const STEP = 5;

type Hours = Pick<Schedule, 'days' | 'from' | 'to'>;

function covers({ days, from, to }: Hours, weekday: number, minute: number): boolean {
  const today = days.includes(weekday);
  const yesterday = days.includes((weekday + 6) % 7);
  if (from < to) return today && minute >= from && minute < to;
  return (today && minute >= from) || (yesterday && minute < to);
}

export function openShare(hours: Hours, weekday: number, hour: number): number {
  let open = 0;
  for (let minute = 0; minute < 60; minute += STEP) {
    if (covers(hours, weekday, hour * 60 + minute)) open += STEP;
  }
  return open / 60;
}

export function span(first: number, last: number): { from: number; to: number } {
  return { from: first * 60, to: ((last + 1) % 24) * 60 };
}
