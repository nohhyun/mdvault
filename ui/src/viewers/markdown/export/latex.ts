import { type Align, type Block, type Colored, COLORS, type Color, displayed, type Inline, plainText, room } from "./model";
import { drawEmoji, emojiName, type Picture } from "./pictures";

export interface Latex {
  text: string;
  /** Every image the text uses. */
  pictures: Picture[];
}

/** The core replaces this with the folder that holds the images. */
export const FOLDER = "IMAGES-FOLDER";

export function toLatex(blocks: Block[]): Latex {
  const writer = new Writer();
  const body = writer.blocks(blocks);
  return { text: `${preamble(body)}\\begin{document}\n\n${body}\\end{document}\n`, pictures: [...writer.pictures.values()] };
}

const ESCAPES: Record<string, string> = { "\\": "\\textbackslash{}", "~": "\\textasciitilde{}", "^": "\\textasciicircum{}" };
export const escape = (text: string) => text.replace(/[\\{}$&#_%~^]/g, (c) => ESCAPES[c] ?? `\\${c}`);

const CJK = "\\p{Script=Hangul}\\p{Script=Han}\\p{Script=Hiragana}\\p{Script=Katakana}\\u3000-\\u303f\\uff00-\\uffef";
/** Pictures: flags, keycaps, and whatever is drawn as an emoji, except the plain shapes and arrows that fonts have. */
const EMOJI = "\\p{RI}\\p{RI}|[0-9#*]\\ufe0f?\\u20e3|(?![\\u0000-\\u22ff\\u25a0-\\u25ff])\\p{Extended_Pictographic}"
  + "(?:\\ufe0f|\\p{EMod})?(?:\\u200d\\p{Extended_Pictographic}(?:\\ufe0f|\\p{EMod})?)*";
/** What the text font has. */
const LATIN = "\\u0000-\\u024f\\u0300-\\u036f\\u1e00-\\u1eff\\u2010\\u2012-\\u2015\\u2018-\\u201e\\u2020-\\u2022\\u2026\\u2030\\u2039\\u203a\\u20ac\\u2122";
const PIECES = new RegExp(`(?<emoji>${EMOJI})|(?<cjk>[${CJK}]+)|(?<latin>[${LATIN}]+)|(?<drop>[\\ufe00-\\ufe0f\\u200b-\\u200f\\u2060]+)|(?<symbol>.)`, "gsu");

/** What needs no other font. */
export const TEXT = new RegExp(`^[${CJK}${LATIN}]*$`, "u");

const LIST_DEPTH = 4;

class Writer {
  pictures = new Map<string, Picture>();
  #depth = { itemize: 0, enumerate: 0 };

  blocks(blocks: Block[], pad = ""): string {
    return blocks.map((block, i) => {
      const text = this.#block(block, pad);
      const next = blocks[i + 1];
      // LaTeX only keeps a heading with the text after it, not with anything else.
      if (pad || block.type !== "heading" || !next || next.type === "paragraph") return text;
      const lines = next.type === "code" ? Math.min(next.lines.length, 10) + 6 : next.type === "table" ? 8 : 6;
      return `\\together{${lines}}\n${text}`;
    }).join("");
  }

  #block(block: Block, pad: string): string {
    switch (block.type) {
      case "heading": {
        const content = this.inline(block.content.filter((part) => part.type !== "break"));
        if (block.level === 1) return `{\\huge\\bfseries\\raggedright ${content}\\par}\n\\bigskip\n\n`;
        const command = ["section", "subsection", "subsubsection", "paragraph"][Math.min(block.level - 2, 3)];
        return `\\${command}*{${content}}\n\n`;
      }
      case "paragraph": {
        const only = block.content.filter((part) => part.type !== "text" || part.text.trim());
        if (only.length > 0 && only.every((part) => part.type === "picture")) {
          return `${pad}\\begin{center}\n${only.map((part) => `${pad}  ${this.inline([part])}\n`).join("")}${pad}\\end{center}\n\n`;
        }
        const formula = displayed(block.content);
        if (formula) return `${pad}\\begin{formula}${formula.code}\\end{formula}\n\n`;
        return `${pad}${this.inline(block.content)}\n\n`;
      }
      case "quote":
        return `${pad}\\begin{quote}\\itshape\n${this.blocks(block.blocks, `${pad}  `).trimEnd()}\n${pad}\\end{quote}\n\n`;
      case "rule":
        return `${pad}\\begin{center}\\rule{0.4\\linewidth}{0.4pt}\\end{center}\n\n`;
      case "code":
        // Not indented: every space in it is printed.
        return `\\begin{codeblock}{${codeSize(block.lines)}}%\n${block.lines.map((line) => line.map((part) => {
          const text = this.#text(part.text, "block");
          return part.color ? `\\${COMMANDS[part.color]}{${text}}` : text;
        }).join("")).join("\n")}\n\\end{codeblock}\n\n`;
      case "list":
        return this.#list(block, pad);
      case "table":
        return this.#table(block, pad);
    }
  }

  #list(list: Block & { type: "list" }, pad: string): string {
    if (list.items.length === 0) return "";
    const kind = list.ordered ? "enumerate" : "itemize";
    // LaTeX has no more levels, so anything deeper joins the last one.
    const nested = this.#depth[kind] < LIST_DEPTH && this.#depth.itemize + this.#depth.enumerate < 6;
    if (nested) this.#depth[kind]++;
    const items = list.items.map((item) => {
      const label = item.checked === undefined ? "" : item.checked ? "[$\\boxtimes$]" : "[$\\square$]";
      const text = this.blocks(item.blocks, `${pad}    `).trim();
      // A bracket would be taken for a label.
      return `${pad}  \\item${label} ${text.startsWith("[") ? `{}${text}` : text}\n`;
    }).join("");
    const counter = `enum${"i".repeat(this.#depth.enumerate).replace("iiii", "iv")}`;
    if (!nested) return `${items}\n`;
    this.#depth[kind]--;
    const start = list.ordered && list.start !== 1 ? `${pad}  \\setcounter{${counter}}{${list.start - 1}}\n` : "";
    return `${pad}\\begin{${kind}}\n${start}${items}${pad}\\end{${kind}}\n\n`;
  }

  #table({ columns, crowded, head, rows }: Block & { type: "table" }, pad: string): string {
    const natural: Record<Align, string> = { left: "l", center: "c", right: "r" };
    const wrapped: Record<Align, string> = { left: "\\raggedright", center: "\\centering", right: "\\raggedleft" };
    // The gaps between columns take 2\tabcolsep each.
    const gaps = 2 * (columns.length - 1);
    const spec = columns.map(({ align, width, fixed }) => fixed
      ? `>{${wrapped[align]}\\arraybackslash}p{${width.toFixed(3)}\\dimexpr\\linewidth-${gaps}\\tabcolsep\\relax}` : natural[align]);
    const cell = (content: Inline[]) => {
      const text = this.inline(content);
      return text.startsWith("[") || text.startsWith("*") ? `{}${text}` : text;
    };
    const line = (cells: Inline[][]) => `${pad}  ${cells.map(cell).join(" & ")} \\\\\n`;
    const bold = head.map((cell) => cell.map((part) => (part.type === "text" ? { ...part, bold: true } : part)));
    const [before, after] = crowded ? [`${pad}{\\footnotesize\\setlength{\\tabcolsep}{2.5pt}\n`, `${pad}}\n`] : ["", ""];
    return `${before}${pad}\\begin{longtable}{@{\\extracolsep{\\fill}}${spec.join("")}@{}}\n${pad}  \\toprule\n${line(bold)}${pad}  \\midrule\n`
      + `${pad}  \\endhead\n${pad}  \\bottomrule\n${pad}  \\endfoot\n${rows.map(line).join("")}${pad}\\end{longtable}\n${after}\n`;
  }

  inline(content: Inline[]): string {
    return content.map((part, i) => {
      switch (part.type) {
        case "text": {
          let text = this.#text(part.text, part.code);
          if (part.code) text = `\\texttt{${text}}`;
          // A row of short pieces, such as `a`/`b`/`c`, can go on in the next line too.
          else if (i > 0) text = text.replace(/^[/|,;:]+(?=\S|$)/, "$&\\allowbreak{}");
          if (part.raised) text = `\\textsuperscript{${text}}`;
          if (part.lowered) text = `\\textsubscript{${text}}`;
          if (part.strike) text = `\\sout{${text}}`;
          if (part.italic) text = `\\emph{${text}}`;
          if (part.bold) text = `\\textbf{${text}}`;
          return text;
        }
        case "break":
          return `${i === 0 ? "\\leavevmode" : ""}\\newline\n`;
        case "link":
          return `\\href{${escape(part.href)}}{${this.inline(part.content)}}`;
        case "picture": {
          this.pictures.set(part.picture.name, part.picture);
          const points = part.picture.width * 0.75;
          const width = points > 200 ? "\\linewidth" : `${points.toFixed(0)}pt`;
          return `\\includegraphics[width=${width},height=0.7\\textheight,keepaspectratio]{${part.picture.name}}`;
        }
        case "formula":
          return `$${part.code}$`;
        case "footnote":
          return `\\footnote{${this.#argument(part.blocks)}}`;
      }
    }).join("");
  }

  /** Inside a command only text and simple paragraphs work. */
  #argument(blocks: Block[]): string {
    return blocks.map((block): string => {
      switch (block.type) {
        case "heading": case "paragraph": return this.inline(block.content);
        case "quote": return this.#argument(block.blocks);
        case "list": return block.items.map((item) => `• ${this.#argument(item.blocks)}`).join("\\par ");
        case "code": return block.lines.map((line) => `\\texttt{${this.#text(line.map((p) => p.text).join(""), true)}}`).join("\\par ");
        case "table": return [block.head, ...block.rows].map((row) => escape(row.map(plainText).join(" – "))).join("\\par ");
        case "rule": return "";
      }
    }).filter(Boolean).join("\\par ");
  }

  #text(text: string, code: boolean | "block" = false): string {
    let out = "";
    for (const { 0: piece, groups } of text.matchAll(PIECES)) {
      if (groups!.emoji) {
        const name = emojiName(piece);
        if (!this.pictures.has(name)) this.pictures.set(name, drawEmoji(piece));
        out += `\\emoji{${name}}`;
      } else if (groups!.symbol) {
        // The code font has most symbols, in the right width.
        out += code ? piece : `\\sym{${piece}}`;
      } else if (groups!.latin) {
        out += piece.split(code === "block" ? /(\S{25,})/ : /(\S{12,})/).map((part, i) => (i % 2 ? breakable(part) : escape(part))).join("");
      } else if (!groups!.drop) out += piece;
    }
    return out;
  }
}

/** In points. A diagram falls apart if its lines are broken, so a wide one is made smaller instead. */
function codeSize(lines: Colored[][]): number {
  const texts = lines.map((line) => line.map((part) => part.text).join(""));
  const longest = Math.max(...texts.map(room));
  const drawn = texts.some((text) => /[\u2500-\u257f]/.test(text));
  if (longest <= CODE_LINE || (longest > 120 && !drawn)) return CODE_SIZE;
  return Math.floor(Math.max(5, (CODE_SIZE * CODE_LINE) / longest) * 10) / 10;
}
const CODE_SIZE = 11;
/** How many characters of that size fit. */
const CODE_LINE = 78;

/** Lets a long address or path go on in the next line. */
const breakable = (word: string) =>
  word.split(/(?<=[/.\-_?&=,:;|)\]>])(?=[^/.\-_?&=,:;|)\]>])/).flatMap((part) => part.match(/.{1,24}/gsu) ?? []).map(escape).join("\\allowbreak{}");

const COMMANDS: Record<Color, string> = {
  keyword: "codekeyword", string: "codestring", number: "codenumber", type: "codetype", comment: "codecomment",
};

function preamble(body: string): string {
  const has = (text: string) => body.includes(text);
  const korean = new RegExp(`[${CJK}]`, "u").test(body);
  const packages = ["microtype", "graphicx", "xcolor", "array", "booktabs", "longtable", "amsmath", "amssymb"];
  const parts = [`% Exported from mdvault. Typeset it with XeLaTeX.
\\documentclass[11pt]{article}
\\usepackage[letterpaper, top=1in, bottom=1.1in, left=1.2in, right=1.2in]{geometry}
% Without its usual settings, which would turn straight quotes and dashes into others, and change digits in formulas.
\\usepackage[no-config, no-math]{fontspec}
\\usepackage{${packages.join(", ")}}
`];
  if (has("\\sout{")) parts.push("\\usepackage[normalem]{ulem}\n");
  if (korean) parts.push("\\usepackage[CJKspace=true]{xeCJK}\n");
  parts.push(`\\usepackage[colorlinks, urlcolor=link, linkcolor=link]{hyperref}

% Uses the Mac's own fonts, or TeX's if they are missing.
\\IfFontExistsTF{Iowan Old Style}{\\setmainfont{Iowan Old Style}[Numbers=OldStyle]}{\\setmainfont{TeX Gyre Pagella}}
\\IfFontExistsTF{Menlo}{\\setmonofont{Menlo}[Scale=0.8]}{\\setmonofont{Latin Modern Mono}}
`);
  if (korean) {
    parts.push(`\\IfFontExistsTF{AppleMyungjo}{\\setCJKmainfont{AppleMyungjo}[AutoFakeBold, AutoFakeSlant]}{}
\\IfFontExistsTF{Apple SD Gothic Neo}{\\setCJKmonofont{Apple SD Gothic Neo}[Scale=0.85]\\setCJKsansfont{Apple SD Gothic Neo}}{}
% Quotation marks and dashes stay in the text font.
\\xeCJKDeclareCharClass{Default}{"2010 -> "2027, "2190 -> "27BF, "00B7, "00D7}
`);
  }
  if (has("\\sym{")) {
    parts.push(`\\IfFontExistsTF{Arial Unicode MS}{\\newfontfamily\\symbolfont{Arial Unicode MS}[Scale=0.9]}{\\newcommand{\\symbolfont}{}}
\\newcommand{\\sym}[1]{{\\symbolfont #1}}
`);
  }
  if (has("\\includegraphics") || has("\\emoji{")) parts.push(`\\graphicspath{{${FOLDER}/}}\n`);
  if (has("\\emoji{")) parts.push("\\newcommand{\\emoji}[1]{\\raisebox{-0.2em}{\\includegraphics[height=1.1em]{#1}}}\n");
  if (has("\\begin{formula}")) {
    parts.push(`
% A formula in lines of its own. Unlike \\[ \\], a long one goes on in the next line.
\\newenvironment{formula}{\\begin{center}$\\displaystyle}{$\\end{center}}
`);
  }
  if (has("\\together{")) {
    parts.push(`
% Goes on to the next page unless this many lines still fit, so that no heading is left behind.
\\newcommand{\\together}[1]{\\par\\penalty-100
  \\ifdim\\dimexpr\\pagegoal-\\pagetotal\\relax<#1\\baselineskip \\vfil\\break\\fi}
`);
  }
  parts.push("\n\\definecolor{link}{HTML}{1F4F63}\n");
  if (has("\\begin{codeblock}")) {
    parts.push(`
% Code: prints every space and line as it is, on a shade that may go on over several pages.
\\usepackage{framed}
\\definecolor{shade}{HTML}{F5F5F3}
${(Object.keys(COLORS) as Color[]).filter((c) => has(`\\${COMMANDS[c]}{`))
  .map((c) => `\\definecolor{${c}}{HTML}{${COLORS[c].light}}\\newcommand{\\${COMMANDS[c]}}[1]{\\textcolor{${c}}{#1}}\n`).join("")}\\newcommand{\\codeline}{\\leavevmode\\endgraf}
{\\catcode\`\\^^M=\\active \\gdef\\codelines{\\catcode\`\\^^M=\\active \\let^^M=\\codeline}}
{\\catcode\`\\ =\\active \\gdef\\codespaces{\\catcode\`\\ =\\active \\def {\\leavevmode\\ }}}
\\newenvironment{codeblock}[1]
  {\\def\\FrameCommand{\\fboxsep=8pt\\colorbox{shade}}\\MakeFramed{\\advance\\hsize-\\width\\FrameRestore}%
   \\normalfont\\fontsize{#1}{1.25\\dimexpr#1pt\\relax}\\ttfamily\\raggedright\\setlength{\\parskip}{0pt}\\setlength{\\parindent}{0pt}\\codespaces\\codelines}
  {\\endMakeFramed}
`);
  }
  parts.push(`
\\setlength{\\parindent}{0pt}
\\setlength{\\parskip}{0.6em}
\\setlength{\\emergencystretch}{3em}
\\setlength{\\LTleft}{0pt}
\\setlength{\\LTright}{0pt}
\\renewcommand{\\arraystretch}{1.2}
% Lists without extra space between items.
\\makeatletter
\\def\\@listi{\\leftmargin\\leftmargini\\topsep0.3em\\parsep0pt\\itemsep0pt}
\\let\\@listI\\@listi
\\def\\@listii{\\leftmargin\\leftmarginii\\topsep0pt\\parsep0pt\\itemsep0pt}
\\def\\@listiii{\\leftmargin\\leftmarginiii\\topsep0pt\\parsep0pt\\itemsep0pt}
\\makeatother
\\widowpenalty=10000 \\clubpenalty=10000

`);
  return parts.join("");
}
