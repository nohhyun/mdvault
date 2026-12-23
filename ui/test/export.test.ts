import { beforeEach, expect, it, vi } from "vitest";
import { connectFake, FakeVault } from "../src/api/fake";
import { Documents } from "../src/documents";
import { markdown } from "../src/viewers/markdown";
import { toHtml } from "../src/viewers/markdown/export/html";
import { toLatex } from "../src/viewers/markdown/export/latex";
import { type Block, readNote } from "../src/viewers/markdown/export/model";
import { diagramsToImages, loadPictures, type Picture } from "../src/viewers/markdown/export/pictures";
import { toWord } from "../src/viewers/markdown/export/word";
import { finishedNote } from "../src/viewers/markdown/note";
import { Workbench } from "../src/workbench";

// There's no canvas here.
vi.mock(import("../src/viewers/markdown/export/pictures"), async (original) => {
  const real = await original();
  return { ...real, drawEmoji: (e: string) => ({ name: real.emojiName(e), mime: "image/png", data: "RU1P", width: 16, height: 16 }) };
});

const picture: Picture = { name: "image-1.png", mime: "image/png", data: "UElD", width: 1000, height: 500 };

function read(html: string): { note: HTMLElement; blocks: Block[]; pictures: Map<HTMLImageElement, Picture> } {
  const note = document.createElement("article");
  note.innerHTML = html;
  const pictures = new Map([...note.querySelectorAll("img")].map((img) => [img, picture]));
  return { note, pictures, blocks: readNote(note, pictures) };
}
const latex = (html: string) => toLatex(read(html).blocks).text.split("\\begin{document}\n\n")[1]!.replace("\\end{document}\n", "").trim();
const word = (html: string, part = "word/document.xml") => toWord(read(html).blocks, "A title").find((p) => p.name === part)!.text!;
const texts = (xml: string) => [...xml.matchAll(/<w:t [^>]*>([^<]*)/g)].map((m) => m[1]).join("");

beforeEach(() => {
  document.body.innerHTML = '<div id="app"></div>';
});

it("LaTeX: nothing in a note is taken as a command", () => {
  expect(latex("<p>\\input{x} 50% a_b #1 &amp; $x$ ~ ^ -- \"q\"</p>"))
    .toBe("\\textbackslash{}input\\{x\\} 50\\% a\\_b \\#1 \\& \\$x\\$ \\textasciitilde{} \\textasciicircum{} -- \"q\"");
  expect(latex("<pre><code>\\end{codeblock}\n  % x\n</code></pre>"))
    .toBe("\\begin{codeblock}{11}%\n\\textbackslash{}end\\{codeblock\\}\n  \\% x\n\\end{codeblock}");
  expect(latex('<p><a href="https://a.b/?x=1&amp;y=%20#z">l</a></p>')).toBe("\\href{https://a.b/?x=1\\&y=\\%20\\#z}{l}");
  // Brackets would become options.
  expect(latex("<ul><li>[x]</li></ul>")).toContain("\\item {}[x]");
  expect(latex("<table><tr><th>a</th></tr><tr><td>[b]</td></tr></table>")).toContain("{}[b] \\\\");
});

it("LaTeX: symbols, emoji and Korean", () => {
  const { text, pictures } = toLatex(read("<p>a → 👍🏽 ✅ 🇰🇷 ⚠️ é – 여행</p><pre><code>├─ ✅</code></pre>").blocks);
  expect(text).toContain("a \\sym{→} \\emoji{emoji-1f44d-1f3fd.png} \\emoji{emoji-2705.png} \\emoji{emoji-1f1f0-1f1f7.png} \\emoji{emoji-26a0-fe0f.png} é – 여행");
  expect(text).toContain("├─ \\emoji{emoji-2705.png}");
  expect(text).toContain("xeCJK");
  expect(pictures).toHaveLength(4);
  expect(toLatex(read("<p>plain 12 # *</p>").blocks).text).not.toMatch(/xeCJK|emoji|symbolfont|graphicspath|codeblock/);
});

it("LaTeX: a wide diagram gets smaller, other long lines are broken", () => {
  const size = (line: string) => /codeblock\}\{([\d.]+)/.exec(latex(`<pre><code>${line}</code></pre>`))![1];
  expect([size("x".repeat(78)), size("─".repeat(110)), size("─".repeat(400)), size("word ".repeat(60))]).toEqual(["11", "7.8", "5", "11"]);
});

it("LaTeX: a heading stays with what follows", () => {
  expect(latex("<h2>a</h2><p>b</p>")).toBe("\\section*{a}\n\nb");
  expect(latex("<h2>a</h2><ul><li>b</li></ul>")).toMatch(/^\\together\{6\}\n\\section\*\{a\}/);
});

it("LaTeX: lists, footnotes and tables", () => {
  expect(latex('<ol start="3"><li>a<ul><li><input type="checkbox" checked=""> b</li></ul></li></ol>'))
    .toBe("\\begin{enumerate}\n  \\setcounter{enumi}{2}\n  \\item a\n\n    \\begin{itemize}\n      \\item[$\\boxtimes$] b\n    \\end{itemize}\n\\end{enumerate}");
  const deep = latex("<ul><li>1".repeat(7) + "</li></ul>".repeat(7));
  expect(deep.match(/\\begin/g)).toHaveLength(4);
  expect(deep.match(/\\item /g)).toHaveLength(7);
  const note = '<p>x<sup class="footnote-reference"><a href="#md-1">1</a></sup></p><div class="footnote-definition" id="md-1">'
    + '<sup class="footnote-definition-label">1</sup><p>why<sup class="footnote-reference"><a href="#md-1">1</a></sup></p></div>';
  expect(latex(note)).toBe("x\\footnote{why}");
  const long = "word ".repeat(40);
  const table = latex(`<table><tr><th>a</th><th style="text-align: right">b</th></tr><tr><td>${long}</td><td>1</td></tr></table>`);
  expect(table).toMatch(/raggedright.*p\{0\.\d+.*raggedleft.*p\{0\.\d+/);
  expect(latex('<table><tr><th>a</th><th style="text-align: right">b</th></tr></table>')).toContain("\\fill}}lr@{}}");
  expect(latex(`<table><tr>${"<th>School</th>".repeat(14)}</tr></table>`)).toContain("\\footnotesize");
});

it("Word: well-formed, with everything in it", () => {
  const html = '<h1>T &amp; "q"</h1><h2>H</h2><p>a <strong>b<em>c</em></strong> <a href="https://x.y/?a=1&amp;b=2">l</a><br>2 <img alt="&lt;pic&gt;"></p>'
    + '<ol><li>one</li></ol><p>x<sup class="footnote-reference"><a href="#md-1">1</a></sup></p><ol><li>again<ul><li>in</li></ul></li></ol>'
    + "<pre><code>  if &lt;x&gt;\n\ny</code></pre><table><tr><th>k</th></tr><tr><td>v</td></tr></table><hr>"
    + '<div class="footnote-definition" id="md-1"><sup class="footnote-definition-label">1</sup><p>note <a href="https://z.z">z</a></p></div>';
  for (const part of toWord(read(html).blocks, "A <title>")) {
    if (!part.text) continue;
    const parsed = new DOMParser().parseFromString(part.text, "application/xml");
    expect(parsed.querySelector("parsererror"), part.name).toBeNull();
  }
  const xml = word(html);
  expect(texts(xml)).toBe("T &#38; &#34;q&#34;Ha bc l2 onexagainin  if &#60;x&#62;ykv");
  expect(xml).toContain('<w:pStyle w:val="Title"/>');
  expect(xml).toContain('<w:pStyle w:val="Heading1"/>');
  expect(texts(word(html, "word/footnotes.xml"))).toBe(" note z");
  expect(word(html, "word/_rels/footnotes.xml.rels")).toContain("https://z.z/");
  expect(word(html, "word/_rels/document.xml.rels")).toContain("media/image-1.png");
  // Every list counts by itself.
  expect([...xml.matchAll(/<w:numId w:val="(\d+)"/g)].map((m) => m[1])).toEqual(["1", "2", "3"]);
  expect(word('<ol start="3"><li>c</li></ol>', "word/numbering.xml")).toContain('<w:lvl w:ilvl="0"><w:start w:val="3"/><w:numFmt w:val="decimal"/>');
});

it("code is monospaced and colored in every format", async () => {
  const html = '<p>use <code>x</code></p><pre><code class="language-js"><span class="tok-keyword">const</span> a</code></pre>';
  expect(latex(html)).toContain("use \\texttt{x}");
  expect(latex(html)).toContain("\\codekeyword{const} a");
  const xml = word(html);
  expect(xml).toMatch(/w:ascii="Courier New"[^/]*\/><w:noProof\/><\/w:rPr><w:t [^>]*>x</);
  expect(xml).toMatch(/w:val="Code".*w:color w:val="8B3A8F"\/><\/w:rPr><w:t [^>]*>const</);
  expect(word(html, "word/styles.xml")).toMatch(/w:styleId="Code".*?w:ascii="Courier New"/);
  const { note, pictures } = read(html);
  expect(await toHtml(note, "n", pictures)).toMatch(/code \{ font-family: ui-monospace.*monospace;/);
  expect(await toHtml(note, "n", pictures)).toContain('<span class="tok-keyword">const</span>');
});

it("web page: one file, without anything of the app's", async () => {
  const { note, pictures } = read('<div data-line="1"><h1 id="md-a">A <em>b</em></h1></div><div data-line="2"><p><img src="vault://localhost/1/x.png" alt="p"></p></div>');
  const page = await toHtml(note, "file", pictures);
  expect(page).toContain("<title>A b</title>");
  expect(page).toMatch(/src="data:image\/png;base64,UElD".* width="1000"/);
  expect(page).not.toMatch(/vault:|data-line|<div>/);
  expect(note.innerHTML).toContain("vault://");
});

it("links to other notes become text, links within the note stay", async () => {
  const api = new FakeVault({});
  api.render = async () => '<h2 id="md-day-1">Day 1</h2><p><a class="internal" href="#" data-path="x.md">x</a> <a class="unresolved" href="#" data-path="y">y</a> <a class="internal" href="#" data-at="Day 1">d</a> <a href="https://a.b">w</a></p>';
  const note = await finishedNote(api, { path: "n.md", text: "" } as never);
  expect(note.querySelector("p")!.innerHTML).toBe('x y <a href="#md-day-1">d</a> <a href="https://a.b">w</a>');
});

it("exports the current text from the menu", async () => {
  const vault = new FakeVault({ "x/a.md": "one" });
  const documents = new Documents(vault);
  const workbench = new Workbench(document.getElementById("app")!, connectFake(vault), vault, documents, { md: async () => markdown });
  await workbench.start({ api: vault, documents, workbench }, []);
  await workbench.run("export-html");
  expect(vault.calls).toEqual([]);
  await workbench.openFile({ path: "x/a.md" });
  documents.find("x/a.md")!.edited(() => "edited");
  for (const id of ["html", "word", "latex", "latex-pdf", "pdf"]) await workbench.run(`export-${id}`);
  expect(vault.calls.filter((c) => c.startsWith("export"))).toEqual(["export html a", "export word a", "export latex a", "export latexPdf a", "export pdf a"]);
  expect(vault.exported[0]!.text).toContain("edited");
  expect(document.querySelector(".notice")!.textContent).toContain("Exported a.html.");
});

it("lets go of the images made from diagrams once they're read, even if that fails", async () => {
  const { note } = read('<div class="diagram"><svg viewBox="0 0 10 20"></svg></div>');
  const revoked = vi.spyOn(URL, "revokeObjectURL");
  diagramsToImages(note);
  const src = note.querySelector("img")!.src;
  expect(src).toMatch(/^blob:/);
  vi.spyOn(HTMLImageElement.prototype, "decode").mockRejectedValue(new Error("no pictures here"));
  await loadPictures(note);
  expect(revoked.mock.calls).toEqual([[src]]);
});
