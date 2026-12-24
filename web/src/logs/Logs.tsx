import { Button, Group, Tabs } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { History, RefreshCw } from 'lucide-react';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { readPowerHistory } from './api';
import { PowerHistory } from './PowerHistory';
import styles from './logs.module.css';

export default function Logs() {
  const history = useQuery({
    queryKey: ['reboot-history'],
    queryFn: ({ signal }) => readPowerHistory(signal),
    gcTime: 0,
  });

  return (
    <>
      <div className={shared.pageHeader}>
        <h1>日志</h1>
        <Button variant="default" leftSection={<RefreshCw size={15} />}
          loading={history.isFetching} onClick={() => history.refetch()}>刷新</Button>
      </div>
      <Tabs className={styles.panel} defaultValue="power">
        <Group justify="space-between" gap="sm" mb="md">
          <Tabs.List aria-label="日志类型">
            <Tabs.Tab value="power" leftSection={<History size={16} />}>开关机记录</Tabs.Tab>
          </Tabs.List>
          <span className={styles.muted}>
            最近 30 个事件{history.data && ` · 主机时区 ${history.data.timezone}`}
          </span>
        </Group>
        <Tabs.Panel value="power" keepMounted={false}>
          {history.isPending && <Pending />}
          {history.error && <Failure error={history.error} retry={history.refetch} />}
          {history.data && <PowerHistory data={history.data} updatedAt={history.dataUpdatedAt} />}
        </Tabs.Panel>
      </Tabs>
    </>
  );
}
