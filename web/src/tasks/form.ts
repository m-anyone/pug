import { decode, encode, type Rule } from './plans.ts';
import type { Definition, Preset, Script, Snapshot, Summary, Task } from './types.ts';

export type ScriptFields = Omit<Script, 'timeout'> & { timeout: string };
export type Fields = { name: string; plans: Rule[] } & (ScriptFields | Preset);
export type Draft = { base: Task | null; timezone: string; initial: Fields; fields: Fields };

export function edit(snapshot: Snapshot, source?: Task | 'reboot'): Draft {
  const task = source === 'reboot' ? null : source ?? null;
  const fields: Fields = source === 'reboot' || task?.action === 'reboot' ? {
    action: 'reboot', name: task?.name ?? '重启主机',
    plans: task?.plans.map(decode) ?? [decode({ kind: 'daily', cron: '0 4 * * *', enabled: false })],
  } : {
    name: task?.name ?? '', code: task?.code ?? '', interpreter: task?.interpreter ?? 'bash',
    user: task?.user ?? snapshot.users[0] ?? '', timeout: String(task?.timeout ?? 10),
    plans: task?.plans.map(decode) ?? [],
  };
  return { base: task, timezone: task?.timezone ?? snapshot.timezone, initial: fields, fields };
}

export function definition(fields: Fields): Definition {
  const common = { name: fields.name.trim(), plans: fields.plans.map(encode) };
  // Only scripts carry a user and executable content. Presets identify a fixed host operation.
  return fields.action ? { ...common, action: fields.action }
    : { ...fields, ...common, timeout: Number(fields.timeout) };
}

export function sameTask(a: Definition, b: Definition) {
  if (a.action !== b.action || a.name !== b.name || a.plans.length !== b.plans.length) return false;
  if (!a.action && !b.action && (a.code !== b.code || a.interpreter !== b.interpreter ||
    a.user !== b.user || a.timeout !== b.timeout)) return false;
  return a.plans.every((p, i) =>
    p.kind === b.plans[i].kind && p.enabled === b.plans[i].enabled && p.cron === b.plans[i].cron);
}

export function changed({ initial, fields }: Draft) {
  return initial !== fields && !sameTask(definition(initial), definition(fields));
}

export function stale(draft: Draft, latest: Summary | undefined, timezone: string) {
  return draft.timezone !== timezone || draft.base?.revision !== latest?.revision;
}

export function problem(fields: Fields, users: string[]) {
  const { name } = fields;
  if (!name.trim()) return '请输入任务名称';
  if ([...name.trim()].length > 64) return '任务名称最多 64 个字符';
  if (/\p{Cc}/u.test(name.trim())) return '请移除任务名称中的控制字符';
  if (fields.action) return null;
  const { code, user, timeout } = fields;
  if (!code.trim()) return '请输入脚本内容';
  if (code.includes('\0')) return '请移除脚本中的空字符';
  if (new TextEncoder().encode(code).length > 65536) return '脚本内容最多 64 KiB';
  if (!users.includes(user)) return '请选择可用的执行用户';
  if (!Number.isInteger(Number(timeout)) || Number(timeout) < 1 || Number(timeout) > 1440) {
    return '超时时间为 1 到 1440 分钟的整数';
  }
  return null;
}
