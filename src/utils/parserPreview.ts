import { parseInlineCategorySuffix } from './categories.ts';

export interface TracklistPreviewStats {
  totalLines: number;
  validLines: number;
  missingSeparatorLines: number;
  duplicateLines: number;
  categorizedLines: number;
}

const PREFIX_RE = /^(?:\d{1,4}\s*[.)]\s+|[-*•]\s+)/;

function normalizeSegment(s: string): string {
  return s
    .toLowerCase()
    .replace(/&/g, ' and ')
    .replace(/[^a-z0-9\p{L}\p{N}\s]/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function splitArtistTitle(cleaned: string): [string, string] | null {
  for (const sep of [' - ', ' – ', ' — ', ' | ']) {
    const idx = cleaned.indexOf(sep);
    if (idx > 0) {
      const left = cleaned.slice(0, idx).trim();
      const right = cleaned.slice(idx + sep.length).trim();
      if (left && right) return [left, right];
    }
  }
  for (const sep of ['–', '—', '-']) {
    const idx = cleaned.indexOf(sep);
    if (idx > 0) {
      const left = cleaned.slice(0, idx).trim();
      const right = cleaned.slice(idx + sep.length).trim();
      if (left && right) return [left, right];
    }
  }
  return null;
}

export function previewTracklist(raw: string): TracklistPreviewStats {
  const seen = new Set<string>();
  let totalLines = 0;
  let validLines = 0;
  let missingSeparatorLines = 0;
  let duplicateLines = 0;
  let categorizedLines = 0;

  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('//')) {
      continue;
    }
    const cleaned = trimmed.replace(PREFIX_RE, '').replace(/\s+/g, ' ').trim();
    if (!cleaned) continue;

    totalLines += 1;
    const { trackText, category } = parseInlineCategorySuffix(cleaned);
    const parts = splitArtistTitle(trackText);
    if (!parts) {
      missingSeparatorLines += 1;
      continue;
    }

    const key = `${normalizeSegment(parts[0])}|${normalizeSegment(parts[1])}`;
    if (seen.has(key)) {
      duplicateLines += 1;
    } else {
      seen.add(key);
      validLines += 1;
      if (category) {
        categorizedLines += 1;
      }
    }
  }

  return {
    totalLines,
    validLines,
    missingSeparatorLines,
    duplicateLines,
    categorizedLines,
  };
}

export function estimatePublishQuota(
  isNewPlaylist: boolean,
  trackCount: number,
  verifyBatch: boolean,
  existingTrackCount = 0
): number {
  const insertCost = trackCount * 50;
  const baseCost = isNewPlaylist
    ? 50
    : existingTrackCount === 0
      ? 1
      : Math.ceil(existingTrackCount / 50);
  const verifyCost = verifyBatch && trackCount > 0 ? Math.ceil(trackCount / 50) : 0;
  return baseCost + insertCost + verifyCost;
}

export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) return '—';
  const m = Math.floor(seconds / 60);
  const s = Math.floor(seconds % 60);
  return `${m}:${String(s).padStart(2, '0')}`;
}

const MUSICAL_MODIFIERS: ReadonlyArray<{ label: string; re: RegExp }> = [
  { label: 'Acoustic', re: /\bacoustic\b/i },
  { label: 'Live', re: /\blive\b/i },
  { label: 'Unplugged', re: /\bunplugged\b/i },
  { label: 'Remix', re: /\bremix\b/i },
  { label: 'Instrumental', re: /\binstrumental\b/i },
  { label: 'Piano', re: /\bpiano\b/i },
  { label: 'Orchestral', re: /\borchestral\b/i },
  { label: 'A Cappella', re: /\ba\s*capp?ella\b/i },
  { label: 'Cover', re: /\bcover\b/i },
  { label: 'Demo', re: /\bdemo\b/i },
  { label: 'Radio Edit', re: /\bradio\s+edit\b/i },
  { label: 'Extended', re: /\bextended\b/i },
];

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function hasLiveModifier(text: string): boolean {
  const withoutJunk = text.replace(/\blive\s+(?:lyrics?|wallpaper)\b/gi, ' ');
  return /\blive\b/i.test(withoutJunk);
}

/**
 * Clean a non-ATV (MV/Lyrics/UGC) track title using the user's base title while
 * preserving musical modifiers (Acoustic, Live, Remix, etc.) present in either
 * the user's title or the selected video title, without duplicating modifiers or
 * carrying over YouTube upload junk (Lyrics, Official Video, HD, @Channel, etc.).
 */
export function buildNonAtvCleanTitle(
  baseTitle: string,
  selectedTitle?: string | null,
  baseArtist?: string | null
): string {
  const base = baseTitle.trim() || (selectedTitle ?? '').trim();
  const rawSelected = (selectedTitle ?? '').trim();
  if (!base || !rawSelected) {
    return base;
  }

  let remainder = rawSelected;
  const artist = (baseArtist ?? '').trim();
  if (artist) {
    remainder = remainder.replace(new RegExp(escapeRegExp(artist), 'gi'), ' ');
  }
  remainder = remainder.replace(new RegExp(escapeRegExp(base), 'gi'), ' ');

  const parenChunks = Array.from(rawSelected.matchAll(/[\(\[]([^\)\]]+)[\)\]]/g))
    .map((m) => m[1])
    .join(' ');
  const candidateText = `${remainder} ${parenChunks}`.trim();
  if (!candidateText) {
    return base;
  }

  const matched: string[] = [];
  for (const mod of MUSICAL_MODIFIERS) {
    if (mod.re.test(base)) {
      continue;
    }
    const found =
      mod.label === 'Live' ? hasLiveModifier(candidateText) : mod.re.test(candidateText);
    if (found) {
      matched.push(mod.label);
    }
  }

  if (matched.length === 0) {
    return base;
  }
  return `${base} (${matched.join(', ')})`;
}
