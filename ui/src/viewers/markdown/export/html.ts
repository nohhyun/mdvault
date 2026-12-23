import { h } from "../../../dom";
import css from "./page.css?raw";
import type { Pictures } from "./pictures";

/** One file that needs nothing else. */
export async function toHtml(note: HTMLElement, name: string, pictures: Pictures): Promise<string> {
  const page = note.cloneNode(true) as HTMLElement;
  const originals = [...note.querySelectorAll("img")];
  page.querySelectorAll("img").forEach((img, i) => {
    const picture = pictures.get(originals[i]!);
    if (!picture) return;
    img.src = `data:${picture.mime};base64,${picture.data}`;
    // It may hold more pixels than it's shown with.
    img.setAttribute("width", String(picture.width));
  });
  const heading = page.querySelector("h1")?.cloneNode(true) as HTMLElement | undefined;
  heading?.querySelectorAll<HTMLElement>("[data-source]").forEach((el) => (el.textContent = el.dataset.source!));
  for (const el of page.querySelectorAll("*")) {
    for (const { name } of [...el.attributes]) if (name.startsWith("data-")) el.removeAttribute(name);
  }
  // These only carried line numbers.
  for (const div of page.querySelectorAll("div:not([class]):not([id])")) div.replaceWith(...div.childNodes);
  const lang = /[가-힣]/.test(page.textContent ?? "") && !/[a-z]{4}/i.test(page.textContent ?? "") ? "ko" : "en";
  const title = h("title", {}, heading?.textContent?.trim() || name);
  const math = page.querySelector(".katex") ? `\n${(await import("./math-css")).default}` : "";
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
${title.outerHTML}
<style>
${css.trim()}${math}
</style>
</head>
<body>
${page.innerHTML.trim().replace(/\n{3,}/g, "\n\n")}
</body>
</html>
`;
}
