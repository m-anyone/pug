import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { QueryClient } from '@tanstack/react-query';
import { ApiError, replaceSession } from '../src/api/client.ts';
import { newPlan, type Schedule } from '../src/reboot/plans.ts';
import { CheckFailed, checkPlan, savePlan } from '../src/reboot/save.ts';

const plans = [{ ...newPlan(), enabled: true }, newPlan()];
const input = { change: { revision: 'r1', plans }, timezone: 'UTC' };
const current: Schedule = { revision: 'r2', plans, timezone: 'UTC', time: 123456, uptime: 25 };

test('the PUT carries only the revision and plans and accepts a matching readback', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(current));
  const change = { ...current, revision: 'r1', time: 10, uptime: null };
  assert.deepEqual(await savePlan({ ...input, change }), { current, saved: true });
  assert.equal(fetch.mock.callCount(), 1);
  const [url, options] = fetch.mock.calls[0].arguments;
  assert.equal(url, '/api/reboot');
  assert.equal(options?.method, 'PUT');
  assert.deepEqual(JSON.parse(String(options?.body)), input.change);
});

test('ambiguous saves trigger a single GET, including deletion of the last plan', async (t) => {
  const cleared = { ...current, plans: [] };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(cleared));
  for (const write of [
    async () => { throw new TypeError('Connection reset'); },
    async () => { throw new DOMException('Timed out', 'TimeoutError'); },
    async () => new Response(null, { status: 502 }),
    async () => new Response(null, { status: 504 }),
    async () => new Response('{'),
    async () => Response.json({ ...current, plans: [{ days: [] }] }),
  ]) {
    fetch.mock.resetCalls();
    fetch.mock.mockImplementationOnce(write);
    const result = await savePlan({ ...input, change: { ...input.change, plans: [] } });
    assert.deepEqual(result, { current: cleared, saved: true });
    assert.deepEqual(fetch.mock.calls.map(c => c.arguments[1]?.method), ['PUT', 'GET']);
  }
});

test('manual verification after a failed read only checks the original draft', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => new Response(null, { status: 504 }));
  await assert.rejects(savePlan(input), CheckFailed);
  fetch.mock.mockImplementationOnce(async () => Response.json({}));
  await assert.rejects(checkPlan(input), CheckFailed);
  fetch.mock.mockImplementationOnce(async () => Response.json(current));
  assert.deepEqual(await checkPlan(input), { current, saved: true });
  assert.deepEqual(fetch.mock.calls.map(c => c.arguments[1]?.method), ['PUT', 'GET', 'GET', 'GET']);
});

test('timezones and edits to disabled plans count as conflicts', async (t) => {
  const changed = { ...current, timezone: 'Asia/Tokyo' };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(changed));
  fetch.mock.mockImplementationOnce(async () => Response.json({ current: changed }, { status: 409 }));
  assert.deepEqual(await savePlan(input), { current: changed, saved: false });
  assert.equal(fetch.mock.callCount(), 1);
  assert.deepEqual(await checkPlan(input), { current: changed, saved: false });
  const other = { ...current, plans: [plans[0], { ...plans[1], time: '03:01' }] };
  fetch.mock.mockImplementationOnce(async () => Response.json(other));
  assert.deepEqual(await checkPlan(input), { current: other, saved: false });
});

test('explicit rejections and session cancellation end the write immediately', async (t) => {
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(current));
  for (const status of [401, 403, 422, 500]) {
    const denied = new ApiError(status, '保存失败');
    fetch.mock.mockImplementationOnce(async () => { throw denied; });
    await assert.rejects(savePlan(input), denied);
  }
  const pending = savePlan(input);
  replaceSession(new QueryClient(), null);
  await assert.rejects(pending, { name: 'AbortError' });
  assert.deepEqual(fetch.mock.calls.map(c => c.arguments[1]?.method), Array(5).fill('PUT'));
});
