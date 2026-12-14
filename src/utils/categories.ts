export interface DecadeMeta {
  folder: '1960s' | '1970s' | '1980s' | '1990s' | '2000s' | '2010s' | '2020s';
  metal: 'Platinum' | 'Gold' | 'Silver' | 'Bronze' | 'Copper' | 'Steel' | 'Chrome';
}

export interface TempoMeta {
  suffix: 'slow' | 'upbeat' | 'dance' | 'frcalt';
  label: string;
}

export interface CategoryOption {
  value: string;
  label: string;
}

export interface CategoryOptionGroup {
  group: string;
  options: CategoryOption[];
}

export const DECADES: readonly DecadeMeta[] = [
  { folder: '1960s', metal: 'Platinum' },
  { folder: '1970s', metal: 'Gold' },
  { folder: '1980s', metal: 'Silver' },
  { folder: '1990s', metal: 'Bronze' },
  { folder: '2000s', metal: 'Copper' },
  { folder: '2010s', metal: 'Steel' },
  { folder: '2020s', metal: 'Chrome' },
];

export const TEMPOS: readonly TempoMeta[] = [
  { suffix: 'slow', label: 'Slow' },
  { suffix: 'upbeat', label: 'Upbeat' },
  { suffix: 'dance', label: 'Dance' },
  { suffix: 'frcalt', label: 'FRC/Alt' },
];

export const CATEGORY_OPTION_GROUPS: readonly CategoryOptionGroup[] = [
  {
    group: 'Western (1960s – 2020s)',
    options: DECADES.flatMap((d) =>
      TEMPOS.map((t) => ({
        value: `${d.folder}/${d.metal}_${t.suffix}`,
        label: `${d.folder} · ${d.metal} — ${t.label}`,
      }))
    ),
  },
  {
    group: 'OPM (1960s – 2020s & Regional)',
    options: [
      ...DECADES.flatMap((d) =>
        TEMPOS.map((t) => ({
          value: `OPM/${d.folder}/${d.metal}_${t.suffix}`,
          label: `OPM ${d.folder} · ${d.metal} — ${t.label}`,
        }))
      ),
      { value: 'OPM/Regional', label: 'OPM · Regional (Vispop / Bisrock)' },
    ],
  },
  {
    group: 'Seasonal / Christmas',
    options: [
      { value: 'Christmas', label: 'Christmas (International)' },
      { value: 'OPM/Christmas', label: 'OPM · Christmas (Pasko)' },
    ],
  },
  {
    group: 'Language & Other',
    options: [
      { value: 'Japanese', label: 'Japanese' },
      { value: 'Mandarin', label: 'Mandarin' },
      { value: 'Worship', label: 'Worship / Gospel' },
      { value: 'Uncategorized', label: 'Uncategorized' },
    ],
  },
];

const CANONICAL_DIR_MAP = new Map<string, string>(
  CATEGORY_OPTION_GROUPS.flatMap((g) => g.options.map((o) => [o.value.toLowerCase(), o.value]))
);

export function normalizeCanonicalCategory(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const cleaned = raw.trim().replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  if (!cleaned || cleaned.includes('..')) return null;
  return CANONICAL_DIR_MAP.get(cleaned.toLowerCase()) ?? null;
}

function parseDecadeToken(raw: string): DecadeMeta | null {
  const lower = raw.trim().toLowerCase();
  switch (lower) {
    case '1960s':
    case '60s':
    case 'platinum':
      return DECADES[0];
    case '1970s':
    case '70s':
    case 'gold':
      return DECADES[1];
    case '1980s':
    case '80s':
    case 'silver':
      return DECADES[2];
    case '1990s':
    case '90s':
    case 'bronze':
      return DECADES[3];
    case '2000s':
    case '00s':
    case 'copper':
      return DECADES[4];
    case '2010s':
    case '10s':
    case 'steel':
      return DECADES[5];
    case '2020s':
    case '20s':
    case 'chrome':
      return DECADES[6];
  }
  if (/^\d{4}$/.test(lower)) {
    const yr = Number(lower);
    if (yr >= 1960 && yr <= 1969) return DECADES[0];
    if (yr >= 1970 && yr <= 1979) return DECADES[1];
    if (yr >= 1980 && yr <= 1989) return DECADES[2];
    if (yr >= 1990 && yr <= 1999) return DECADES[3];
    if (yr >= 2000 && yr <= 2009) return DECADES[4];
    if (yr >= 2010 && yr <= 2019) return DECADES[5];
    if (yr >= 2020 && yr <= 2029) return DECADES[6];
  }
  return null;
}

function parseTempoToken(raw: string): TempoMeta | null {
  const lower = raw.trim().toLowerCase();
  switch (lower) {
    case 'slow':
    case 'ballad':
    case 'ballads':
    case 'chill':
      return TEMPOS[0];
    case 'upbeat':
    case 'pop':
    case 'rock':
    case 'midtempo':
    case 'fast':
      return TEMPOS[1];
    case 'dance':
    case 'retro':
    case 'newwave':
    case 'new wave':
    case 'new-wave':
    case 'disco':
    case 'synthpop':
    case 'club':
      return TEMPOS[2];
    case 'frcalt':
    case 'frc_alt':
    case 'frc-alt':
    case 'frc':
    case 'alt':
    case 'alternative':
    case 'folk':
    case 'country':
    case 'folk rock':
    case 'folk_rock':
    case 'frc/alternative':
    case 'frc / alternative':
    case 'frc/alt':
      return TEMPOS[3];
    default:
      return null;
  }
}

export function parseCategoryTokens(rawTags: string): string | null {
  const trimmed = rawTags.trim();
  if (!trimmed) return null;

  let opm = false;
  let regionalKeyword = false;
  let phRegional = false;
  let japanese = false;
  let mandarin = false;
  let korean = false;
  let worship = false;
  let christmas = false;
  let opmChristmas = false;
  let uncategorized = false;
  let decade: DecadeMeta | null = null;
  let tempo: TempoMeta | null = null;

  for (const rawSeg of trimmed.split(',')) {
    const tok = rawSeg.trim();
    if (!tok) return null;
    const lower = tok.toLowerCase();

    if (['opm', 'philippine', 'philippines', 'pinoy', 'filipino'].includes(lower)) {
      opm = true;
      continue;
    }
    if (lower === 'regional') {
      regionalKeyword = true;
      continue;
    }
    if (
      [
        'opm/regional',
        'opm regional',
        'opm-regional',
        'vispop',
        'bisrock',
        'bisaya',
        'cebuano',
        'ilokano',
        'ilocano',
        'hiligaynon',
        'ilonggo',
        'kapampangan',
        'waray',
        'bikol',
        'bicol',
        'chavacano',
      ].includes(lower)
    ) {
      phRegional = true;
      continue;
    }
    if (['japanese', 'japan', 'jpop', 'j-pop', 'jrock', 'j-rock', 'city pop', 'citypop'].includes(lower)) {
      japanese = true;
      continue;
    }
    if (['mandarin', 'mandopop', 'chinese', 'cpop', 'c-pop'].includes(lower)) {
      mandarin = true;
      continue;
    }
    if (
      [
        'korean',
        'korea',
        'kpop',
        'k-pop',
        'k pop',
        'hallyu',
        'k-ballad',
        'kballad',
        'k-rock',
        'krock',
        'k-indie',
        'kindie',
        'k-rnb',
        'krnb',
        'kdrama',
        'k-drama',
      ].includes(lower)
    ) {
      korean = true;
      continue;
    }
    if (
      ['worship', 'gospel', 'christian', 'ccm', 'praise', 'praise & worship', 'praise and worship'].includes(
        lower
      )
    ) {
      worship = true;
      continue;
    }
    if (['christmas', 'xmas', 'x-mas', 'holiday', 'holidays', 'yuletide'].includes(lower)) {
      christmas = true;
      continue;
    }
    if (
      [
        'opm/christmas',
        'opm christmas',
        'opm-christmas',
        'pinoy christmas',
        'filipino christmas',
        'pasko',
        'pamasko',
      ].includes(lower)
    ) {
      opmChristmas = true;
      continue;
    }
    if (lower === 'uncategorized') {
      uncategorized = true;
      continue;
    }

    const d = parseDecadeToken(tok);
    if (d) {
      decade = d;
      continue;
    }
    const t = parseTempoToken(tok);
    if (t) {
      tempo = t;
      continue;
    }

    const underscoreIdx = tok.indexOf('_');
    if (underscoreIdx > 0) {
      const dm = parseDecadeToken(tok.slice(0, underscoreIdx));
      const tm = parseTempoToken(tok.slice(underscoreIdx + 1));
      if (dm && tm) {
        decade = dm;
        tempo = tm;
        continue;
      }
    }

    return null;
  }

  if (christmas || opmChristmas) {
    if (uncategorized) return null;
    const isOpmXmas = opmChristmas || opm || phRegional;
    if (isOpmXmas) {
      if (japanese || mandarin || korean) return null;
      return 'OPM/Christmas';
    }
    const eastAsianCount = Number(japanese) + Number(mandarin) + Number(korean);
    if (regionalKeyword || eastAsianCount > 1) return null;
    return 'Christmas';
  }

  if (
    japanese &&
    !mandarin &&
    !korean &&
    !worship &&
    !opm &&
    !uncategorized &&
    !regionalKeyword &&
    !phRegional
  ) {
    return 'Japanese';
  }
  if (
    mandarin &&
    !japanese &&
    !korean &&
    !worship &&
    !opm &&
    !uncategorized &&
    !regionalKeyword &&
    !phRegional
  ) {
    return 'Mandarin';
  }
  if (
    uncategorized &&
    !opm &&
    !japanese &&
    !mandarin &&
    !worship &&
    !regionalKeyword &&
    !phRegional &&
    !decade &&
    !tempo
  ) {
    return 'Uncategorized';
  }
  if (worship && !japanese && !mandarin && !uncategorized) {
    return 'Worship';
  }
  if (
    (phRegional || (opm && regionalKeyword)) &&
    !japanese &&
    !mandarin &&
    !korean &&
    !worship &&
    !uncategorized
  ) {
    return 'OPM/Regional';
  }
  if (
    korean &&
    !opm &&
    !japanese &&
    !mandarin &&
    !worship &&
    !regionalKeyword &&
    !phRegional &&
    !decade &&
    !tempo
  ) {
    return 'Uncategorized';
  }
  if (
    !japanese &&
    !mandarin &&
    !worship &&
    !uncategorized &&
    !regionalKeyword &&
    !phRegional &&
    !(korean && opm) &&
    decade &&
    tempo
  ) {
    const base = `${decade.folder}/${decade.metal}_${tempo.suffix}`;
    return opm ? `OPM/${base}` : base;
  }
  return null;
}

export function parseInlineCategorySuffix(line: string): {
  trackText: string;
  category: string | null;
} {
  const idx = line.lastIndexOf(':');
  if (idx <= 0) {
    return { trackText: line, category: null };
  }
  const left = line.slice(0, idx).trimEnd();
  const right = line.slice(idx + 1).trim();
  if (!left || !right) {
    return { trackText: line, category: null };
  }
  const cat = parseCategoryTokens(right);
  if (cat) {
    return { trackText: left, category: cat };
  }
  return { trackText: line, category: null };
}

export function detectCategoryFromScript(artist: string, title: string): string {
  const combined = `${artist} ${title}`;
  let hasKana = false;
  let hasHangul = false;
  let hasCjk = false;

  for (const ch of combined) {
    const cp = ch.codePointAt(0) ?? 0;
    if (
      (cp >= 0x3040 && cp <= 0x309f) ||
      (cp >= 0x30a0 && cp <= 0x30ff) ||
      (cp >= 0xff66 && cp <= 0xff9f)
    ) {
      hasKana = true;
    } else if ((cp >= 0xac00 && cp <= 0xd7af) || (cp >= 0x1100 && cp <= 0x11ff)) {
      hasHangul = true;
    } else if ((cp >= 0x4e00 && cp <= 0x9fff) || (cp >= 0x3400 && cp <= 0x4dbf)) {
      hasCjk = true;
    }
  }

  if (hasKana) return 'Japanese';
  if (hasCjk && !hasHangul) return 'Mandarin';
  return 'Uncategorized';
}

export function resolveEffectiveCategory(
  explicit: string | null | undefined,
  playlistDefault: string | null | undefined,
  artist: string,
  title: string
): string {
  const normExplicit = normalizeCanonicalCategory(explicit);
  if (normExplicit) return normExplicit;

  const normDefault = normalizeCanonicalCategory(playlistDefault);
  if (normDefault) return normDefault;

  return detectCategoryFromScript(artist, title);
}

export function formatCategoryLabel(relDir: string | null | undefined): string {
  const norm = normalizeCanonicalCategory(relDir);
  if (!norm) return 'Uncategorized';
  if (
    norm === 'Japanese' ||
    norm === 'Mandarin' ||
    norm === 'Worship' ||
    norm === 'Christmas' ||
    norm === 'Uncategorized'
  ) {
    return norm;
  }
  if (norm === 'OPM/Regional') return 'OPM · Regional';
  if (norm === 'OPM/Christmas') return 'OPM · Christmas';
  const parts = norm.split('/');
  const opm = parts[0] === 'OPM';
  const decade = opm ? parts[1] : parts[0];
  const leaf = opm ? parts[2] : parts[1];
  const [metal, suffix] = leaf.split('_');
  const tempoLabel = TEMPOS.find((t) => t.suffix === suffix)?.label ?? suffix;
  return opm ? `OPM ${decade} · ${metal} ${tempoLabel}` : `${decade} · ${metal} ${tempoLabel}`;
}
