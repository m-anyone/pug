import { Alert, Button, Group, Text } from '@mantine/core';
import { AlertTriangle, Play } from 'lucide-react';
import shared from '../shared/shared.module.css';
import { changed, problem, stale, type Draft, type Fields } from './form';
import { PlanEditor } from './PlanEditor';
import { Script } from './Script';
import type { Snapshot, Summary } from './types';
import { usePreview } from './usePreview';
import styles from './editor.module.css';

function Conflict({ latest, draft, timezone, refresh }: {
  latest?: Summary;
  draft: Draft;
  timezone: string;
  refresh: (keep: boolean) => void;
}) {
  const removed = draft.base && !latest;
  return (
    <Alert color="orange" icon={<AlertTriangle size={17} />} title={removed ? '任务已删除' : '任务或主机时区已更新'}>
      <Text size="sm">
        {removed ? '当前草稿可另存为新任务.' : !draft.base ? `请按新时区 ${timezone} 核对计划.`
          : `主机时区 ${timezone}. 保留草稿后保存, 将以草稿内容替换最新设置.`}
      </Text>
      <Group mt="sm" gap="xs">
        {latest && <Button size="xs" variant="default" onClick={() => refresh(false)}>加载最新值</Button>}
        <Button size="xs" variant="light" onClick={() => refresh(true)}>
          {removed ? '另存为新任务' : '保留草稿'}
        </Button>
      </Group>
    </Alert>
  );
}

export function Editor({ draft, snapshot, updatedAt, setDraft, refresh, cancel, save, run, loading }: {
  draft: Draft;
  snapshot: Snapshot;
  updatedAt: number;
  setDraft: (draft: Draft) => void;
  refresh: (keep: boolean) => void;
  cancel: () => void;
  save: () => void;
  run: (task: Summary) => void;
  loading: boolean;
}) {
  const { fields, base } = draft;
  const latest = snapshot.tasks.find(t => t.id === base?.id);
  const preview = usePreview(draft, latest, snapshot.timezone);
  const dirty = changed(draft);
  const conflict = stale(draft, latest, snapshot.timezone);
  const invalid = problem(fields, snapshot.users);
  const canSave = dirty && !invalid && !conflict && !preview.error && !preview.problem &&
    !preview.loading && preview.timezone === snapshot.timezone;
  const running = latest?.last?.status === 'running';
  const patch = (values: Partial<Fields>) => setDraft({ ...draft, fields: { ...fields, ...values } });
  return (
    <>
      {conflict && <Conflict draft={draft} latest={latest} timezone={snapshot.timezone} refresh={refresh} />}
      <fieldset disabled={loading} className={styles.editor}>
        <section className={`${shared.panel} ${styles.script}`}>
          <div className={styles.body}>
            <Script fields={fields} users={snapshot.users} dirty={dirty} saved={!!base} patch={patch} />
            {invalid && (base || dirty) && (
              <Text size="sm" role="alert" c="red">{invalid}</Text>
            )}
          </div>
          <div className={styles.actions}>
            {latest && (
              <Button variant="default" leftSection={<Play size={15} />} disabled={dirty || conflict || running || !!invalid}
                onClick={() => run(latest)}>{running ? '运行中' : '立即运行'}</Button>
            )}
            <Group gap={6} ml="auto">
              {(!base || dirty) && <Button variant="subtle" onClick={cancel}>{base ? '还原' : '取消'}</Button>}
              <Button disabled={!canSave} onClick={save}>保存任务</Button>
            </Group>
          </div>
        </section>
        <section className={`${shared.panel} ${styles.plans}`}>
          <PlanEditor rules={fields.plans} edit={plans => patch({ plans })} snapshot={snapshot}
            preview={preview} updatedAt={updatedAt} />
        </section>
      </fieldset>
    </>
  );
}
