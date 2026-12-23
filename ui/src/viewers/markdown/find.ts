import { h } from "../../dom";

const BLOCKS = "p, li, td, th, pre, h1, h2, h3, h4, h5, h6, blockquote, div, text";
const MOST = 5000;

/** Finds text in the formatted note. Matches are painted without touching its HTML. */
export class FindBar {
  #input = h("input", { type: "text", placeholder: "Find", "aria-label": "Find in note" });
  #count = h("span.hint");
  readonly el = h("div.find", { hidden: true }, this.#input, this.#count,
    h("button", { title: "Previous (⇧↩)", "aria-label": "Previous match", onclick: () => this.#step(-1) }, "‹"),
    h("button", { title: "Next (↩)", "aria-label": "Next match", onclick: () => this.#step(1) }, "›"),
    h("button", { title: "Close (esc)", "aria-label": "Close find", onclick: () => this.#leave() }, "×"));
  #ranges: Range[] = [];
  #at = 0;

  constructor(private body: HTMLElement, private closed: () => void) {
    this.#input.addEventListener("input", () => {
      this.#at = 0;
      this.refresh();
      this.#reveal();
    });
    this.el.addEventListener("keydown", (e) => {
      if (e.isComposing) return;
      if (e.key === "Escape") this.#leave();
      else if (e.key === "Enter" && e.target === this.#input) this.#step(e.shiftKey ? -1 : 1);
      else return;
      e.preventDefault();
    });
  }

  open(): void {
    this.el.hidden = false;
    this.#input.focus();
    this.#input.select();
    this.refresh();
  }

  close(): void {
    this.el.hidden = true;
    this.#ranges = [];
    this.#paint();
  }

  #leave(): void {
    this.close();
    this.closed();
  }

  /** Searches again, as after the note was rendered anew. */
  refresh(): void {
    if (this.el.hidden) return;
    this.#ranges = findText(this.body, this.#input.value);
    this.#at = Math.min(this.#at, Math.max(0, this.#ranges.length - 1));
    this.#paint();
  }

  #step(by: number): void {
    const { length } = this.#ranges;
    if (length === 0) return;
    this.#at = (this.#at + by + length) % length;
    this.#paint();
    this.#reveal();
  }

  #reveal(): void {
    this.#ranges[this.#at]?.startContainer.parentElement?.scrollIntoView({ block: "center" });
  }

  #paint(): void {
    const { length } = this.#ranges;
    this.#count.textContent = length > 0 ? `${this.#at + 1} of ${length}` : this.#input.value ? "None" : "";
    // Missing before macOS 14.2. Stepping through matches still works there.
    if (typeof CSS === "undefined" || !CSS.highlights) return;
    CSS.highlights.set("found", new Highlight(...this.#ranges));
    const current = new Highlight(...this.#ranges.slice(this.#at, this.#at + 1));
    current.priority = 1;
    CSS.highlights.set("found-current", current);
  }
}

/** Matches may span bold text or links, but not two paragraphs. */
export function findText(root: HTMLElement, query: string): Range[] {
  if (!query) return [];
  const nodes: { node: Text; start: number }[] = [];
  let text = "";
  let block: Element | null | undefined;
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    // Descriptions in diagrams aren't shown.
    if (node.parentElement?.matches("title, desc")) continue;
    const here = node.parentElement?.closest(BLOCKS);
    if (here !== block) text += "\0";
    block = here;
    nodes.push({ node, start: text.length });
    text += node.data;
  }
  // A line break in the source is a space on the page.
  const pattern = query.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&").replace(/\s+/g, "\\s+");
  const ranges: Range[] = [];
  let i = 0;
  for (const match of text.matchAll(new RegExp(pattern, "giu"))) {
    const end = match.index + match[0].length;
    while (i + 1 < nodes.length && nodes[i + 1]!.start <= match.index) i++;
    let last = i;
    while (last + 1 < nodes.length && nodes[last + 1]!.start < end) last++;
    const range = document.createRange();
    range.setStart(nodes[i]!.node, match.index - nodes[i]!.start);
    range.setEnd(nodes[last]!.node, end - nodes[last]!.start);
    ranges.push(range);
    if (ranges.length === MOST) break;
  }
  return ranges;
}
