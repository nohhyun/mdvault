import { beforeEach, expect, it } from "vitest";
import { FakeVault } from "../src/api/fake";
import { toHtml } from "../src/viewers/markdown/export/html";
import { exportNote } from "../src/viewers/markdown/export";
import { toLatex } from "../src/viewers/markdown/export/latex";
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

it("LaTeX and Word keep the source of a formula as text", async () => {
  const note = await shown(`<p>a ${inline("x^2 % \\input{y}")} ${display("\n\\nope\n")}</p>`);
  const blocks = readNote(note, new Map());
  expect(toLatex(blocks).text).toContain("a \\$x\\textasciicircum{}2 \\% \\textbackslash{}input\\{y\\}\\$ \\$\\$ \\textbackslash{}nope \\$\\$\n");
  const word = toWord(blocks, "t").find((p) => p.name === "word/document.xml")!.text!;
  expect(word.replace(/<[^>]+>/g, "")).toContain("a $x^2 % \\input{y}$ $$ \\nope $$");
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
});

it("lists three mistakes at most", async () => {
  const api = new FakeVault({});
  api.render = async () => `<p>${inline("\\nope").repeat(5)}</p>`;
  await exportNote(api, { path: "n.md", text: "" } as never, "html");
  expect(document.querySelector(".notice.bad")!.textContent).toMatch(/^Exported n\.html\. Kept as source, because of mistakes: (Undefined[^;]*; ){3}and 2 more\./);
});
