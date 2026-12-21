import { ApiError, request } from '../api/client.ts';
import { isSchedule, samePlans, update, type Change, type Schedule } from './plans.ts';

export type Submission = { change: Change; timezone: string };

export class CheckFailed extends Error {}

function verified({ change, timezone }: Submission, current: Schedule) {
  // Compare the full draft in its original timezone, including disabled plans.
  return { current, saved: current.timezone === timezone && samePlans(current.plans, change.plans) };
}

function cancelled(error: unknown) {
  return error instanceof Error && error.name === 'AbortError';
}

export async function checkPlan(input: Submission) {
  try {
    const current = await request<unknown>('reboot', 'GET', undefined, AbortSignal.timeout(10_000));
    if (isSchedule(current)) return verified(input, current);
  } catch (error) {
    if (cancelled(error) || (error instanceof ApiError && [401, 403].includes(error.status))) throw error;
  }
  throw new CheckFailed('暂时无法确认保存结果, 请重新核对');
}

export async function savePlan(input: Submission) {
  const { revision, plans } = input.change;
  try {
    const result = await update({ revision, plans }, AbortSignal.timeout(30_000));
    if (isSchedule(result.current)) return verified(input, result.current);
  } catch (error) {
    if (cancelled(error) || (error instanceof ApiError && ![408, 409, 502, 504].includes(error.status))) throw error;
  }
  // The write may already be committed. Verify it with one read in the same session.
  return checkPlan(input);
}
