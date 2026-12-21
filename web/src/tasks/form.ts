import { decode, encode, type Rule } from './plans.ts';
import type { Definition, Snapshot, Summary, Task } from './types.ts';

export type Fields = Omit<Definition, 'plans' | 'timeout'> & { plans: Rule[]; timeout: string };
export type Draft = { base: Task | null; timezone: string; initial: Fields; fields: Fields };

export function edit(snapshot: Snapshot, task: Task | null = null): Draft {
  const fields: Fields = {
    name: task?.name ?? '', code: task?.code ?? '', interpreter: task?.interpreter ?? 'bash',
    user: task?.user ?? snapshot.users[0] ?? '', timeout: String(task?.timeout ?? 10),
    plans: task?.plans.map(decode) ?? [],
  };
  return { base: task, timezone: task?.timezone ?? snapshot.timezone, initial: fields, fields };
}

export function definition(fields: Fields): Definition {
  return { ...fields, name: fields.name.trim(), timeout: Number(fields.timeout), plans: fields.plans.map(encode) };
}

export function sameTask(a: Definition, b: Definition) {
  return a.name === b.name && a.code === b.code && a.interpreter === b.interpreter && a.user === b.user &&
    a.timeout === b.timeout && a.plans.length === b.plans.length && a.plans.every((p, i) =>
      p.kind === b.plans[i].kind && p.enabled === b.plans[i].enabled && p.cron === b.plans[i].cron);
}

export function changed({ initial, fields }: Draft) {
  return initial !== fields && !sameTask(definition(initial), definition(fields));
}

export function stale(draft: Draft, latest: Summary | undefined, timezone: string) {
  return draft.timezone !== timezone || draft.base?.revision !== latest?.revision;
}

export function problem(fields: Fields, users: string[]) {
  const { name, code, user, timeout } = fields;
  if (!name.trim()) return '请输入任务名称';
  if ([...name.trim()].length > 64) return '任务名称最多 64 个字符';
  if (/\p{Cc}/u.test(name.trim())) return '请移除任务名称中的控制字符';
  if (!code.trim()) return '请输入脚本内容';
  if (code.includes('\0')) return '请移除脚本中的空字符';
  if (new TextEncoder().encode(code).length > 65536) return '脚本内容最多 64 KiB';
  if (!users.includes(user)) return '请选择可用的执行用户';
  if (!Number.isInteger(Number(timeout)) || Number(timeout) < 1 || Number(timeout) > 1440) {
    return '超时时间为 1 到 1440 分钟的整数';
  }
  return null;
}
