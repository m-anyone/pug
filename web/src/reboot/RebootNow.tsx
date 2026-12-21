import { useEffect, useRef, useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Alert, Button, Group, Loader, Modal, Stack, Text } from '@mantine/core';
import { AlertTriangle, Power } from 'lucide-react';
import { Failure } from '../shared/Feedback';
import { rebootNow, watchReboot } from './now';

export function RebootNow() {
  const [opened, setOpened] = useState(false);
  const client = useQueryClient();
  const started = useRef<number | null>(null);
  const [recovered, setRecovered] = useState<boolean | null>(null);
  const reboot = useMutation({ mutationFn: rebootNow });
  const confirming = reboot.isIdle || reboot.isPending;
  const waiting = reboot.isSuccess && recovered === null;
  const busy = reboot.isPending || waiting;

  useEffect(() => {
    if (!waiting || started.current === null) return;
    return watchReboot(started.current, (restarted) => {
      setRecovered(restarted);
      if (restarted) {
        // Refresh server snapshots in place so the editor keeps its draft.
        void client.invalidateQueries({ queryKey: ['reboot'] });
        void client.invalidateQueries({ queryKey: ['reboot-history'] });
      }
    });
  }, [client, waiting]);

  function open() {
    if (opened) return;
    started.current = null;
    setRecovered(null);
    reboot.reset();
    setOpened(true);
  }

  function confirm() {
    // Claim this confirmation synchronously, before the mutation renders its pending state.
    if (!opened || started.current !== null) return;
    started.current = performance.now();
    reboot.mutate();
  }

  function close() {
    if (started.current !== null && (confirming || waiting)) return;
    setOpened(false);
  }

  return (
    <>
      <Button variant="light" color="red" c="red.9" leftSection={<Power size={16} />} onClick={open}>
        立即重启
      </Button>
      <Modal opened={opened} onClose={close} centered
        title={confirming ? '确认立即重启主机?' : waiting ? '正在重启主机' : '立即重启'}
        closeButtonProps={{ 'aria-label': '关闭', disabled: busy }}>
        <Stack gap="md">
          {confirming ? (
            <>
              <Alert color="orange" icon={<AlertTriangle size={18} />}>
                整台主机将立即重启, 正在运行的服务和连接将中断. 请先保存工作.
              </Alert>
              <Text size="sm">已保存的重启计划将保持原样.</Text>
              <Group justify="end">
                <Button variant="default" onClick={close} disabled={reboot.isPending} data-autofocus>取消</Button>
                <Button color="red.8" loading={reboot.isPending} onClick={confirm}>确认重启</Button>
              </Group>
            </>
          ) : waiting ? (
            <Group wrap="nowrap" role="status">
              <Loader size="sm" />
              <Text size="sm">
                {reboot.data === 'accepted' ? '重启请求已提交.' : '连接中断, 正在核对重启结果.'}
                {' '}主机恢复连接后将自动刷新重启计划和开关机记录.
              </Text>
            </Group>
          ) : (
            <>
              {reboot.isError ? <Failure error={reboot.error} /> : (
                <Text size="sm" role="status">
                  {recovered ? '主机已重新启动.' : '暂时无法确认重启结果, 请检查主机连接并刷新开关机记录.'}
                </Text>
              )}
              <Group justify="end"><Button variant="default" onClick={close}>知道了</Button></Group>
            </>
          )}
        </Stack>
      </Modal>
    </>
  );
}
