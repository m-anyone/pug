import type { Plan } from './plans.ts';

const day = 86_400_000;

// Represent the host's calendar fields on a UTC axis to do weekday arithmetic
// independently of the browser's timezone.
function wallClock(timezone: string) {
  const format = new Intl.DateTimeFormat('en-GB', {
    timeZone: timezone, year: 'numeric', month: 'numeric', day: 'numeric',
    hour: 'numeric', minute: 'numeric', hourCycle: 'h23',
  });
  return (ms: number) => {
    const parts = Object.fromEntries(format.formatToParts(ms).map(({ type, value }) => [type, Number(value)]));
    return Date.UTC(parts.year, parts.month - 1, parts.day, parts.hour, parts.minute);
  };
}

export function nextReboot(plans: Plan[], timezone: string, seconds: number) {
  const active = plans.filter(plan => plan.enabled);
  if (!active.length || !Number.isFinite(seconds)) return null;
  let local;
  try {
    local = wallClock(timezone);
  } catch {
    return null;
  }

  const now = Math.floor(seconds / 60) * 60_000;
  const today = Math.floor(local(now) / day) * day;
  // Check both offsets around clock changes. The round trip skips nonexistent
  // minutes in spring and distinguishes the two occurrences of a repeated hour.
  // Two weeks cover the next weekly occurrence if this week's minute is skipped.
  const offsets = new Set<number>();
  for (let i = 0; i <= 15; i++) {
    const sample = now + i * day;
    offsets.add(local(sample) - sample);
  }
  for (let i = 0; i <= 14; i++) {
    const date = today + i * day;
    const weekday = new Date(date).getUTCDay() || 7;
    let first = Infinity;
    for (const plan of active) {
      if (!plan.days.includes(weekday)) continue;
      const [hour, minute] = plan.time.split(':').map(Number);
      const target = date + (hour * 60 + minute) * 60_000;
      for (const offset of offsets) {
        const instant = target - offset;
        if (instant > now && instant < first && local(instant) === target) first = instant;
      }
    }
    if (Number.isFinite(first)) return first / 1000;
  }
  return null;
}
