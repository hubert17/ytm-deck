(function () {
  try {
    var search = typeof window !== 'undefined' ? window.location.search : '';
    var qs = new URLSearchParams(search);
    var isPlugin = (qs.get('client') || '').trim().toLowerCase() === 'poordooytify';
    var urlTheme = (qs.get('theme') || '').trim().toLowerCase();
    var pref;
    if (isPlugin && (urlTheme === 'light' || urlTheme === 'dark')) {
      pref = urlTheme;
    } else {
      var stored = localStorage.getItem('ytmdeck_theme');
      pref = stored === 'light' || stored === 'dark' ? stored : 'system';
    }

    var systemDark =
      typeof window !== 'undefined' &&
      window.matchMedia &&
      window.matchMedia('(prefers-color-scheme: dark)').matches;
    var isDark = pref === 'dark' || (pref === 'system' && systemDark);

    if (isPlugin) {
      document.documentElement.classList.add('client-poordooytify');
      document.title = 'Playlist Builder';
      var accentRaw = (qs.get('accent') || '').trim();
      var hexMatch = accentRaw.match(/^#?([0-9a-fA-F]{6})$/);
      if (hexMatch) {
        var hex = '#' + hexMatch[1].toLowerCase();
        document.documentElement.style.setProperty('--primary', hex);
        document.documentElement.style.setProperty('--primary-hover', hex);
      }
    }

    var colorSchemeMeta = document.querySelector('meta[name="color-scheme"]');
    if (colorSchemeMeta) {
      colorSchemeMeta.setAttribute('content', pref === 'system' ? 'light dark' : pref);
    }

    var themeColorMeta = document.querySelector('meta[name="theme-color"]');
    if (themeColorMeta) {
      if (isPlugin) {
        themeColorMeta.setAttribute('content', isDark ? '#0c0f0d' : '#16a34a');
      } else {
        themeColorMeta.setAttribute('content', isDark ? '#0b0d11' : '#e11d48');
      }
    }

    document.documentElement.classList.toggle('dark', isDark);
    document.documentElement.classList.toggle('light', pref === 'light');
  } catch (e) {
    // Ignore storage or DOM errors during early theme init
  }
})();
