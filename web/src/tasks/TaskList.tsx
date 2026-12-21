import { ActionIcon, Button, Group, Tooltip } from '@mantine/core';
import { List, Pencil, Play, Trash2 } from 'lucide-react';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { HostTime } from './HostTime';
import { describe } from './plans';
import { RunStatus } from './RunStatus';
import type { Snapshot, Summary } from './types';
import styles from './table.module.css';

export function TaskList({ snapshot, updatedAt, edit, run, remove, loading }: {
  snapshot: Snapshot;
  updatedAt: number;
  edit: (task: Summary) => void;
  run: (task: Summary) => void;
  remove: (task: Summary) => void;
  loading?: number;
}) {
  const { tasks, timezone, time } = snapshot;
  return (
    <section className={`${shared.panel} ${styles.panel}`}>
      <Group justify="space-between" gap="xs">
        <h2><List size={18} />任务列表</h2>
        <div className={styles.muted}>主机时间 <HostTime time={time} updatedAt={updatedAt} timezone={timezone} /> · {timezone}</div>
      </Group>
      {!tasks.length ? <p className={styles.empty}>暂无定时任务</p> : (
        <div className={styles.scroll}>
          <table aria-label="任务列表">
            <thead><tr><th>任务名称</th><th>运行计划</th><th>下次运行</th><th>最近结果</th><th>操作</th></tr></thead>
            <tbody>{tasks.map(task => {
              const enabled = task.plans.filter(p => p.enabled);
              const running = task.last?.status === 'running';
              const unavailable = !snapshot.users.includes(task.user);
              const runLabel = running ? '运行中' : '立即运行';
              return (
                <tr key={task.id}>
                  <td data-label="任务名称">
                    <div>
                      <button className={styles.name} disabled={!!loading} onClick={() => edit(task)}>{task.name}</button>
                      <div className={styles.muted}>{task.user} · {task.interpreter}</div>
                    </div>
                  </td>
                  <td data-label="运行计划">
                    <div>{enabled.length ? enabled.map((p, i) => (
                      <div key={i}>{p.kind === 'cron' ? <code>{p.cron}</code> : describe(p)}</div>
                    )) : '仅手动'}</div>
                  </td>
                  <td data-label="下次运行">{task.next.length ? localTime(task.next[0], timezone).slice(0, 16) : '-'}</td>
                  <td data-label="最近结果"><RunStatus run={task.last} /></td>
                  <td data-label="操作">
                    <Group justify="end" wrap="nowrap" gap={0}>
                      <Button variant="light" size="xs" mr={4} leftSection={<Play size={14} />}
                        aria-label={`${runLabel} ${task.name}`} title={unavailable ? '执行用户已不可用' : undefined}
                        disabled={running || unavailable || !!loading} onClick={() => run(task)}>
                        {runLabel}
                      </Button>
                      <Tooltip label="编辑">
                        <ActionIcon variant="subtle" size="lg" color="gray" aria-label={`编辑 ${task.name}`}
                          loading={loading === task.id} disabled={!!loading} onClick={() => edit(task)}><Pencil size={16} /></ActionIcon>
                      </Tooltip>
                      <Tooltip label="删除">
                        <ActionIcon variant="subtle" size="lg" color="gray" aria-label={`删除 ${task.name}`}
                          disabled={running || !!loading} onClick={() => remove(task)}><Trash2 size={16} /></ActionIcon>
                      </Tooltip>
                    </Group>
                  </td>
                </tr>
              );
            })}</tbody>
          </table>
        </div>
      )}
    </section>
  );
}
