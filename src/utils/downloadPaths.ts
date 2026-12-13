const ILLEGAL_FILENAME_CHARS_RE = /[\x00-\x1f\x7f\\/:*?"<>|]/g;

/**
 * Strip characters that are illegal in Windows/macOS filenames while leaving
 * spaces and normal punctuation intact during live input.
 */
export function stripIllegalFilenameChars(raw: string): string {
  return raw.replace(ILLEGAL_FILENAME_CHARS_RE, '');
}

const WINDOWS_RESERVED_NAMES = new Set([
  'CON',
  'PRN',
  'AUX',
  'NUL',
  'COM1',
  'COM2',
  'COM3',
  'COM4',
  'COM5',
  'COM6',
  'COM7',
  'COM8',
  'COM9',
  'LPT1',
  'LPT2',
  'LPT3',
  'LPT4',
  'LPT5',
  'LPT6',
  'LPT7',
  'LPT8',
  'LPT9',
]);

function isWindowsReservedStem(stem: string): boolean {
  const base = stem.split('.')[0].trim().toUpperCase();
  return WINDOWS_RESERVED_NAMES.has(base);
}

function trimUtf8ToBytes(str: string, maxBytes: number): string {
  const encoder = new TextEncoder();
  if (encoder.encode(str).length <= maxBytes) {
    return str;
  }
  let out = '';
  let used = 0;
  for (const ch of str) {
    const bytes = encoder.encode(ch).length;
    if (used + bytes > maxBytes) break;
    out += ch;
    used += bytes;
  }
  return out;
}

/**
 * Mirrors Rust `ytm_deck_core::m3u::sanitize_path_component` for live UI folder previews.
 */
export function sanitizeFolderSegment(raw: string, maxBytes = 120): string {
  const maxB = Math.max(16, maxBytes);
  let cleaned = '';
  for (const ch of raw) {
    const code = ch.charCodeAt(0);
    if (code <= 0x1f || code === 0x7f) continue;
    if ('\\/:*?"<>|'.includes(ch)) {
      cleaned += '_';
    } else {
      cleaned += ch;
    }
  }

  while (cleaned.includes('..')) {
    cleaned = cleaned.replace(/\.\./g, '_');
  }

  const collapsed = cleaned.trim().replace(/\s+/g, ' ');
  const trimmed = collapsed.replace(/^[.\s]+|[.\s]+$/g, '');
  let result = trimUtf8ToBytes(trimmed, maxB).replace(/^[.\s]+|[.\s]+$/g, '');

  if (!result || result === '_') {
    return 'Playlist';
  }

  if (isWindowsReservedStem(result)) {
    result = trimUtf8ToBytes(`_${result}`, maxB).replace(/^[.\s]+|[.\s]+$/g, '');
  }

  return result || 'Playlist';
}

export function joinPreviewPath(baseDir: string, playlistName: string): string {
  const base = baseDir.trim().replace(/[\\/]+$/, '');
  const segment = sanitizeFolderSegment(playlistName || 'YTM-Deck Downloads');
  if (!base) return segment;
  const sep = base.includes('\\') && !base.includes('/') ? '\\' : '/';
  return `${base}${sep}${segment}`;
}

export function joinPlaylistM3u8PreviewPath(baseDir: string, playlistName: string): string {
  const base = baseDir.trim().replace(/[\\/]+$/, '');
  const segment = sanitizeFolderSegment(playlistName || 'YTM-Deck Downloads');
  const m3u = `${segment}.m3u8`;
  if (!base) return m3u;
  const sep = base.includes('\\') && !base.includes('/') ? '\\' : '/';
  return `${base}${sep}${m3u}`;
}
