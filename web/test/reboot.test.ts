import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { rebootNow } from '../src/reboot/now.ts';
import { daysLabel, edit, newPlan, stale, submission, toggleDay, update, validate,
  type Schedule } from '../src/reboot/plans.ts';

const initial: Schedule = { revision: 'r1', plans: [], timezone: 'UTC', time: 1000, uptime: 100 };
const active = { ...newPlan(), enabled: true, days: [1, 3, 7] };

test('an immediate reboot sends one confirmed POST independent of the schedule', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 204 }));
  assert.equal(await rebootNow(), 'accepted');
  assert.equal(fetch.mock.callCount(), 1);
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/reboot/now');
  assert.equal(options?.method, 'POST');
  assert.deepEqual(JSON.parse(String(options?.body)), { confirm: true });
  assert.equal(new Headers(options?.headers).get('X-Pug-Request'), '1');
});

test('an interrupted reboot response leaves the result open for verification', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => {
    throw new TypeError('Connection reset');
  });
  assert.equal(await rebootNow(), 'unknown');
  assert.equal(fetch.mock.callCount(), 1);
  for (const status of [502, 504]) {
    fetch.mock.mockImplementationOnce(async () => new Response(null, { status }));
    assert.equal(await rebootNow(), 'unknown');
  }
  assert.equal(fetch.mock.callCount(), 3);
});

test('an explicit reboot failure retains the server message', async (t) => {
  const error = '重启失败, 请检查 Pug 日志';
  t.mock.method(globalThis, 'fetch', async () => Response.json({ error }, { status: 500 }));
  await assert.rejects(rebootNow(), { message: error });
});

test('new plans start disabled and weekdays are Monday to Sunday', () => {
  const plan = newPlan();
  assert.equal(plan.enabled, false);
  assert.equal(daysLabel(plan.days), '每天');
  assert.equal(daysLabel(active.days), '周一 周三 周日');
  assert.deepEqual(toggleDay(active.days, 3), [1, 7]);
  assert.deepEqual(toggleDay(active.days, 2), [1, 2, 3, 7]);
  assert.equal(validate([plan]), null);
});

test('restoring the first form clears its draft while keeping intentional removals', () => {
  const defaults = newPlan();
  assert.equal(edit(initial, [defaults]), null);
  assert.ok(edit(initial, [{ ...defaults, enabled: true }]));
  assert.ok(edit(initial, [{ ...defaults, days: [1, 2] }]));
  assert.ok(edit({ ...initial, plans: [defaults] }, []));
});

test('require a weekday and a valid 24-hour time even when disabled', () => {
  for (const days of [[], [0], [8], [1, 1], [1.5]]) {
    assert.ok(validate([{ ...newPlan(), days }]));
  }
  for (const time of ['7:00', '24:00', '21:60', '11:00:00', '']) {
    assert.ok(validate([{ ...newPlan(), time }]));
  }
  for (const time of ['00:00', '23:59']) {
    assert.equal(validate([{ ...newPlan(), time }]), null);
  }
});

test('reject overlap only for enabled rows, up to 32 rows', () => {
  assert.match(validate([active, { ...active, days: [2, 7] }])!, /周日 03:00/);
  assert.equal(validate([active, newPlan(), { ...active, days: [2] }]), null);
  assert.equal(validate([active, { ...active, time: '03:01' }]), null);
  assert.equal(validate(Array.from({ length: 32 }, newPlan)), null);
  assert.ok(validate(Array.from({ length: 33 }, newPlan)));
});

test('an external schedule or timezone change blocks stale submission, including deletions', () => {
  const draft = edit(initial, [active]);
  const current = { ...initial, revision: 'r2', plans: [newPlan()] };
  assert.equal(submission(draft, current), null);
  assert.equal(stale(draft, { ...initial, timezone: 'Asia/Tokyo' }), true);
  assert.deepEqual(draft?.plans, [active]);
  assert.equal(edit(initial, []), null);
  const deletion = edit(current, []);
  assert.equal(submission(deletion, initial), null);
  assert.deepEqual(submission(deletion, current), { revision: 'r2', plans: [] });
});

test('a 409 retains the old schedule without replaying its PUT', async (t) => {
  const current = { ...initial, revision: 'r2', timezone: 'Asia/Tokyo' };
  const fetch = t.mock.method(globalThis, 'fetch', async () =>
    Response.json({ current, error: '已更新' }, { status: 409 }));
  const change = submission(edit(initial, [active]), initial)!;
  assert.deepEqual(await update(change), { current, saved: false });
  assert.equal(fetch.mock.callCount(), 1);
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/reboot');
  assert.equal(options?.method, 'PUT');
  assert.deepEqual(JSON.parse(String(options?.body)), { revision: 'r1', plans: [active] });
});
