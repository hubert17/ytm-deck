use crate::models::ParsedTrackLine;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

pub const EXPLICIT_MODIFIER_KEYWORDS: &[&str] = &[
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
    "unplugged",
    "demo",
    "medley",
    "session",
];

fn leading_prefix_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^(?:\d{1,4}\s*[.)]\s+|[-*•]\s+)").expect("valid leading prefix regex")
    })
}

fn whitespace_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s+").expect("valid whitespace regex"))
}

pub fn collapse_whitespace(input: &str) -> String {
    whitespace_regex().replace_all(input.trim(), " ").into_owned()
}

pub fn normalize_token_key(artist: &str, title: &str) -> String {
    format!(
        "{}|{}",
        normalize_segment(artist),
        normalize_segment(title)
    )
}

fn normalize_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            out.push(ch);
        } else if ch.is_whitespace() || ch == '-' || ch == '_' || ch == '&' {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        }
    }
    out.trim().to_string()
}

fn explicit_modifier_regexes() -> &'static [(&'static str, Regex)] {
    static RES: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    RES.get_or_init(|| {
        EXPLICIT_MODIFIER_KEYWORDS
            .iter()
            .map(|&kw| {
                let pattern = format!(r"\b{}\b", regex::escape(kw));
                (kw, Regex::new(&pattern).expect("valid modifier regex"))
            })
            .collect()
    })
}

pub fn extract_allowed_modifiers(raw: &str) -> HashSet<String> {
    let lower = raw.to_lowercase();
    let mut modifiers = HashSet::new();
    for &(kw, ref re) in explicit_modifier_regexes() {
        if re.is_match(&lower) {
            modifiers.insert(kw.to_string());
        }
    }
    modifiers
}

fn split_artist_title(cleaned: &str) -> Option<(String, String)> {
    // Pass 1: prefer whitespace-padded dash/en-dash/em-dash so hyphenated artists like
    // "Blink-182 - All the Small Things" or "Jay-Z - 99 Problems" split on the real divider.
    for sep in [" - ", " – ", " — ", " | "] {
        if let Some((left, right)) = cleaned.split_once(sep) {
            let artist = collapse_whitespace(left);
            let title = collapse_whitespace(right);
            if !artist.is_empty() && !title.is_empty() {
                return Some((artist, title));
            }
        }
    }

    // Pass 2: fallback to unpadded en-dash / em-dash or single hyphen.
    for sep in ["–", "—", "-"] {
        if let Some((left, right)) = cleaned.split_once(sep) {
            let artist = collapse_whitespace(left);
            let title = collapse_whitespace(right);
            if !artist.is_empty() && !title.is_empty() {
                return Some((artist, title));
            }
        }
    }

    None
}

pub fn parse_single_line(line_number: usize, raw: &str) -> Option<ParsedTrackLine> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
        return None;
    }

    let without_prefix = leading_prefix_regex().replace(trimmed, "");
    let cleaned = collapse_whitespace(&without_prefix);
    if cleaned.is_empty() {
        return None;
    }

    let allowed_modifiers = extract_allowed_modifiers(&cleaned);

    match split_artist_title(&cleaned) {
        Some((artist, title)) => {
            let normalized_key = normalize_token_key(&artist, &title);
            Some(ParsedTrackLine {
                line_number,
                raw: cleaned,
                artist,
                title,
                normalized_key,
                allowed_modifiers,
                is_input_duplicate: false,
                warning: None,
            })
        }
        None => Some(ParsedTrackLine {
            line_number,
            raw: cleaned.clone(),
            artist: String::new(),
            title: cleaned.clone(),
            normalized_key: normalize_token_key("", &cleaned),
            allowed_modifiers,
            is_input_duplicate: false,
            warning: Some("Missing 'Artist - Title' separator".to_string()),
        }),
    }
}

pub fn parse_tracklist(input: &str) -> Vec<ParsedTrackLine> {
    let mut seen = HashSet::new();
    let mut parsed = Vec::new();

    for (idx, line) in input.lines().enumerate() {
        if let Some(mut item) = parse_single_line(idx + 1, line) {
            if item.warning.is_none() {
                if !seen.insert(item.normalized_key.clone()) {
                    item.is_input_duplicate = true;
                }
            }
            parsed.push(item);
        }
    }

    parsed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_numbered_and_hyphenated_artists() {
        let input = r#"
# My favorite studio tracks
1. Blink-182 - All the Small Things
2) Jay-Z – 99 Problems
- Daft Punk — Instant Crush
• Yoasobi - アイドル

// duplicate below
Daft Punk - Instant Crush
"#;
        let rows = parse_tracklist(input);
        assert_eq!(rows.len(), 5);

        assert_eq!(rows[0].artist, "Blink-182");
        assert_eq!(rows[0].title, "All the Small Things");
        assert!(!rows[0].is_input_duplicate);

        assert_eq!(rows[1].artist, "Jay-Z");
        assert_eq!(rows[1].title, "99 Problems");

        assert_eq!(rows[2].artist, "Daft Punk");
        assert_eq!(rows[2].title, "Instant Crush");

        assert_eq!(rows[3].artist, "Yoasobi");
        assert_eq!(rows[3].title, "アイドル");

        assert!(rows[4].is_input_duplicate);
    }

    #[test]
    fn preserves_explicit_modifiers_and_flags_missing_separator() {
        let rows = parse_tracklist("Nirvana - About a Girl (MTV Unplugged Live)\nJustASongTitle");
        assert_eq!(rows.len(), 2);
        assert!(rows[0].allowed_modifiers.contains("live"));
        assert!(rows[0].allowed_modifiers.contains("unplugged"));
        assert!(rows[1].warning.is_some());
    }
}
