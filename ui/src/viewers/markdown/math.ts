import type { KatexOptions } from "katex";

/** Formulas come from the note, so they get no links, no HTML, and no endless macros or sizes. */
const OPTIONS: KatexOptions = { output: "html", trust: false, strict: "ignore", maxExpand: 1000, maxSize: 50 };

/** Typesets the formulas, all at once. KaTeX is loaded when a note first has one. Stops when no longer `wanted`. */
export async function typeset(root: HTMLElement, wanted: () => boolean, changed: () => void): Promise<void> {
  const formulas = [...root.querySelectorAll<HTMLElement>(".math-inline, .math-display")];
  if (formulas.length === 0) return;
  const [{ default: katex }] = await Promise.all([import("katex"), import("katex/dist/katex.min.css")]);
  // Otherwise formulas would change size once more on screen, and could be missing on paper.
  await Promise.allSettled([...document.fonts].filter((font) => font.family.includes("KaTeX")).map((font) => font.load()));
  if (!wanted()) return;
  for (const el of formulas) {
    const tex = el.textContent ?? "";
    const displayMode = el.classList.contains("math-display");
    const written = displayMode ? `$$${tex}$$` : `$${tex}$`;
    // For exports that can't use the result.
    el.dataset.source = written;
    try {
      katex.render(tex, el, { ...OPTIONS, displayMode });
      el.setAttribute("role", "math");
      el.setAttribute("aria-label", tex);
    } catch (e) {
      el.textContent = written;
      el.dataset.problem = (e as Error).message.replace("KaTeX parse error: ", "");
    }
  }
  changed();
}
