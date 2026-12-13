use crate::models::{
    MusicVideoType, ParsedTrackLine, RawInnerTubeTrack, RejectedCandidatePreview,
    ResolvedTrackRow, RowStatus, SkipReason, TrackCandidate,
};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

const BANNED_VARIANT_KEYWORDS: &[&str] = &[
    "live",
    "concert",
    "cover",
    "karaoke",
    "instrumental",
    "remix",
    "acoustic",
    "sped up",
    "slowed",
    "reverb",
    "nightcore",
    "8d",
    "tribute",
    "mashup",
    "unplugged",
    "bbc radio",
    "tiny desk",
    "demo",
    "medley",
    "session",
];

fn studio_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)[\(\[](?:[^)\]]*(?:remaster(?:ed)?|album version|original mix|mono|stereo|explicit|clean|single version|deluxe|anniversary|radio edit|edit)[^)\]]*)[\)\]]",
        )
        .expect("valid studio tag regex")
    })
}

fn feat_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)[\(\[](?:feat\.?|ft\.?|featuring)\s+[^)\]]+[\)\]]")
            .expect("valid feat regex")
    })
}

fn remaster_hint_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(remaster(?:ed)?|radio edit|deluxe|anniversary)\b")
            .expect("valid remaster regex")
    })
}

fn video_noise_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)[\(\[](?:[^)\]]*(?:official\s*(?:music\s*)?video|music\s*video|official\s*lyric\s*video|lyric\s*video|with\s*lyrics|lyrics?|official\s*audio|audio|\bhd\b|\bhq\b|\b4k\b|\bmv\b)[^)\]]*)[\)\]]",
        )
        .expect("valid video noise tag regex")
    })
}

fn strip_video_noise_tags(raw: &str) -> String {
    video_noise_tag_regex().replace_all(raw, " ").into_owned()
}

pub fn normalize_for_similarity(raw: &str, strip_studio_tags: bool) -> String {
    let mut s = raw.to_lowercase();
    s = feat_regex().replace_all(&s, " ").into_owned();
    if strip_studio_tags {
        s = studio_tag_regex().replace_all(&s, " ").into_owned();
    }
    s = s.replace('&', " and ");

    let mut clean = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch.is_alphanumeric() {
            clean.push(ch);
        } else if ch.is_whitespace() || ch == '-' || ch == '_' || ch == '/' {
            if !clean.ends_with(' ') {
                clean.push(' ');
            }
        }
    }
    clean.trim().to_string()
}

const LIVE_RELATED_KEYWORDS: &[&str] = &[
    "live",
    "concert",
    "unplugged",
    "session",
    "bbc radio",
    "tiny desk",
];

fn banned_keyword_regexes() -> &'static [(&'static str, Regex)] {
    static RES: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    RES.get_or_init(|| {
        BANNED_VARIANT_KEYWORDS
            .iter()
            .map(|&kw| {
                let pattern = format!(r"\b{}\b", regex::escape(kw));
                (kw, Regex::new(&pattern).expect("valid banned keyword regex"))
            })
            .collect()
    })
}

fn find_banned_keyword(text: &str, allowed_modifiers: &HashSet<String>) -> Option<String> {
    let lower = text.to_lowercase();
    let live_allowed = allowed_modifiers.contains("live")
        || allowed_modifiers.contains("concert")
        || allowed_modifiers.contains("unplugged");
    for &(kw, ref re) in banned_keyword_regexes() {
        if allowed_modifiers.contains(kw)
            || (live_allowed && LIVE_RELATED_KEYWORDS.contains(&kw))
        {
            continue;
        }
        if re.is_match(&lower) {
            return Some(kw.to_string());
        }
    }
    None
}

fn token_jaccard(a: &str, b: &str) -> f32 {
    let set_a: HashSet<&str> = a.split_whitespace().collect();
    let set_b: HashSet<&str> = b.split_whitespace().collect();
    if set_a.is_empty() && set_b.is_empty() {
        return 1.0;
    }
    if set_a.is_empty() || set_b.is_empty() {
        return 0.0;
    }
    let inter = set_a.intersection(&set_b).count() as f32;
    let union = set_a.union(&set_b).count() as f32;
    inter / union
}

fn normalized_levenshtein(a: &str, b: &str) -> f32 {
    let av: Vec<char> = a.chars().collect();
    let bv: Vec<char> = b.chars().collect();
    let m = av.len();
    let n = bv.len();
    if m == 0 && n == 0 {
        return 1.0;
    }
    if m == 0 || n == 0 {
        return 0.0;
    }

    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];

    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = if av[i - 1] == bv[j - 1] { 0 } else { 1 };
            curr[j] = (prev[j] + 1)
                .min(curr[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let dist = prev[n] as f32;
    let max_len = m.max(n) as f32;
    (1.0 - (dist / max_len)).max(0.0)
}

fn similarity_score(input: &str, candidate: &str) -> f32 {
    if input.is_empty() || candidate.is_empty() {
        return 0.0;
    }
    if input == candidate {
        return 1.0;
    }
    let jacc = token_jaccard(input, candidate);
    let lev = normalized_levenshtein(input, candidate);
    let contains_bonus = if candidate.contains(input) || input.contains(candidate) {
        0.10
    } else {
        0.0
    };
    (0.55 * jacc + 0.45 * lev + contains_bonus).min(1.0)
}

fn best_artist_similarity(norm_input: &str, candidate_artists: &[String]) -> f32 {
    if norm_input.is_empty() || candidate_artists.is_empty() {
        return 0.0;
    }

    let combined_artists = candidate_artists.join(" ");
    let mut best = similarity_score(norm_input, &normalize_for_similarity(&combined_artists, false));

    for artist in candidate_artists {
        let s = similarity_score(norm_input, &normalize_for_similarity(artist, false));
        if s > best {
            best = s;
        }
    }

    best
}

pub fn match_track(line: &ParsedTrackLine, candidates: &[RawInnerTubeTrack]) -> ResolvedTrackRow {
    if line.warning.is_some() {
        let reason = SkipReason::MissingSeparator;
        return ResolvedTrackRow {
            line_number: line.line_number,
            raw: line.raw.clone(),
            artist: line.artist.clone(),
            title: line.title.clone(),
            normalized_key: line.normalized_key.clone(),
            status: RowStatus::Skipped,
            selected: None,
            alternatives: vec![],
            skip_message: Some(reason.human_message()),
            skip_reason: Some(reason),
            top_rejected: None,
            included: false,
            from_cache: false,
            category: line.category.clone(),
            video_alternatives: vec![],
        };
    }

    if line.is_input_duplicate {
        let reason = SkipReason::InputDuplicate;
        return ResolvedTrackRow {
            line_number: line.line_number,
            raw: line.raw.clone(),
            artist: line.artist.clone(),
            title: line.title.clone(),
            normalized_key: line.normalized_key.clone(),
            status: RowStatus::Skipped,
            selected: None,
            alternatives: vec![],
            skip_message: Some(reason.human_message()),
            skip_reason: Some(reason),
            top_rejected: None,
            included: false,
            from_cache: false,
            category: line.category.clone(),
            video_alternatives: vec![],
        };
    }

    if candidates.is_empty() {
        let reason = SkipReason::NoResults;
        return ResolvedTrackRow {
            line_number: line.line_number,
            raw: line.raw.clone(),
            artist: line.artist.clone(),
            title: line.title.clone(),
            normalized_key: line.normalized_key.clone(),
            status: RowStatus::Skipped,
            selected: None,
            alternatives: vec![],
            skip_message: Some(reason.human_message()),
            skip_reason: Some(reason),
            top_rejected: None,
            included: false,
            from_cache: false,
            category: line.category.clone(),
            video_alternatives: vec![],
        };
    }

    let norm_input_artist = normalize_for_similarity(&line.artist, false);
    let norm_input_title = normalize_for_similarity(&line.title, true);
    let input_has_remaster = remaster_hint_regex().is_match(&line.title);
    let mut passing: Vec<TrackCandidate> = Vec::new();
    let mut first_reject_reason: Option<SkipReason> = None;
    let mut top_rejected: Option<RejectedCandidatePreview> = None;

    for raw_cand in candidates {
        // Gate 1: Strict Art Track Only (ATV)
        if raw_cand.music_video_type != MusicVideoType::Atv {
            let reason = SkipReason::NotArtTrack;
            if first_reject_reason.is_none() {
                first_reject_reason = Some(reason.clone());
                top_rejected = Some(RejectedCandidatePreview {
                    video_id: raw_cand.video_id.clone(),
                    title: raw_cand.title.clone(),
                    artists: raw_cand.artists.clone(),
                    album: raw_cand.album.clone(),
                    duration_sec: raw_cand.duration_sec,
                    thumbnail_url: raw_cand.thumbnail_url.clone(),
                    music_video_type: raw_cand.music_video_type,
                    reason: reason.human_message(),
                    view_count: raw_cand.view_count,
                    view_count_text: raw_cand.view_count_text.clone(),
                });
            }
            continue;
        }

        // Gate 2: Banned Variant Keywords (unless explicitly requested in user input)
        let combined_text = format!(
            "{} {}",
            raw_cand.title,
            raw_cand.album.as_deref().unwrap_or("")
        );
        if let Some(banned) = find_banned_keyword(&combined_text, &line.allowed_modifiers) {
            let reason = SkipReason::BannedVariantKeyword(banned);
            if top_rejected.is_none() || matches!(first_reject_reason, Some(SkipReason::NotArtTrack))
            {
                first_reject_reason = Some(reason.clone());
                top_rejected = Some(RejectedCandidatePreview {
                    video_id: raw_cand.video_id.clone(),
                    title: raw_cand.title.clone(),
                    artists: raw_cand.artists.clone(),
                    album: raw_cand.album.clone(),
                    duration_sec: raw_cand.duration_sec,
                    thumbnail_url: raw_cand.thumbnail_url.clone(),
                    music_video_type: raw_cand.music_video_type,
                    reason: reason.human_message(),
                    view_count: raw_cand.view_count,
                    view_count_text: raw_cand.view_count_text.clone(),
                });
            }
            continue;
        }

        // Gate 3: Artist & Title similarity
        let artist_score = best_artist_similarity(&norm_input_artist, &raw_cand.artists);
        let norm_cand_title = normalize_for_similarity(&raw_cand.title, true);
        let title_score = similarity_score(&norm_input_title, &norm_cand_title);

        if artist_score < 0.70 || title_score < 0.70 {
            let reason = SkipReason::LowSimilarity;
            if top_rejected.is_none() {
                first_reject_reason = Some(reason.clone());
                top_rejected = Some(RejectedCandidatePreview {
                    video_id: raw_cand.video_id.clone(),
                    title: raw_cand.title.clone(),
                    artists: raw_cand.artists.clone(),
                    album: raw_cand.album.clone(),
                    duration_sec: raw_cand.duration_sec,
                    thumbnail_url: raw_cand.thumbnail_url.clone(),
                    music_video_type: raw_cand.music_video_type,
                    reason: format!(
                        "Low match (artist {:.0}%, title {:.0}%)",
                        artist_score * 100.0,
                        title_score * 100.0
                    ),
                    view_count: raw_cand.view_count,
                    view_count_text: raw_cand.view_count_text.clone(),
                });
            }
            continue;
        }

        // Prefer clean original studio releases slightly above remasters/radio edits
        let mut confidence = 0.50 * title_score + 0.50 * artist_score;
        if remaster_hint_regex().is_match(&raw_cand.title) && !input_has_remaster {
            confidence = (confidence - 0.04).max(0.0);
        }

        passing.push(TrackCandidate {
            video_id: raw_cand.video_id.clone(),
            title: raw_cand.title.clone(),
            artists: raw_cand.artists.clone(),
            album: raw_cand.album.clone(),
            duration_sec: raw_cand.duration_sec,
            thumbnail_url: raw_cand.thumbnail_url.clone(),
            is_explicit: raw_cand.is_explicit,
            music_video_type: raw_cand.music_video_type,
            channel_title: None,
            is_topic_channel: false,
            auto_generated_verified: None,
            confidence,
            view_count: raw_cand.view_count,
            view_count_text: raw_cand.view_count_text.clone(),
        });
    }

    if passing.is_empty() {
        let reason = first_reject_reason.unwrap_or(SkipReason::NoResults);
        return ResolvedTrackRow {
            line_number: line.line_number,
            raw: line.raw.clone(),
            artist: line.artist.clone(),
            title: line.title.clone(),
            normalized_key: line.normalized_key.clone(),
            status: RowStatus::Skipped,
            selected: None,
            alternatives: vec![],
            skip_message: Some(reason.human_message()),
            skip_reason: Some(reason),
            top_rejected,
            included: false,
            from_cache: false,
            category: line.category.clone(),
            video_alternatives: vec![],
        };
    }

    passing.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Deduplicate by video_id while preserving highest ranked order
    let mut seen_ids = HashSet::new();
    passing.retain(|c| seen_ids.insert(c.video_id.clone()));

    let selected = passing.remove(0);
    passing.truncate(3);

    ResolvedTrackRow {
        line_number: line.line_number,
        raw: line.raw.clone(),
        artist: line.artist.clone(),
        title: line.title.clone(),
        normalized_key: line.normalized_key.clone(),
        status: RowStatus::Matched,
        selected: Some(selected),
        alternatives: passing,
        skip_reason: None,
        skip_message: None,
        top_rejected: None,
        included: true,
        from_cache: false,
        category: line.category.clone(),
        video_alternatives: vec![],
    }
}

fn split_candidate_artist_title(clean_title: &str) -> Option<(&str, &str)> {
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = clean_title.split_once(sep) {
            let l = left.trim();
            let r = right.trim();
            if !l.is_empty() && !r.is_empty() {
                return Some((l, r));
            }
        }
    }
    None
}

pub fn rank_video_alternatives(
    line: &ParsedTrackLine,
    candidates: &[RawInnerTubeTrack],
) -> Vec<TrackCandidate> {
    if line.warning.is_some() || candidates.is_empty() {
        return Vec::new();
    }

    let norm_input_artist = normalize_for_similarity(&line.artist, false);
    let norm_input_title = normalize_for_similarity(&line.title, true);
    if norm_input_artist.is_empty() || norm_input_title.is_empty() {
        return Vec::new();
    }

    let mut ranked: Vec<(f32, TrackCandidate)> = Vec::new();

    for raw_cand in candidates {
        if raw_cand.music_video_type == MusicVideoType::Atv {
            continue;
        }

        let combined_text = format!(
            "{} {}",
            raw_cand.title,
            raw_cand.album.as_deref().unwrap_or("")
        );
        if find_banned_keyword(&combined_text, &line.allowed_modifiers).is_some() {
            continue;
        }

        let cleaned_cand_title = strip_video_noise_tags(&raw_cand.title);
        let norm_cand_title = normalize_for_similarity(&cleaned_cand_title, true);
        let direct_artist = best_artist_similarity(&norm_input_artist, &raw_cand.artists);
        let direct_title = similarity_score(&norm_input_title, &norm_cand_title);

        let (mut artist_score, mut title_score) = (direct_artist, direct_title);

        // Handle UGC lyric uploads like title "Artist - Title (Lyrics)" uploaded by a lyrics channel
        if let Some((cand_left, cand_right)) = split_candidate_artist_title(&cleaned_cand_title) {
            let split_artist = similarity_score(
                &norm_input_artist,
                &normalize_for_similarity(cand_left, false),
            );
            let split_title = similarity_score(
                &norm_input_title,
                &normalize_for_similarity(cand_right, true),
            );
            if (split_artist + split_title) > (artist_score + title_score) {
                artist_score = split_artist;
                title_score = split_title;
            }
        } else if norm_cand_title.contains(&norm_input_artist)
            && norm_cand_title.contains(&norm_input_title)
        {
            artist_score = artist_score.max(0.85);
            title_score = title_score.max(0.85);
        }

        if title_score < 0.65 || artist_score < 0.55 {
            continue;
        }

        let confidence = (0.50 * title_score + 0.50 * artist_score).clamp(0.0, 1.0);
        let view_boost = ((raw_cand.view_count.unwrap_or(0) as f32) + 1.0).log10() * 0.04;
        let lower_title = raw_cand.title.to_ascii_lowercase();
        let type_bonus = if raw_cand.music_video_type == MusicVideoType::Omv
            || lower_title.contains("lyric")
        {
            0.05
        } else {
            0.0
        };
        let rank_score = confidence + view_boost + type_bonus;

        ranked.push((
            rank_score,
            TrackCandidate {
                video_id: raw_cand.video_id.clone(),
                title: raw_cand.title.clone(),
                artists: raw_cand.artists.clone(),
                album: raw_cand.album.clone(),
                duration_sec: raw_cand.duration_sec,
                thumbnail_url: raw_cand.thumbnail_url.clone(),
                is_explicit: raw_cand.is_explicit,
                music_video_type: raw_cand.music_video_type,
                channel_title: None,
                is_topic_channel: false,
                auto_generated_verified: None,
                confidence,
                view_count: raw_cand.view_count,
                view_count_text: raw_cand.view_count_text.clone(),
            },
        ));
    }

    ranked.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.view_count.unwrap_or(0).cmp(&a.1.view_count.unwrap_or(0)))
    });

    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for (_, cand) in ranked {
        if seen_ids.insert(cand.video_id.clone()) {
            out.push(cand);
            if out.len() >= 5 {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_single_line;

    fn make_raw(
        video_id: &str,
        title: &str,
        artist: &str,
        album: Option<&str>,
        mtype: MusicVideoType,
    ) -> RawInnerTubeTrack {
        RawInnerTubeTrack {
            video_id: video_id.to_string(),
            title: title.to_string(),
            artists: vec![artist.to_string()],
            album: album.map(ToOwned::to_owned),
            duration_sec: Some(215),
            thumbnail_url: None,
            is_explicit: false,
            music_video_type: mtype,
            view_count: None,
            view_count_text: None,
        }
    }

    #[test]
    fn rejects_omv_ugc_and_live_covers_even_when_titles_match() {
        let line = parse_single_line(1, "Daft Punk - Instant Crush").unwrap();
        let cands = vec![
            make_raw("omv1", "Instant Crush", "Daft Punk", None, MusicVideoType::Omv),
            make_raw(
                "live1",
                "Instant Crush (Live at Coachella)",
                "Daft Punk",
                Some("Live Concert"),
                MusicVideoType::Atv,
            ),
            make_raw(
                "cover1",
                "Instant Crush (Acoustic Cover)",
                "Daft Punk",
                None,
                MusicVideoType::Atv,
            ),
        ];

        let row = match_track(&line, &cands);
        assert_eq!(row.status, RowStatus::Skipped);
        assert!(row.selected.is_none());
    }

    #[test]
    fn prefers_original_studio_atv_over_remaster_and_keeps_alternative() {
        let line = parse_single_line(1, "The Beatles - Come Together").unwrap();
        let cands = vec![
            make_raw(
                "remaster1",
                "Come Together (Remastered 2009)",
                "The Beatles",
                Some("Abbey Road (Remastered)"),
                MusicVideoType::Atv,
            ),
            make_raw(
                "orig1",
                "Come Together",
                "The Beatles",
                Some("Abbey Road"),
                MusicVideoType::Atv,
            ),
        ];

        let row = match_track(&line, &cands);
        assert_eq!(row.status, RowStatus::Matched);
        assert_eq!(row.selected.as_ref().unwrap().video_id, "orig1");
        assert_eq!(row.alternatives.len(), 1);
        assert_eq!(row.alternatives[0].video_id, "remaster1");
    }

    #[test]
    fn allows_live_when_explicitly_requested_by_user() {
        let line = parse_single_line(1, "Nirvana - About a Girl (Live)").unwrap();
        let cands = vec![make_raw(
            "live_atv",
            "About a Girl (Live)",
            "Nirvana",
            Some("MTV Unplugged"),
            MusicVideoType::Atv,
        )];

        let row = match_track(&line, &cands);
        assert_eq!(row.status, RowStatus::Matched);
        assert_eq!(row.selected.unwrap().video_id, "live_atv");
    }

    #[test]
    fn rejects_wrong_artist_false_positive() {
        let line = parse_single_line(1, "Queen - Bohemian Rhapsody").unwrap();
        let cands = vec![make_raw(
            "tribute1",
            "Bohemian Rhapsody",
            "Royal Philharmonic Tribute Orchestra",
            None,
            MusicVideoType::Atv,
        )];

        let row = match_track(&line, &cands);
        assert_eq!(row.status, RowStatus::Skipped);
        assert!(matches!(row.skip_reason, Some(SkipReason::LowSimilarity)));
    }

    #[test]
    fn rank_video_alternatives_prefers_high_view_omv_and_ugc_lyrics_and_rejects_karaoke() {
        let line = parse_single_line(1, "Ric Segreto - Don't Know What To Do").unwrap();
        let mut mv_low = make_raw(
            "mv_low",
            "Don't Know What To Do (Official Video)",
            "Ric Segreto",
            None,
            MusicVideoType::Omv,
        );
        mv_low.view_count = Some(50_000);
        mv_low.view_count_text = Some("50K views".to_string());

        let mut lyrics_high = make_raw(
            "lyrics_high",
            "Ric Segreto - Don't Know What To Do (Lyrics)",
            "OPM Lyrics Hub",
            None,
            MusicVideoType::Ugc,
        );
        lyrics_high.view_count = Some(12_000_000);
        lyrics_high.view_count_text = Some("12M views".to_string());

        let mut karaoke = make_raw(
            "karaoke_1",
            "Don't Know What To Do (Karaoke Version)",
            "Ric Segreto",
            None,
            MusicVideoType::Ugc,
        );
        karaoke.view_count = Some(99_000_000);

        let ranked = rank_video_alternatives(&line, &[mv_low, karaoke, lyrics_high]);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].video_id, "lyrics_high");
        assert_eq!(ranked[0].view_count_text.as_deref(), Some("12M views"));
        assert_eq!(ranked[1].video_id, "mv_low");
    }
}
