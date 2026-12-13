import test from 'node:test';
import assert from 'node:assert/strict';
import {
  CATEGORY_OPTION_GROUPS,
  detectCategoryFromScript,
  formatCategoryLabel,
  normalizeCanonicalCategory,
  parseInlineCategorySuffix,
  resolveEffectiveCategory,
} from '../src/utils/categories.ts';

test('CATEGORY_OPTION_GROUPS covers 61 canonical directories with Worship, OPM/Regional, and frcalt', () => {
  const allValues = CATEGORY_OPTION_GROUPS.flatMap((g) => g.options.map((o) => o.value));
  assert.equal(allValues.length, 61);
  assert.ok(allValues.includes('1960s/Platinum_slow'));
  assert.ok(allValues.includes('1980s/Silver_dance'));
  assert.ok(allValues.includes('1990s/Bronze_frcalt'));
  assert.ok(allValues.includes('OPM/1980s/Silver_slow'));
  assert.ok(allValues.includes('OPM/2020s/Chrome_frcalt'));
  assert.ok(allValues.includes('OPM/Regional'));
  assert.ok(allValues.includes('Japanese'));
  assert.ok(allValues.includes('Mandarin'));
  assert.ok(allValues.includes('Worship'));
  assert.ok(allValues.includes('Uncategorized'));
  assert.equal(allValues.some((v) => v.includes('frc_alt')), false);
});

test('parseInlineCategorySuffix mirrors Rust parser and preserves colons in titles', () => {
  assert.deepEqual(parseInlineCategorySuffix('James Ingram - Just Once : 1980s, slow'), {
    trackText: 'James Ingram - Just Once',
    category: '1980s/Silver_slow',
  });
  assert.deepEqual(
    parseInlineCategorySuffix("Ric Segreto - Don't Know What To Do : OPM, 1980s, slow"),
    {
      trackText: "Ric Segreto - Don't Know What To Do",
      category: 'OPM/1980s/Silver_slow',
    }
  );
  assert.deepEqual(parseInlineCategorySuffix('Nirvana - Come As You Are : 90s, alternative'), {
    trackText: 'Nirvana - Come As You Are',
    category: '1990s/Bronze_frcalt',
  });
  assert.deepEqual(parseInlineCategorySuffix('YOASOBI - Idol : Japanese'), {
    trackText: 'YOASOBI - Idol',
    category: 'Japanese',
  });
  assert.deepEqual(parseInlineCategorySuffix('Missing Filemon - Sinesine : OPM, Regional'), {
    trackText: 'Missing Filemon - Sinesine',
    category: 'OPM/Regional',
  });
  assert.deepEqual(parseInlineCategorySuffix('Missing Filemon - Sinesine : OPM/Regional'), {
    trackText: 'Missing Filemon - Sinesine',
    category: 'OPM/Regional',
  });
  assert.deepEqual(parseInlineCategorySuffix('Kurt Fick - Hahahahasula : Vispop'), {
    trackText: 'Kurt Fick - Hahahahasula',
    category: 'OPM/Regional',
  });
  assert.deepEqual(parseInlineCategorySuffix('Phylum - Wanted Pangga : Bisrock'), {
    trackText: 'Phylum - Wanted Pangga',
    category: 'OPM/Regional',
  });
  assert.deepEqual(parseInlineCategorySuffix('Artist - Song: Regional'), {
    trackText: 'Artist - Song: Regional',
    category: null,
  });
  assert.deepEqual(parseInlineCategorySuffix('NewJeans - Super Shy : K-pop, 2020s, upbeat'), {
    trackText: 'NewJeans - Super Shy',
    category: '2020s/Chrome_upbeat',
  });
  assert.deepEqual(parseInlineCategorySuffix('PSY - Gangnam Style : Korean, 2010s, dance'), {
    trackText: 'PSY - Gangnam Style',
    category: '2010s/Steel_dance',
  });
  assert.deepEqual(parseInlineCategorySuffix('IU - Through the Night : Korean'), {
    trackText: 'IU - Through the Night',
    category: 'Uncategorized',
  });
  assert.deepEqual(parseInlineCategorySuffix('Paul Kim - Every Day, Every Moment : K-ballad'), {
    trackText: 'Paul Kim - Every Day, Every Moment',
    category: 'Uncategorized',
  });
  assert.deepEqual(parseInlineCategorySuffix('Artist - Title : K-pop, 2020s'), {
    trackText: 'Artist - Title : K-pop, 2020s',
    category: null,
  });
  assert.deepEqual(parseInlineCategorySuffix('Artist - Title : Japanese, K-pop'), {
    trackText: 'Artist - Title : Japanese, K-pop',
    category: null,
  });
  assert.deepEqual(
    parseInlineCategorySuffix('Hillsong UNITED - Oceans (Where Feet May Fail) : Worship'),
    {
      trackText: 'Hillsong UNITED - Oceans (Where Feet May Fail)',
      category: 'Worship',
    }
  );
  assert.deepEqual(parseInlineCategorySuffix('Victory Worship - Lilim : OPM, Worship'), {
    trackText: 'Victory Worship - Lilim',
    category: 'Worship',
  });
  assert.deepEqual(parseInlineCategorySuffix('CAIN - Egypt : Gospel'), {
    trackText: 'CAIN - Egypt',
    category: 'Worship',
  });
  assert.deepEqual(parseInlineCategorySuffix('Chris Tomlin - How Great Is Our God : CCM'), {
    trackText: 'Chris Tomlin - How Great Is Our God',
    category: 'Worship',
  });
  assert.deepEqual(parseInlineCategorySuffix('Artist - Title : Japanese, Worship'), {
    trackText: 'Artist - Title : Japanese, Worship',
    category: null,
  });
  assert.deepEqual(parseInlineCategorySuffix('Artist - Song: Part 2'), {
    trackText: 'Artist - Song: Part 2',
    category: null,
  });
});

test('detectCategoryFromScript and resolveEffectiveCategory follow expected precedence', () => {
  assert.equal(detectCategoryFromScript('Yoasobi', 'アイドル'), 'Japanese');
  assert.equal(detectCategoryFromScript('周杰倫', '夜曲'), 'Mandarin');
  assert.equal(detectCategoryFromScript('BTS', 'Dynamite 한국어'), 'Uncategorized');
  assert.equal(detectCategoryFromScript('Daft Punk', 'Instant Crush'), 'Uncategorized');

  assert.equal(
    resolveEffectiveCategory('1980s/Silver_slow', 'OPM/1990s/Bronze_slow', 'Yoasobi', 'アイドル'),
    '1980s/Silver_slow'
  );
  assert.equal(
    resolveEffectiveCategory(null, 'OPM/1990s/Bronze_slow', 'Yoasobi', 'アイドル'),
    'OPM/1990s/Bronze_slow'
  );
  assert.equal(resolveEffectiveCategory(null, null, 'Yoasobi', 'アイドル'), 'Japanese');
});

test('formatCategoryLabel and normalizeCanonicalCategory format cleanly', () => {
  assert.equal(normalizeCanonicalCategory('opm/1980s/silver_frcalt'), 'OPM/1980s/Silver_frcalt');
  assert.equal(normalizeCanonicalCategory('opm/regional'), 'OPM/Regional');
  assert.equal(normalizeCanonicalCategory('worship'), 'Worship');
  assert.equal(normalizeCanonicalCategory('../etc'), null);
  assert.equal(formatCategoryLabel('1980s/Silver_slow'), '1980s · Silver Slow');
  assert.equal(formatCategoryLabel('OPM/1990s/Bronze_frcalt'), 'OPM 1990s · Bronze FRC/Alt');
  assert.equal(formatCategoryLabel('OPM/Regional'), 'OPM · Regional');
  assert.equal(formatCategoryLabel('Worship'), 'Worship');
  assert.equal(formatCategoryLabel('Japanese'), 'Japanese');
});
