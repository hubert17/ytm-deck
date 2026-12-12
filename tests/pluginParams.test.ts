import test from 'node:test';
import assert from 'node:assert/strict';
import {
  formatOwnerPlaylistTitle,
  parsePluginParams,
  stripOwnerSuffix,
  stripTokenFromSearch,
} from '../src/utils/pluginParams.ts';
import { buildAiPlaylistPrompt, type AiPromptContext } from '../src/utils/aiPrompt.ts';

function blankContext(overrides: Partial<AiPromptContext> = {}): AiPromptContext {
  return {
    mode: 'new',
    playlistName: '',
    playlistDescription: '',
    appendPlaylistTitle: '',
    appendPlaylistItemCount: 0,
    rawLines: '',
    includeContext: true,
    ...overrides,
  };
}

test('parsePluginParams parses client case-insensitively, sanitizes username, validates theme and accent', () => {
  const parsed = parsePluginParams(
    '?client=Poordooytify&username=@@hubert/17..test&theme=DARK&accent=22C57E&token=sec123'
  );
  assert.equal(parsed.isPlugin, true);
  assert.equal(parsed.username, 'hubert_17_test');
  assert.equal(parsed.theme, 'dark');
  assert.equal(parsed.accent, '#22c57e');
  assert.equal(parsed.token, 'sec123');

  const defaults = parsePluginParams('?client=poordooytify&accent=invalid&theme=sepia');
  assert.equal(defaults.isPlugin, true);
  assert.equal(defaults.username, null);
  assert.equal(defaults.theme, null);
  assert.equal(defaults.accent, '#22c57e');
  assert.equal(defaults.token, null);

  const web = parsePluginParams('?username=hubert17&theme=dark');
  assert.equal(web.isPlugin, false);
  assert.equal(web.accent, null);
});

test('stripTokenFromSearch removes token while preserving remaining query params', () => {
  assert.equal(
    stripTokenFromSearch('?client=poordooytify&username=hubert17&token=secret&theme=dark'),
    '?client=poordooytify&username=hubert17&theme=dark'
  );
  assert.equal(stripTokenFromSearch('?token=secret'), '');
  assert.equal(stripTokenFromSearch('?client=poordooytify'), '?client=poordooytify');
});

test('formatOwnerPlaylistTitle suffixes username idempotently', () => {
  assert.equal(
    formatOwnerPlaylistTitle('Late Night Mix', 'hubert17'),
    'Late Night Mix (@hubert17)'
  );
  assert.equal(
    formatOwnerPlaylistTitle('Late Night Mix (@HUBERT17)', 'hubert17'),
    'Late Night Mix (@HUBERT17)'
  );
  assert.equal(
    formatOwnerPlaylistTitle('Late Night Mix', '@hubert17'),
    'Late Night Mix (@hubert17)'
  );
  assert.equal(formatOwnerPlaylistTitle('Late Night Mix', null), 'Late Night Mix');
  assert.equal(formatOwnerPlaylistTitle('   ', 'hubert17'), 'Playlist (@hubert17)');
});

test('stripOwnerSuffix removes trailing (@username) case-insensitively', () => {
  assert.equal(
    stripOwnerSuffix('Late Night Mix (@hubert17)', 'hubert17'),
    'Late Night Mix'
  );
  assert.equal(
    stripOwnerSuffix('Late Night Mix (@HUBERT17)', '@hubert17'),
    'Late Night Mix'
  );
  assert.equal(
    stripOwnerSuffix('Late Night Mix', 'hubert17'),
    'Late Night Mix'
  );
  assert.equal(
    stripOwnerSuffix('Late Night Mix (@hubert17)', null),
    'Late Night Mix (@hubert17)'
  );
});

test('buildAiPlaylistPrompt white-labels completely when brand is poordooytify', () => {
  const blank = buildAiPlaylistPrompt(blankContext({ brand: 'poordooytify' }));
  assert.match(blank, /Poordooytify/);
  assert.match(blank, /Artist repeat policy \(soft max 3\)/);
  assert.match(blank, /Personalize your examples naturally/);
  assert.match(blank, /tailor 2–3 of those starter examples/);
  assert.match(blank, /Do NOT output a playlist description/);
  assert.match(blank, /32 characters max/);
  assert.doesNotMatch(blank, /ytm-deck/i);
  assert.doesNotMatch(blank, /youtube/i);

  const withContext = buildAiPlaylistPrompt(
    blankContext({
      brand: 'poordooytify',
      playlistName: '90s Road Trip',
      playlistDescription: 'Should not appear in poordooytify mode',
      rawLines: 'Daft Punk - Instant Crush\nRadiohead - Creep',
    })
  );
  assert.match(withContext, /90s Road Trip/);
  assert.match(withContext, /Do NOT output a playlist description/);
  assert.doesNotMatch(withContext, /Should not appear/);
  assert.doesNotMatch(withContext, /ytm-deck/i);
  assert.doesNotMatch(withContext, /youtube/i);
});
