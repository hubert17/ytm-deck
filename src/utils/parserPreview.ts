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
