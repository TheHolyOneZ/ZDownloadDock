const UNITS = ['B', 'kB', 'MB', 'GB', 'TB', 'PB'];

const whole = new Intl.NumberFormat('en', { maximumFractionDigits: 0 });
const single = new Intl.NumberFormat('en', { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const double = new Intl.NumberFormat('en', { minimumFractionDigits: 2, maximumFractionDigits: 2 });

export function bytes(value: number): string {
  let amount = Math.max(0, value);
  let unit = 0;
  while (amount >= 999.5 && unit < UNITS.length - 1) {
    amount /= 1000;
    unit++;
  }
  const shape = unit === 0 || amount >= 99.95 ? whole : amount >= 9.995 ? single : double;
  return `${shape.format(amount)} ${UNITS[unit]}`;
}

export function axis(value: number): string {
  let amount = value;
  let unit = 0;
  while (amount >= 1000 && unit < UNITS.length - 1) {
    amount /= 1000;
    unit++;
  }
  return amount === 0 ? '0' : `${Number(amount.toFixed(2))} ${UNITS[unit]}`;
}

export function plural(amount: number, word: string): string {
  return `${count(amount)} ${amount === 1 ? word : `${word}s`}`;
}

export function percent(done: number, total: number | null): string | null {
  if (!total) return null;
  const share = Math.min(1, done / total);
  return `${share === 1 ? 100 : Math.min(99, Math.floor(share * 100))}%`;
}

export function count(value: number): string {
  return whole.format(value);
}

export function host(url: string): string {
  if (url.startsWith('magnet:')) return 'Torrent';
  try {
    return new URL(url).hostname.replace(/^www\./, '') || url;
  } catch {
    return url;
  }
}

export function speed(bytesPerSecond: number): string {
  return `${bytes(bytesPerSecond)}/s`;
}

export function remaining(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds > 99 * 86400) return '';
  if (seconds < 1) return 'almost done';
  if (seconds <= 59) return `${Math.ceil(seconds)} s left`;
  const minutes = Math.ceil(seconds / 60);
  if (minutes < 60) return `${minutes} min left`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ${minutes % 60} min left`;
  return `${Math.floor(hours / 24)} d ${hours % 24} h left`;
}

export function duration(seconds: number): string {
  const whole = Math.round(seconds);
  const two = (value: number) => String(value).padStart(2, '0');
  const [hours, minutes] = [Math.floor(whole / 3600), Math.floor(whole / 60) % 60];
  return hours > 0
    ? `${hours}:${two(minutes)}:${two(whole % 60)}`
    : `${minutes}:${two(whole % 60)}`;
}

const clock = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
const dayAndClock = new Intl.DateTimeFormat('en-GB', {
  day: 'numeric',
  month: 'short',
  hour: '2-digit',
  minute: '2-digit',
});

export function moment(milliseconds: number, now = Date.now()): string {
  const date = new Date(milliseconds);
  const sameDay = date.toDateString() === new Date(now).toDateString();
  return (sameDay ? clock : dayAndClock).format(date);
}

export function ago(milliseconds: number, now = Date.now()): string {
  const minutes = Math.floor((now - milliseconds) / 60_000);
  if (minutes < 1) return 'Just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} h ago`;
  const days = Math.floor(hours / 24);
  return days < 30 ? `${days} d ago` : moment(milliseconds, now);
}
