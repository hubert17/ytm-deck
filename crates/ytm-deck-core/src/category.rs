use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Decade {
    D1960s,
    D1970s,
    D1980s,
    D1990s,
    D2000s,
    D2010s,
    D2020s,
}

impl Decade {
    pub const ALL: &'static [Decade] = &[
        Decade::D1960s,
        Decade::D1970s,
        Decade::D1980s,
        Decade::D1990s,
        Decade::D2000s,
        Decade::D2010s,
        Decade::D2020s,
    ];

    pub fn folder_name(self) -> &'static str {
        match self {
            Self::D1960s => "1960s",
            Self::D1970s => "1970s",
            Self::D1980s => "1980s",
            Self::D1990s => "1990s",
            Self::D2000s => "2000s",
            Self::D2010s => "2010s",
            Self::D2020s => "2020s",
        }
    }

    pub fn metal_name(self) -> &'static str {
        match self {
            Self::D1960s => "Platinum",
            Self::D1970s => "Gold",
            Self::D1980s => "Silver",
            Self::D1990s => "Bronze",
            Self::D2000s => "Copper",
            Self::D2010s => "Steel",
            Self::D2020s => "Chrome",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "1960s" | "60s" | "platinum" => return Some(Self::D1960s),
            "1970s" | "70s" | "gold" => return Some(Self::D1970s),
            "1980s" | "80s" | "silver" => return Some(Self::D1980s),
            "1990s" | "90s" | "bronze" => return Some(Self::D1990s),
            "2000s" | "00s" | "copper" => return Some(Self::D2000s),
            "2010s" | "10s" | "steel" => return Some(Self::D2010s),
            "2020s" | "20s" | "chrome" => return Some(Self::D2020s),
            _ => {}
        }

        if lower.len() == 4 {
            if let Ok(year) = lower.parse::<u16>() {
                return match year {
                    1960..=1969 => Some(Self::D1960s),
                    1970..=1979 => Some(Self::D1970s),
                    1980..=1989 => Some(Self::D1980s),
                    1990..=1999 => Some(Self::D1990s),
                    2000..=2009 => Some(Self::D2000s),
                    2010..=2019 => Some(Self::D2010s),
                    2020..=2029 => Some(Self::D2020s),
                    _ => None,
                };
            }
        }

        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TempoGenre {
    Slow,
    Upbeat,
    Dance,
    FrcAlt,
}

impl TempoGenre {
    pub const ALL: &'static [TempoGenre] = &[
        TempoGenre::Slow,
        TempoGenre::Upbeat,
        TempoGenre::Dance,
        TempoGenre::FrcAlt,
    ];

    pub fn folder_suffix(self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Upbeat => "upbeat",
            Self::Dance => "dance",
            Self::FrcAlt => "frcalt",
        }
    }

    pub fn parse_token(raw: &str) -> Option<Self> {
        let lower = raw.trim().to_ascii_lowercase();
        match lower.as_str() {
            "slow" | "ballad" | "ballads" | "chill" => Some(Self::Slow),
            "upbeat" | "pop" | "rock" | "midtempo" | "fast" => Some(Self::Upbeat),
            "dance" | "retro" | "newwave" | "new wave" | "new-wave" | "disco" | "synthpop"
            | "club" => Some(Self::Dance),
            "frcalt" | "frc_alt" | "frc-alt" | "frc" | "alt" | "alternative" | "folk"
            | "country" | "folk rock" | "folk_rock" | "frc/alternative" | "frc / alternative"
            | "frc/alt" => Some(Self::FrcAlt),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackCategory {
    Decade {
        opm: bool,
        decade: Decade,
        tempo: TempoGenre,
    },
    OpmRegional,
    OpmChristmas,
    Japanese,
    Mandarin,
    Worship,
    Christmas,
    Uncategorized,
}

impl TrackCategory {
    pub fn relative_dir(&self) -> String {
        match *self {
            Self::Decade { opm, decade, tempo } => {
                if opm {
                    format!(
                        "OPM/{}/{}_{}",
                        decade.folder_name(),
                        decade.metal_name(),
                        tempo.folder_suffix()
                    )
                } else {
                    format!(
                        "{}/{}_{}",
                        decade.folder_name(),
                        decade.metal_name(),
                        tempo.folder_suffix()
                    )
                }
            }
            Self::OpmRegional => "OPM/Regional".to_string(),
            Self::OpmChristmas => "OPM/Christmas".to_string(),
            Self::Japanese => "Japanese".to_string(),
            Self::Mandarin => "Mandarin".to_string(),
            Self::Worship => "Worship".to_string(),
            Self::Christmas => "Christmas".to_string(),
            Self::Uncategorized => "Uncategorized".to_string(),
        }
    }

    pub fn is_uncategorized(&self) -> bool {
        matches!(self, Self::Uncategorized)
    }

    pub fn from_relative_dir(raw: &str) -> Option<Self> {
        let cleaned = raw
            .trim()
            .replace('\\', "/")
            .trim_matches('/')
            .to_string();
        if cleaned.is_empty() || cleaned.contains("..") {
            return None;
        }
        if cleaned.eq_ignore_ascii_case("OPM/Regional") {
            return Some(Self::OpmRegional);
        }
        if cleaned.eq_ignore_ascii_case("OPM/Christmas") {
            return Some(Self::OpmChristmas);
        }
        if cleaned.eq_ignore_ascii_case("Japanese") {
            return Some(Self::Japanese);
        }
        if cleaned.eq_ignore_ascii_case("Mandarin") {
            return Some(Self::Mandarin);
        }
        if cleaned.eq_ignore_ascii_case("Worship") {
            return Some(Self::Worship);
        }
        if cleaned.eq_ignore_ascii_case("Christmas") {
            return Some(Self::Christmas);
        }
        if cleaned.eq_ignore_ascii_case("Uncategorized") {
            return Some(Self::Uncategorized);
        }

        let parts: Vec<&str> = cleaned.split('/').collect();
        let (opm, decade_part, leaf_part) = match parts.as_slice() {
            [d, leaf] => (false, *d, *leaf),
            [root, d, leaf] if root.eq_ignore_ascii_case("OPM") => (true, *d, *leaf),
            _ => return None,
        };

        let decade = Decade::parse_token(decade_part)?;
        let (metal_part, tempo_part) = leaf_part.split_once('_')?;
        let leaf_decade = Decade::parse_token(metal_part)?;
        if leaf_decade != decade || !metal_part.eq_ignore_ascii_case(decade.metal_name()) {
            return None;
        }
        let tempo = TempoGenre::parse_token(tempo_part)?;
        if !tempo_part.eq_ignore_ascii_case(tempo.folder_suffix()) {
            return None;
        }
        if !decade_part.eq_ignore_ascii_case(decade.folder_name()) {
            return None;
        }

        Some(Self::Decade { opm, decade, tempo })
    }

    pub fn all_canonical_dirs() -> Vec<String> {
        let mut dirs = Vec::with_capacity(63);
        for &opm in &[false, true] {
            for &decade in Decade::ALL {
                for &tempo in TempoGenre::ALL {
                    dirs.push(Self::Decade { opm, decade, tempo }.relative_dir());
                }
            }
        }
        dirs.push(Self::OpmRegional.relative_dir());
        dirs.push(Self::OpmChristmas.relative_dir());
        dirs.push(Self::Japanese.relative_dir());
        dirs.push(Self::Mandarin.relative_dir());
        dirs.push(Self::Worship.relative_dir());
        dirs.push(Self::Christmas.relative_dir());
        dirs.push(Self::Uncategorized.relative_dir());
        dirs
    }
}

pub fn parse_category_tokens(raw_tags: &str) -> Option<TrackCategory> {
    let trimmed = raw_tags.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut opm = false;
    let mut regional_keyword = false;
    let mut ph_regional = false;
    let mut japanese = false;
    let mut mandarin = false;
    let mut korean = false;
    let mut worship = false;
    let mut christmas = false;
    let mut opm_christmas = false;
    let mut uncategorized = false;
    let mut decade: Option<Decade> = None;
    let mut tempo: Option<TempoGenre> = None;

    for raw_seg in trimmed.split(',') {
        let tok = raw_seg.trim();
        if tok.is_empty() {
            return None;
        }
        let lower = tok.to_ascii_lowercase();
        match lower.as_str() {
            "opm" | "philippine" | "philippines" | "pinoy" | "filipino" => {
                opm = true;
                continue;
            }
            "regional" => {
                regional_keyword = true;
                continue;
            }
            "opm/regional" | "opm regional" | "opm-regional" | "vispop" | "bisrock"
            | "bisaya" | "cebuano" | "ilokano" | "ilocano" | "hiligaynon" | "ilonggo"
            | "kapampangan" | "waray" | "bikol" | "bicol" | "chavacano" => {
                ph_regional = true;
                continue;
            }
            "japanese" | "japan" | "jpop" | "j-pop" | "jrock" | "j-rock" | "city pop"
            | "citypop" => {
                japanese = true;
                continue;
            }
            "mandarin" | "mandopop" | "chinese" | "cpop" | "c-pop" => {
                mandarin = true;
                continue;
            }
            "korean" | "korea" | "kpop" | "k-pop" | "k pop" | "hallyu" | "k-ballad"
            | "kballad" | "k-rock" | "krock" | "k-indie" | "kindie" | "k-rnb" | "krnb"
            | "kdrama" | "k-drama" => {
                korean = true;
                continue;
            }
            "worship" | "gospel" | "christian" | "ccm" | "praise" | "praise & worship"
            | "praise and worship" => {
                worship = true;
                continue;
            }
            "christmas" | "xmas" | "x-mas" | "holiday" | "holidays" | "yuletide" => {
                christmas = true;
                continue;
            }
            "opm/christmas" | "opm christmas" | "opm-christmas" | "pinoy christmas"
            | "filipino christmas" | "pasko" | "pamasko" => {
                opm_christmas = true;
                continue;
            }
            "uncategorized" => {
                uncategorized = true;
                continue;
            }
            _ => {}
        }

        if let Some(d) = Decade::parse_token(tok) {
            decade = Some(d);
            continue;
        }
        if let Some(t) = TempoGenre::parse_token(tok) {
            tempo = Some(t);
            continue;
        }
        if let Some((metal_part, tempo_part)) = tok.split_once('_') {
            if let (Some(d), Some(t)) = (
                Decade::parse_token(metal_part),
                TempoGenre::parse_token(tempo_part),
            ) {
                decade = Some(d);
                tempo = Some(t);
                continue;
            }
        }

        return None;
    }

    if christmas || opm_christmas {
        if uncategorized {
            return None;
        }
        let is_opm_xmas = opm_christmas || opm || ph_regional;
        if is_opm_xmas {
            if japanese || mandarin || korean {
                return None;
            }
            return Some(TrackCategory::OpmChristmas);
        }
        let east_asian_count = usize::from(japanese) + usize::from(mandarin) + usize::from(korean);
        if regional_keyword || east_asian_count > 1 {
            return None;
        }
        return Some(TrackCategory::Christmas);
    }

    if japanese
        && !mandarin
        && !korean
        && !worship
        && !opm
        && !uncategorized
        && !regional_keyword
        && !ph_regional
    {
        return Some(TrackCategory::Japanese);
    }
    if mandarin
        && !japanese
        && !korean
        && !worship
        && !opm
        && !uncategorized
        && !regional_keyword
        && !ph_regional
    {
        return Some(TrackCategory::Mandarin);
    }
    if uncategorized
        && !opm
        && !japanese
        && !mandarin
        && !worship
        && !regional_keyword
        && !ph_regional
        && decade.is_none()
        && tempo.is_none()
    {
        return Some(TrackCategory::Uncategorized);
    }
    if worship && !japanese && !mandarin && !uncategorized {
        return Some(TrackCategory::Worship);
    }
    if (ph_regional || (opm && regional_keyword))
        && !japanese
        && !mandarin
        && !korean
        && !worship
        && !uncategorized
    {
        return Some(TrackCategory::OpmRegional);
    }
    if korean
        && !opm
        && !japanese
        && !mandarin
        && !worship
        && !regional_keyword
        && !ph_regional
        && decade.is_none()
        && tempo.is_none()
    {
        return Some(TrackCategory::Uncategorized);
    }
    if !japanese
        && !mandarin
        && !worship
        && !uncategorized
        && !regional_keyword
        && !ph_regional
        && !(korean && opm)
    {
        if let (Some(d), Some(t)) = (decade, tempo) {
            return Some(TrackCategory::Decade {
                opm,
                decade: d,
                tempo: t,
            });
        }
    }

    None
}

pub fn parse_inline_category_suffix(line: &str) -> (&str, Option<TrackCategory>) {
    let Some(idx) = line.rfind(':') else {
        return (line, None);
    };
    let left = line[..idx].trim_end();
    let right = line[idx + 1..].trim();
    if left.is_empty() || right.is_empty() {
        return (line, None);
    }
    if let Some(cat) = parse_category_tokens(right) {
        (left, Some(cat))
    } else {
        (line, None)
    }
}

pub fn detect_category_from_script(artist: &str, title: &str) -> TrackCategory {
    let mut has_kana = false;
    let mut has_hangul = false;
    let mut has_cjk = false;

    for ch in artist.chars().chain(title.chars()) {
        match ch {
            '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}' => {
                has_kana = true;
            }
            '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' => {
                has_hangul = true;
            }
            '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' => {
                has_cjk = true;
            }
            _ => {}
        }
    }

    if has_kana {
        TrackCategory::Japanese
    } else if has_cjk && !has_hangul {
        TrackCategory::Mandarin
    } else {
        TrackCategory::Uncategorized
    }
}

pub fn resolve_effective_category(
    explicit: Option<&str>,
    playlist_default: Option<&str>,
    artist: &str,
    title: &str,
) -> TrackCategory {
    if let Some(cat) = explicit.and_then(TrackCategory::from_relative_dir) {
        return cat;
    }
    if let Some(cat) = playlist_default.and_then(TrackCategory::from_relative_dir) {
        return cat;
    }
    detect_category_from_script(artist, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_seven_decades_and_opm_to_metal_subfolders_with_frcalt() {
        let expected_western = [
            (Decade::D1960s, TempoGenre::Slow, "1960s/Platinum_slow"),
            (Decade::D1970s, TempoGenre::Upbeat, "1970s/Gold_upbeat"),
            (Decade::D1980s, TempoGenre::Dance, "1980s/Silver_dance"),
            (Decade::D1990s, TempoGenre::FrcAlt, "1990s/Bronze_frcalt"),
            (Decade::D2000s, TempoGenre::Slow, "2000s/Copper_slow"),
            (Decade::D2010s, TempoGenre::Upbeat, "2010s/Steel_upbeat"),
            (Decade::D2020s, TempoGenre::Dance, "2020s/Chrome_dance"),
        ];

        for (d, t, path) in expected_western {
            let cat = TrackCategory::Decade {
                opm: false,
                decade: d,
                tempo: t,
            };
            assert_eq!(cat.relative_dir(), path);
            assert_eq!(TrackCategory::from_relative_dir(path), Some(cat));

            let opm_cat = TrackCategory::Decade {
                opm: true,
                decade: d,
                tempo: t,
            };
            let opm_path = format!("OPM/{path}");
            assert_eq!(opm_cat.relative_dir(), opm_path);
            assert_eq!(TrackCategory::from_relative_dir(&opm_path), Some(opm_cat));
        }

        assert_eq!(TrackCategory::OpmRegional.relative_dir(), "OPM/Regional");
        assert_eq!(
            TrackCategory::from_relative_dir("opm/regional"),
            Some(TrackCategory::OpmRegional)
        );
        assert_eq!(TrackCategory::OpmChristmas.relative_dir(), "OPM/Christmas");
        assert_eq!(
            TrackCategory::from_relative_dir("opm/christmas"),
            Some(TrackCategory::OpmChristmas)
        );
        assert_eq!(TrackCategory::Japanese.relative_dir(), "Japanese");
        assert_eq!(TrackCategory::Mandarin.relative_dir(), "Mandarin");
        assert_eq!(TrackCategory::Worship.relative_dir(), "Worship");
        assert_eq!(
            TrackCategory::from_relative_dir("worship"),
            Some(TrackCategory::Worship)
        );
        assert_eq!(TrackCategory::Christmas.relative_dir(), "Christmas");
        assert_eq!(
            TrackCategory::from_relative_dir("christmas"),
            Some(TrackCategory::Christmas)
        );
        assert_eq!(TrackCategory::Uncategorized.relative_dir(), "Uncategorized");
        assert_eq!(TrackCategory::all_canonical_dirs().len(), 63);
    }

    #[test]
    fn parses_inline_category_suffixes_and_aliases_safely() {
        let (track1, cat1) = parse_inline_category_suffix("James Ingram - Just Once : 1980s, slow");
        assert_eq!(track1, "James Ingram - Just Once");
        assert_eq!(cat1.unwrap().relative_dir(), "1980s/Silver_slow");

        let (track2, cat2) =
            parse_inline_category_suffix("Ric Segreto - Don't Know What To Do : OPM, 1980s, slow");
        assert_eq!(track2, "Ric Segreto - Don't Know What To Do");
        assert_eq!(cat2.unwrap().relative_dir(), "OPM/1980s/Silver_slow");

        let (track3, cat3) = parse_inline_category_suffix("Depeche Mode - Enjoy the Silence : 80s, newwave");
        assert_eq!(track3, "Depeche Mode - Enjoy the Silence");
        assert_eq!(cat3.unwrap().relative_dir(), "1980s/Silver_dance");

        let (track4, cat4) = parse_inline_category_suffix("Nirvana - Come As You Are : 1992, alternative");
        assert_eq!(track4, "Nirvana - Come As You Are");
        assert_eq!(cat4.unwrap().relative_dir(), "1990s/Bronze_frcalt");

        let (track5, cat5) = parse_inline_category_suffix("YOASOBI - Idol : Japanese");
        assert_eq!(track5, "YOASOBI - Idol");
        assert_eq!(cat5, Some(TrackCategory::Japanese));

        let (track6, cat6) = parse_inline_category_suffix("Jay Chou - Nocturne : Mandarin");
        assert_eq!(track6, "Jay Chou - Nocturne");
        assert_eq!(cat6, Some(TrackCategory::Mandarin));

        let (track7, cat7) = parse_inline_category_suffix("Missing Filemon - Sinesine : OPM, Regional");
        assert_eq!(track7, "Missing Filemon - Sinesine");
        assert_eq!(cat7, Some(TrackCategory::OpmRegional));

        let (track8, cat8) = parse_inline_category_suffix("Missing Filemon - Sinesine : OPM/Regional");
        assert_eq!(track8, "Missing Filemon - Sinesine");
        assert_eq!(cat8, Some(TrackCategory::OpmRegional));

        let (track9, cat9) = parse_inline_category_suffix("Kurt Fick - Hahahahasula : Vispop");
        assert_eq!(track9, "Kurt Fick - Hahahahasula");
        assert_eq!(cat9, Some(TrackCategory::OpmRegional));

        let (track10, cat10) = parse_inline_category_suffix("Phylum - Wanted Pangga : Bisrock");
        assert_eq!(track10, "Phylum - Wanted Pangga");
        assert_eq!(cat10, Some(TrackCategory::OpmRegional));

        let (track11, cat11) = parse_inline_category_suffix("Aggressive Audio - Lingin : OPM, Bisrock");
        assert_eq!(track11, "Aggressive Audio - Lingin");
        assert_eq!(cat11, Some(TrackCategory::OpmRegional));

        let (track12, cat12) =
            parse_inline_category_suffix("NewJeans - Super Shy : K-pop, 2020s, upbeat");
        assert_eq!(track12, "NewJeans - Super Shy");
        assert_eq!(cat12.unwrap().relative_dir(), "2020s/Chrome_upbeat");

        let (track13, cat13) =
            parse_inline_category_suffix("PSY - Gangnam Style : Korean, 2010s, dance");
        assert_eq!(track13, "PSY - Gangnam Style");
        assert_eq!(cat13.unwrap().relative_dir(), "2010s/Steel_dance");

        let (track14, cat14) = parse_inline_category_suffix("IU - Through the Night : Korean");
        assert_eq!(track14, "IU - Through the Night");
        assert_eq!(cat14, Some(TrackCategory::Uncategorized));

        let (track15, cat15) =
            parse_inline_category_suffix("Paul Kim - Every Day, Every Moment : K-ballad");
        assert_eq!(track15, "Paul Kim - Every Day, Every Moment");
        assert_eq!(cat15, Some(TrackCategory::Uncategorized));

        let (track16, cat16) = parse_inline_category_suffix("Artist - Song : K-pop");
        assert_eq!(track16, "Artist - Song");
        assert_eq!(cat16, Some(TrackCategory::Uncategorized));

        let (track17, cat17) = parse_inline_category_suffix(
            "Hillsong UNITED - Oceans (Where Feet May Fail) : Worship",
        );
        assert_eq!(track17, "Hillsong UNITED - Oceans (Where Feet May Fail)");
        assert_eq!(cat17, Some(TrackCategory::Worship));

        let (track18, cat18) =
            parse_inline_category_suffix("Victory Worship - Lilim : OPM, Worship");
        assert_eq!(track18, "Victory Worship - Lilim");
        assert_eq!(cat18, Some(TrackCategory::Worship));

        for tag in ["Gospel", "CCM", "Christian", "Praise", "Worship, 2020s, slow"] {
            let line = format!("CAIN - Egypt : {tag}");
            let (t, c) = parse_inline_category_suffix(&line);
            assert_eq!(t, "CAIN - Egypt");
            assert_eq!(c, Some(TrackCategory::Worship));
        }

        for tag in [
            "Christmas",
            "Xmas",
            "X-Mas",
            "Holiday",
            "Holidays",
            "Yuletide",
            "Christmas, 1990s, upbeat",
            "Worship, Christmas",
            "Japanese, Christmas",
            "Mandarin, Christmas",
            "K-pop, Christmas",
        ] {
            let line = format!("Mariah Carey - All I Want for Christmas Is You : {tag}");
            let (t, c) = parse_inline_category_suffix(&line);
            assert_eq!(t, "Mariah Carey - All I Want for Christmas Is You");
            assert_eq!(c, Some(TrackCategory::Christmas));
        }

        for tag in [
            "OPM, Christmas",
            "OPM/Christmas",
            "OPM Christmas",
            "OPM-Christmas",
            "Pinoy Christmas",
            "Filipino Christmas",
            "Pasko",
            "Pamasko",
            "OPM, Xmas",
            "OPM, Holiday",
            "OPM, Christmas, 1990s, slow",
            "OPM, Worship, Christmas",
            "OPM, Regional, Christmas",
            "Vispop, Christmas",
        ] {
            let line = format!("Jose Mari Chan - Christmas in Our Hearts : {tag}");
            let (t, c) = parse_inline_category_suffix(&line);
            assert_eq!(t, "Jose Mari Chan - Christmas in Our Hearts");
            assert_eq!(c, Some(TrackCategory::OpmChristmas));
        }
    }

    #[test]
    fn preserves_colons_inside_song_titles_when_tokens_are_not_categories() {
        let (t1, c1) = parse_inline_category_suffix("Artist - Song: Part 2");
        assert_eq!(t1, "Artist - Song: Part 2");
        assert_eq!(c1, None);

        let (t2, c2) = parse_inline_category_suffix("AC/DC - Back in Black: Remastered");
        assert_eq!(t2, "AC/DC - Back in Black: Remastered");
        assert_eq!(c2, None);

        let (t3, c3) = parse_inline_category_suffix("Artist - Title : 1980s, unknown_tag");
        assert_eq!(t3, "Artist - Title : 1980s, unknown_tag");
        assert_eq!(c3, None);

        let (t4, c4) = parse_inline_category_suffix("Artist - Title : 1980s");
        assert_eq!(t4, "Artist - Title : 1980s");
        assert_eq!(c4, None);

        let (t5, c5) = parse_inline_category_suffix("Artist - Song: Regional");
        assert_eq!(t5, "Artist - Song: Regional");
        assert_eq!(c5, None);

        let (t6, c6) = parse_inline_category_suffix("Artist - Title : K-pop, 2020s");
        assert_eq!(t6, "Artist - Title : K-pop, 2020s");
        assert_eq!(c6, None);

        let (t7, c7) = parse_inline_category_suffix("Artist - Title : Japanese, K-pop");
        assert_eq!(t7, "Artist - Title : Japanese, K-pop");
        assert_eq!(c7, None);

        let (t8, c8) = parse_inline_category_suffix("Artist - Title : OPM, Korean, 2020s, upbeat");
        assert_eq!(t8, "Artist - Title : OPM, Korean, 2020s, upbeat");
        assert_eq!(c8, None);

        let (t9, c9) = parse_inline_category_suffix("Artist - Title : Japanese, Worship");
        assert_eq!(t9, "Artist - Title : Japanese, Worship");
        assert_eq!(c9, None);

        for rejected in [
            "Artist - Title : Uncategorized, Christmas",
            "Artist - Title : OPM, Japanese, Christmas",
            "Artist - Title : OPM, K-pop, Christmas",
            "Artist - Title : Pasko, Japanese",
            "Artist - Title : Japanese, Mandarin, Christmas",
            "Artist - Title : Regional, Christmas",
        ] {
            let (t, c) = parse_inline_category_suffix(rejected);
            assert_eq!(t, rejected);
            assert_eq!(c, None);
        }
    }

    #[test]
    fn detects_japanese_mandarin_and_uncategorized_scripts() {
        assert_eq!(
            detect_category_from_script("Yoasobi", "アイドル"),
            TrackCategory::Japanese
        );
        assert_eq!(
            detect_category_from_script("藤井風", "死ぬのがいいわ"),
            TrackCategory::Japanese
        );
        assert_eq!(
            detect_category_from_script("周杰倫", "夜曲"),
            TrackCategory::Mandarin
        );
        assert_eq!(
            detect_category_from_script("BTS", "Dynamite 한국어"),
            TrackCategory::Uncategorized
        );
        assert_eq!(
            detect_category_from_script("Daft Punk", "Instant Crush"),
            TrackCategory::Uncategorized
        );
    }

    #[test]
    fn rejects_invalid_or_traversal_relative_dirs() {
        assert_eq!(TrackCategory::from_relative_dir("../1980s/Silver_slow"), None);
        assert_eq!(TrackCategory::from_relative_dir("1980s/Silver_frc_alt"), None);
        assert_eq!(TrackCategory::from_relative_dir("1980s/Gold_slow"), None);
        assert_eq!(
            TrackCategory::from_relative_dir("opm/1980s/silver_frcalt")
                .unwrap()
                .relative_dir(),
            "OPM/1980s/Silver_frcalt"
        );
    }
}
