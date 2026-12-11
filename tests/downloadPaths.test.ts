import test from 'node:test';
import assert from 'node:assert/strict';
import { joinPreviewPath, sanitizeFolderSegment } from '../src/utils/downloadPaths.ts';

test('sanitizeFolderSegment mirrors Rust NTFS/macOS sanitization', () => {
  assert.equal(sanitizeFolderSegment('Late Night: Mix / 2026?'), 'Late Night_ Mix _ 2026_');
  assert.equal(sanitizeFolderSegment('../../etc'), '____etc');
  assert.equal(sanitizeFolderSegment('../escape/..'), '__escape__');
  assert.equal(sanitizeFolderSegment('CON'), '_CON');
  assert.equal(sanitizeFolderSegment('...'), 'Playlist');
});

test('joinPreviewPath builds platform-consistent folder previews', () => {
  assert.equal(
    joinPreviewPath('C:\\Users\\Alice\\Music\\ytm-deck\\', 'Chill: Beats'),
    'C:\\Users\\Alice\\Music\\ytm-deck\\Chill_ Beats'
  );
  assert.equal(
    joinPreviewPath('/Users/alice/Music/ytm-deck/', 'Chill: Beats'),
    '/Users/alice/Music/ytm-deck/Chill_ Beats'
  );
});
