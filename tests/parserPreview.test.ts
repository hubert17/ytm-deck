import test from 'node:test';
import assert from 'node:assert/strict';
import {
  appendClipboardSongs,
  buildNonAtvCleanTitle,
  estimatePublishQuota,
  formatDuration,
  parseSimpleSongRows,
  previewTracklist,
  removeSongFromRawLines,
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

test('buildNonAtvCleanTitle strips YouTube junk while preserving musical modifiers', () => {
  assert.equal(
    buildNonAtvCleanTitle('Forevermore', 'Side A - Forevermore (Lyrics)', 'Side A'),
    'Forevermore'
  );
  assert.equal(
    buildNonAtvCleanTitle(
      'Love Moves in Mysterious Ways',
      'Love Moves In Mysterious Ways -Nina-(lyrics)@MarizDigno',
      'Nina'
    ),
    'Love Moves in Mysterious Ways'
  );
  assert.equal(
    buildNonAtvCleanTitle(
      'Forevermore',
      'Side A - Forevermore (Acoustic Version) (Official Video)',
      'Side A'
    ),
    'Forevermore (Acoustic)'
  );
  assert.equal(
    buildNonAtvCleanTitle('214', 'Rivermaya - 214 (Live at Araneta) [HD]', 'Rivermaya'),
    '214 (Live)'
  );
  assert.equal(
    buildNonAtvCleanTitle(
      'Forevermore (Acoustic)',
      'Side A - Forevermore (Acoustic) [Official Lyric Video]',
      'Side A'
    ),
    'Forevermore (Acoustic)'
  );
  assert.equal(
    buildNonAtvCleanTitle(
      "Why Don't We Live Together",
      "Barry Manilow - Why Don't We Live Together (Lyrics)",
      'Barry Manilow'
    ),
    "Why Don't We Live Together"
  );
  assert.equal(
    buildNonAtvCleanTitle('Piano Man', 'Billy Joel - Piano Man (Official HD Video)', 'Billy Joel'),
    'Piano Man'
  );
});

test('parseSimpleSongRows strips category suffixes and numbering while preserving rawLine', () => {
  const input = [
    '```text',
    '# Comment',
    '1. James Ingram - Just Once : 1980s, slow',
    '2) Ric Segreto - Don\'t Know What To Do : OPM, 1980s, slow',
    '- james ingram - just once',
    'InvalidLineWithoutDash',
    '```',
  ].join('\n');

  const rows = parseSimpleSongRows(input);
  assert.equal(rows.length, 2);
  assert.equal(rows[0].artistTitle, 'James Ingram - Just Once');
  assert.equal(rows[0].rawLine, '1. James Ingram - Just Once : 1980s, slow');
  assert.equal(rows[1].artistTitle, "Ric Segreto - Don't Know What To Do");
  assert.equal(rows[1].rawLine, "2) Ric Segreto - Don't Know What To Do : OPM, 1980s, slow");
});

test('appendClipboardSongs appends unique songs, skips duplicates, strips fences, and preserves categories', () => {
  const existing = 'James Ingram - Just Once : 1980s, slow';
  const clipboard = [
    '```text',
    '1. James Ingram - Just Once : 1980s, slow',
    '2. Fleetwood Mac - Dreams : 1970s, frcalt',
    '- YOASOBI - Idol : Japanese',
    'Some intro sentence without separator',
    '```',
  ].join('\n');

  const res = appendClipboardSongs(existing, clipboard);
  assert.equal(res.addedCount, 2);
  assert.equal(res.duplicateCount, 1);
  assert.equal(res.ignoredCount, 1);
  assert.equal(
    res.nextRawLines,
    [
      'James Ingram - Just Once : 1980s, slow',
      'Fleetwood Mac - Dreams : 1970s, frcalt',
      'YOASOBI - Idol : Japanese',
    ].join('\n')
  );

  const dupOnly = appendClipboardSongs(res.nextRawLines, 'Fleetwood Mac - Dreams');
  assert.equal(dupOnly.addedCount, 0);
  assert.equal(dupOnly.duplicateCount, 1);
  assert.equal(dupOnly.nextRawLines, res.nextRawLines);
});

test('removeSongFromRawLines removes matching song and duplicates while keeping other lines & categories', () => {
  const raw = [
    'James Ingram - Just Once : 1980s, slow',
    'Fleetwood Mac - Dreams : 1970s, frcalt',
    '1. James Ingram - Just Once',
    'YOASOBI - Idol : Japanese',
  ].join('\n');

  const rows = parseSimpleSongRows(raw);
  const updated = removeSongFromRawLines(raw, rows[0].dedupeKey);
  assert.equal(
    updated,
    [
      'Fleetwood Mac - Dreams : 1970s, frcalt',
      'YOASOBI - Idol : Japanese',
    ].join('\n')
  );
});
