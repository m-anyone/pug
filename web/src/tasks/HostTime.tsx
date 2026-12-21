import { localTime } from '../shared/format';
import { useClock } from '../shared/useClock';

export function HostTime({ time, updatedAt, timezone }: { time: number; updatedAt: number; timezone: string }) {
  const now = useClock(time, updatedAt);
  return <time dateTime={new Date(now * 1000).toISOString()}>{localTime(now, timezone)}</time>;
}
