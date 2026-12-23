import { escape } from "./word";

/** Every attribute that KaTeX's MathML may have here. Any other means something that would get lost. */
const ATTRIBUTES: Record<string, RegExp> = {
  mrow: /^$/, msup: /^$/, msub: /^$/, msubsup: /^$/, munderover: /^$/, msqrt: /^$/, mroot: /^$/, mtr: /^$/, mtd: /^$/,
  mi: /^mathvariant=/, mn: /^mathvariant=/, mtext: /^mathvariant=/,
  // Sizes and gaps, which Word chooses by itself.
  mo: /^(mathvariant|stretchy|fence|separator|lspace|rspace|minsize|maxsize)=/,
  mspace: /^width=/, mstyle: /^(scriptlevel|displaystyle)=/, mpadded: /^(width=\+|lspace=0\.3em)/,
  mfrac: /^linethickness=0px$/, mover: /^accent=true$/, munder: /^accentunder=true$/, menclose: /^notation=box$/,
  mtable: /^(rowspacing|columnspacing|columnalign)=/,
};

/** The accents that KaTeX writes, and the ones Word puts over a letter. */
const ACCENTS: Record<string, string> = {
  "^": "\u0302", "ˇ": "\u030c", "~": "\u0303", "ˊ": "\u0301", "ˋ": "\u0300", "˙": "\u0307", "¨": "\u0308", "˘": "\u0306",
  "ˉ": "\u0305", "⃗": "\u20d7", "˚": "\u030a", "→": "\u20d7", "←": "\u20d6", "↔": "\u20e1",
};
const VARIANTS: Record<string, string> = {
  normal: '<m:sty m:val="p"/>', bold: '<m:sty m:val="b"/>', italic: '<m:sty m:val="i"/>', "bold-italic": '<m:sty m:val="bi"/>',
  "double-struck": '<m:scr m:val="double-struck"/><m:sty m:val="p"/>', script: '<m:scr m:val="script"/><m:sty m:val="p"/>',
  fraktur: '<m:scr m:val="fraktur"/><m:sty m:val="p"/>', "sans-serif": '<m:scr m:val="sans-serif"/><m:sty m:val="p"/>',
  monospace: '<m:scr m:val="monospace"/><m:sty m:val="p"/>',
};
const TEXT: Record<string, string> = { "": "", normal: "", bold: "<w:b/>", italic: "<w:i/>", "bold-italic": "<w:b/><w:i/>" };

const LARGE = /^[∑∏∐∫∬∭∮⋃⋂⨆⋁⋀⨄⨁⨂⨀]$/u;
/** Where what a sum or integral covers ends. */
const RELATION = /^[=<>≤≥≠≈≡∼≃≅∝→⇒⟹⇔⟺,;]$/u;
/** Word marks an empty place with a box, but not this. */
const NOTHING = "\u200b";
const APPLY = "\u2061";

/** Turns KaTeX's MathML into a formula for Word, or fails if there's anything it doesn't know. */
export const toWordMath = (mathml: Element): string => convert(mathml);

function convert(el: Element): string {
  const name = el.localName;
  // Part of `\vdots`: a line without a width, which only makes room.
  if (name === "mpadded" && !el.textContent && el.firstElementChild?.getAttribute("width") === "0em") return "";
  for (const { name: attribute, value } of el.attributes) {
    if (!ATTRIBUTES[name]?.test(`${attribute}=${value}`)) refuse(`${name} with ${attribute}="${value}"`);
  }
  const all = [...el.children];
  const [base, second, third] = all;
  const last = all.at(-1);
  switch (name) {
    case "mrow": case "mstyle": case "mtd": case "mpadded":
      return row(all);
    case "mi": case "mn": case "mo":
      return all.length > 0 ? row(all) : symbol(el);
    case "mtext":
      return words(el);
    case "mspace":
      return space(parseFloat(el.getAttribute("width") ?? "0"));
    case "mfrac":
      return `<m:f>${el.hasAttribute("linethickness") ? '<m:fPr><m:type m:val="noBar"/></m:fPr>' : ""}${part("num", base!)}${part("den", second!)}</m:f>`;
    case "msqrt":
      return `<m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>${row(all) || run(NOTHING)}</m:e></m:rad>`;
    case "mroot":
      return `<m:rad>${part("deg", second!)}${part("e", base!)}</m:rad>`;
    case "msup":
      return `<m:sSup>${part("e", base!)}${part("sup", second!)}</m:sSup>`;
    case "msub":
      return `<m:sSub>${part("e", base!)}${part("sub", second!)}</m:sSub>`;
    case "msubsup":
      return `<m:sSubSup>${part("e", base!)}${part("sub", second!)}${part("sup", third!)}</m:sSubSup>`;
    case "munder":
      return el.hasAttribute("accentunder") || /^[⏟]$/.test(last!.textContent!) ? decorated(base!, last!, "bot") : limit("limLow", part("e", base!), last!);
    case "mover":
      return el.hasAttribute("accent") || /^[⏞]$/.test(last!.textContent!) ? decorated(base!, last!, "top") : limit("limUpp", part("e", base!), last!);
    case "munderover":
      return limit("limUpp", `<m:e>${limit("limLow", part("e", base!), second!)}</m:e>`, third!);
    case "menclose":
      return `<m:borderBox><m:e>${row(all)}</m:e></m:borderBox>`;
    case "mtable":
      return table(el, all);
    default:
      return refuse(name);
  }
}

const part = (name: string, el: Element) => `<m:${name}>${convert(el) || run(NOTHING)}</m:${name}>`;
const limit = (name: string, base: string, el: Element) => `<m:${name}>${base}${part("lim", el)}</m:${name}>`;

function row(all: Element[]): string {
  const [first, last] = [fence(all[0]), all.length > 1 ? fence(all.at(-1)) : undefined];
  if (first !== undefined || last !== undefined) {
    const inside = row(all.slice(first === undefined ? 0 : 1, last === undefined ? undefined : -1));
    return `<m:d><m:dPr><m:begChr m:val="${escape(first ?? "")}"/><m:endChr m:val="${escape(last ?? "")}"/></m:dPr><m:e>${inside || run(NOTHING)}</m:e></m:d>`;
  }
  let out = "";
  for (let i = 0; i < all.length; i++) {
    const el = all[i]!;
    const large = operator(el);
    if (large) {
      // Word wants to know what the sum is of.
      let end = i + 1;
      while (end < all.length && !RELATION.test(all[end]!.textContent!)) end++;
      out += `${large}<m:e>${row(all.slice(i + 1, end)) || run(NOTHING)}</m:e></m:nary>`;
      i = end - 1;
      continue;
    }
    // Between a function and what it's of. With an exponent, that is after the exponent.
    const applied = el.textContent === APPLY || (el.children.length > 0 && el.firstElementChild!.textContent!.endsWith(APPLY));
    const next = all[i + 1]?.textContent;
    out += (el.textContent === APPLY ? "" : convert(el)) + (applied && next && !next.startsWith("(") ? run("\u2009") : "");
  }
  return out;
}

/** The character of a delimiter that grows with what's inside. */
function fence(el: Element | undefined): string | undefined {
  const grows = el?.localName === "mo" && el.getAttribute("fence") === "true" && !el.hasAttribute("minsize") && !el.hasAttribute("lspace");
  return grows ? el.textContent!.replace("∣", "|").replace("∥", "‖") : undefined;
}

/** The start of a sum, integral and so on, up to what it covers. */
function operator(el: Element): string | undefined {
  const scripts = /^(msub|msup|msubsup|munder|mover|munderover)$/.test(el.localName) ? [...el.children] : [];
  const base = scripts.length > 0 ? scripts[0]! : el;
  if (base.localName !== "mo" || !LARGE.test(base.textContent!)) return undefined;
  const over = /^(msup|mover)$/.test(el.localName);
  const [sub, sup] = over ? [undefined, scripts[1]] : [scripts[1], scripts[2]];
  const hide = (which: string, script?: Element) => (script ? "" : `<m:${which}Hide m:val="1"/>`);
  return `<m:nary><m:naryPr><m:chr m:val="${base.textContent}"/><m:limLoc m:val="${/^m(under|over)/.test(el.localName) ? "undOvr" : "subSup"}"/>`
    + `${hide("sub", sub)}${hide("sup", sup)}</m:naryPr>${sub ? part("sub", sub) : "<m:sub/>"}${sup ? part("sup", sup) : "<m:sup/>"}`;
}

function decorated(base: Element, mark: Element, where: "top" | "bot"): string {
  const character = mark.textContent!;
  const inside = part("e", base);
  if (character === "‾") return `<m:bar><m:barPr><m:pos m:val="${where}"/></m:barPr>${inside}</m:bar>`;
  if (character === "⏞" || character === "⏟") {
    return `<m:groupChr><m:groupChrPr><m:chr m:val="${character}"/><m:pos m:val="${where}"/><m:vertJc m:val="${where === "top" ? "bot" : "top"}"/></m:groupChrPr>${inside}</m:groupChr>`;
  }
  const accent = where === "top" ? ACCENTS[character] : undefined;
  if (!accent) return refuse(`the accent ${character}`);
  return `<m:acc><m:accPr><m:chr m:val="${accent}"/></m:accPr>${inside}</m:acc>`;
}

function table(el: Element, rows: Element[]): string {
  const align = (el.getAttribute("columnalign") ?? refuse("mtable")).split(" ");
  const aligned = align[0] === "right" && el.getAttribute("columnspacing")!.startsWith("0em");
  const cells = rows.map((r) => [...r.children]);
  if (aligned) {
    // Word lines these up at the `&`, like LaTeX.
    return `<m:eqArr>${cells.map((r) => `<m:e>${r.map(convert).join(run("&")) || run(NOTHING)}</m:e>`).join("")}</m:eqArr>`;
  }
  const columns = align.map((a) => `<m:mc><m:mcPr><m:count m:val="1"/><m:mcJc m:val="${a}"/></m:mcPr></m:mc>`).join("");
  return `<m:m><m:mPr><m:plcHide m:val="1"/><m:mcs>${columns}</m:mcs></m:mPr>`
    + `${cells.map((r) => `<m:mr>${align.map((_, i) => (r[i] ? part("e", r[i]) : "<m:e/>")).join("")}</m:mr>`).join("")}</m:m>`;
}

function symbol(el: Element): string {
  const text = el.textContent!.replaceAll(APPLY, "");
  if (text.includes("&")) refuse("&");
  const variant = el.getAttribute("mathvariant") ?? ([...text].length > 1 && el.localName === "mi" ? "normal" : "");
  if (variant && !VARIANTS[variant]) refuse(variant);
  return text && run(text, VARIANTS[variant]);
}

function words(el: Element): string {
  // An invisible mark that KaTeX adds to negative spaces.
  if (el.textContent!.includes("\u2063")) return "";
  const style = TEXT[el.getAttribute("mathvariant") ?? ""];
  if (style === undefined) return refuse(`text in ${el.getAttribute("mathvariant")}`);
  if (el.textContent!.includes("&")) refuse("&");
  return `<m:r><m:rPr><m:nor/></m:rPr><w:rPr>${style}</w:rPr><m:t xml:space="preserve">${escape(el.textContent!)}</m:t></m:r>`;
}

/** The space characters nearest to a width in ems. */
const space = (em: number) => (em < 0.1 ? "" : run(em < 0.2 ? "\u2009" : em < 0.45 ? "\u2005" : em < 0.8 ? "\u2002" : "\u2003".repeat(Math.round(em))));

const run = (text: string, properties = "") => `<m:r>${properties && `<m:rPr>${properties}</m:rPr>`}`
  + `<w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr><m:t xml:space="preserve">${escape(text)}</m:t></m:r>`;

function refuse(what: string): never {
  throw new Error(what);
}
