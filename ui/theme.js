// Paint the loading screen in the right colors before anything else loads.
// The app passes ?theme=dark|light; the preview falls back to the system setting.
(function () {
  var t = new URLSearchParams(location.search).get('theme');
  var dark = t ? t === 'dark' : window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.body.className = dark ? 'theme-dark' : 'theme-light';
})();
