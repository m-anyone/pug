import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { nextReboot } from '../src/reboot/next.ts';
import { newPlan } from '../src/reboot/plans.ts';

const seconds = (iso: string) => Date.parse(iso) / 1000;
const plan = (time: string, ...days: number[]) => ({ time, days, enabled: true });

test('show the earliest enabled plan according to the host calendar', () => {
  const now = seconds('2026-12-20T23:45:00Z');
  assert.equal(nextReboot([], 'UTC', now), null);
  assert.equal(nextReboot([newPlan()], 'UTC', now), null);
  const plans = [plan('08:30', 1), plan('23:55', 7), plan('08:05', 1, 3), newPlan()];
  assert.equal(nextReboot(plans, 'UTC', now), seconds('2026-12-20T23:55:00Z'));
  assert.equal(nextReboot(plans, 'Asia/Shanghai', now), seconds('2026-12-21T00:05:00Z'));
  assert.equal(nextReboot(plans, 'Invalid/Zone', now), null);
});

test('skip a minute that has already begun, including a weekly plan crossing into a new year', () => {
  const plans = [plan('00:00', 4)];
  const start = seconds('2026-12-31T00:00:00Z');
  assert.equal(nextReboot(plans, 'UTC', start - 1), start);
  for (const now of [start, start + 59]) {
    assert.equal(nextReboot(plans, 'UTC', now), seconds('2027-01-07T00:00:00Z'));
  }
});

test('skip a missing local minute and distinguish repeated minutes during daylight saving changes', () => {
  const zone = 'America/New_York';
  const spring = seconds('2026-03-08T06:30:00Z');
  assert.equal(nextReboot([plan('02:30', 7)], zone, spring), seconds('2026-03-15T06:30:00Z'));
  const autumn = seconds('2026-11-01T05:45:00Z');
  assert.equal(nextReboot([plan('01:30', 7)], zone, autumn), seconds('2026-11-01T06:30:00Z'));
});
