import type { Gate } from './bindings';
import { showClock } from './entry';

const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];

export function opening(gate: Gate, now = new Date()): string | null {
  if (gate.opensAt === null || gate.opensInDays === null) return null;
  const clock = showClock(gate.opensAt);
  if (gate.opensInDays === 0) return clock;
  if (gate.opensInDays === 1) return `tomorrow, ${clock}`;
  return `${DAYS[(now.getDay() + 6 + gate.opensInDays) % 7]}, ${clock}`;
}
