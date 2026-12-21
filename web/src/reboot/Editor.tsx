import { useState } from 'react';
import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Button, Group, Text } from '@mantine/core';
import { Check, Plus } from 'lucide-react';
import { publish } from '../api/revision';
import { Failure } from '../shared/Feedback';
import shared from '../shared/shared.module.css';
import { PlanRow, PlanTitle } from './PlanRow';
import { PlanSummary } from './PlanSummary';
import { Conflict, Confirm } from './Review';
import { edit, maxPlans, newPlan, stale, submission, validate, type Draft, type Plan, type Schedule } from './plans';
import { CheckFailed, checkPlan, savePlan, type Submission } from './save';
import styles from './reboot.module.css';

export function Editor({ latest, updatedAt }: { latest: Schedule; updatedAt: number }) {
  const client = useQueryClient();
  const [draft, setDraft] = useState<Draft | null>(null);
  const [reviewing, review] = useState(false);
  const [unverified, setUnverified] = useState<Submission | null>(null);
  const save = useMutation({ mutationFn: unverified ? checkPlan : savePlan });
  const base = draft?.base ?? latest;
  const plans = draft?.plans ?? latest.plans;
  const conflict = stale(draft, latest);
  const change = submission(draft, latest);
  const problem = validate(plans);
  const locked = save.isPending || !!unverified;
  // Show an editable first plan on a fresh host. A deliberate deletion stays empty until saved.
  const rows = !draft && !plans.length ? [newPlan()] : plans;

  function revise(next: Plan[] | null, original = base) {
    save.reset();
    setDraft(next && edit(original, next));
    review(false);
  }

  function confirm() {
    // A lost response keeps the submitted draft frozen until a read verifies the result.
    const input = unverified ?? (change && { change, timezone: base.timezone });
    if (!input || save.isPending) return;
    review(false);
    save.mutate(input, {
      onSuccess({ current, saved }) {
        publish(client, 'reboot', current);
        setUnverified(null);
        if (saved) setDraft(null);
      },
      onError(error) {
        if (error instanceof CheckFailed) setUnverified(input);
      },
    });
  }

  return (
    <>
      <section className={`${shared.panel} ${styles.editor}`} data-checking={!!unverified}>
        {rows.length !== 1 && <PlanTitle />}
        {rows.length === 0 && <p className={styles.empty}>保存后将删除所有计划.</p>}
        {rows.map((plan, i) => (
          <PlanRow key={i} plan={plan} number={i + 1} single={rows.length === 1} disabled={locked}
            onEdit={(next) => revise(rows.with(i, next))}
            remove={plans.length ? () => revise(plans.toSpliced(i, 1)) : undefined} />
        ))}
        {plans.length === maxPlans && <Text size="sm" c="var(--muted)">已达到 {maxPlans} 条计划的上限</Text>}
        {problem && <Text size="sm" c="red" role="alert">{problem}</Text>}
        {save.error && !(save.error instanceof CheckFailed) && <Failure error={save.error} />}
        {unverified && <Text size="sm" c="orange.9" role="alert">保存结果待确认, 请重新核对.</Text>}
        {save.data && !save.data.saved && !conflict && <Text size="sm" c="orange.9" role="alert">本次修改尚未生效, 请核对后保存.</Text>}
        {conflict && !locked && <Conflict latest={latest} discard={() => revise(null)} keep={() => revise(plans, latest)} />}
        <div className={styles.footer}>
          {plans.length < maxPlans && (draft || plans.length > 0) && (
            <Button leftSection={<Plus size={15} />} size="compact-sm" variant="subtle"
              disabled={locked} onClick={() => revise([...plans, newPlan()])}>添加计划</Button>
          )}
          {draft && !locked && !conflict && <span role="status">待保存</span>}
          {save.data?.saved && save.data.current.revision === latest.revision && (
            <Group gap={5} role="status" c="var(--green)"><Check size={16} />已保存</Group>
          )}
          <Group gap="xs" ml="auto">
            {unverified ? <Button loading={save.isPending} onClick={confirm}>重新核对</Button> : (
              <>
                <Button disabled={!draft || locked} variant="default" onClick={() => revise(null)}>还原</Button>
                <Button disabled={!change} loading={save.isPending} onClick={() => review(true)}>保存计划</Button>
              </>
            )}
          </Group>
        </div>
        {reviewing && change && <Confirm plans={plans} timezone={base.timezone}
          dismiss={() => review(false)} submit={confirm} />}
      </section>
      {!unverified && <PlanSummary saved={latest} updatedAt={updatedAt} />}
    </>
  );
}
