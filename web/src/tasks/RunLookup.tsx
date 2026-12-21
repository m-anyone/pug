import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Group, Modal, Stack, Text } from '@mantine/core';
import { Failure } from '../shared/Feedback';
import { localTime } from '../shared/format';
import { lookupRun, type Command } from './api';
import { RunStatus } from './RunStatus';

export function RunLookup({ command, timezone, dismiss }: {
  command: Extract<Command, { kind: 'run' }>;
  timezone: string;
  dismiss: () => void;
}) {
  const client = useQueryClient();
  const lookup = useMutation({
    mutationFn: lookupRun,
    onSuccess() {
      // The original request may be older than the task's current last run.
      void client.invalidateQueries({ queryKey: ['tasks'] });
      void client.invalidateQueries({ queryKey: ['task-runs'] });
    },
  });
  const run = lookup.data;

  return (
    <Modal opened centered title="本次运行结果" onClose={dismiss} closeButtonProps={{ 'aria-label': '关闭' }}>
      <Stack gap="md">
        <Text fw={600} style={{ overflowWrap: 'anywhere' }}>{command.task.name}</Text>
        {run ? (
          <Stack gap="xs" role="status">
            <Group gap="xs">
              <RunStatus run={run} />
              {run.exitCode != null && <Text size="sm">退出码 {run.exitCode}</Text>}
            </Group>
            <Text size="sm">开始时间 {localTime(run.startedAt, timezone)} ({timezone})</Text>
          </Stack>
        ) : lookup.isPending ? (
          <Text size="sm" role="status">正在查询本次运行记录...</Text>
        ) : lookup.error ? <Failure error={lookup.error} /> : (
          <Alert color="orange" role="alert">
            {run === null
              ? '暂未查到本次运行记录. 脚本可能已执行, 请稍后再查, 或核对执行结果后再决定是否重新运行.'
              : '暂时无法确认脚本是否已启动. 请查询本次运行记录.'}
          </Alert>
        )}
        <Group justify="end" gap="xs">
          <Button variant="default" onClick={dismiss} data-autofocus>关闭</Button>
          {(!run || run.status === 'running') && (
            <Button loading={lookup.isPending} onClick={() => lookup.mutate(command)}>查询执行结果</Button>
          )}
        </Group>
      </Stack>
    </Modal>
  );
}
