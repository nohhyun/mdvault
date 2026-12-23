import { h } from "../../dom";

/** What a drawing may consist of. Not links, pictures or movement. */
const PARTS = new Set(("svg g path rect circle ellipse polygon polyline line text tspan title desc "
  + "defs linearGradient stop").split(" "));
/** Drawings, or what's wrong with them, by theme and source. Rendering a note again doesn't make them flash. */
const drawn = new Map<string, Element | string>();
const MOST = 200;

/**
 * Draws the Mermaid blocks, loading the library when it's first needed. One that can't be drawn keeps
 * its source, with the reason in `data-problem`. Each block is replaced inside `change`, so that the
 * caller can hold the page still. Stops when no longer `wanted`.
 */
export async function diagrams(root: HTMLElement, wanted: () => boolean, change: (replace: () => void) => void, light = false): Promise<void> {
  const theme = !light && matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "default";
  for (const code of root.querySelectorAll<HTMLElement>("pre > code.language-mermaid")) {
    const pre = code.parentElement!;
    const source = code.textContent ?? "";
    const key = `${theme}\n${source}`;
    // Without waiting for those already drawn, so that they appear together with the text.
    const result = drawn.get(key) ?? await draw(source, theme).catch(explain);
    if (!wanted()) return;
    if (drawn.size >= MOST) drawn.clear();
    drawn.set(key, result);
    change(() => {
      if (typeof result === "string") pre.dataset.problem = result;
      else pre.replaceWith(h("div.diagram", {}, result.cloneNode(true)));
    });
  }
}

async function draw(source: string, theme: "default" | "dark"): Promise<Element> {
  const { default: mermaid } = await import("mermaid");
  const config = {
    theme,
    // The strictest: no scripts, and nothing from the web.
    securityLevel: "stricter" as const,
    // What a note can't change, besides Mermaid's own list. Colors have to suit the page, and
    // the fonts are ones that have the same widths everywhere.
    secure: ["theme", "themeVariables", "darkMode", "fontFamily", "altFontFamily"],
    // WebKit prints shadows as coarse pixels.
    themeVariables: { dropShadow: "none", background: theme === "dark" ? "#1e1f22" : "#ffffff" },
    // Plain colors, which need no style sheet and work in any program.
    output: { cssVariables: false },
  };
  // Not `render`, which wants an id. Without one, ids are made from the source, so they never clash.
  await mermaid.prepare(source, { config });
  const { svg } = mermaid.renderSync(source, { config });
  // Parsed apart from the page, where nothing loads or runs before it's cleaned.
  return clean(new DOMParser().parseFromString(svg, "image/svg+xml").documentElement);
}

/** Mermaid removes what's harmful too, but an exported web page has no other protection. */
function clean(svg: Element): Element {
  for (const el of [svg, ...svg.querySelectorAll("*")]) {
    if (el.localName === "a") el.replaceWith(...el.childNodes);
    else if (!PARTS.has(el.localName)) el.remove();
    for (const { name, value } of [...el.attributes]) {
      if (/^on|href$|^cursor$/i.test(name) || /url\((?!#)|@import|\\/i.test(value)) el.removeAttribute(name);
    }
  }
  return svg;
}

function explain(e: unknown): string {
  const { code, shortMessage, line, diagnostics } = e as Partial<import("mermaid").MermaidError>;
  if (code === "UNSUPPORTED_DIAGRAM") return "The first line isn't a kind of diagram that Mermaid knows.";
  return diagnostics?.length ? `Line ${line}: ${shortMessage}` : shortMessage ?? String(e);
}
