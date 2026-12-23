import { expect, it } from "vitest";
import { FakeVault } from "../src/api/fake";
import { diagrams } from "../src/viewers/markdown/diagrams";
import { toHtml } from "../src/viewers/markdown/export/html";
import { findText } from "../src/viewers/markdown/find";
import { finishedNote } from "../src/viewers/markdown/note";

function note(...sources: string[]): HTMLElement {
  const root = document.createElement("article");
  for (const source of sources) {
    root.innerHTML += '<div data-line="1"><pre><code class="language-mermaid"></code></pre></div>';
    root.querySelector("div:last-child code")!.textContent = source;
  }
  return root;
}
async function draw(...sources: string[]): Promise<HTMLElement> {
  const root = note(...sources);
  await diagrams(root, () => true, (replace) => replace());
  return root;
}

it("draws each diagram, and leaves one with a mistake as it was typed", async () => {
  const root = await draw("flowchart LR\n  A[여행] --> B", "flowchart LR\n  A[x", "sequenceDiagram\n  A->>B: hi", "nonsense");
  expect(root.querySelectorAll(".diagram > svg")).toHaveLength(2);
  expect(root.querySelector("svg")!.textContent).toContain("여행");
  const wrong = [...root.querySelectorAll<HTMLElement>("pre")];
  expect(wrong.map((pre) => pre.textContent)).toEqual(["flowchart LR\n  A[x", "nonsense"]);
  expect(wrong[0]!.dataset.problem).toMatch(/^Line 2: /);
  expect(wrong[1]!.dataset.problem).toBe("The first line isn't a kind of diagram that Mermaid knows.");
});

it("shows what is already drawn right away, mistakes included", async () => {
  const sources = ["flowchart LR\n  again --> B", "flowchart LR\n  again[x", "pie\n  \"a\" : 1"];
  await draw(...sources);
  const root = note(...sources);
  void diagrams(root, () => true, (replace) => replace());
  expect(root.querySelectorAll("svg, [data-problem]")).toHaveLength(3);
});

it("stops when the note is no longer shown", async () => {
  const root = note("flowchart LR\n  late --> B");
  await diagrams(root, () => false, (replace) => replace());
  expect(root.querySelector("svg")).toBeNull();
});

const HOSTILE = {
  settings: `%%{init: {"securityLevel": "loose", "theme": "dark", "fontFamily": "x;} @import url(https://evil.test/a); {", "themeCSS": "* { background: url(https://evil.test/b) }",
    "themeVariables": {"mainBkg": "url(https://evil.test/c)", "lineColor": "#123456"}, "flowchart": {"htmlLabels": true, "theme": "dark"}, "imageLabels": true, "secure": []}}%%
flowchart LR
  A --> B`,
  frontmatter: "---\nconfig:\n  securityLevel: loose\n  imageLabels: true\n  linkSchemes: [javascript]\n  theme: dark\n  themeCSS: \"@import 'https://evil.test/d'\"\n---\nflowchart LR\n  A --> B",
  labels: "flowchart LR\n  A[\"<img src='https://evil.test/e.png' onerror='alert(1)'><script>alert(1)</script><iframe src='https://evil.test/f'></iframe>\"] --> B",
  links: 'flowchart LR\n  A --> B --> C --> D\n  click A "https://evil.test/g" "tip" _blank\n  click B "javascript:alert(1)"\n  click C call alert(1)\n  click D "other/page"',
  images: 'flowchart LR\n  A@{ img: "https://evil.test/h.png", w: 60, h: 60 }\n  B@{ img: "/i.png", w: 60, h: 60 }\n  C@{ img: "data:image/png;base64,iVBORw0KGgo=", w: 60, h: 60 }\n  D@{ icon: "fa:user" }\n  A --> B --> C --> D',
  styles: "flowchart LR\n  A --> B\n  classDef x fill:#f00,filter:url(https://evil.test/j),cursor:pointer\n  class A x",
  movement: "flowchart LR\n  A e1@--> B\n  B e2@--> C\n  e1@{ animate: true }\n  e2@{ step: 1 }",
  menus: 'sequenceDiagram\n  participant A\n  link A: Page @ https://evil.test/k\n  links A: {"E": "https://evil.test/l"}\n  A->>B: <b onclick="alert(1)">hi</b>',
};

it.each(Object.entries(HOSTILE))("nothing in a diagram can act, load or lead anywhere: %s", async (_, source) => {
  const root = await draw(source);
  const svg = root.querySelector("svg");
  // Refused altogether.
  if (!svg) return expect(root.querySelector("[data-problem]")).not.toBeNull();
  const allowed = /^(svg|g|path|rect|circle|ellipse|polygon|polyline|line|text|tspan|title|desc|defs|linearGradient|stop)$/;
  for (const el of [svg, ...svg.querySelectorAll("*")]) {
    expect(el.localName).toMatch(allowed);
    for (const { name, value } of el.attributes) {
      expect(name).not.toMatch(/^on|href$|^cursor$/);
      if (name !== "xmlns" && name !== "aria-label") expect(value).not.toMatch(/evil|:\/\/|javascript|@import|url\((?!#)/);
    }
  }
});

it("a note can't choose colors that don't suit the page, or the font", async () => {
  const [mine, plain] = await Promise.all([HOSTILE.settings, "flowchart LR\n  A --> B"].map(async (source) => (await draw(source)).querySelector("svg")!.outerHTML));
  expect(mine).toBe(plain);
});

it("finds the labels, each by itself, and not what isn't shown", async () => {
  const root = await draw('flowchart LR\n  A[One] --> B[Two]\n  click A "https://example.com" "hidden tip"');
  expect(["One", "Two", "OneTwo", "hidden"].map((query) => findText(root, query).length)).toEqual([1, 1, 0, 0]);
});

it("a web page holds the drawing itself, or the source of one with a mistake", async () => {
  const api = new FakeVault({});
  api.render = async () => note("flowchart LR\n  A --> B", "flowchart LR\n  A[x").innerHTML;
  const page = await toHtml(await finishedNote(api, { path: "n.md", text: "" } as never), "n", new Map());
  expect(page.match(/<svg/g)).toHaveLength(1);
  expect(page).toContain("A[x</code>");
  expect(page).not.toMatch(/data-|Line 2/);
});
