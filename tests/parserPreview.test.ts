import test from 'node:test';
import assert from 'node:assert/strict';
import {
  estimatePublishQuota,
  formatDuration,
  previewTracklist,
} from '../src/utils/parserPreview.ts';

test('previewTracklist counts valid, duplicate, categorized, and missing-separator lines accurately', () => {
  const input = [
    '# Comment ignored',
    '1. Blink-182 - All the Small Things : 1990s, upbeat',
    '2. Daft Punk - Instant Crush',
    'Daft Punk - Instant Crush : 2010s, dance',
    'JustASingleTitle',
    '',
  ].join('\n');

  const stats = previewTracklist(input);
  assert.equal(stats.totalLines, 4);
  assert.equal(stats.validLines, 2);
  assert.equal(stats.categorizedLines, 1);
  assert.equal(stats.duplicateLines, 1);
  assert.equal(stats.missingSeparatorLines, 1);
});

test('estimatePublishQuota and formatDuration match YouTube Data API v3 costs', () => {
  assert.equal(estimatePublishQuota(true, 50, true, 0), 2551);
  assert.equal(estimatePublishQuota(false, 5, false, 120), 253);
  assert.equal(formatDuration(337), '5:37');
  assert.equal(formatDuration(null), '—');
});
