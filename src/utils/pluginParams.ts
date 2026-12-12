export interface PluginParams {
  isPlugin: boolean;
  username: string | null;
  theme: 'dark' | 'light' | null;
  accent: string | null;
  token: string | null;
}

const ILLEGAL_USERNAME_CHARS_RE = /[\\/:*?"<>|]/g;
const HEX_COLOR_RE = /^#?([0-9a-fA-F]{6})$/;

export function sanitizePluginUsername(raw: string | null | undefined): string | null {
  if (!raw) return null;
  let cleaned = raw.trim().replace(/^@+/, '').trim();
  if (!cleaned) return null;

  let noCtrl = '';
  for (let i = 0; i < cleaned.length; i += 1) {
    const code = cleaned.charCodeAt(i);
    if (code >= 0x20 && code !== 0x7f) {
      noCtrl += cleaned[i];
    }
  }
  cleaned = noCtrl
    .replace(ILLEGAL_USERNAME_CHARS_RE, '_')
    .replace(/\.{2,}/g, '_')
    .replace(/\s+/g, ' ')
    .replace(/^[.\s]+|[.\s]+$/g, '')
    .slice(0, 48)
    .replace(/^[.\s]+|[.\s]+$/g, '');

  if (!cleaned || cleaned === '_') {
    return null;
  }
  return cleaned;
}

export function normalizePluginAccent(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const m = raw.trim().match(HEX_COLOR_RE);
  if (!m) return null;
  return `#${m[1].toLowerCase()}`;
}

export function parsePluginTheme(raw: string | null | undefined): 'dark' | 'light' | null {
  if (!raw) return null;
  const lower = raw.trim().toLowerCase();
  if (lower === 'dark' || lower === 'light') return lower;
  return null;
}

export function parsePluginParams(search: string): PluginParams {
  const qs = new URLSearchParams(search.startsWith('?') ? search.slice(1) : search);
  const clientRaw = qs.get('client')?.trim().toLowerCase() ?? '';
  const isPlugin = clientRaw === 'poordooytify';
  const username = sanitizePluginUsername(qs.get('username'));
  const theme = parsePluginTheme(qs.get('theme'));
  const rawToken = qs.get('token')?.trim() || null;
  const parsedAccent = normalizePluginAccent(qs.get('accent'));
  const accent = isPlugin ? (parsedAccent ?? '#22c57e') : null;

  return {
    isPlugin,
    username,
    theme,
    accent,
    token: rawToken,
  };
}

export function stripTokenFromSearch(search: string): string {
  const qs = new URLSearchParams(search.startsWith('?') ? search.slice(1) : search);
  if (!qs.has('token')) {
    return search;
  }
  qs.delete('token');
  const next = qs.toString();
  return next ? `?${next}` : '';
}

export function formatOwnerPlaylistTitle(playlistName: string, username: string | null): string {
  const trimmed = playlistName.trim();
  const cleanUser = sanitizePluginUsername(username);
  if (!cleanUser) {
    return trimmed;
  }
  const base = trimmed || 'Playlist';
  const suffix = `(@${cleanUser})`.toLowerCase();
  if (base.toLowerCase().endsWith(suffix)) {
    return base;
  }
  return `${base} (@${cleanUser})`;
}

export function stripOwnerSuffix(playlistName: string, username: string | null): string {
  const trimmed = playlistName.trim();
  const cleanUser = sanitizePluginUsername(username);
  if (!cleanUser) {
    return trimmed;
  }
  const suffix = ` (@${cleanUser})`;
  if (trimmed.toLowerCase().endsWith(suffix.toLowerCase())) {
    return trimmed.slice(0, trimmed.length - suffix.length).trim();
  }
  return trimmed;
}
