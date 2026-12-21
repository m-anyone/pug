import { Group, NativeSelect, TextInput } from '@mantine/core';
import { Check, SquareTerminal } from 'lucide-react';
import { Code } from './Code';
import { RootWarning } from './RootWarning';
import { interpreters } from './types';
import type { Fields } from './form';
import styles from './editor.module.css';

const shells = Object.entries(interpreters).map(([value, label]) => ({ value, label }));

export function Script({ fields, users, dirty, saved, patch }: {
  fields: Fields;
  users: string[];
  dirty: boolean;
  saved: boolean;
  patch: (values: Partial<Fields>) => void;
}) {
  const unavailable = !users.includes(fields.user);
  return (
    <>
      <Group justify="space-between" gap="xs">
        <h2><SquareTerminal size={18} />任务脚本</h2>
        <span role="status" className={styles.status} data-saved={saved && !dirty}>
          {dirty ? '待保存' : saved ? <><Check size={15} />已保存</> : '新建任务'}
        </span>
      </Group>
      <TextInput autoComplete="off" label="任务名称" placeholder="例如 网站配置备份"
        value={fields.name} onChange={event => patch({ name: event.currentTarget.value })} />
      <div>
        <Group justify="space-between" gap="xs" mb={8}>
          <label htmlFor="task-code" className={styles.label}>脚本内容</label>
          <NativeSelect className={styles.shell} aria-label="脚本解释器" size="xs" data={shells}
            value={fields.interpreter}
            onChange={event => patch({ interpreter: event.currentTarget.value as Fields['interpreter'] })} />
        </Group>
        <Code interpreter={fields.interpreter} value={fields.code} change={code => patch({ code })} />
      </div>
      <div className={styles.options}>
        <NativeSelect label="执行用户" value={fields.user}
          onChange={event => patch({ user: event.currentTarget.value })}>
          {unavailable && <option disabled value={fields.user}>{fields.user || '请选择'}</option>}
          {users.map(user => <option key={user} value={user}>{user}</option>)}
        </NativeSelect>
        <TextInput label="超时 (分钟)" value={fields.timeout} type="number" min={1} max={1440} step={1}
          onChange={event => patch({ timeout: event.currentTarget.value })} />
      </div>
      {!unavailable && <RootWarning user={fields.user} />}
    </>
  );
}
