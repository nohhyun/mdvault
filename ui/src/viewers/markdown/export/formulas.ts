import type { ExportFormat } from "../../../api";
import { toMathml } from "../math";
import { toLatexMath } from "./latex-math";
import { clean } from "./model";
import { toWordMath } from "./word-math";

/** Leaves out the numbers of equations. `\\` is matched too, so that what follows it isn't taken for a command. */
const withoutNumbers = (tex: string) => tex.replace(
  /\\(?:(begin|end)\s*\{(?:(align|gather)|equation\*?)\}|(?:nonumber|notag)(?![a-zA-Z])|[^])/g,
  (all, side?: string, name?: string) => (name ? `\\${side}{${name}*}` : side ? (side === "begin" ? "{" : "}") : /^\\no/.test(all) ? " " : all),
);

/** Translates the typeset formulas. One that can't be is kept as source, with the reason in `data-problem`. */
export function convertFormulas(note: HTMLElement, format: ExportFormat): void {
  for (const el of note.querySelectorAll<HTMLElement>(".math[data-source]:not([data-problem])")) {
    const display = el.classList.contains("math-display");
    const tex = withoutNumbers(el.dataset.source!.slice(display ? 2 : 1, display ? -2 : -1));
    try {
      if (clean(tex) !== tex) throw new Error("a character that no file can have");
      el.dataset.converted = format === "word" ? toWordMath(toMathml(tex, display)) : toLatexMath(tex);
    } catch (e) {
      const source = el.dataset.source!.replace(/\s+/g, " ");
      const short = source.length > 40 ? `${source.slice(0, 40)}…` : source;
      el.dataset.problem = `${short} can't be written for ${format === "word" ? "Word" : "LaTeX"} (${(e as Error).message})`;
    }
  }
}
