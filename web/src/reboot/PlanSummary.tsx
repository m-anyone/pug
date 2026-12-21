import { useMemo } from 'react';
import { CalendarClock, Clock3 } from 'lucide-react';
import { localTime } from '../shared/format';
import shared from '../shared/shared.module.css';
import { nextReboot } from './next';
import type { Schedule } from './plans';
import { useClock } from '../shared/useClock';
import styles from './summary.module.css';

export function PlanSummary({ saved, updatedAt }: { saved: Schedule; updatedAt: number }) {
  const { plans, timezone } = saved;
  const now = useClock(saved.time, updatedAt);
  const minute = Math.floor(now / 60);
  const next = useMemo(() => nextReboot(plans, timezone, minute * 60), [plans, timezone, minute]);
  const active = plans.filter(plan => plan.enabled).length;
  const date = next === null ? null : new Date(next * 1000);
  return (
    <section className={`${shared.panel} ${styles.card}`}>
      <div className={styles.header}>
        <h2><CalendarClock size={18} />下次重启</h2>
        <span className={styles.status} data-active={!!active}>
          {active ? (plans.length > 1 ? `已启用 ${active} 条` : '已启用') : '已关闭'}
        </span>
      </div>
      {next !== null && date ? (
        <time dateTime={date.toISOString()}>
          <strong>{localTime(next, timezone).slice(11, 16)}</strong>
          {date.toLocaleDateString('zh-CN', { timeZone: timezone, month: 'long', day: 'numeric', weekday: 'short' })}
        </time>
      ) : <p className={styles.empty}>{active ? '请核对系统时区' : '暂无安排'}</p>}
      <div className={styles.clock}>
        <h3><Clock3 size={16} />主机时间</h3>
        <span>{localTime(now, timezone).slice(11)} <small>{timezone}</small></span>
      </div>
    </section>
  );
}
