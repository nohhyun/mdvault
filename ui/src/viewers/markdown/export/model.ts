import type { Picture, Pictures } from "./pictures";

/** A note as plain data, from which the LaTeX and Word files are written. */
export type Block =
  | { type: "heading"; level: number; content: Inline[] }
  | { type: "paragraph"; content: Inline[] }
  | { type: "list"; ordered: boolean; start: number; items: Item[] }
  | { type: "quote"; blocks: Block[] }
  | { type: "code"; lines: Colored[][] }
  /** `crowded`: too many words side by side for the usual size. */
  | { type: "table"; columns: Column[]; crowded: boolean; head: Inline[][]; rows: Inline[][][] }
  | { type: "rule" };

export interface Item {
  /** For a checklist. */
  checked?: boolean;
  blocks: Block[];
}

export type Align = "left" | "center" | "right";
export interface Column {
  align: Align;
  /** Part of the table's width. */
  width: number;
  /** Needs that exact width, because its entries may take several lines. */
  fixed: boolean;
}

export type Color = "keyword" | "string" | "number" | "type" | "comment";
export interface Colored {
  text: string;
  color?: Color;
}

export interface Style {
  bold?: boolean;
  italic?: boolean;
  code?: boolean;
  strike?: boolean;
  raised?: boolean;
  lowered?: boolean;
}

export type Inline =
  | ({ type: "text"; text: string } & Style)
  | { type: "break" }
  | { type: "link"; href: string; content: Inline[] }
  | { type: "picture"; picture: Picture; alt: string }
  /** `code` is written for the file it goes into. `display`: in a line of its own, if it's alone in a paragraph. */
  | { type: "formula"; code: string; display: boolean; source: string }
  | { type: "footnote"; blocks: Block[] };

export const COLORS: Record<Color, { classes: string[]; light: string; dark: string }> = {
  keyword: { classes: ["tok-keyword"], light: "8B3A8F", dark: "D59AD8" },
  string: { classes: ["tok-string", "tok-string2"], light: "2F7038", dark: "97CF9B" },
  number: { classes: ["tok-number", "tok-bool", "tok-atom"], light: "A5560B", dark: "E6B070" },
  type: { classes: ["tok-typeName", "tok-className", "tok-namespace"], light: "28609B", dark: "8FBCEC" },
  comment: { classes: ["tok-comment", "tok-meta"], light: "6F747C", dark: "8B9098" },
};

const BLOCKS = new Set(("ADDRESS ARTICLE ASIDE BLOCKQUOTE CENTER DD DETAILS DIV DL DT FIGCAPTION FIGURE FOOTER H1 H2 H3 H4 H5 H6 "
  + "HEADER HR LI MAIN NAV OL P PRE SECTION SUMMARY TABLE UL").split(" "));
const STYLES: Record<string, Style> = {
  STRONG: { bold: true }, B: { bold: true }, EM: { italic: true }, I: { italic: true }, CITE: { italic: true },
  CODE: { code: true }, KBD: { code: true }, SAMP: { code: true }, TT: { code: true },
  DEL: { strike: true }, S: { strike: true }, STRIKE: { strike: true }, SUP: { raised: true }, SUB: { lowered: true },
};

export function readNote(note: HTMLElement, pictures: Pictures): Block[] {
  return new Reader(note, pictures).blocks(note);
}

class Reader {
  /** Footnotes being read, in case one refers to itself. */
  #inside = new Set<Element>();

  constructor(private note: HTMLElement, private pictures: Pictures) {}

  blocks(parent: Node): Block[] {
    const out: Block[] = [];
    let loose: Inline[] = [];
    const flush = () => {
      const content = tidy(loose);
      if (content.length > 0) out.push({ type: "paragraph", content });
      loose = [];
    };
    for (const node of parent.childNodes) {
      if (!(node instanceof HTMLElement) || !BLOCKS.has(node.tagName)) {
        const [formula] = node instanceof HTMLElement && node.dataset.converted !== undefined ? this.#inline(node, {}) : [];
        if (formula?.type === "formula" && formula.display) {
          flush();
          out.push({ type: "paragraph", content: [formula] });
          continue;
        }
        loose.push(...this.#inline(node, {}));
        continue;
      }
      flush();
      if (!node.classList.contains("footnote-definition")) out.push(...this.#block(node));
    }
    flush();
    return out;
  }

  #block(el: HTMLElement): Block[] {
    switch (el.tagName) {
      case "H1": case "H2": case "H3": case "H4": case "H5": case "H6":
        return [{ type: "heading", level: Number(el.tagName[1]), content: tidy(this.#children(el, {})) }];
      case "UL": case "OL":
        return [{
          type: "list", ordered: el.tagName === "OL", start: Number(el.getAttribute("start") ?? 1),
          items: [...el.children].filter((c) => c.tagName === "LI").map((li) => this.#item(li)),
        }];
      case "BLOCKQUOTE":
        return [{ type: "quote", blocks: this.blocks(el) }];
      case "PRE":
        return [{ type: "code", lines: codeLines(el) }];
      case "TABLE":
        return this.#table(el);
      case "HR":
        return [{ type: "rule" }];
      default:
        return this.blocks(el);
    }
  }

  #item(li: Element): Item {
    const box = li.querySelector<HTMLInputElement>(":scope > input, :scope > p:first-child > input");
    return { ...(box && { checked: box.hasAttribute("checked") }), blocks: this.blocks(li) };
  }

  #table(el: Element): Block[] {
    const rows = [...el.querySelectorAll("tr")].map((row) => [...row.children].filter((c) => /^T[HD]$/.test(c.tagName)));
    const head = rows.shift();
    if (!head) return [];
    const read = (cells: Element[]) => head.map((_, i) => (cells[i] ? tidy(this.#children(cells[i]!, {})) : []));
    const table = { head: read(head), rows: rows.map(read) };
    const align = head.map((cell) => /center|right/.exec(cell.getAttribute("style") ?? "")?.[0] as Align | undefined);
    return [{ type: "table", ...table, ...measure([table.head, ...table.rows], align) }];
  }

  #children(node: Node, style: Style): Inline[] {
    return [...node.childNodes].flatMap((child) => this.#inline(child, style));
  }

  #inline(node: Node, style: Style): Inline[] {
    if (node.nodeType === Node.TEXT_NODE) {
      return [{ type: "text", text: clean(node.nodeValue ?? "").replace(/[ \t\r\n]+/g, " "), ...style }];
    }
    if (!(node instanceof HTMLElement)) return [];
    if (node instanceof HTMLImageElement) {
      const picture = this.pictures.get(node);
      return picture ? [{ type: "picture", picture, alt: node.alt }] : [];
    }
    if (node.dataset.converted !== undefined) {
      return [{ type: "formula", code: node.dataset.converted, display: node.classList.contains("math-display"), source: node.dataset.source! }];
    }
    if (node.dataset.source) return [{ type: "text", text: clean(node.dataset.source).replace(/\s+/g, " "), ...style }];
    if (node.tagName === "BR") return [{ type: "break" }];
    if (node.tagName === "INPUT") return [];
    if (node.classList.contains("footnote-reference")) return this.#footnote(node);
    if (node.tagName === "A") {
      const content = this.#children(node, style);
      const href = address(node.getAttribute("href") ?? "");
      return href ? [{ type: "link", href, content }] : content;
    }
    return this.#children(node, { ...style, ...STYLES[node.tagName] });
  }

  #footnote(reference: HTMLElement): Inline[] {
    const id = reference.querySelector("a")?.getAttribute("href")?.slice(1) ?? "";
    const found = [...this.note.querySelectorAll(".footnote-definition")].find((el) => el.id === id);
    if (!found || this.#inside.has(found)) return [];
    this.#inside.add(found);
    const copy = found.cloneNode(true) as HTMLElement;
    copy.querySelector(".footnote-definition-label")?.remove();
    const blocks = this.blocks(copy);
    this.#inside.delete(found);
    return [{ type: "footnote", blocks }];
  }
}

/** Only addresses that every program accepts. */
function address(href: string): string | null {
  if (!/^(https?|mailto):/i.test(href)) return null;
  try {
    return new URL(href).href;
  } catch {
    return null;
  }
}

/** Without characters that aren't allowed in XML, and have no meaning in a document. */
// eslint-disable-next-line no-control-regex
export const clean = (text: string) => text.replace(/[\0-\x08\x0b\x0c\x0e-\x1f\x7f\ufeff\ufffe\uffff]/g, "");

/** Without spaces at the start, the end, around line breaks, or doubled between two parts. */
function tidy(content: Inline[]): Inline[] {
  const out: Inline[] = [];
  let atStart = true;
  for (const part of content) {
    if (part.type === "text") {
      const text: string = atStart ? part.text.replace(/^ /, "") : part.text;
      if (!text) continue;
      out.push({ ...part, text });
      atStart = text.endsWith(" ");
    } else {
      out.push(part);
      atStart = part.type === "break";
    }
  }
  for (let i = out.length - 1; i >= 0; i--) {
    const part = out[i]!;
    const next = out[i + 1];
    if (part.type === "text" && (!next || next.type === "break")) part.text = part.text.replace(/ $/, "");
    if ((part.type === "text" && !part.text) || (part.type === "break" && !next)) out.splice(i, 1);
  }
  return out;
}

function codeLines(pre: Element): Colored[][] {
  const lines: Colored[][] = [[]];
  const add = (text: string, color?: Color) => {
    clean(text).replaceAll("\t", "    ").split("\n").forEach((part, i) => {
      if (i > 0) lines.push([]);
      if (part) lines.at(-1)!.push(color ? { text: part, color } : { text: part });
    });
  };
  const visit = (node: Node, color?: Color) => {
    if (node.nodeType === Node.TEXT_NODE) add(node.nodeValue ?? "", color);
    else if (node instanceof Element) {
      const own = (Object.keys(COLORS) as Color[]).find((c) => COLORS[c].classes.some((name) => node.classList.contains(name)));
      for (const child of node.childNodes) visit(child, own ?? color);
    }
  };
  visit(pre);
  while (lines.length > 1 && lines.at(-1)!.length === 0) lines.pop();
  return lines;
}

export const plainText = (content: Inline[]): string => content.map((part) =>
  part.type === "text" ? part.text : part.type === "link" ? plainText(part.content) : part.type === "break" ? "\n"
    : part.type === "formula" ? part.source : "").join("");

/** The formula, if it has the paragraph for itself. */
export function displayed(content: Inline[]): (Inline & { type: "formula" }) | undefined {
  const [formula, ...rest] = content;
  return formula?.type === "formula" && formula.display && rest.length === 0 ? formula : undefined;
}

/** Korean and emoji take about twice the room. */
export const room = (text: string) => [...text].reduce((sum, c) => sum + (c > "\u1100" && !/[\u2010-\u2bff]/.test(c) ? 1.8 : 1), 0);

/** Characters in a line. */
const LINE = 88;

/** Shares the width of a line between columns. Short ones get what they need, long ones the rest. */
function measure(rows: Inline[][][], align: (Align | undefined)[]): { columns: Column[]; crowded: boolean } {
  const need = align.map((_, i) => {
    const cells = rows.map((row) => row[i] ?? []);
    const texts = cells.map(plainText);
    return {
      full: Math.max(2, ...texts.map((t) => Math.max(...t.split("\n").map(room)))) + 3,
      word: Math.max(2, ...texts.flatMap((t) => t.split(/\s/)).map((w) => Math.min(24, room(w)))) + 3,
      // Only a column of a fixed width can hold several lines or a picture.
      fixed: cells.some((cell) => cell.some((part) => part.type === "break" || part.type === "picture")),
    };
  });
  const total = need.reduce((sum, n) => sum + n.full, 0);
  let widths = need.map((n) => n.full);
  if (total > LINE) {
    // A longer column gets more, but not in proportion, so that short ones stay readable.
    const fair = LINE / need.length;
    const long = need.map((n) => n.full > fair);
    const left = LINE - need.reduce((sum, n, i) => sum + (long[i] ? 0 : n.full), 0);
    const weight = need.map((n, i) => (long[i] ? Math.sqrt(n.full) : 0));
    const weights = weight.reduce((a, b) => a + b, 0);
    widths = need.map((n, i) => (long[i] ? Math.max(n.word, (left * weight[i]!) / weights) : n.full));
  }
  const sum = widths.reduce((a, b) => a + b, 0);
  return {
    // Well below a full line, a table fits whatever its letters are.
    columns: need.map((n, i) => ({ align: align[i] ?? "left", width: widths[i]! / sum, fixed: n.fixed || total > 0.8 * LINE })),
    crowded: need.reduce((all, n) => all + n.word, 0) > 0.8 * LINE,
  };
}
