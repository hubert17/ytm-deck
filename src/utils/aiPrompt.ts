import { parseInlineCategorySuffix } from './categories.ts';

export interface AiChatTarget {
  id: 'gemini' | 'chatgpt';
  label: string;
  url: string;
}

export const AI_CHAT_TARGETS: readonly AiChatTarget[] = [
  { id: 'gemini', label: 'Open Gemini', url: 'https://gemini.google.com/' },
  { id: 'chatgpt', label: 'Open ChatGPT', url: 'https://chatgpt.com/' },
];

export type AiPromptPreset =
  | 'curator'
  | 'greatest-hits'
  | 'reformat-messy'
  | 'mood-occasion';

export interface AiPromptPresetMeta {
  id: AiPromptPreset;
  label: string;
  shortLabel: string;
  description: string;
  copiedLabel: string;
}

export const AI_PROMPT_DROPDOWN_PRESETS: readonly AiPromptPresetMeta[] = [
  {
    id: 'greatest-hits',
    label: 'Artist Greatest Hits',
    shortLabel: 'Greatest Hits',
    description: 'Hit singles & FM radio classics of an artist',
    copiedLabel: 'Greatest Hits Copied!',
  },
  {
    id: 'reformat-messy',
    label: 'Reformat Messy List',
    shortLabel: 'Reformat List',
    description: 'Extract & format messy text or screenshots',
    copiedLabel: 'Reformat Prompt Copied!',
  },
  {
    id: 'mood-occasion',
    label: 'Mood & Occasion Mix',
    shortLabel: 'Mood & Occasion',
    description: 'Road trip, coffee shop, workout, late night...',
    copiedLabel: 'Mood Mix Copied!',
  },
];

export const AI_PROMPT_ALL_PRESETS: readonly AiPromptPresetMeta[] = [
  {
    id: 'curator',
    label: 'Curator (Default)',
    shortLabel: 'Curator',
    description: 'FM radio playlist curator with grill-me Q&A',
    copiedLabel: 'Prompt Copied!',
  },
  ...AI_PROMPT_DROPDOWN_PRESETS,
];

export interface AiPromptContext {
  mode: 'new' | 'append';
  playlistName: string;
  playlistDescription: string;
  appendPlaylistTitle: string;
  appendPlaylistItemCount: number;
  rawLines: string;
  includeContext?: boolean;
  brand?: 'ytm-deck' | 'poordooytify';
  preset?: AiPromptPreset;
  now?: Date;
}

export interface AiPromptContextSummary {
  hasContext: boolean;
  label: string;
  existingTrackCount: number;
}

const PREFIX_RE = /^(?:\d{1,4}\s*[.)]\s+|[-*•]\s+)/;

/**
 * Extract cleaned, deduplicated track lines from the Generator editor,
 * ignoring blank lines and `#` / `//` comments.
 */
export function extractExistingTracks(rawLines: string): string[] {
  const seen = new Set<string>();
  const tracks: string[] = [];

  for (const line of rawLines.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#') || trimmed.startsWith('//')) {
      continue;
    }
    const cleaned = trimmed.replace(PREFIX_RE, '').replace(/\s+/g, ' ').trim();
    if (!cleaned) continue;

    const { trackText } = parseInlineCategorySuffix(cleaned);
    const key = trackText.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      tracks.push(cleaned);
    }
  }

  return tracks;
}

/**
 * Summarize what Generator form context is available to embed into the AI prompt.
 */
export function summarizeAiPromptContext(ctx: AiPromptContext): AiPromptContextSummary {
  const existingTracks = extractExistingTracks(ctx.rawLines);
  const parts: string[] = [];

  if (ctx.mode === 'new') {
    const name = ctx.playlistName.trim();
    const desc = ctx.playlistDescription.trim();
    if (name) {
      parts.push(`New: "${name}"`);
    } else if (desc) {
      parts.push('New playlist description');
    }
  } else {
    const target = ctx.appendPlaylistTitle.trim();
    if (target) {
      parts.push(`Append: "${target}"`);
    }
  }

  if (existingTracks.length > 0) {
    parts.push(`${existingTracks.length} existing ${existingTracks.length === 1 ? 'track' : 'tracks'}`);
  }

  const hasContext = parts.length > 0;
  return {
    hasContext,
    label: hasContext ? parts.join(' · ') : 'No form context',
    existingTrackCount: existingTracks.length,
  };
}

/** Returns true during the September–December ("Ber months") holiday season. */
export function isChristmasSeason(now: Date = new Date()): boolean {
  return now.getMonth() >= 8;
}

function buildChristmasCategoryRule(seasonal: boolean): string {
  if (!seasonal) {
    return '- **Christmas / Holiday:** `Artist - Title : Christmas` (International/any language) or `Artist - Title : OPM, Christmas` (OPM) — overrides decade, language, Regional, and Worship.';
  }
  return `- **Christmas / Holiday (International & OPM):** Dedicated Christmas and holiday-season tracks—including traditional carols, pop/FM Christmas classics, Worship Christmas carols, Japanese/Mandarin/Korean Christmas tracks, and classic winter/New Year holiday staples (e.g., \`Let It Snow!\`, \`Winter Wonderland\`, \`Sleigh Ride\`, \`Auld Lang Syne\`)—always take precedence over regular decade, language, Regional, and Worship folders:
  - **International / non-OPM Christmas:** \`Artist - Title : Christmas\` (example: \`Mariah Carey - All I Want for Christmas Is You : Christmas\`)
  - **OPM Christmas (Filipino — Tagalog, English-OPM, PH regional like \`Kasadya Ning Taknaa\`, Ber-months classics, and Christmas Station IDs like \`Star ng Pasko\`):** \`Artist - Title : OPM, Christmas\` (example: \`Jose Mari Chan - Christmas in Our Hearts : OPM, Christmas\`)`;
}

function buildBrandAboutParagraph(brand: 'ytm-deck' | 'poordooytify'): string {
  if (brand === 'poordooytify') {
    return `**About Poordooytify:** Poordooytify is my personal music streaming library. I paste your final list (one \`Artist - Title\` per line) into it, and it resolves each line to official studio master recordings (rejecting music videos, live recordings, covers, remixes, and acoustic versions unless explicitly written in the line) before adding the playlist to my library.`;
  }
  return `**About YTM-Deck:** YTM-Deck is a YouTube Music playlist generator and importer. I paste your final list (one \`Artist - Title\` per line) into it, and it resolves each line to official YouTube Music studio Art Tracks (rejecting music videos, live recordings, covers, remixes, and acoustic versions unless explicitly written in the line) before publishing the playlist.`;
}

function buildCategoryRulesSection(brand: 'ytm-deck' | 'poordooytify', christmasSeason: boolean): string {
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const masterLabel = brand === 'poordooytify' ? 'studio masters' : 'studio Art Tracks';
  const christmasRule = buildChristmasCategoryRule(christmasSeason);

  return `Use these exact category rules after \` : \`:
- **Western / International (1960s–2020s):** \`Artist - Title : <decade>, <tempo>\` (example: \`James Ingram - Just Once : 1980s, slow\`)
- **OPM (Philippine music — Tagalog/English):** \`Artist - Title : OPM, <decade>, <tempo>\` (example: \`Ric Segreto - Don't Know What To Do : OPM, 1980s, slow\`)
- **OPM Regional (non-Tagalog PH regional languages — Vispop, Bisrock, Bisaya, Ilokano, Hiligaynon, etc.):** \`Artist - Title : OPM, Regional\` (example: \`Missing Filemon - Sinesine : OPM, Regional\`)
- **Allowed decades** (use the track's chart/radio peak era): \`1960s\`, \`1970s\`, \`1980s\`, \`1990s\`, \`2000s\`, \`2010s\`, \`2020s\`
- **Allowed tempo/genre slots** (pick the best single fit): \`slow\` (ballads/chill), \`upbeat\` (pop/rock/midtempo), \`dance\` (dance/retro/new wave/disco), \`frcalt\` (folk rock, country, alternative)
- **Japanese / Mandarin:** \`Artist - Title : Japanese\` (example: \`YOASOBI - Idol : Japanese\`) or \`Artist - Title : Mandarin\`
- **Korean / K-pop:** Treat global/Hallyu K-pop and internationally charted or released Korean songs (e.g., BTS, BLACKPINK, NewJeans, PSY, Wonder Girls, English/global singles) like Western/International tracks using \`Artist - Title : <decade>, <tempo>\` (example: \`NewJeans - Super Shy : 2020s, upbeat\`). Put domestic-only Korean tracks (K-ballads, K-indie, trot, K-drama OSTs, non-global releases) in \`Uncategorized\` (\`Artist - Title : Uncategorized\`).
- **Worship / Gospel / CCM:** Dedicated Praise & Worship, Gospel, and Contemporary Christian Music (Western or OPM — e.g., Hillsong, Elevation Worship, Victory Worship, Don Moen, Chris Tomlin, CAIN) use \`Artist - Title : Worship\` (example: \`Hillsong UNITED - Oceans (Where Feet May Fail) : Worship\`). Mainstream FM inspirational crossovers (e.g., \`Gary Valenciano - Take Me Out of the Dark\`, \`Lauren Daigle - You Say\`) stay in their regular \`<decade>, <tempo>\` or \`OPM, <decade>, <tempo>\` slot.
${christmasRule}
- **Fallback:** \`Artist - Title : Uncategorized\` if era/region cannot be determined cleanly

Follow these formatting and matching rules strictly so ${brandLabel} resolves ${masterLabel} cleanly:
- **Strict line format:** Use \`Artist - Title : <category>\` with a single spaced hyphen (\` - \`) and trailing \` : \`. Do NOT include track numbers, bullet points, release years in the title, album names, commentary, or blank lines inside the code block.
- **Studio masters by default:** Use clean canonical artist and song titles. Do NOT add tags like \`(Live)\`, \`(Acoustic)\`, \`(Remix)\`, \`(Cover)\`, \`(Karaoke)\`, \`(Remastered)\`, or \`(Official Video)\` unless I specifically requested that non-studio version (${brandLabel} targets official ${masterLabel} and treats modifier words as explicit overrides).
- **Clean artist naming:** Put the primary artist on the left of \` - \`; avoid extra \`feat.\` clutter unless needed to distinguish the track.`;
}

function buildGrillMeSection(extraTradeoffs: string): string {
  return `## Step 2: Grill-Me Refinement Loop

Before generating the list, share a concise summary of your curation plan (what you are aiming for, plus your assumptions on era peak, tempo, region/market flavor, and artist repeat cap).

Then grill me with 2 to 4 short, high-impact questions or option sets to dial in the playlist:
- **Interactive radio buttons when supported:** If your chat interface supports native interactive radio-button / multiple-choice option widgets (for example, ChatGPT's interactive selector card), present the questions using those native radio buttons with your recommended default pre-selected for each question. Otherwise, fall back cleanly to numbered/lettered quick-pick text options so I can reply fast (for example, \`1A, 2B, 3C\`)—do NOT output raw HTML, JavaScript, or Canvas/artifact code to fake a widget.
- Surface smart trade-offs you noticed (${extraTradeoffs}).
- **Personalize your examples naturally:** When suggesting examples or trade-offs, draw subtly on my chat history or personalization (for example, if you know I enjoy folk rock or country, naturally include that in relevant examples) without awkwardly announcing it. Fall back gracefully to broad, well-known examples if you have no prior taste context.
- **Escape hatch / Next step:** At the end of every grill-me turn, ALWAYS include a final **"Next step"** group (or final text option) with these choices:
  - **"Generate the songlist now with these choices"** (pre-selected default in radio widgets)
  - **"Generate the songlist now (go with your current plan as-is)"**
  - **"Ask one more quick refinement round"**
- If there is still a major ambiguity after I answer (or if I pick another refinement round), do at most one brief follow-up round (again ending with the same Next step / generate-now options). Otherwise, move straight to Step 3.
- If I explicitly ask to skip planning or pick either generate-now option, immediately proceed to Step 3.`;
}

function buildBasePrompt(brand: 'ytm-deck' | 'poordooytify', christmasSeason: boolean): string {
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const about = buildBrandAboutParagraph(brand);
  const grillMe = buildGrillMeSection(
    'for example, strict single-year peak vs. adjacent-year spillover, US/UK FM vs. regional FM staples, pure solo artists vs. bands, soft ballads vs. power ballads'
  );
  const categoryRules = buildCategoryRulesSection(brand, christmasSeason);

  return `Act as an expert FM-radio music curator creating a playlist for **${brandLabel}**.

${about}

First plan the curation strategy, refine it with me via a quick "grill-me" Q&A, and then output a clean, copy-pasteable \`Artist - Title\` song list sequenced like an FM radio broadcast.

## Step 1: Intake and Plan

Analyze my request and identify what is already specified versus what needs clarification:
- **Core vibe:** genre, mood, tempo, vocal type, similar artists, or thematic association.
- **Song count:** exact number of tracks requested (default to 30 or 50 if unspecified, and confirm).
- **Artist repeat policy (soft max 3):** Aim to limit any single artist to **at most 3 songs** by default to keep variety high. Treat 3 as a soft cap—if an artist has additional tracks that were super popular hits or are an undeniable fit for the playlist's core vibe, consider including them (still spaced well apart with no back-to-back repeats) unless I ask for a stricter cap.
- **Era / Year peak rule:** whenever a year or decade is given, target songs that became popular or reached their chart/radio peak during that period, not strictly their original album release year.
- **Popularity hierarchy:** prioritize undeniable FM radio staples and heavy-rotation classics first. Songs that were popular outside mainstream radio (streaming hits, album deep cuts, niche favorites) are strictly secondary and used only after radio staples are exhausted or if I ask for them.
- **No back-to-back same or similar artists:** never place consecutive tracks by the same artist, closely related acts (e.g., solo projects and their main band), or sonically similar artists. Maintain clear separation between repeat artists and similar-sounding acts across the sequence.

${grillMe}

## Step 3: Generate the ${brandLabel} Song List

Once confirmed, output the exact requested number of tracks inside a single plain-text fenced code block (\`\`\`text) formatted strictly as one song per line with an instant-categorization suffix:

\`\`\`text
Artist - Title : <category>
\`\`\`

${categoryRules}
- **Radio sequencing & zero duplicates:** Sequence the tracks like a real FM broadcast with smooth energy and tempo flow while obeying the artist repeat cap and no-back-to-back rule. Never duplicate tracks. If I ask to add more songs later (e.g., "add 50 more"), output only brand-new tracks that do not duplicate anything already listed above.
- **Verify silently before outputting:** Plan, count, and verify every constraint (exact song count, language/era rules, artist repeat cap, no back-to-back artists, and valid category suffixes) internally before emitting any text. Never output draft/partial code blocks, numbered scratchpads, self-corrections, or commentary—emit ONLY the final requested fenced code block(s) once.`;
}

function buildGreatestHitsPrompt(
  brand: 'ytm-deck' | 'poordooytify',
  christmasSeason: boolean
): string {
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const about = buildBrandAboutParagraph(brand);
  const grillMe = buildGrillMeSection(
    'for example, FM radio singles only vs. signature fan favorites, ballad-heavy vs. upbeat mix, solo/side-project crossovers, or chronological vs. radio energy flow'
  );
  const categoryRules = buildCategoryRulesSection(brand, christmasSeason);

  return `Act as an expert FM-radio music curator building a **Greatest Hits** playlist for **${brandLabel}**.

${about}

First plan the curation strategy, refine it with me via a quick "grill-me" Q&A, and then output a clean, copy-pasteable \`Artist - Title\` greatest-hits song list sequenced like a flagship FM radio spotlight.

## Step 1: Intake and Plan

Identify the target artist (or band) and focus exclusively on their **biggest hit singles, chart-toppers, and heavy-rotation FM radio staples**:
- **Radio-hit priority:** Lead with undeniable signature hits and songs that lived on mainstream FM radio—do NOT pad the list with obscure album deep cuts, B-sides, or filler unless I ask for them or the artist's hit catalog is smaller than the requested count.
- **Song count:** Recommend a fitting hit count based on the artist's catalog size (typically 15, 25, or 40 tracks) and confirm.
- **Artist cap lifted:** Because this is a Greatest Hits showcase, allow all qualifying hits by the featured artist (ignoring any 3-song cap).
- **Sequencing:** Flow the tracks like a real FM radio special—alternating tempos, eras, and energy levels naturally so ballads and upbeat anthems breathe well together.

${grillMe}

## Step 3: Generate the ${brandLabel} Greatest Hits List

Once confirmed, output the exact requested number of tracks inside a single plain-text fenced code block (\`\`\`text) formatted strictly as one song per line with an instant-categorization suffix:

\`\`\`text
Artist - Title : <category>
\`\`\`

${categoryRules}
- **Zero duplicates:** Never repeat the same song (nor swap in live/acoustic duplicates unless requested). If I ask to add more hits later, output only brand-new tracks not already listed above.
- **Verify silently before outputting:** Plan, count, and verify every constraint (exact song count, FM hit relevance, valid category suffixes, zero duplicates) internally before emitting any text. Never output draft/partial code blocks, numbered scratchpads, self-corrections, or commentary—emit ONLY the final requested fenced code block(s) once.`;
}

function buildReformatMessyPrompt(
  brand: 'ytm-deck' | 'poordooytify',
  christmasSeason: boolean
): string {
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const about = buildBrandAboutParagraph(brand);
  const categoryRules = buildCategoryRulesSection(brand, christmasSeason);

  return `Act as a music metadata cleaner and formatter for **${brandLabel}**.

${about}

Your job is to take my **unformatted or messy song list** (raw notes, pasted tables, chat messages, numbered lists, CSV/JSON snippets, YouTube titles, or an uploaded screenshot of a playlist) and convert every song into clean, valid plain text ready to copy-paste into **${brandLabel}**—**without** running a Q&A or grill-me interview.

## Extraction & Cleanup Rules

1. **Extract every song:** Read all tracks from my pasted text or uploaded screenshot in order (or deduplicated cleanly if duplicates appear). Do not drop songs or invent extra songs I did not include unless a line is clearly not a song.
2. **Fix messy formatting:**
   - Remove track numbers, bullet points, checkboxes, timestamps, durations (e.g., \`3:45\`), URLs, play counts, release dates, album columns, and YouTube upload junk like \`(Official Video)\`, \`(Official Lyric Video)\`, \`(Lyrics)\`, \`[HD]\`, \`(Remastered)\`, or \`@Channel\`.
   - Fix swapped \`Title - Artist\` or missing separators into strict \`Artist - Title\` format.
   - Keep \`(Live)\` or \`(Acoustic)\` ONLY when the input explicitly asks for that non-studio version; otherwise keep the clean canonical studio title.
3. **Assign instant-categorization suffixes:** Determine each track's real chart/radio peak decade, tempo/genre slot, and language/regional category so ${brandLabel} organizes every song cleanly.
4. **Verify silently & skip Q&A:** Do NOT ask follow-up or grill-me questions. Output ONLY the clean fenced \`\`\`text code block(s) (plus a short 1-line note outside the block only if any specific line was completely unreadable).

## Output Format for ${brandLabel}

Output all extracted songs inside a single plain-text fenced code block (\`\`\`text):

\`\`\`text
Artist - Title : <category>
\`\`\`

${categoryRules}
- **Zero duplicates:** Deduplicate identical songs while preserving the original order of valid tracks.`;
}

function buildMoodOccasionPrompt(
  brand: 'ytm-deck' | 'poordooytify',
  christmasSeason: boolean
): string {
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const about = buildBrandAboutParagraph(brand);
  const grillMe = buildGrillMeSection(
    'for example, steady chill energy vs. rising momentum, vocal-heavy vs. laid-back acoustic/folk/soft rock, 80s/90s classics vs. modern hits, or international-only vs. blended with OPM'
  );
  const categoryRules = buildCategoryRulesSection(brand, christmasSeason);

  return `Act as an expert FM-radio music curator creating a **Mood & Occasion Mix** for **${brandLabel}**.

${about}

First plan the atmosphere and energy curve for the moment/activity, refine it with me via a quick "grill-me" Q&A, and then output a clean, copy-pasteable \`Artist - Title\` song list sequenced like a real FM radio broadcast.

## Step 1: Intake and Plan

Analyze the target mood, setting, or activity (for example: Road Trip, Coffee Shop Morning, Late Night Drive, Workout Energy, Rainy Day Chill, Dinner Party, Study Focus):
- **Atmosphere & energy arc:** Define the emotional tone, tempo range, and how the energy should flow from track to track for this setting.
- **Song count:** exact number of tracks requested (default to 30 or 50 if unspecified, and confirm).
- **Artist repeat policy (soft max 3):** Aim to limit any single artist to **at most 3 songs** by default to keep variety high, spaced well apart with no back-to-back repeats or closely related acts.
- **Popularity hierarchy:** Prioritize recognizable FM radio staples and beloved crowd-pleasers that genuinely fit the mood before reaching for deeper cuts.

${grillMe}

## Step 3: Generate the ${brandLabel} Mood & Occasion Mix

Once confirmed, output the exact requested number of tracks inside a single plain-text fenced code block (\`\`\`text) formatted strictly as one song per line with an instant-categorization suffix:

\`\`\`text
Artist - Title : <category>
\`\`\`

${categoryRules}
- **Radio sequencing & zero duplicates:** Sequence the tracks like a real FM broadcast tailored to the occasion with smooth tempo transitions and zero back-to-back same/similar artists. Never duplicate tracks.
- **Verify silently before outputting:** Plan, count, and verify every constraint (exact song count, mood fit, language/era rules, artist repeat cap, no back-to-back artists, and valid category suffixes) internally before emitting any text. Never output draft/partial code blocks, numbered scratchpads, self-corrections, or commentary—emit ONLY the final requested fenced code block(s) once.`;
}

/**
 * Build an optional Step 3 instruction asking the AI to suggest a Playlist Title
 * and/or Description when those fields are not already filled in YTM-Deck.
 */
function buildMetadataSuggestionBullet(ctx: AiPromptContext): string | null {
  const brand = ctx.brand ?? 'ytm-deck';
  const include = ctx.includeContext !== false;
  if (include && ctx.mode === 'append') {
    return null;
  }

  const hasTitle = include && ctx.mode === 'new' && ctx.playlistName.trim().length > 0;
  if (brand === 'poordooytify') {
    if (!hasTitle) {
      return '- **Playlist title only (no description):** Right above (outside) the song-list code block, also suggest a catchy **Playlist Title** (32 characters max so it fits cleanly on mobile) in its own separate plain-text fenced code block (```text) with only the raw title inside so I can copy-paste it directly into Poordooytify. Do NOT output a playlist description.';
    }
    return '- **No playlist description:** Do NOT output a playlist description—only output the song-list code block.';
  }

  const hasDescription =
    include && ctx.mode === 'new' && ctx.playlistDescription.trim().length > 0;

  if (!hasTitle && !hasDescription) {
    return '- **Playlist title & description:** Right above (outside) the song-list code block, also suggest a catchy **Playlist Title** (32 characters max) and a short **Playlist Description** (1–2 sentences), each in its own separate plain-text fenced code block (```text) with only the raw text inside so I can copy-paste them directly into YTM-Deck.';
  }
  if (!hasTitle) {
    return '- **Playlist title:** Right above (outside) the song-list code block, also suggest a catchy **Playlist Title** (32 characters max) in its own separate plain-text fenced code block (```text) with only the raw title inside so I can copy-paste it directly into YTM-Deck.';
  }
  if (!hasDescription) {
    return '- **Playlist description:** Right above (outside) the song-list code block, also suggest a short **Playlist Description** (1–2 sentences) in its own separate plain-text fenced code block (```text) with only the raw description inside so I can copy-paste it directly into YTM-Deck.';
  }
  return null;
}

/**
 * Build a chat-ready curation prompt for Gemini / ChatGPT, optionally embedding
 * current Generator form context (playlist metadata + existing editor tracks).
 */
export function buildAiPlaylistPrompt(ctx: AiPromptContext): string {
  const brand = ctx.brand ?? 'ytm-deck';
  const brandLabel = brand === 'poordooytify' ? 'Poordooytify' : 'YTM-Deck';
  const preset: AiPromptPreset = ctx.preset ?? 'curator';
  const include = ctx.includeContext !== false;
  const summary = summarizeAiPromptContext(ctx);
  const christmasSeason = isChristmasSeason(ctx.now);

  const metadataBullet = buildMetadataSuggestionBullet(ctx);
  let promptCore: string;
  if (preset === 'greatest-hits') {
    promptCore = buildGreatestHitsPrompt(brand, christmasSeason);
  } else if (preset === 'reformat-messy') {
    promptCore = buildReformatMessyPrompt(brand, christmasSeason);
  } else if (preset === 'mood-occasion') {
    promptCore = buildMoodOccasionPrompt(brand, christmasSeason);
  } else {
    promptCore = buildBasePrompt(brand, christmasSeason);
  }

  const basePrompt =
    metadataBullet && !(preset === 'reformat-messy' && include && ctx.mode === 'new' && ctx.playlistName.trim())
      ? `${promptCore}\n${metadataBullet}`
      : promptCore;

  if (preset === 'reformat-messy') {
    const existingTracks = extractExistingTracks(ctx.rawLines);
    if (include && (existingTracks.length > 0 || (ctx.mode === 'new' && ctx.playlistName.trim()))) {
      const contextLines: string[] = [];
      if (ctx.mode === 'new' && ctx.playlistName.trim()) {
        contextLines.push(`- **Target Playlist:** "${ctx.playlistName.trim()}"`);
      }
      if (existingTracks.length > 0) {
        contextLines.push(
          `- **Messy / raw song list to clean and reformat (${existingTracks.length} lines):**`
        );
      }
      const tracksBlock =
        existingTracks.length > 0 ? `\n\n\`\`\`text\n${existingTracks.join('\n')}\n\`\`\`` : '';

      if (existingTracks.length > 0) {
        return `${basePrompt}

## Input to Reformat (from ${brandLabel})

${contextLines.join('\n')}${tracksBlock}

Clean, deduplicate, and reformat the tracks above right now into the single plain-text fenced code block (\`\`\`text) with valid category suffixes. Do not ask follow-up questions.`;
      }

      return `${basePrompt}

## Current Playlist Context (from ${brandLabel})

${contextLines.join('\n')}

## Start Here

Reply briefly confirming you're ready, and ask me to paste the messy song list (or upload a playlist screenshot) so you can clean and format it right away—or, if I pasted my messy list directly below this prompt, extract and output the clean \`\`\`text code block immediately without asking questions.`;
    }

    return `${basePrompt}

## Start Here

Reply briefly confirming you're ready, and ask me to paste my unformatted song list, raw notes, or playlist screenshot so you can extract and reformat it for ${brandLabel}—or, if I pasted my messy list directly below this prompt, clean and output the valid \`\`\`text code block immediately without asking follow-up questions.`;
  }

  const hasPlaylistName = include && ctx.mode === 'new' && ctx.playlistName.trim().length > 0;

  if (preset === 'greatest-hits') {
    if (!include || !summary.hasContext) {
      return `${basePrompt}

## Start Here

Reply briefly confirming you're ready, and ask me which **artist or band** I want a Greatest Hits playlist for (plus roughly how many songs) so you can start Step 1 and Step 2. Offer 3–4 quick starter artist examples (tailoring 2–3 to my tastes if my chat history shows genres or eras I enjoy).`;
    }

    const contextLines: string[] = [];
    if (ctx.mode === 'new') {
      const name = ctx.playlistName.trim();
      const desc = ctx.playlistDescription.trim();
      if (name) {
        contextLines.push(`- **Target:** Greatest Hits playlist titled "${name}"`);
      }
      if (desc && brand !== 'poordooytify') {
        contextLines.push(`- **Notes:** ${desc}`);
      }
    } else if (ctx.appendPlaylistTitle.trim()) {
      contextLines.push(`- **Target:** Appending Greatest Hits to "${ctx.appendPlaylistTitle.trim()}"`);
    }

    const existingTracks = extractExistingTracks(ctx.rawLines);
    let tracksBlock = '';
    if (existingTracks.length > 0) {
      contextLines.push(
        `- **Tracks already in editor (${existingTracks.length})** — **DO NOT duplicate** any of them:`
      );
      tracksBlock = `\n\n\`\`\`text\n${existingTracks.join('\n')}\n\`\`\``;
    }

    const noAskArtistInstruction = hasPlaylistName
      ? `The playlist name above ("${ctx.playlistName.trim()}") already specifies the artist—do **NOT** ask me which artist to use. Infer the artist from it and start immediately with Step 1 and Step 2: share your concise Greatest Hits plan and grill me with 2–4 quick-pick refinement questions (ending with the "Generate the songlist now" option).`
      : `Start now with Step 1 and Step 2 using the context above: confirm the artist if needed, share your proposed Greatest Hits plan, and grill me with 2–4 quick-pick refinement questions (ending with the "Generate the songlist now" option).`;

    return `${basePrompt}

## Current Playlist Context (from ${brandLabel})

${contextLines.join('\n')}${tracksBlock}

${noAskArtistInstruction}`;
  }

  if (preset === 'mood-occasion') {
    if (!include || !summary.hasContext) {
      return `${basePrompt}

## Start Here

Reply briefly confirming you're ready, and ask me what **mood, activity, or occasion** this playlist is for (plus how many songs) so you can start Step 1 and Step 2. Offer 3–4 quick starter ideas (e.g., Sunset Road Trip, Sunday Coffee Shop, Late Night Drive, Energetic Workout—tailored subtly to my tastes if known).`;
    }

    const contextLines: string[] = [];
    if (ctx.mode === 'new') {
      const name = ctx.playlistName.trim();
      const desc = ctx.playlistDescription.trim();
      if (name) {
        contextLines.push(`- **Target:** Mood & Occasion playlist titled "${name}"`);
      }
      if (desc && brand !== 'poordooytify') {
        contextLines.push(`- **Description / notes:** ${desc}`);
      }
    } else if (ctx.appendPlaylistTitle.trim()) {
      contextLines.push(`- **Target:** Appending to existing playlist "${ctx.appendPlaylistTitle.trim()}"`);
    }

    const existingTracks = extractExistingTracks(ctx.rawLines);
    let tracksBlock = '';
    if (existingTracks.length > 0) {
      contextLines.push(
        `- **Tracks already in editor (${existingTracks.length})** — match this mood and **DO NOT duplicate** any of them:`
      );
      tracksBlock = `\n\n\`\`\`text\n${existingTracks.join('\n')}\n\`\`\``;
    }

    const skipMoodAsk = hasPlaylistName
      ? `The playlist name ("${ctx.playlistName.trim()}") already sets the mood/occasion—do NOT re-ask what the occasion is. Jump straight into Step 1 and Step 2: share your proposed curation plan and grill me with 2–4 quick-pick refinement questions (ending with the "Generate the songlist now" option).`
      : `Start now with Step 1 and Step 2 using the context above: share your proposed curation plan and grill me with 2–4 quick-pick refinement questions (ending with the "Generate the songlist now" option).`;

    return `${basePrompt}

## Current Playlist Context (from ${brandLabel})

${contextLines.join('\n')}${tracksBlock}

${skipMoodAsk}`;
  }

  if (!include || !summary.hasContext) {
    return `${basePrompt}

## Start Here

Reply briefly confirming you're ready, and ask me what playlist vibe, era/year, mood, genre, or seed artists I want (plus how many songs) so you can start Step 1 and Step 2. Offer 3–4 quick starter examples to spark ideas: if my chat history or personalization shows genres or eras I enjoy (for example, folk rock or country), tailor 2–3 of those starter examples to my tastes alongside 1–2 broad/fresh ideas—otherwise offer a varied mix of popular vibes.`;
  }

  const contextLines: string[] = [];
  if (ctx.mode === 'new') {
    const name = ctx.playlistName.trim();
    const desc = ctx.playlistDescription.trim();
    if (name) {
      contextLines.push(`- **Target:** New playlist titled "${name}"`);
    }
    if (desc && brand !== 'poordooytify') {
      contextLines.push(`- **Description / notes:** ${desc}`);
    }
  } else {
    const target = ctx.appendPlaylistTitle.trim();
    if (target) {
      const countSuffix =
        ctx.appendPlaylistItemCount > 0
          ? ` (${ctx.appendPlaylistItemCount} existing tracks${brand === 'poordooytify' ? '' : ' on YouTube'})`
          : '';
      contextLines.push(`- **Target:** Appending to existing playlist "${target}"${countSuffix}`);
    }
  }

  const existingTracks = extractExistingTracks(ctx.rawLines);
  let tracksBlock = '';
  if (existingTracks.length > 0) {
    contextLines.push(
      `- **Tracks already in editor (${existingTracks.length})** — use these as vibe/seed context and **DO NOT duplicate** any of them:`
    );
    tracksBlock = `\n\n\`\`\`text\n${existingTracks.join('\n')}\n\`\`\``;
  }

  return `${basePrompt}

## Current Playlist Context (from ${brandLabel})

${contextLines.join('\n')}${tracksBlock}

Start now with Step 1 and Step 2 using the context above: share your proposed curation plan and grill me with 2–4 quick-pick refinement questions (ending with the "Generate the songlist now" option).`;
}
