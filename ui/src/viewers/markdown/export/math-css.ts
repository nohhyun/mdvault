import css from "katex/dist/katex.min.css?raw";

const FONTS = "/node_modules/katex/dist/";
const fonts = import.meta.glob<string>("/node_modules/katex/dist/fonts/*.woff2", { query: "?inline", import: "default", eager: true });

/** KaTeX's styles, with its fonts inside. A long formula can be scrolled. */
export default css.trim().replace(/src:url\((fonts\/[\w-]+\.woff2)\)[^;}]*/g, (_, font) => `src:url(${fonts[FONTS + font]}) format("woff2")`)
  + "\n.katex-display { overflow-x: auto; overflow-y: hidden; }";
