import { describe } from "../../api";
import type { Doc } from "../../documents";
import { debounce, h } from "../../dom";
import { type AppContext, parseLocation, title } from "../../workbench";
import { diagrams } from "./diagrams";
import { highlight } from "./highlight";
import { typeset } from "./math";

/** The rendered note. The HTML comes from the core, already sanitized. */
export class Preview {
  /** The reader scrolled or followed a link within the note. */
  onScroll: () => void = () => {};
  /** The content was replaced. */
  onRendered: () => void = () => {};
  readonly body = h("article");
  #turn = 0;
  #visible = false;
  #stale = true;
  #quietUntil = 0;
  /** A place to go once the note has been rendered. */
  #wanted: number | null = null;
  #later = debounce(150, () => void this.#render());
  #dark = matchMedia("(prefers-color-scheme: dark)");
  #recolor = () => this.update();

  constructor(private el: HTMLElement, private doc: Doc, private ctx: AppContext) {
    el.append(this.body);
    el.addEventListener("click", (e) => void this.#click(e));
    el.addEventListener("auxclick", (e) => e.preventDefault());
    // Diagrams have fixed colors.
    this.#dark.addEventListener("change", this.#recolor);
    el.addEventListener("scroll", () => {
      if (performance.now() > this.#quietUntil) this.onScroll();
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

  async #render(): Promise<void> {
    if (!this.#visible) return;
    const text = this.doc.text;
    const turn = ++this.#turn;
    this.#stale = false;
    try {
      const html = await this.ctx.api.render(this.doc.path, text);
      if (turn !== this.#turn) return;
      const line = this.topLine();
      const current = () => turn === this.#turn;
      this.body.innerHTML = html;
      const change = (replace: () => void) => {
        this.#steadily(replace);
        this.onRendered();
      };
      void typeset(this.body, current, change);
      void diagrams(this.body, current, change);
      // Not the same distance from the top: what isn't drawn yet has another height.
      this.scrollTo(this.#wanted ?? line);
      this.#wanted = null;
      this.onRendered();
      void highlight(this.body, current, () => this.onRendered());
    } catch (e) {
      this.body.replaceChildren(h("p.empty", {}, describe(e)));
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
      } else if (link.classList.contains("removed") && path) {
        await this.#add(path, newTab);
      } else if (path) {
        await workbench.openFile({ path, at: parseLocation(at), newTab });
      } else if (at) {
        const line = await api.headingLine(this.doc.path, at);
        if (line !== null) {
          this.scrollTo(line);
          this.onScroll();
        }
      } else {
        const href = link.getAttribute("href") ?? "";
        // Footnotes. Ids from notes carry a prefix.
        if (href.startsWith("#")) this.body.querySelector(`#${CSS.escape(`md-${href.slice(1)}`)}`)?.scrollIntoView();
        else if (/^(https?|mailto):/i.test(href)) await api.openExternal(href);
      }
    } catch (e) {
      workbench.notice(describe(e), { bad: true });
    }
  }

  /** Offers to add what a link leads to back to the vault. */
  async #add(path: string, newTab: boolean): Promise<void> {
    const { api, workbench } = this.ctx;
    const answer = await workbench.ask({
      title: `“${title(path)}” isn't part of this vault`,
      body: [path],
      buttons: [{ id: "cancel", label: "Cancel" }, { id: "ok", label: "Add to Vault", primary: true }],
    });
    if (answer?.button !== "ok") return;
    await api.setInVault(path, true);
    await workbench.refreshTree();
    await workbench.openFile({ path, newTab });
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

  /** Where each block starts, and the last one ends, on the page and in the source. */
  *#places(top: number): Generator<{ line: number; y: number }> {
    for (const block of this.body.querySelectorAll<HTMLElement>("[data-line]")) {
      yield { line: Number(block.dataset.line), y: block.getBoundingClientRect().top - top };
    }
    const end = this.body.lastElementChild;
    if (end) yield { line: this.doc.text.split("\n").length + 1, y: end.getBoundingClientRect().bottom - top };
  }

  topLine(): number {
    const top = this.el.getBoundingClientRect().top;
    let before = { line: 1, y: this.body.getBoundingClientRect().top - top };
    for (const here of this.#places(top)) {
      if (here.y > 0) {
        const part = here.y > before.y ? -before.y / (here.y - before.y) : 0;
        return before.line + Math.max(0, part) * (here.line - before.line);
      }
      before = here;
    }
    return before.line;
  }

  scrollTo(line: number): void {
    if (this.#stale || this.body.childElementCount === 0) this.#wanted = line;
    if (line <= 1) return this.#quietly(() => (this.el.scrollTop = 0));
    const top = this.el.getBoundingClientRect().top - this.el.scrollTop;
    let before = { line: 1, y: 0 };
    let after: typeof before | null = null;
    for (const here of this.#places(top)) {
      if (here.line > line) {
        after = here;
        break;
      }
      before = here;
    }
    const part = after && after.line > before.line ? (line - before.line) / (after.line - before.line) : 0;
    this.#quietly(() => (this.el.scrollTop = before.y + part * ((after?.y ?? before.y) - before.y)));
  }

  /** Changes the content without moving what's in view, even if something above it grows. */
  #steadily(change: () => void): void {
    const top = this.el.getBoundingClientRect().top;
    // Rows too, because a table is a single block.
    const blocks = [...this.body.querySelectorAll("[data-line], tr")];
    const first = blocks.find((block) => block.getBoundingClientRect().top >= top) ?? blocks.at(-1);
    const before = first?.getBoundingClientRect().top ?? 0;
    change();
    const moved = (first?.getBoundingClientRect().top ?? 0) - before;
    if (moved !== 0) this.#quietly(() => (this.el.scrollTop += moved));
  }

  #quietly(scroll: () => void): void {
    this.#quietUntil = performance.now() + 150;
    scroll();
  }

  focus(): void {
    this.el.focus({ preventScroll: true });
  }

  destroy(): void {
    this.#turn++;
    this.#later.cancel();
    this.#dark.removeEventListener("change", this.#recolor);
  }
}
