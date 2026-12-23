import type { KatexOptions } from "katex";

/** Formulas come from the note, so they get no links, no HTML, and no endless macros or sizes. */
const OPTIONS: KatexOptions = { output: "html", trust: false, strict: "ignore", maxExpand: 1000, maxSize: 50 };

/** Without trust, KaTeX leaves out what these hold, and doesn't call it an error. */
const REFUSED = ["\\href", "\\url", "\\includegraphics", "\\htmlClass", "\\htmlId", "\\htmlStyle", "\\htmlData"];
/** New for each formula, because a formula can change them. */
const macros = () => Object.fromEntries(REFUSED.map((command) => [command, () => {
  throw new Error(`${command} isn't allowed`);
}]));

let katex: typeof import("katex").default | undefined;

/**
 * Typesets the formulas, all inside one `change`, so that the caller can hold the page still. KaTeX is
 * loaded when a note first has one. A formula with a mistake keeps its source, with the reason in
 * `data-problem`. Stops when no longer `wanted`.
 */
export async function typeset(root: HTMLElement, wanted: () => boolean, change: (replace: () => void) => void): Promise<void> {
  const formulas = [...root.querySelectorAll<HTMLElement>(".math-inline, .math-display")];
  if (formulas.length === 0) return;
  // Without waiting once it's there, so that formulas appear together with the text.
  if (!katex) {
    const [loaded] = await Promise.all([import("katex"), import("katex/dist/katex.min.css")]);
    // Otherwise formulas would change size once more on screen, and could be missing on paper.
    await Promise.allSettled([...document.fonts].filter((font) => font.family.includes("KaTeX")).map((font) => font.load()));
    katex = loaded.default;
  }
  if (wanted()) change(() => formulas.forEach(show));
}

/** In a form that Word's formulas can be made from. */
export function toMathml(tex: string, displayMode: boolean): Element {
  const el = document.createElement("div");
  katex!.render(tex, el, { ...OPTIONS, output: "mathml", displayMode });
  return el.querySelector("semantics")!.firstElementChild!;
}

function show(el: HTMLElement): void {
  const tex = el.textContent ?? "";
  const displayMode = el.classList.contains("math-display");
  const written = displayMode ? `$$${tex}$$` : `$${tex}$`;
  // For exports that can't use the result.
  el.dataset.source = written;
  try {
    katex!.render(tex, el, { ...OPTIONS, macros: macros(), displayMode });
    el.setAttribute("role", "math");
    el.setAttribute("aria-label", tex);
  } catch (e) {
    el.textContent = written;
    el.dataset.problem = (e as Error).message.replace("KaTeX parse error: ", "");
  }
}
