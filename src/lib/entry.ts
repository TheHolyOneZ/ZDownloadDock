import type { Header } from './bindings';

const MEGA = 1_000_000;

export function showMegabytes(value: number | null): string {
  return value === null ? '' : String(Number((value / MEGA).toFixed(3)));
}

export function readMegabytes(text: string): number | null | undefined {
  const trimmed = text.trim().replace(',', '.');
  if (trimmed === '') return null;
  if (!/^\d*\.?\d+$|^\d+\.$/.test(trimmed)) return undefined;
  const value = Math.round(Number(trimmed) * MEGA);
  return value >= 1000 && value <= Number.MAX_SAFE_INTEGER ? value : undefined;
}

export function showRatio(percent: number | null): string {
  return percent === null ? '' : String(percent / 100);
}

export function readRatio(text: string): number | null | undefined {
  const trimmed = text.trim().replace(',', '.');
  if (trimmed === '') return null;
  if (!/^\d*\.?\d+$|^\d+\.$/.test(trimmed)) return undefined;
  const percent = Math.round(Number(trimmed) * 100);
  return percent <= 1_000_000 ? percent : undefined;
}

export function readWhole(lowest: number, highest: number): (text: string) => number | undefined {
  return (text) => {
    if (!/^\d+$/.test(text.trim())) return undefined;
    const value = Number(text);
    return value >= lowest && value <= highest ? value : undefined;
  };
}

export function showClock(minutes: number): string {
  const two = (value: number) => String(value).padStart(2, '0');
  return `${two(Math.floor(minutes / 60))}:${two(minutes % 60)}`;
}

export function readClock(text: string): number | undefined {
  const found = /^\s*(\d{1,2})(?:[:.](\d{2}))?\s*$/.exec(text);
  if (!found) return undefined;
  const hours = Number(found[1]);
  const minutes = Number(found[2] ?? 0);
  return hours < 24 && minutes < 60 ? hours * 60 + minutes : undefined;
}

export function nextTime(minutes: number, now = new Date()): number {
  const next = new Date(now);
  next.setHours(Math.floor(minutes / 60), minutes % 60, 0, 0);
  if (next <= now) next.setDate(next.getDate() + 1);
  return next.getTime();
}

export function showHeaders(headers: readonly Header[]): string {
  return headers.map((header) => `${header.name}: ${header.value}`).join('\n');
}

export function readHeaders(text: string): Header[] {
  return text
    .split('\n')
    .filter((line) => line.trim())
    .map((line) => {
      const at = line.indexOf(':');
      return at < 0
        ? { name: line.trim(), value: '' }
        : { name: line.slice(0, at).trim(), value: line.slice(at + 1).trim() };
    });
}
