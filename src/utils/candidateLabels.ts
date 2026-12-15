import type { TrackCandidate } from '../services/platform.ts';
import { formatDuration } from './parserPreview.ts';

export interface CandidateOptionItem {
  videoId: string;
  label: string;
}

export function shortCandidateLabel(cand: TrackCandidate): string {
  if (cand.musicVideoType === 'MUSIC_VIDEO_TYPE_ATV') {
    const detail = cand.album?.trim() || formatDuration(cand.durationSec);
    return `Studio · ${detail}`;
  }
  const kind = cand.musicVideoType === 'MUSIC_VIDEO_TYPE_OMV' ? 'MV' : 'Lyrics/Video';
  const views = cand.viewCountText?.trim();
  return views ? `${kind} · ${views}` : `${kind} · ${formatDuration(cand.durationSec)}`;
}

export function buildCandidateOptions(candidates: TrackCandidate[]): CandidateOptionItem[] {
  const raw = candidates.map((c) => ({ cand: c, base: shortCandidateLabel(c) }));
  const counts = new Map<string, number>();
  for (const item of raw) {
    counts.set(item.base, (counts.get(item.base) ?? 0) + 1);
  }
  return raw.map(({ cand, base }) => {
    if ((counts.get(base) ?? 0) > 1) {
      const dur = formatDuration(cand.durationSec);
      const suffix = base.endsWith(dur) ? cand.videoId.slice(0, 6) : dur;
      return { videoId: cand.videoId, label: `${base} · ${suffix}` };
    }
    return { videoId: cand.videoId, label: base };
  });
}
