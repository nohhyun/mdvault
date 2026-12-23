import { defineConfig } from "vitest/config";

export default defineConfig({
  // The window runs in the WebKit of macOS 14 or later.
  build: { target: "safari17", modulePreload: { polyfill: false }, assetsInlineLimit: 0 },
  plugins: [{
    // KaTeX has every font in three formats. WebKit needs only this one.
    name: "woff2-only",
    enforce: "pre",
    transform: (css, id) => id.endsWith("/katex.min.css") ? css.replace(/,url\([^)]*\) format\("(woff|truetype)"\)/g, "") : undefined,
  }],
  server: { port: 1420, strictPort: true, host: "127.0.0.1" },
  test: { environment: "happy-dom", include: ["test/**/*.test.ts"], css: true },
});
