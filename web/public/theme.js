/*
 * Applies the stored theme before the first paint, so a light-theme user never
 * sees the dark ground flash. Keep the key and the colors in step with
 * src/theme/theme.ts.
 */
try {
  if (localStorage.getItem('saffron.theme') === 'light') {
    document.documentElement.dataset.theme = 'light'
    document.querySelector('meta[name="color-scheme"]').setAttribute('content', 'light')
    document.querySelector('meta[name="theme-color"]').setAttribute('content', '#f1e8da')
  }
} catch {
  // Storage can be blocked; the default theme then stands.
}
