import { LanguageDescription } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { classHighlighter, highlightCode } from "@lezer/highlight";
import { describe } from "../../api";
import type { Doc } from "../../documents";
import { debounce, h } from "../../dom";
import { type AppContext, parseLocation } from "../../workbench";

/** Longer notes are only rendered on request. */
const LIVE_LIMIT = 1_000_000;

/** The rendered note. The HTML comes from the core, already sanitized. */
export class Preview {
  onScroll: (line: number) => void = () => {};
  #body = h("article");
  #turn = 0;
  #visible = false;
  #stale = true;
  #quietUntil = 0;
  /** A place to go once the note has been rendered. */
  #wanted: number | null = null;
  #later = debounce(150, () => void this.#render());

  constructor(private el: HTMLElement, private doc: Doc, private ctx: AppContext) {
    el.append(this.#body);
    el.addEventListener("click", (e) => void this.#click(e));
    el.addEventListener("auxclick", (e) => e.preventDefault());
    el.addEventListener("scroll", () => {
      if (performance.now() > this.#quietUntil) this.onScroll(this.topLine());
    });
  }

  set visible(visible: boolean) {
    this.#visible = visible;
    if (visible && this.#stale) void this.#render();
  }

  update(): void {
    this.#stale = true;
    if (this.#visible) this.#later();
  }

  async #render(force = false): Promise<void> {
    if (!this.#visible) return;
    const text = this.doc.text;
    if (text.length > LIVE_LIMIT && !force) {
      const button = h("button", { onclick: () => void this.#render(true) }, "Update Preview");
      this.el.querySelector(".long")?.remove();
      this.el.prepend(h("p.long", {}, "This note is long, so its preview isn't live. ", button));
      return;
    }
    this.el.querySelector(".long")?.remove();
    const turn = ++this.#turn;
    this.#stale = false;
    try {
      const html = await this.ctx.api.render(this.doc.path, text);
      if (turn !== this.#turn) return;
      const top = this.el.scrollTop;
      this.#body.innerHTML = html;
      this.#quietly(() => (this.el.scrollTop = top));
      if (this.#wanted !== null) this.scrollTo(this.#wanted);
      this.#wanted = null;
      void this.#highlight(turn);
    } catch (e) {
      this.#body.replaceChildren(h("p.empty", {}, describe(e)));
    }
  }

  /** Colors code blocks, loading each language when it's first needed. */
  async #highlight(turn: number): Promise<void> {
    for (const code of this.#body.querySelectorAll<HTMLElement>("pre > code[class^=language-]")) {
      const name = code.className.replace(/^language-/, "").split(/\s/)[0]!;
      const language = LanguageDescription.matchLanguageName(languages, name);
      if (!language) continue;
      const support = await language.load().catch(() => null);
      if (turn !== this.#turn) return;
      if (!support) continue;
      const text = code.textContent ?? "";
      const out = document.createDocumentFragment();
      highlightCode(text, support.language.parser.parse(text), classHighlighter,
        (part, classes) => out.append(classes ? h("span", { className: classes }, part) : part),
        () => out.append("\n"));
      code.replaceChildren(out);
    }
  }

  async #click(e: MouseEvent): Promise<void> {
    const link = (e.target as Element).closest("a");
    if (!link) return;
    // Nothing here may navigate the window itself.
    e.preventDefault();
    const { api, workbench } = this.ctx;
    const { path, at } = link.dataset;
    const newTab = e.metaKey;
    try {
      if (link.classList.contains("unresolved") && path) {
        await this.#create(link, path, newTab);
      } else if (path) {
        await workbench.openFile({ path, at: parseLocation(at), newTab });
      } else if (at) {
        const line = await api.headingLine(this.doc.path, at);
        if (line !== null) this.scrollTo(line);
      } else {
        const href = link.getAttribute("href") ?? "";
        // Footnotes. Ids from notes carry a prefix.
        if (href.startsWith("#")) this.#body.querySelector(`#${CSS.escape(`md-${href.slice(1)}`)}`)?.scrollIntoView();
        else if (/^(https?|mailto):/i.test(href)) await api.openExternal(href);
      }
    } catch (e) {
      workbench.notice(describe(e), { bad: true });
    }
  }

  /** Creates the note an unresolved link asks for. */
  async #create(link: HTMLElement, target: string, newTab: boolean): Promise<void> {
    const { api, workbench } = this.ctx;
    const extension = /\.([a-z0-9]{1,5})$/i.exec(target)?.[1]?.toLowerCase();
    if (target.endsWith("/") || (extension && extension !== "md" && /[a-z]/.test(extension))) {
      workbench.notice(`“${target}” isn't in this vault.`, { bad: true });
      return;
    }
    const kind = link.dataset.kind === "wiki" ? "wiki" : "markdown";
    const path = await api.pathForLink(this.doc.path, target, kind);
    await api.createNote(path, "");
    await workbench.refreshTree();
    await workbench.openFile({ path, newTab });
  }

  #blocks(): HTMLElement[] {
    return [...this.#body.querySelectorAll<HTMLElement>("[data-line]")];
  }

  topLine(): number {
    const top = this.el.getBoundingClientRect().top;
    let before = { line: 1, y: this.#body.getBoundingClientRect().top - top };
    for (const block of this.#blocks()) {
      const here = { line: Number(block.dataset.line), y: block.getBoundingClientRect().top - top };
      if (here.y > 0) {
        const part = here.y > before.y ? -before.y / (here.y - before.y) : 0;
        return before.line + Math.max(0, part) * (here.line - before.line);
      }
      before = here;
    }
    return before.line;
  }

  scrollTo(line: number): void {
    if (this.#stale || this.#body.childElementCount === 0) this.#wanted = line;
    if (line <= 1) return this.#quietly(() => (this.el.scrollTop = 0));
    const top = this.el.getBoundingClientRect().top - this.el.scrollTop;
    let before = { line: 1, y: 0 };
    let after: typeof before | null = null;
    for (const block of this.#blocks()) {
      const here = { line: Number(block.dataset.line), y: block.getBoundingClientRect().top - top };
      if (here.line > line) {
        after = here;
        break;
      }
      before = here;
    }
    const part = after && after.line > before.line ? (line - before.line) / (after.line - before.line) : 0;
    this.#quietly(() => (this.el.scrollTop = before.y + part * ((after?.y ?? before.y) - before.y)));
  }

  #quietly(scroll: () => void): void {
    this.#quietUntil = performance.now() + 150;
    scroll();
  }

  destroy(): void {
    this.#turn++;
    this.#later.cancel();
  }
}
