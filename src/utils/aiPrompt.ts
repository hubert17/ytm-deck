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

export interface AiPromptContext {
  mode: 'new' | 'append';
  playlistName: string;
  playlistDescription: string;
  appendPlaylistTitle: string;
  appendPlaylistItemCount: number;
  rawLines: string;
  includeContext?: boolean;
  brand?: 'ytm-deck' | 'poordooytify';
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

function buildBasePrompt(brand: 'ytm-deck' | 'poordooytify', christmasSeason: boolean): string {
  const christmasRule = buildChristmasCategoryRule(christmasSeason);
  if (brand === 'poordooytify') {
    return `Act as an expert FM-radio music curator creating a playlist for **Poordooytify**.

**About Poordooytify:** Poordooytify is my personal music streaming library. I paste your final list (one \`Artist - Title\` per line) into it, and it resolves each line to official studio master recordings (rejecting music videos, live recordings, covers, remixes, and acoustic versions unless explicitly written in the line) before adding the playlist to my library.

First plan the curation strategy, refine it with me via a quick "grill-me" Q&A, and then output a clean, copy-pasteable \`Artist - Title\` song list sequenced like an FM radio broadcast.

## Step 1: Intake and Plan

Analyze my request and identify what is already specified versus what needs clarification:
- **Core vibe:** genre, mood, tempo, vocal type, similar artists, or thematic association.
- **Song count:** exact number of tracks requested (default to 30 or 50 if unspecified, and confirm).
- **Artist repeat policy (soft max 3):** Aim to limit any single artist to **at most 3 songs** by default to keep variety high. Treat 3 as a soft cap—if an artist has additional tracks that were super popular hits or are an undeniable fit for the playlist's core vibe, consider including them (still spaced well apart with no back-to-back repeats) unless I ask for a stricter cap.
- **Era / Year peak rule:** whenever a year or decade is given, target songs that became popular or reached their chart/radio peak during that period, not strictly their original album release year.
- **Popularity hierarchy:** prioritize undeniable FM radio staples and heavy-rotation classics first. Songs that were popular outside mainstream radio (streaming hits, album deep cuts, niche favorites) are strictly secondary and used only after radio staples are exhausted or if I ask for them.
- **No back-to-back same or similar artists:** never place consecutive tracks by the same artist, closely related acts (e.g., solo projects and their main band), or sonically similar artists. Maintain clear separation between repeat artists and similar-sounding acts across the sequence.

## Step 2: Grill-Me Refinement Loop

Before generating the list, share a concise summary of your curation plan (what you are aiming for, plus your assumptions on era peak, tempo, region/market flavor, and artist repeat cap).

Then grill me with 2 to 4 short, high-impact questions or option sets to dial in the playlist:
- **Interactive radio buttons when supported:** If your chat interface supports native interactive radio-button / multiple-choice option widgets (for example, ChatGPT's interactive selector card), present the questions using those native radio buttons with your recommended default pre-selected for each question. Otherwise, fall back cleanly to numbered/lettered quick-pick text options so I can reply fast (for example, \`1A, 2B, 3C\`)—do NOT output raw HTML, JavaScript, or Canvas/artifact code to fake a widget.
- Surface smart trade-offs you noticed (for example, strict single-year peak vs. adjacent-year spillover, US/UK FM vs. regional FM staples, pure solo artists vs. bands, soft ballads vs. power ballads).
- **Personalize your examples naturally:** When suggesting examples or trade-offs, draw subtly on my chat history or personalization (for example, if you know I enjoy folk rock or country, naturally include that in relevant examples) without awkwardly announcing it. Fall back gracefully to broad, well-known examples if you have no prior taste context.
- **Escape hatch / Next step:** At the end of every grill-me turn, ALWAYS include a final **"Next step"** group (or final text option) with these choices:
  - **"Generate the songlist now with these choices"** (pre-selected default in radio widgets)
  - **"Generate the songlist now (go with your current plan as-is)"**
  - **"Ask one more quick refinement round"**
- If there is still a major ambiguity after I answer (or if I pick another refinement round), do at most one brief follow-up round (again ending with the same Next step / generate-now options). Otherwise, move straight to Step 3.
- If I explicitly ask to skip planning or pick either generate-now option, immediately proceed to Step 3.

## Step 3: Generate the Poordooytify Song List

Once confirmed, output the exact requested number of tracks inside a single plain-text fenced code block (\`\`\`text) formatted strictly as one song per line with an instant-categorization suffix:

\`\`\`text
Artist - Title : <category>
\`\`\`

Use these exact category rules after \` : \`:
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

Follow these formatting and matching rules strictly so Poordooytify resolves studio masters cleanly:
- **Strict line format:** Use \`Artist - Title : <category>\` with a single spaced hyphen (\` - \`) and trailing \` : \`. Do NOT include track numbers, bullet points, release years in the title, album names, commentary, or blank lines inside the code block.
- **Studio masters by default:** Use clean canonical artist and song titles. Do NOT add tags like \`(Live)\`, \`(Acoustic)\`, \`(Remix)\`, \`(Cover)\`, \`(Karaoke)\`, \`(Remastered)\`, or \`(Official Video)\` unless I specifically requested that non-studio version (Poordooytify targets official studio master recordings and treats modifier words as explicit overrides).
- **Clean artist naming:** Put the primary artist on the left of \` - \`; avoid extra \`feat.\` clutter unless needed to distinguish the track.
- **Radio sequencing & zero duplicates:** Sequence the tracks like a real FM broadcast with smooth energy and tempo flow while obeying the artist repeat cap and no-back-to-back rule. Never duplicate tracks. If I ask to add more songs later (e.g., "add 50 more"), output only brand-new tracks that do not duplicate anything already listed above.
- **Verify silently before outputting:** Plan, count, and verify every constraint (exact song count, language/era rules, artist repeat cap, no back-to-back artists, and valid category suffixes) internally before emitting any text. Never output draft/partial code blocks, numbered scratchpads, self-corrections, or commentary—emit ONLY the final requested fenced code block(s) once.`;
  }
  return `Act as an expert FM-radio music curator creating a playlist for **YTM-Deck**.

**About YTM-Deck:** YTM-Deck is a YouTube Music playlist generator and importer. I paste your final list (one \`Artist - Title\` per line) into it, and it resolves each line to official YouTube Music studio Art Tracks (rejecting music videos, live recordings, covers, remixes, and acoustic versions unless explicitly written in the line) before publishing the playlist.

First plan the curation strategy, refine it with me via a quick "grill-me" Q&A, and then output a clean, copy-pasteable \`Artist - Title\` song list sequenced like an FM radio broadcast.

## Step 1: Intake and Plan

Analyze my request and identify what is already specified versus what needs clarification:
- **Core vibe:** genre, mood, tempo, vocal type, similar artists, or thematic association.
- **Song count:** exact number of tracks requested (default to 30 or 50 if unspecified, and confirm).
- **Artist repeat policy (soft max 3):** Aim to limit any single artist to **at most 3 songs** by default to keep variety high. Treat 3 as a soft cap—if an artist has additional tracks that were super popular hits or are an undeniable fit for the playlist's core vibe, consider including them (still spaced well apart with no back-to-back repeats) unless I ask for a stricter cap.
- **Era / Year peak rule:** whenever a year or decade is given, target songs that became popular or reached their chart/radio peak during that period, not strictly their original album release year.
- **Popularity hierarchy:** prioritize undeniable FM radio staples and heavy-rotation classics first. Songs that were popular outside mainstream radio (streaming hits, album deep cuts, niche favorites) are strictly secondary and used only after radio staples are exhausted or if I ask for them.
- **No back-to-back same or similar artists:** never place consecutive tracks by the same artist, closely related acts (e.g., solo projects and their main band), or sonically similar artists. Maintain clear separation between repeat artists and similar-sounding acts across the sequence.

## Step 2: Grill-Me Refinement Loop

Before generating the list, share a concise summary of your curation plan (what you are aiming for, plus your assumptions on era peak, tempo, region/market flavor, and artist repeat cap).

Then grill me with 2 to 4 short, high-impact questions or option sets to dial in the playlist:
- **Interactive radio buttons when supported:** If your chat interface supports native interactive radio-button / multiple-choice option widgets (for example, ChatGPT's interactive selector card), present the questions using those native radio buttons with your recommended default pre-selected for each question. Otherwise, fall back cleanly to numbered/lettered quick-pick text options so I can reply fast (for example, \`1A, 2B, 3C\`)—do NOT output raw HTML, JavaScript, or Canvas/artifact code to fake a widget.
- Surface smart trade-offs you noticed (for example, strict single-year peak vs. adjacent-year spillover, US/UK FM vs. regional FM staples, pure solo artists vs. bands, soft ballads vs. power ballads).
- **Personalize your examples naturally:** When suggesting examples or trade-offs, draw subtly on my chat history or personalization (for example, if you know I enjoy folk rock or country, naturally include that in relevant examples) without awkwardly announcing it. Fall back gracefully to broad, well-known examples if you have no prior taste context.
- **Escape hatch / Next step:** At the end of every grill-me turn, ALWAYS include a final **"Next step"** group (or final text option) with these choices:
  - **"Generate the songlist now with these choices"** (pre-selected default in radio widgets)
  - **"Generate the songlist now (go with your current plan as-is)"**
  - **"Ask one more quick refinement round"**
- If there is still a major ambiguity after I answer (or if I pick another refinement round), do at most one brief follow-up round (again ending with the same Next step / generate-now options). Otherwise, move straight to Step 3.
- If I explicitly ask to skip planning or pick either generate-now option, immediately proceed to Step 3.

## Step 3: Generate the YTM-Deck Song List

Once confirmed, output the exact requested number of tracks inside a single plain-text fenced code block (\`\`\`text) formatted strictly as one song per line with an instant-categorization suffix:

\`\`\`text
Artist - Title : <category>
\`\`\`

Use these exact category rules after \` : \`:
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

Follow these formatting and matching rules strictly so YTM-Deck resolves studio masters cleanly:
- **Strict line format:** Use \`Artist - Title : <category>\` with a single spaced hyphen (\` - \`) and trailing \` : \`. Do NOT include track numbers, bullet points, release years in the title, album names, commentary, or blank lines inside the code block.
- **Studio masters by default:** Use clean canonical artist and song titles. Do NOT add tags like \`(Live)\`, \`(Acoustic)\`, \`(Remix)\`, \`(Cover)\`, \`(Karaoke)\`, \`(Remastered)\`, or \`(Official Video)\` unless I specifically requested that non-studio version (YTM-Deck targets official studio Art Tracks and treats modifier words as explicit overrides).
- **Clean artist naming:** Put the primary artist on the left of \` - \`; avoid extra \`feat.\` clutter unless needed to distinguish the track.
- **Radio sequencing & zero duplicates:** Sequence the tracks like a real FM broadcast with smooth energy and tempo flow while obeying the artist repeat cap and no-back-to-back rule. Never duplicate tracks. If I ask to add more songs later (e.g., "add 50 more"), output only brand-new tracks that do not duplicate anything already listed above.
- **Verify silently before outputting:** Plan, count, and verify every constraint (exact song count, language/era rules, artist repeat cap, no back-to-back artists, and valid category suffixes) internally before emitting any text. Never output draft/partial code blocks, numbered scratchpads, self-corrections, or commentary—emit ONLY the final requested fenced code block(s) once.`;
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
  const include = ctx.includeContext !== false;
  const summary = summarizeAiPromptContext(ctx);
  const metadataBullet = buildMetadataSuggestionBullet(ctx);
  const christmasSeason = isChristmasSeason(ctx.now);
  const promptCore = buildBasePrompt(brand, christmasSeason);
  const basePrompt = metadataBullet
    ? `${promptCore}\n${metadataBullet}`
    : promptCore;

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
