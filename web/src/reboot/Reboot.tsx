import { Box } from '@mantine/core';
import { useQuery } from '@tanstack/react-query';
import { ApiError, request } from '../api/client';
import { Failure, Pending } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { Editor } from './Editor';
import { History } from './History';
import { RebootNow } from './RebootNow';
import { isSchedule } from './plans';
import styles from './reboot.module.css';

export default function Reboot() {
  const schedule = useQuery({
    queryKey: ['reboot'],
    queryFn: async ({ signal }) => {
      const schedule = await request<unknown>('reboot', 'GET', undefined, signal);
      if (!isSchedule(schedule)) throw new ApiError(502, '重启计划数据异常, 请重新加载');
      return schedule;
    },
    gcTime: 0,
  });

  return (
    <Box maw={1060} className={styles.page}>
      <div className={shared.pageHeader}>
        <h1>重启计划</h1>
        <RebootNow />
      </div>
      <div className={styles.layout}>
        {schedule.isPending && <Pending />}
        {schedule.error && <div className={styles.error}><Failure error={schedule.error} retry={schedule.refetch} /></div>}
        {schedule.data && <Editor latest={schedule.data} updatedAt={schedule.dataUpdatedAt} />}
        <History />
      </div>
    </Box>
  );
}
