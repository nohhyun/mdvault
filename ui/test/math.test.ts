import { beforeEach, expect, it } from "vitest";
import { FakeVault } from "../src/api/fake";
import { toHtml } from "../src/viewers/markdown/export/html";
import { exportNote } from "../src/viewers/markdown/export";
import { convertFormulas } from "../src/viewers/markdown/export/formulas";
import { toLatex } from "../src/viewers/markdown/export/latex";
import { toLatexMath } from "../src/viewers/markdown/export/latex-math";
import { readNote } from "../src/viewers/markdown/export/model";
import { toWord } from "../src/viewers/markdown/export/word";
import { findText } from "../src/viewers/markdown/find";
import { typeset } from "../src/viewers/markdown/math";
import { finishedNote } from "../src/viewers/markdown/note";

// Two things that KaTeX and its fonts need, and this page doesn't have.
Object.defineProperties(document, { compatMode: { value: "CSS1Compat" }, fonts: { value: [] } });

const inline = (tex: string) => `<span class="math math-inline">${tex}</span>`;
const display = (tex: string) => `<span class="math math-display">${tex}</span>`;

async function shown(html: string): Promise<HTMLElement> {
  const note = document.createElement("article");
  note.innerHTML = html;
  await typeset(note, () => true, (replace) => replace());
  return note;
}

beforeEach(() => {
  document.body.innerHTML = "";
  document.head.innerHTML = "";
});

it("typesets formulas in one change, only if there are any and they're still wanted", async () => {
  const note = document.createElement("article");
  let changes = 0;
  const change = (replace: () => void) => {
    changes++;
    replace();
  };
  note.innerHTML = '<p>$5 <code class="math">x</code></p>';
  await typeset(note, () => true, change);
  expect(changes).toBe(0);
  note.innerHTML = `<p>${inline("x^2")} ${display("\n\\frac12\n")}</p>`;
  await typeset(note, () => false, change);
  expect(changes).toBe(0);
  expect(note.querySelector(".katex")).toBeNull();
  // From now on without waiting.
  void typeset(note, () => true, change);
  expect(changes).toBe(1);
  expect(note.querySelectorAll(".katex")).toHaveLength(2);
  expect(note.querySelectorAll(".katex-display")).toHaveLength(1);
  expect(note.querySelector(".math")!.getAttribute("aria-label")).toBe("x^2");
});

it("shows the source of a formula with a mistake, and the rest as usual", async () => {
  const note = await shown(`<p>${inline("\\frac{1")} ${display("\\nope")} ${inline("x")}</p>`);
  const [first, second, third] = note.querySelectorAll<HTMLElement>(".math");
  expect(first!.textContent).toBe("$\\frac{1$");
  expect(first!.dataset.problem).toContain("expected '}'");
  expect(second!.textContent).toBe("$$\\nope$$");
  expect(second!.dataset.problem).toContain("Undefined control sequence");
  expect(third!.querySelector(".katex")).not.toBeNull();
  expect(third!.dataset.problem).toBeUndefined();
});

it("formulas can't add links, load anything, run code or go on forever", async () => {
  const refused = [
    "\\href{javascript:alert(1)}{x}", "\\href{https://e.com}{x}", "\\url{https://e.com}", "\\includegraphics{https://e.com/x.png}",
    "\\htmlId{app}{x}", "\\htmlClass{notices}{x}", "\\htmlStyle{position:fixed}{x}", "\\htmlData{path=x}{x}",
    "\\href{&amp;#106;avascript:alert(1)}{x}", "\\href{:x}{x}", "\\url{ a:b}", "\\def\\x{\\href{a}{b}}\\x",
  ];
  const note = await shown([
    ...refused, "\\text{&lt;img src=x onerror=alert(1)&gt;}", "\\def\\x{\\x\\x}\\x", "\\rule{100000em}{100000em}", "{".repeat(20000),
  ].map(inline).join(""));
  expect(note.querySelector("a, img, script, .notices, [id], [data-path]")).toBeNull();
  expect([...note.querySelectorAll("[style]")].map((el) => el.getAttribute("style")).join()).not.toMatch(/fixed|100000em/);
  const formulas = [...note.querySelectorAll<HTMLElement>(".math")];
  for (const el of formulas.slice(0, refused.length)) {
    expect(el.dataset.problem, el.dataset.source).toMatch(/^\\\w+ isn't allowed$/);
    expect(el.textContent).toBe(el.dataset.source);
  }
  const others = formulas.slice(refused.length).filter((el) => el.dataset.problem);
  expect(others.map((el) => el.dataset.source!.slice(0, 5))).toEqual(["$\\def", "${{{{"]);
});

it("find sees a formula once, without its source", async () => {
  const note = await shown(`<p>so ${inline("\\alpha+1")} is</p>`);
  expect(findText(note, "α")).toHaveLength(1);
  expect(findText(note, "alpha")).toHaveLength(0);
});

it("web page: styles and fonts for math only if there is any", async () => {
  const page = await toHtml(await shown(`<h1>The ${inline("x^2")}</h1>`), "n", new Map());
  expect(page).toContain("<title>The $x^2$</title>");
  expect(page).toContain('url(data:font/woff2;base64,');
  expect(page).not.toMatch(/url\((?!data:)|\.woff|\.ttf|data-(source|problem)/);
  expect(await toHtml(await shown("<p>$5</p>"), "n", new Map())).not.toMatch(/katex|@font-face/i);
});

async function converted(tex: string, format: "latex" | "word", wrap = inline): Promise<HTMLElement> {
  const note = await shown(`<p>${wrap(tex.replaceAll("&", "&amp;").replaceAll("<", "&lt;"))}</p>`);
  convertFormulas(note, format);
  return note.querySelector<HTMLElement>(".math")!;
}
const latex = async (tex: string) => (await converted(tex, "latex")).dataset.converted?.replace(/ +/g, " ").trim();
const word = async (tex: string) => (await converted(tex, "word", display)).dataset.converted
  ?.replace(/<w:rPr>.*?<\/w:rPr>| xml:space="preserve"/g, "").replace(/<m:r><m:t>(.*?)<\/m:t><\/m:r>/g, "$1");

it("LaTeX: writes the formula again, with every brace", async () => {
  expect(await latex("\\frac12 + x_i^2")).toBe("\\frac{1}{2} + x_{i}^{2}");
  expect(await latex("x^\\frac ab \\sqrt[3]x")).toBe("x^{\\frac{a}{b}} \\sqrt[{3}]{x}");
  expect(await latex("\\left( \\sum\\limits_{i}\\alpha x \\right]")).toBe("\\left( \\sum \\limits _{i}\\alpha x \\right]");
  expect(await latex("x \\text{ if 속도 é}")).toBe("x \\text{ if 속도 é}");
  expect(await latex("\\begin{array}{c|c}\\hline a&b\\\\ c&d\\end{array}")).toBe("\\begin{array}{c|c}\\hline a&b\\\\ c&d\\end{array}");
});

it("LaTeX: refuses what KaTeX accepts but LaTeX would run, or read differently", async () => {
  const hostile = [
    "\\def\\x{\\input{/etc/passwd}}y", "\\gdef\\x{\\write18{ls}}y", "\\newcommand{\\x}{\\include{a}}y", "\\let\\x=\\alpha \\x", "\\def\\alpha{x}\\alpha",
    "x % \\input{y}", "x^^5cinput{y}", "\\text{^^5cinput}", "\\char`\\^", "\\text{$x$}", "\\text{a % b\n}", "\\text{\\textbf{a}}",
    "\\verb|\\input{x}|", "\\color{red}x", "\\kern1em x", "\\cancel{x}", "\\empty", "\\relax x", "\\begin{array}{c}a\\\\[1em]b\\end{array}", "\\mathbb{1}", "\\mathbb{a}",
    "\\begin{matrix}a\\\\ [b]\\end{matrix}", "a \\\\ b", "é", "속도", "\\text{→}",
  ];
  for (const tex of hostile) {
    const el = await converted(tex, "latex");
    if (tex.includes("^^")) expect(el.dataset.problem, tex).toBeDefined();
    else expect(el.dataset.problem ?? el.dataset.converted, tex).toMatch(/can't be written for LaTeX/);
    expect(el.dataset.converted, tex).toBeUndefined();
  }
  // These don't get past KaTeX. But nothing here depends on that.
  for (const tex of ["\\input{x}", "\\write18{ls}", "\\csname input\\endcsname{x}", "\\catcode`\\%=12", "\\end{document}", "\\text{\\end{document}}", "\\text{a % b}", "}\\input{x}{", "{", "}", "x}", "^", "\\frac1",
    "\\left(x", "\\begin{matrix}a", "\\begin{matrix}a\\end{array}", "\\begin{document}", "\\begin{constructor}\\end{constructor}", "$", "#1", "\\", "\\text{", "\\text{a}}", "a & b", "\\@@input x"]) {
    expect(() => toLatexMath(tex), tex).toThrow();
  }
});

it("LaTeX: whatever the source, only known commands and closed braces come out", () => {
  const parts = ["\\frac", "\\text", "\\left(", "\\right)", "\\begin{matrix}", "\\end{matrix}", "\\\\", "\\input", "\\def", "\\x", "\\alpha", "\\sqrt", "[", "]", "{", "}", "{", "}", "^", "_", "%", "#", "$", "&", " ", "\\ ", "a", "1", "\n", "é", "\\", "\\operatorname*"];
  let seed = 1, accepted = 0;
  const random = (n: number) => (seed = (seed * 48271) % 2147483647) % n;
  for (let i = 0; i < 50000; i++) {
    let out: string;
    try {
      out = toLatexMath(Array.from({ length: 1 + random(8) }, () => parts[random(parts.length)]).join(""));
    } catch {
      continue;
    }
    accepted++;
    out = out.replace(/\\[^a-zA-Z]/g, "");
    expect(out).not.toMatch(/\\(input|def|x)|[%#$]|\^\^|\\$/);
    let depth = 0;
    for (const c of out) expect((depth += c === "{" ? 1 : c === "}" ? -1 : 0)).toBeGreaterThanOrEqual(0);
    expect(depth).toBe(0);
  }
  expect(accepted).toBeGreaterThan(1000);
});

it("Word: common formulas", async () => {
  expect(await word("\\frac{a}{b}")).toBe("<m:f><m:num>a</m:num><m:den>b</m:den></m:f>");
  expect(await word("x_i^2")).toBe("<m:sSubSup><m:e>x</m:e><m:sub>i</m:sub><m:sup>2</m:sup></m:sSubSup>");
  expect(await word("\\sqrt[3]{x}")).toBe("<m:rad><m:deg>3</m:deg><m:e>x</m:e></m:rad>");
  // A sum covers what follows, up to the next relation.
  expect(await word("\\sum_{i=1}^n x_i y = z")).toBe('<m:nary><m:naryPr><m:chr m:val="∑"/><m:limLoc m:val="undOvr"/></m:naryPr><m:sub>i=1</m:sub><m:sup>n</m:sup>'
    + "<m:e><m:sSub><m:e>x</m:e><m:sub>i</m:sub></m:sSub>y</m:e></m:nary>=z");
  expect(await word("\\int x")).toContain('<m:limLoc m:val="subSup"/><m:subHide m:val="1"/><m:supHide m:val="1"/></m:naryPr><m:sub/><m:sup/><m:e>x</m:e>');
  expect(await word("\\left(\\frac12\\right]")).toBe('<m:d><m:dPr><m:begChr m:val="("/><m:endChr m:val="]"/></m:dPr><m:e><m:f><m:num>1</m:num><m:den>2</m:den></m:f></m:e></m:d>');
  expect(await word("\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}")).toMatch(/^<m:d>.*<m:mr><m:e>1<\/m:e><m:e>2<\/m:e><\/m:mr><m:mr><m:e>3<\/m:e><m:e>4<\/m:e><\/m:mr><\/m:m><\/m:e><\/m:d>$/);
  expect(await word("\\begin{aligned}a&=b\\\\&=c\\end{aligned}")).toBe("<m:eqArr><m:e>a&#38;=b</m:e><m:e>&#38;=c</m:e></m:eqArr>");
  expect(await word("\\begin{cases}a&b\\end{cases}")).toContain('<m:begChr m:val="{"/><m:endChr m:val=""/>');
  expect(await word("\\vec x + \\overline{ab}")).toBe('<m:acc><m:accPr><m:chr m:val="\u20d7"/></m:accPr><m:e>x</m:e></m:acc>+<m:bar><m:barPr><m:pos m:val="top"/></m:barPr><m:e>ab</m:e></m:bar>');
  expect(await word("\\sin^2 x")).toMatch(/^<m:sSup><m:e><m:r><m:rPr><m:sty m:val="p"\/><\/m:rPr><m:t>sin<\/m:t><\/m:r><\/m:e><m:sup>2<\/m:sup><\/m:sSup>\u2009x$/);
  expect(await word("\\begin{matrix}\\vdots\\end{matrix}")).toContain("⋮");
  expect(await word("\\text{a < b}")).toBe("<m:r><m:rPr><m:nor/></m:rPr><m:t>a\u00a0&#60;\u00a0b</m:t></m:r>");
});

it("Word: refuses a formula with anything it would lose", async () => {
  for (const tex of ["\\text{a\uffff}", "\\cancel{x}", "x + \\color{red}y", "\\phantom{x}", "x\\tag{1}", "\\begin{array}{c|c}a&b\\end{array}", "\\Large x", "a \\& b", "\\rule{1em}{1em}", "\\underrightarrow{ab}", "\\begin{align}a\\tag{1}\\end{align}", "\\begin{equation}a\\tag{1}\\end{equation}"]) {
    const el = await converted(tex, "word", display);
    expect(el.dataset.converted, tex).toBeUndefined();
    expect(el.dataset.problem, tex).toMatch(/can't be written for Word \(/);
  }
});

it("LaTeX and Word have numbered equations without the numbers", async () => {
  const align = "\\begin{align}a&=b\\nonumber\\\\nonumber&=c\\end{align}";
  const code = async (tex: string) => (await converted(tex, "latex", display)).dataset.converted?.replace(/ +/g, " ").trim();
  expect(await code(align)).toBe("\\begin{aligned}a&=b \\\\ nonumber&=c\\end{aligned}");
  expect(await code("\\begin{gather}a\\\\b\\end{gather}")).toBe("\\begin{gathered}a\\\\ b\\end{gathered}");
  expect(await code("\\begin{equation}\\begin{split}a&=b\\end{split}\\end{equation}")).toBe("{\\begin{aligned}a&=b\\end{aligned}}");
  expect(await code("\\begin{equation*}a\\end{equation*}")).toBe("{a}");
  expect(await word(align)).toBe("<m:eqArr><m:e>a&#38;=b</m:e><m:e>nonumber&#38;=c</m:e></m:eqArr>");
  expect(await word("\\begin{gather}a\\\\b\\end{gather}")).toMatch(/<m:mr><m:e>a<\/m:e><\/m:mr><m:mr><m:e>b<\/m:e><\/m:mr><\/m:m>$/);
  expect(await word("\\begin{equation}a=b\\end{equation}")).toBe("a=b");
  for (const tex of ["\\begin{align}a\\tag{1}\\end{align}", "\\begin{equation}a\\tag{1}\\end{equation}"]) {
    expect((await converted(tex, "latex", display)).dataset.problem, tex).toMatch(/can't be written for LaTeX \(\\tag\)$/);
  }
});

it("LaTeX and Word have formulas, and the source of the others", async () => {
  const html = `<p>a ${inline("x^2")} ${inline("\\cancel{x} \\%")} ${display("\ny\n")} b</p><h2>${display("z")}</h2><table><tr><th>${inline("|t|")}</th></tr></table>`;
  const note = await shown(html);
  convertFormulas(note, "latex");
  const { text } = toLatex(readNote(note, new Map()));
  expect(text).toContain("a $x^{2}$ \\$\\textbackslash{}cancel\\{x\\} \\textbackslash{}\\%\\$\n\n\\begin{formula} y \\end{formula}\n\nb\n\n\\together{8}\n\\section*{$z$}");
  expect(text).toContain("$|t|$ \\\\");
  expect(text).toContain("\\newenvironment{formula}");
  const other = await shown(html);
  convertFormulas(other, "word");
  const xml = toWord(readNote(other, new Map()), "t").find((p) => p.name === "word/document.xml")!.text!;
  expect(xml.match(/<m:oMathPara><m:oMath>/g)).toHaveLength(1);
  expect(xml.match(/<m:oMath>/g)).toHaveLength(4);
  expect(xml).toContain("$\\cancel{x} \\%$");
});

it("a link to a heading with a formula stays, with or without its dollars", async () => {
  const api = new FakeVault({});
  api.render = async () => `<h2 id="md-the-x2">The ${inline("x^2")}</h2><p><a class="internal" href="#" data-at="The $x^2$">d</a></p>`;
  const note = await finishedNote(api, { path: "n.md", text: "" } as never);
  expect(note.querySelector("p")!.innerHTML).toBe('<a href="#md-the-x2">d</a>');
});

it("mistakes are reported after every export", async () => {
  const api = new FakeVault({});
  api.render = async () => `<p>${inline("\\nope")}</p>`;
  for (const format of ["html", "pdf", "word"] as const) {
    document.body.innerHTML = "";
    await exportNote(api, { path: "n.md", text: "" } as never, format);
    expect(document.querySelector(".notice.bad")!.textContent, format).toContain("Undefined control sequence: \\nope");
  }
  api.render = async () => `<p>${inline("\\cancel x")}</p>`;
  document.body.innerHTML = "";
  await exportNote(api, { path: "n.md", text: "" } as never, "word");
  expect(document.querySelector(".notice.bad")!.textContent).toContain("Kept as source: $\\cancel x$ can't be written for Word (");
});

it("lists three mistakes at most", async () => {
  const api = new FakeVault({});
  api.render = async () => `<p>${inline("\\nope").repeat(5)}</p>`;
  await exportNote(api, { path: "n.md", text: "" } as never, "html");
  expect(document.querySelector(".notice.bad")!.textContent).toMatch(/^Exported n\.html\. Kept as source: (Undefined[^;]*; ){3}and 2 more\./);
});
