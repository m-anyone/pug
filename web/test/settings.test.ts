import { strict as assert } from 'node:assert';
import { test } from 'node:test';
import { canCheckUpdates } from '../src/settings/version.ts';

test('only a release frontend and an explicitly enabled backend offer online updates', () => {
  const version = '1.2.3';
  for (const dev of [true, false]) {
    assert.equal(canCheckUpdates(undefined, dev), false);
    assert.equal(canCheckUpdates({ version }, dev), false);
    assert.equal(canCheckUpdates({ version, updatesEnabled: false }, dev), false);
    assert.equal(canCheckUpdates({ version, updatesEnabled: true }, dev), !dev);
  }
});
