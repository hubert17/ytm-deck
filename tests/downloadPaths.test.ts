import test from 'node:test';
import assert from 'node:assert/strict';
import {
  joinPlaylistM3u8PreviewPath,
  joinPreviewPath,
  sanitizeFolderSegment,
  stripIllegalFilenameChars,
} from '../src/utils/downloadPaths.ts';

test('stripIllegalFilenameChars removes illegal Windows/macOS filename characters while preserving valid text', () => {
  assert.equal(
    stripIllegalFilenameChars('90s–2000s FM Gold: Feel-Good Pop / Mix*? "Live" <2026>|\x00\n'),
    '90s–2000s FM Gold Feel-Good Pop  Mix Live 2026'
  );
  assert.equal(
    stripIllegalFilenameChars("Late Night (90's) – City Pop!"),
    "Late Night (90's) – City Pop!"
  );
});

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
  assert.equal(
    joinPlaylistM3u8PreviewPath('/Users/alice/Music/ytm-deck/', 'Chill: Beats'),
    '/Users/alice/Music/ytm-deck/Chill_ Beats.m3u8'
  );
});
