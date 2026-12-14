import test from 'node:test';
import assert from 'node:assert/strict';
import {
  buildAiPlaylistPrompt,
  extractExistingTracks,
  isChristmasSeason,
  summarizeAiPromptContext,
  type AiPromptContext,
} from '../src/utils/aiPrompt.ts';

function blankContext(overrides: Partial<AiPromptContext> = {}): AiPromptContext {
  return {
    mode: 'new',
    playlistName: '',
    playlistDescription: '',
    appendPlaylistTitle: '',
    appendPlaylistItemCount: 0,
    rawLines: '',
    ...overrides,
  };
}

test('buildAiPlaylistPrompt returns clean chat-ready prompt without YAML frontmatter when form is blank', () => {
  const prompt = buildAiPlaylistPrompt(blankContext());

  assert.equal(prompt.startsWith('---'), false);
  assert.match(prompt, /\*\*About YTM-Deck:\*\* YTM-Deck is a YouTube Music playlist generator and importer/);
  assert.match(prompt, /official YouTube Music studio Art Tracks/);
  assert.match(prompt, /## Step 1: Intake and Plan/);
  assert.match(prompt, /Artist repeat policy \(soft max 3\)/);
  assert.match(prompt, /## Step 2: Grill-Me Refinement Loop/);
  assert.match(prompt, /Personalize your examples naturally/);
  assert.match(prompt, /native interactive radio-button \/ multiple-choice option widgets/);
  assert.match(prompt, /do NOT output raw HTML, JavaScript, or Canvas\/artifact code/);
  assert.match(prompt, /"Next step"/);
  assert.match(prompt, /"Generate the songlist now with these choices"/);
  assert.match(prompt, /"Generate the songlist now \(go with your current plan as-is\)"/);
  assert.match(prompt, /"Ask one more quick refinement round"/);
  assert.match(prompt, /## Step 3: Generate the YTM-Deck Song List/);
  assert.match(prompt, /Artist - Title : <category>/);
  assert.match(prompt, /James Ingram - Just Once : 1980s, slow/);
  assert.match(prompt, /Ric Segreto - Don't Know What To Do : OPM, 1980s, slow/);
  assert.match(prompt, /OPM, Regional/);
  assert.match(prompt, /Missing Filemon - Sinesine : OPM, Regional/);
  assert.match(prompt, /Korean \/ K-pop/);
  assert.match(prompt, /NewJeans - Super Shy : 2020s, upbeat/);
  assert.match(prompt, /Worship \/ Gospel \/ CCM/);
  assert.match(prompt, /Hillsong UNITED - Oceans \(Where Feet May Fail\) : Worship/);
  assert.match(prompt, /\*\*Christmas \/ Holiday/);
  assert.match(prompt, /OPM, Christmas/);
  assert.match(prompt, /Verify silently before outputting/);
  assert.match(prompt, /Never output draft\/partial code blocks/);
  assert.match(prompt, /frcalt/);
  assert.match(prompt, /Generate the songlist now/);
  assert.match(prompt, /\(Live\)/);
  assert.match(prompt, /\(Acoustic\)/);
  assert.match(prompt, /## Start Here/);
  assert.match(prompt, /tailor 2–3 of those starter examples/);
  assert.match(prompt, /32 characters max/);
  assert.match(prompt, /\*\*Playlist title & description:\*\* .*separate plain-text fenced code block \(```text\)/);
  assert.equal(prompt.includes('## Current Playlist Context'), false);
});

test('buildAiPlaylistPrompt requests only missing title/description in new mode', () => {
  const titleOnlyPrompt = buildAiPlaylistPrompt(
    blankContext({
      mode: 'new',
      playlistName: '90s Late Night Drive',
    })
  );
  assert.match(titleOnlyPrompt, /\*\*Playlist description:\*\* .*separate plain-text fenced code block \(```text\)/);
  assert.equal(titleOnlyPrompt.includes('**Playlist title:**'), false);
  assert.equal(titleOnlyPrompt.includes('**Playlist title & description:**'), false);

  const descOnlyPrompt = buildAiPlaylistPrompt(
    blankContext({
      mode: 'new',
      playlistDescription: 'Atmospheric alt-rock and trip-hop FM staples',
    })
  );
  assert.match(descOnlyPrompt, /32 characters max/);
  assert.match(descOnlyPrompt, /\*\*Playlist title:\*\* .*separate plain-text fenced code block \(```text\)/);
  assert.equal(descOnlyPrompt.includes('**Playlist description:**'), false);
  assert.equal(descOnlyPrompt.includes('**Playlist title & description:**'), false);
});

test('buildAiPlaylistPrompt embeds new-playlist metadata and omits title/description suggestion when both are provided', () => {
  const prompt = buildAiPlaylistPrompt(
    blankContext({
      mode: 'new',
      playlistName: '90s Late Night Drive',
      playlistDescription: 'Atmospheric alt-rock and trip-hop FM staples',
    })
  );

  assert.match(prompt, /## Current Playlist Context \(from YTM-Deck\)/);
  assert.match(prompt, /New playlist titled "90s Late Night Drive"/);
  assert.match(prompt, /Atmospheric alt-rock and trip-hop FM staples/);
  assert.equal(prompt.includes('**Playlist title'), false);
  assert.equal(prompt.includes('## Start Here'), false);
});

test('buildAiPlaylistPrompt embeds append target and omits title/description suggestions', () => {
  const prompt = buildAiPlaylistPrompt(
    blankContext({
      mode: 'append',
      playlistName: 'Ignored New Name',
      playlistDescription: 'Ignored New Description',
      appendPlaylistTitle: 'Classic 80s FM',
      appendPlaylistItemCount: 42,
    })
  );

  assert.match(prompt, /Appending to existing playlist "Classic 80s FM" \(42 existing tracks on YouTube\)/);
  assert.equal(prompt.includes('Ignored New Name'), false);
  assert.equal(prompt.includes('Ignored New Description'), false);
  assert.equal(prompt.includes('**Playlist title'), false);
});

test('extractExistingTracks strips comments/prefixes, deduplicates case-insensitively, and embeds in prompt', () => {
  const rawLines = [
    '# Comment line',
    '// Another comment',
    '',
    '1. Daft Punk - Instant Crush : 2010s, dance',
    '2) Fleetwood Mac - Dreams',
    '- Blink-182 - All the Small Things',
    '• daft punk - instant crush',
    '* Radiohead - Weird Fishes/Arpeggi',
  ].join('\n');

  const extracted = extractExistingTracks(rawLines);
  assert.deepEqual(extracted, [
    'Daft Punk - Instant Crush : 2010s, dance',
    'Fleetwood Mac - Dreams',
    'Blink-182 - All the Small Things',
    'Radiohead - Weird Fishes/Arpeggi',
  ]);

  const prompt = buildAiPlaylistPrompt(blankContext({ rawLines }));
  assert.match(prompt, /Tracks already in editor \(4\)/);
  assert.match(prompt, /Fleetwood Mac - Dreams/);
});

test('includeContext: false omits form context while summarizeAiPromptContext still detects it', () => {
  const ctx = blankContext({
    mode: 'new',
    playlistName: 'Indie Morning',
    rawLines: 'Phoenix - 1901\n',
    includeContext: false,
  });

  const summary = summarizeAiPromptContext(ctx);
  assert.equal(summary.hasContext, true);
  assert.equal(summary.existingTrackCount, 1);
  assert.equal(summary.label, 'New: "Indie Morning" · 1 existing track');

  const prompt = buildAiPlaylistPrompt(ctx);
  assert.match(prompt, /## Start Here/);
  assert.match(prompt, /tailor 2–3 of those starter examples/);
  assert.match(prompt, /\*\*Playlist title & description:\*\*/);
  assert.equal(prompt.includes('Indie Morning'), false);
  assert.equal(prompt.includes('Phoenix - 1901'), false);
});

test('Christmas prompt rule stays compact Jan–Aug and expands Sep–Dec for both brands', () => {
  assert.equal(isChristmasSeason(new Date(2026, 0, 15)), false);
  assert.equal(isChristmasSeason(new Date(2026, 7, 31)), false);
  assert.equal(isChristmasSeason(new Date(2026, 8, 1)), true);
  assert.equal(isChristmasSeason(new Date(2026, 11, 25)), true);

  for (const brand of ['ytm-deck', 'poordooytify'] as const) {
    const offSeason = buildAiPlaylistPrompt(
      blankContext({ brand, now: new Date(2026, 4, 15) })
    );
    assert.match(
      offSeason,
      /\*\*Christmas \/ Holiday:\*\* `Artist - Title : Christmas` \(International\/any language\) or `Artist - Title : OPM, Christmas` \(OPM\) — overrides decade, language, Regional, and Worship\./
    );
    assert.equal(offSeason.includes('Mariah Carey'), false);
    assert.equal(offSeason.includes('Jose Mari Chan'), false);
    assert.equal(offSeason.includes('Star ng Pasko'), false);

    const inSeason = buildAiPlaylistPrompt(
      blankContext({ brand, now: new Date(2026, 8, 1) })
    );
    assert.match(inSeason, /Christmas \/ Holiday \(International & OPM\)/);
    assert.match(inSeason, /Mariah Carey - All I Want for Christmas Is You : Christmas/);
    assert.match(inSeason, /Jose Mari Chan - Christmas in Our Hearts : OPM, Christmas/);
    assert.match(inSeason, /Star ng Pasko/);
  }
});
