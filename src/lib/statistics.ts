import type { Finished } from './bindings';
import { type FileKind, kindOfEnding } from './kinds';

export type Period = 'week' | 'month' | 'year';

export interface Bucket {
  start: number;
  end: number;
  beforeStart: number;
  beforeEnd: number;
  label: string;
  name: string;
}

export interface Sum {
  bytes: number;
  files: number;
}

export interface Share {
  key: string;
  label: string;
  bytes: number;
  share: number;
  dots: number;
}

const DOTS = 100;
const NAMED_KINDS = 4;
const HOURS_PER_CELL = 3;
export const HOUR_CELLS = 24 / HOURS_PER_CELL;

const format = (options: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat('en-GB', options);
const shortDay = format({ weekday: 'short' });
const fullDay = format({ weekday: 'short', day: 'numeric', month: 'short' });
const shortMonth = format({ month: 'short' });
const fullMonth = format({ month: 'long', year: 'numeric' });

const day = (year: number, month: number, date: number) => new Date(year, month, date).getTime();

export function weekStart(now: Date): Date {
  const start = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
  return start;
}

export function bucketsOf(period: Period, now = new Date()): Bucket[] {
  const [year, month] = [now.getFullYear(), now.getMonth()];
  if (period === 'week') {
    const first = weekStart(now);
    return Array.from({ length: 7 }, (_, index) => {
      const at = (shift: number) =>
        day(first.getFullYear(), first.getMonth(), first.getDate() + index + shift);
      return {
        start: at(0),
        end: at(1),
        beforeStart: at(-7),
        beforeEnd: at(-6),
        label: shortDay.format(at(0)),
        name: fullDay.format(at(0)),
      };
    });
  }
  if (period === 'month') {
    const days = new Date(year, month + 1, 0).getDate();
    const daysBefore = new Date(year, month, 0).getDate();
    return Array.from({ length: days }, (_, index) => {
      const date = index + 1;
      const existed = date <= daysBefore;
      const beforeStart = existed ? day(year, month - 1, date) : 0;
      return {
        start: day(year, month, date),
        end: day(year, month, date + 1),
        beforeStart,
        beforeEnd: existed ? day(year, month - 1, date + 1) : 0,
        label: date === 1 || date % 5 === 0 ? String(date) : '',
        name: fullDay.format(day(year, month, date)),
      };
    });
  }
  return Array.from({ length: 12 }, (_, index) => ({
    start: day(year, index, 1),
    end: day(year, index + 1, 1),
    beforeStart: day(year - 1, index, 1),
    beforeEnd: day(year - 1, index + 1, 1),
    label: shortMonth.format(day(year, index, 1)),
    name: fullMonth.format(day(year, index, 1)),
  }));
}

export function sumBetween(files: readonly Finished[], start: number, end: number): Sum {
  const sum = { bytes: 0, files: 0 };
  for (const file of files) {
    if (file.at < start || file.at >= end) continue;
    sum.bytes += file.bytes;
    sum.files += 1;
  }
  return sum;
}

export function sameMomentBefore(period: Period, now = new Date()): number {
  const before = new Date(now);
  if (period === 'week') before.setDate(before.getDate() - 7);
  else {
    const months = period === 'month' ? 1 : 12;
    const last = new Date(now.getFullYear(), now.getMonth() - months + 1, 0).getDate();
    before.setDate(Math.min(now.getDate(), last));
    before.setMonth(now.getMonth() - months);
  }
  return before.getTime();
}

export function sharesOf(files: readonly Finished[]): Share[] {
  const found = new Map<FileKind, number>();
  for (const file of files) {
    const kind = kindOfEnding(file.ending);
    found.set(kind, (found.get(kind) ?? 0) + file.bytes);
  }
  const total = [...found.values()].reduce((sum, bytes) => sum + bytes, 0);
  if (total === 0) return [];
  const sorted = [...found].sort((a, b) => b[1] - a[1]);
  const named = sorted.filter(([kind]) => kind !== 'other').slice(0, NAMED_KINDS);
  const rest = total - named.reduce((sum, [, bytes]) => sum + bytes, 0);
  const parts = named.map(([kind, bytes]) => ({
    key: kind as string,
    label: kind.charAt(0).toUpperCase() + kind.slice(1),
    bytes,
  }));
  if (rest > 0) parts.push({ key: 'other', label: 'Other', bytes: rest });

  const exact = parts.map((part) => (part.bytes / total) * DOTS);
  const dots = exact.map(Math.floor);
  const order = exact
    .map((value, index) => ({ index, missing: value - Math.floor(value) }))
    .sort((a, b) => b.missing - a.missing);
  let left = DOTS - dots.reduce((sum, amount) => sum + amount, 0);
  for (const { index } of order) {
    if (left === 0) break;
    dots[index] = (dots[index] ?? 0) + 1;
    left -= 1;
  }
  return parts.map((part, index) => ({
    ...part,
    share: part.bytes / total,
    dots: dots[index] ?? 0,
  }));
}

export function hoursOf(files: readonly Finished[]): number[][] {
  const cells = Array.from({ length: 7 }, () => Array.from({ length: HOUR_CELLS }, () => 0));
  for (const file of files) {
    const date = new Date(file.at);
    const row = cells[(date.getDay() + 6) % 7];
    const cell = Math.floor(date.getHours() / HOURS_PER_CELL);
    if (row) row[cell] = (row[cell] ?? 0) + 1;
  }
  return cells;
}

export function ticksOf(highest: number): number[] {
  if (highest <= 0) return [0];
  const rough = highest / 4;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].map((factor) => factor * power).find((size) => size >= rough);
  const size = step ?? power * 10;
  return Array.from({ length: Math.ceil(highest / size) + 1 }, (_, index) => index * size);
}
