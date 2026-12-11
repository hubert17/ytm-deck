import test from 'node:test';
import assert from 'node:assert/strict';
import { formatPasscodeInput } from '../src/services/webBackend.ts';

test('formatPasscodeInput formats XXXX-XXXX passcodes cleanly', () => {
  assert.equal(formatPasscodeInput('abcd1234', '', false), 'ABCD-1234');
  assert.equal(formatPasscodeInput('ab', '', false), 'AB');
  assert.equal(formatPasscodeInput('ABCD', 'ABCD-', true), 'ABC');
});
