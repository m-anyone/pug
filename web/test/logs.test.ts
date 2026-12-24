import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { readPowerHistory } from '../src/logs/api.ts';

test('the power tab reads events from the current host after a restore', async t => {
  const first = { time: 3600, uptime: 600, timezone: 'UTC', records: [{ kind: 'boot', time: 3000 }] };
  const target = { time: 7200, uptime: 120, timezone: 'Asia/Shanghai', records: [{ kind: 'boot', time: 7080 }] };
  const fetch = t.mock.method(globalThis, 'fetch', async () => Response.json(target));
  fetch.mock.mockImplementationOnce(async () => Response.json(first));
  assert.deepEqual(await readPowerHistory(), first);
  assert.deepEqual(await readPowerHistory(), target);
  assert.equal(fetch.mock.callCount(), 2);
  for (const { arguments: [url, options] } of fetch.mock.calls) {
    assert.equal(url, '/api/reboot/history');
    assert.equal(options?.method, 'GET');
  }
});
