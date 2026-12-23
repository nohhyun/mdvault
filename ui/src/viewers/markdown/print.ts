import type { Api } from "../../api";
import type { Doc } from "../../documents";
import { h } from "../../dom";
import { title } from "../../workbench";
import { finishedNote } from "./note";

const IMAGE_WAIT = 5000;

/** Prints the note as it is now, saved or not. */
export async function printNote(api: Api, doc: Doc): Promise<void> {
  await layOut(api, doc);
  await api.print(title(doc.path));
}

/**
 * Lays the note out in an element of its own, which only the print styles show. That stays until
 * the next one: the print panel lays it out again whenever the paper or scale changes, and
 * doesn't say when it's done.
 */
export async function layOut(api: Api, doc: Doc): Promise<HTMLElement> {
  const sheet = await finishedNote(api, doc);
  sheet.className = "sheet";
  // Hyphenation needs a language. Korean isn't hyphenated.
  sheet.lang = /[가-힣]/.test(doc.text) && !/[a-z]{4}/i.test(doc.text) ? "ko" : "en";
  keepHeadings(sheet);
  document.querySelector(".sheet")?.remove();
  document.body.append(sheet);
  const images = [...sheet.querySelectorAll("img")].map((img) => img.decode().catch(() => {}));
  await Promise.race([Promise.all(images), new Promise((done) => setTimeout(done, IMAGE_WAIT))]);
  return sheet;
}

/** WebKit may leave a heading alone at the bottom of a page, so it's tied to what follows. */
export function keepHeadings(sheet: HTMLElement): void {
  const blocks = [...sheet.children];
  const isHeading = (el: Element) => /^H[1-6]$/.test((el.firstElementChild ?? el).tagName);
  for (let i = 0; i < blocks.length; i++) {
    if (!isHeading(blocks[i]!)) continue;
    const group = h("div.keep");
    blocks[i]!.before(group);
    group.append(blocks[i]!);
    while (i + 1 < blocks.length && isHeading(blocks[i + 1]!)) group.append(blocks[++i]!);
    const next = blocks[i + 1];
    if (!next) break;
    // A long list or table may be split, so only its start is kept with the heading.
    const long = next.matches("ul, ol, table") || next.querySelector(":scope > :is(ul, ol, table)");
    if (long) group.classList.add("before-long");
    else group.append(blocks[++i]!);
  }
}
