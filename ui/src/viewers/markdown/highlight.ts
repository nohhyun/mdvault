import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { classHighlighter, highlightCode } from "@lezer/highlight";
import { h } from "../../dom";

/** Colors code blocks, loading each language when it's first needed. Stops when no longer `wanted`. */
export async function highlight(root: HTMLElement, wanted: () => boolean, changed: () => void): Promise<void> {
  for (const code of root.querySelectorAll<HTMLElement>("pre > code[class^=language-]")) {
    const name = code.className.replace(/^language-/, "").split(/\s/)[0]!;
    const language = LanguageDescription.matchLanguageName(languages, name);
    if (!language) continue;
    const support = await language.load().catch(() => null);
    if (!wanted()) return;
    if (!support) continue;
    const text = code.textContent ?? "";
    const out = document.createDocumentFragment();
    highlightCode(text, support.language.parser.parse(text), classHighlighter,
      (part, classes) => out.append(classes ? h("span", { className: classes }, part) : part),
      () => out.append("\n"));
    code.replaceChildren(out);
    changed();
  }
}
