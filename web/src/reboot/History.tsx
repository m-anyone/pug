import { useQuery } from '@tanstack/react-query';
import { Button, Group } from '@mantine/core';
import { History as HistoryIcon, RefreshCw } from 'lucide-react';
import { request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { clockDuration, powerCycles, type HistoryData } from './cycles';
import { useClock } from '../shared/useClock';
import styles from './history.module.css';

function LiveDuration({ seconds, updatedAt }: { seconds: number; updatedAt: number }) {
  // Only the current row ticks. Anchor the counter to the latest server sample.
  return clockDuration(useClock(seconds, updatedAt));
}

function Timestamp({ time, timezone }: { time: number | null; timezone: string }) {
  return time === null ? <span className={styles.muted}>未记录</span> : (
    <time dateTime={new Date(time * 1000).toISOString()}>{localTime(time, timezone)}</time>
  );
}

function Cycles({ data, updatedAt }: { data: HistoryData; updatedAt: number }) {
  const cycles = powerCycles(data);
  if (!cycles.length) return <p className={styles.empty}>暂无开关机记录</p>;
  return (
    <div className={styles.list}>
      <table aria-label="最近开关机记录">
        <thead><tr><th>开机时间</th><th>关机时间</th><th>运行时长</th></tr></thead>
        <tbody>
          {cycles.map(({ started, stopped, liveSeconds }) => (
            <tr key={`${started}-${stopped}`}>
              <td data-label="开机时间">
                <div className={styles.start}>
                  <Timestamp time={started} timezone={data.timezone} />
                  {liveSeconds !== null && <span className={styles.current}>本次开机</span>}
                </div>
              </td>
              <td data-label="关机时间">
                {liveSeconds !== null ? '-' : <Timestamp time={stopped} timezone={data.timezone} />}
              </td>
              <td data-label="运行时长">
                {liveSeconds !== null ? <LiveDuration seconds={liveSeconds} updatedAt={updatedAt} />
                  : started !== null && stopped !== null ? clockDuration(stopped - started) : '-'}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function History() {
  const history = useQuery({
    queryKey: ['reboot-history'],
    queryFn: ({ signal }) => request<HistoryData>('reboot/history', 'GET', undefined, signal),
    gcTime: 0,
  });
  return (
    <section className={`${shared.panel} ${styles.history}`}>
      <Group justify="space-between" wrap="nowrap" gap="sm" mb="md">
        <div className={styles.heading}>
          <h2><HistoryIcon size={18} />最近开关机记录</h2>
          <span className={styles.muted}>{history.data?.timezone}</span>
        </div>
        <Button size="xs" miw="max-content" variant="default" leftSection={<RefreshCw size={14} />}
          loading={history.isFetching} onClick={() => history.refetch()}>刷新</Button>
      </Group>
      {history.isPending && <Pending />}
      {history.error && <Failure error={history.error} />}
      {history.data && <Cycles data={history.data} updatedAt={history.dataUpdatedAt} />}
    </section>
  );
}
