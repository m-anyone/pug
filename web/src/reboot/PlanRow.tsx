import { ActionIcon, Button, Group, Switch, TextInput } from '@mantine/core';
import { Trash2 } from 'lucide-react';
import { newPlan, toggleDay, weekdays, type Plan } from './plans';
import styles from './reboot.module.css';

export function PlanTitle() {
  return (
    <div>
      <h2>定时重启</h2>
      <p className={styles.caption}>重启时服务会短暂中断.</p>
    </div>
  );
}

export function PlanRow({ plan, number, single, disabled, onEdit, remove }: {
  plan: Plan;
  number: number;
  single: boolean;
  disabled: boolean;
  onEdit: (plan: Plan) => void;
  remove?: () => void;
}) {
  const id = `reboot-time-${number}`;
  return (
    <div className={styles.row} role="group" aria-label={`计划 ${number}`}>
      <div className={styles.header}>
        {single ? <PlanTitle /> : <h3>计划 {number}</h3>}
        <Group gap={8} wrap="nowrap">
          {remove && (
            <ActionIcon variant="subtle" color="gray" size="lg" disabled={disabled}
              aria-label={`删除计划 ${number}`} title="删除计划" onClick={remove}>
              <Trash2 size={16} />
            </ActionIcon>
          )}
          <Switch size="md" checked={plan.enabled} aria-label={single ? '启用定时重启' : `启用计划 ${number}`}
            disabled={disabled} onChange={(event) => onEdit({ ...plan, enabled: event.currentTarget.checked })} />
        </Group>
      </div>
      <div className={styles.time}>
        <label htmlFor={id}>重启时间</label>
        <TextInput id={id} type="time" lang="zh-CN" step={60} value={plan.time}
          disabled={disabled} onChange={(event) => onEdit({ ...plan, time: event.currentTarget.value })} />
      </div>
      <div className={styles.repeat}>
        <span>重复日期</span>
        <Button type="button" variant="subtle" size="compact-sm" disabled={disabled || plan.days.length === 7}
          onClick={() => onEdit({ ...plan, days: newPlan().days })}>每天</Button>
      </div>
      <div className={styles.days} role="group" aria-label="重复日期">
        {weekdays.map((label, i) => (
          <button key={label} type="button" disabled={disabled} aria-pressed={plan.days.includes(i + 1)}
            onClick={() => onEdit({ ...plan, days: toggleDay(plan.days, i + 1) })}>{label}</button>
        ))}
      </div>
    </div>
  );
}
