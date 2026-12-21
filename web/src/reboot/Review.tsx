import { Alert, Button, Group, Modal, Stack, Text } from '@mantine/core';
import { AlertTriangle } from 'lucide-react';
import { daysLabel, type Plan, type Schedule } from './plans';
import styles from './reboot.module.css';

function Summary({ plans }: { plans: Plan[] }) {
  if (!plans.length) return <Text size="sm">暂无重启计划</Text>;
  return (
    <ol className={styles.summary}>
      {plans.map((plan, i) => (
        <li key={i}>
          <span data-enabled={plan.enabled}>{plan.enabled ? '已启用' : '已停用'}</span>
          <b>{plan.time}</b>
          {daysLabel(plan.days)}
        </li>
      ))}
    </ol>
  );
}

export function Conflict({ latest, discard, keep }: { latest: Schedule; discard: () => void; keep: () => void }) {
  return (
    <Alert color="orange" icon={<AlertTriangle size={18} />} title="重启计划或系统时区已更新">
      <Stack gap="sm">
        <Text size="sm">上方保留了你的草稿. 以下是服务器最新计划, 按 {latest.timezone} 执行.</Text>
        <Summary plans={latest.plans} />
        <Text size="sm">保留草稿后再保存, 将按最新时区替换全部计划.</Text>
        <Group gap="xs">
          <Button size="xs" variant="default" onClick={discard}>加载最新值</Button>
          <Button size="xs" variant="light" onClick={keep}>保留草稿</Button>
        </Group>
      </Stack>
    </Alert>
  );
}

export function Confirm({ plans, timezone, dismiss, submit }: {
  plans: Plan[];
  timezone: string;
  dismiss: () => void;
  submit: () => void;
}) {
  const count = plans.filter((plan) => plan.enabled).length;
  return (
    <Modal opened onClose={dismiss} title="确认保存重启计划" centered
      closeButtonProps={{ 'aria-label': '关闭确认' }}>
      <Stack gap="md">
        <Text size="sm">保存后将用以下 {plans.length} 条计划替换现有计划. 系统时区 {timezone}.</Text>
        <Summary plans={plans} />
        {count > 0 ? (
          <Alert color="orange" icon={<AlertTriangle size={17} />}>
            {count} 条计划将生效. 到点直接重启整台主机, 中断正在运行的服务和连接. 错过的计划将跳过.
          </Alert>
        ) : <Text size="sm">保存后所有定时重启任务将停止.</Text>}
        <Group justify="end">
          <Button variant="default" onClick={dismiss} data-autofocus>取消</Button>
          <Button onClick={submit}>确认保存</Button>
        </Group>
      </Stack>
    </Modal>
  );
}
